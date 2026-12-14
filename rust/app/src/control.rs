use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Weak},
    time::Duration,
};

use crate::{store, wire};
use anyhow::{Result, ensure};
use easytier::proto::{
    api::manage::{self, WebClientService, WebClientServiceClientFactory},
    rpc::standalone::{RuntimeRpcListener, runtime_rpc_listener},
    rpc_types::{controller::BaseController, error},
    web::{self, WebServerService, WebServerServiceServer},
};
use easytier_core::{
    rpc::bidirect::BidirectRpcManager,
    socket::SocketListener,
    tunnel::{Tunnel, web_security},
};
use prost::Message;
use sea_orm::{DatabaseConnection, EntityTrait};
use serde_json::{Value, json};
use tokio::{sync::Mutex, task::JoinSet};
use uuid::Uuid;

#[derive(Clone)]
struct Session {
    db: DatabaseConnection,
    secure: bool,
    remote: Arc<Mutex<Remote>>,
    clients: Clients,
}

type Registry = HashMap<String, Weak<Mutex<Remote>>>;

#[derive(Clone, Default)]
pub struct Clients(
    Arc<Mutex<Registry>>,
    Arc<Mutex<Option<crate::license::Plan>>>,
);

impl Clients {
    pub async fn retry(&self, id: &str, token: &str) -> Result<()> {
        let session = self
            .0
            .lock()
            .await
            .get(id)
            .and_then(Weak::upgrade)
            .ok_or_else(|| anyhow::anyhow!("offline"))?;
        let mut remote = session.try_lock()?;
        ensure!(
            remote
                .tokens
                .get(id)
                .is_some_and(|current| current == token),
            "stale session"
        );
        remote.applied.remove(id);
        Ok(())
    }
    pub async fn set_plan(&self, plan: Option<crate::license::Plan>) {
        *self.1.lock().await = plan;
    }
    pub async fn inspect(&self, id: &str, token: &str) -> Result<Value> {
        let session = self
            .0
            .lock()
            .await
            .get(id)
            .and_then(Weak::upgrade)
            .ok_or_else(|| anyhow::anyhow!("offline"))?;
        let remote = session.try_lock()?;
        ensure!(
            remote
                .tokens
                .get(id)
                .is_some_and(|current| current == token),
            "stale session"
        );
        let response = tokio::time::timeout(
            Duration::from_secs(3),
            remote.client.collect_network_info(
                BaseController::default(),
                manage::CollectNetworkInfoRequest {
                    inst_ids: vec![Uuid::parse_str(id)?.into()],
                },
            ),
        )
        .await??;
        let info = response
            .info
            .and_then(|mut data| data.map.remove(id))
            .ok_or_else(|| anyhow::anyhow!("instance unavailable"))?;
        let node = info.my_node_info.unwrap_or_default();
        let stun = node.stun_info.unwrap_or_default();
        let routes: Vec<_> = info
            .routes
            .iter()
            .take(512)
            .map(|route| {
                json!({
                    "peer": route.peer_id, "via": route.next_hop_peer_id,
                    "host": route.hostname, "ip": route.ipv4_addr.as_ref().filter(|addr| addr.network_length <= 32).map(ToString::to_string),
                    "subnets": route.proxy_cidrs, "cost": route.cost
                })
            })
            .collect();
        let links: Vec<_> = info.peers.iter().flat_map(|peer| &peer.conns)
            .filter(|conn| !conn.is_closed).take(512).map(|conn| json!({
                "id": conn.conn_id, "peer": conn.peer_id, "protocol": conn.tunnel.as_ref().map(|tunnel| &tunnel.tunnel_type),
                "latency": conn.stats.as_ref().map(|stats| stats.latency_us),
                "rx": conn.stats.as_ref().map(|stats| stats.rx_bytes),
                "tx": conn.stats.as_ref().map(|stats| stats.tx_bytes),
                "loss": conn.loss_rate
            })).collect();
        Ok(
            json!({"time":store::now(), "peer":node.peer_id, "running":info.running,
            "udp":stun.udp_nat_type().as_str_name(), "tcp":stun.tcp_nat_type().as_str_name(),
            "routes":routes, "links":links, "revision":remote.applied.get(id)}),
        )
    }
}

struct Remote {
    client: Box<dyn WebClientService<Controller = BaseController> + Send>,
    identity: Option<(String, String)>,
    applied: HashMap<String, i32>,
    dns_tiers: HashMap<String, u8>,
    forwards: HashMap<String, Vec<manage::PortForwardConfig>>,
    tokens: HashMap<String, String>,
}

impl Remote {
    async fn reconcile(
        &mut self,
        db: &DatabaseConnection,
        net: store::network::Model,
        node: store::device::Model,
        tier: u8,
    ) -> Result<()> {
        self.tokens.insert(node.id.clone(), net.token.clone());
        let id = Uuid::parse_str(&node.id)?.into();
        if node.status != "approved" {
            if node.running || node.failed || self.applied.contains_key(&node.id) {
                self.client
                    .delete_network_instance(
                        BaseController::default(),
                        manage::DeleteNetworkInstanceRequest { inst_ids: vec![id] },
                    )
                    .await?;
                self.applied.remove(&node.id);
                self.dns_tiers.remove(&node.id);
                self.forwards.remove(&node.id);
            }
            return Ok(());
        }
        let forwards = crate::tunnels::forwards(db, &node).await?;
        if self.applied.get(&node.id) == Some(&net.revision)
            && self
                .dns_tiers
                .get(&node.id)
                .is_none_or(|previous| *previous == tier)
            && self.forwards.get(&node.id) == Some(&forwards)
            && node.running
            && !node.failed
        {
            return Ok(());
        }
        let base = store::policy::Entity::find_by_id(net.id.to_string())
            .one(db)
            .await?;
        let overrides = store::policy::Entity::find_by_id(node.id.clone())
            .one(db)
            .await?;
        let mut config = crate::policy::compose(
            &net,
            &node,
            base.as_ref().map_or("{}", |row| &row.body),
            overrides.as_ref().map_or("{}", |row| &row.body),
        )?;
        config.port_forwards.extend_from_slice(&forwards);
        let uses_dns = config.enable_magic_dns.is_some() || config.dns.is_some();
        crate::policy::apply_dns_tier(&mut config, tier);
        self.client
            .run_network_instance(
                BaseController::default(),
                manage::RunNetworkInstanceRequest {
                    inst_id: Some(id),
                    config: Some(config),
                    overwrite: true,
                    source: manage::ConfigSource::Web as i32,
                },
            )
            .await?;
        self.forwards.insert(node.id.clone(), forwards);
        if uses_dns {
            self.dns_tiers.insert(node.id.clone(), tier);
        } else {
            self.dns_tiers.remove(&node.id);
        }
        self.applied.insert(node.id, net.revision);
        Ok(())
    }
}

#[async_trait::async_trait]
impl WebServerService for Session {
    type Controller = BaseController;

    async fn get_feature(
        &self,
        _: BaseController,
        _: web::GetFeatureRequest,
    ) -> error::Result<web::GetFeatureResponse> {
        Ok(web::GetFeatureResponse {
            support_encryption: web_security::web_secure_tunnel_supported(),
        })
    }

    async fn heartbeat(
        &self,
        _: BaseController,
        request: web::HeartbeatRequest,
    ) -> error::Result<web::HeartbeatResponse> {
        if !self.secure {
            return Err(error::Error::Shutdown);
        }
        let request = wire::HeartbeatRequest::decode(request.encode_to_vec().as_slice())?;
        let mut remote = self.remote.lock().await;
        let identity = (
            store::identity(&request).map_err(|_| error::Error::Shutdown)?,
            request.user_token.clone(),
        );
        if remote.identity.get_or_insert_with(|| identity.clone()) != &identity {
            return Err(error::Error::Shutdown);
        }
        let pairs = if request.user_token.starts_with("prok_") {
            store::pro_heartbeat(&self.db, &request).await
        } else {
            store::heartbeat(&self.db, &request)
                .await
                .map(|pair| vec![pair])
        }
        .map_err(|_| error::Error::Shutdown)?;
        let mut ids = Vec::new();
        let tier = self
            .clients
            .1
            .lock()
            .await
            .as_ref()
            .map_or(1, |plan| plan.active_tier());
        for (network, device) in pairs {
            ids.push(device.id.clone());
            remote
                .reconcile(&self.db, network, device, tier)
                .await
                .map_err(|_| error::Error::Shutdown)?;
        }
        let mut clients = self.clients.0.lock().await;
        clients.retain(|_, client| client.strong_count() > 0);
        for id in ids {
            clients.insert(id, Arc::downgrade(&self.remote));
        }
        Ok(web::HeartbeatResponse {
            heartbeat_interval_ms: Some(5000),
            heartbeat_timeout_ms: Some(10000),
        })
    }
}

async fn session(db: DatabaseConnection, tunnel: Box<dyn Tunnel>, clients: Clients) -> Result<()> {
    let (tunnel, secure) = web_security::accept_or_upgrade_server_tunnel(tunnel).await?;
    let rpc = BidirectRpcManager::new().set_rx_timeout(Some(Duration::from_secs(45)));
    let client = rpc
        .rpc_client()
        .scoped_client::<WebClientServiceClientFactory<BaseController>>(1, 1, String::new());
    let remote = Mutex::new(Remote {
        client,
        identity: None,
        applied: HashMap::new(),
        dns_tiers: HashMap::new(),
        forwards: HashMap::new(),
        tokens: HashMap::new(),
    });
    rpc.rpc_server().registry().register(
        WebServerServiceServer::new(Session {
            db,
            secure,
            remote: remote.into(),
            clients,
        }),
        "",
    );
    rpc.run_with_tunnel(tunnel);
    rpc.wait().await;
    Ok(())
}

pub async fn listen(addr: SocketAddr) -> Result<RuntimeRpcListener> {
    ensure!(
        web_security::web_secure_tunnel_supported(),
        "EasyTier secure tunnel unavailable"
    );
    let mut listener = runtime_rpc_listener(addr);
    listener.listen().await?;
    Ok(listener)
}

pub async fn serve(
    mut listener: RuntimeRpcListener,
    db: DatabaseConnection,
    clients: Clients,
) -> Result<()> {
    let mut sessions = JoinSet::new();
    loop {
        while sessions.try_join_next().is_some() {}
        if sessions.len() >= 512 {
            sessions.join_next().await;
        }
        let tunnel = listener.accept().await?;
        sessions.spawn(session(db.clone(), tunnel, clients.clone()));
    }
}
