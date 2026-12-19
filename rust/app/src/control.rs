use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use crate::{
    admission::{LIMITS, Registrations},
    cross_network, store, wire,
};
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
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder};
use serde_json::{Value, json};
use tokio::{
    sync::{Mutex, Semaphore, watch},
    task::JoinSet,
};
use uuid::Uuid;

mod ming;

#[derive(Clone)]
struct Session {
    db: DatabaseConnection,
    secure: bool,
    remote: Arc<Mutex<Remote>>,
    clients: Clients,
    source: IpAddr,
    auth: watch::Sender<Authentication>,
}

#[derive(Clone, Copy, PartialEq)]
enum Authentication {
    Pending,
    Accepted,
    Rejected,
}

type Registry = HashMap<String, Weak<Mutex<Remote>>>;

pub type Relays = Arc<Mutex<HashMap<i32, Arc<easytier::instance::factory::NativeCoreInstance>>>>;
#[derive(Clone, Default)]
pub struct Clients {
    metrics: Arc<Mutex<ming::History>>,
    sessions: Arc<Mutex<Registry>>,
    plan: Arc<Mutex<Option<crate::license::Plan>>>,
    registrations: Arc<Registrations>,
    pub relays: Relays,
}

impl Clients {
    pub async fn stop_device(&self, id: &str) {
        let Some(session) = self
            .sessions
            .lock()
            .await
            .remove(id)
            .and_then(|w| w.upgrade())
        else {
            return;
        };
        let Ok(inst) = Uuid::parse_str(id) else {
            return;
        };
        let _ = tokio::time::timeout(Duration::from_secs(3), async {
            let mut remote = session.lock().await;
            let mut instances = vec![inst];
            instances.extend(
                remote
                    .cross_networks
                    .iter()
                    .filter(|(_, (owner, _))| owner == id)
                    .map(|(id, _)| *id),
            );
            remote.delete_cross_instances(&instances).await
        })
        .await;
    }
    pub async fn retry(&self, id: &str, token: &str) -> Result<()> {
        let session = self
            .sessions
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
        *self.plan.lock().await = plan;
    }
    pub async fn inspect(&self, id: &str, token: &str) -> Result<Value> {
        self.inspect_instance(id, token, Uuid::parse_str(id)?, None)
            .await
    }

    pub(crate) async fn inspect_instance(
        &self,
        id: &str,
        token: &str,
        instance: Uuid,
        expected: Option<&manage::NetworkConfig>,
    ) -> Result<Value> {
        let session = self
            .sessions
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
        if let Some(expected) = expected {
            ensure!(
                remote
                    .cross_networks
                    .get(&instance)
                    .is_some_and(|(owner, deployed)| owner == id && deployed == expected),
                "pending configuration"
            );
        }
        let response = tokio::time::timeout(
            Duration::from_secs(3),
            remote.client.collect_network_info(
                BaseController::default(),
                manage::CollectNetworkInfoRequest {
                    inst_ids: vec![instance.into()],
                },
            ),
        )
        .await??;
        let info = response
            .info
            .and_then(|mut data| data.map.remove(&instance.to_string()))
            .ok_or_else(|| anyhow::anyhow!("instance unavailable"))?;
        let node = info.my_node_info.unwrap_or_default();
        let virtual_ipv6 = node
            .virtual_ipv6
            .as_ref()
            .filter(|address| address.address.is_some() && address.network_length <= 128)
            .map(ToString::to_string);
        let public_ipv6 = node
            .ips
            .as_ref()
            .and_then(|ips| ips.public_ipv6.as_ref())
            .map(ToString::to_string);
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
        let links: Vec<_> = info.peers.iter().flat_map(|peer| {
                let primary=peer.default_conn_id.as_ref().map(ToString::to_string);
                peer.conns.iter().map(move|conn|(conn,primary.as_ref()==Some(&conn.conn_id)))
            })
            .filter(|(conn,_)| !conn.is_closed).take(512).map(|(conn,primary)| json!({
                "primary":primary,
                "id": conn.conn_id, "peer": conn.peer_id, "protocol": conn.tunnel.as_ref().map(|tunnel| &tunnel.tunnel_type),
                "addressFamily": conn.tunnel.as_ref().and_then(crate::relay::address_family),
                "latency": conn.stats.as_ref().map(|stats| stats.latency_us),
                "rx": conn.stats.as_ref().map(|stats| stats.rx_bytes),
                "tx": conn.stats.as_ref().map(|stats| stats.tx_bytes),
                "loss": conn.loss_rate
            })).collect();
        Ok(
            json!({"time":store::now(), "peer":node.peer_id, "running":info.running,
            "listeners":node.listeners.iter().map(|l|l.url.as_str()).collect::<Vec<_>>(),"udp":stun.udp_nat_type().as_str_name(), "tcp":stun.tcp_nat_type().as_str_name(),
            "routes":routes, "links":links, "revision":remote.applied.get(id),"addresses":remote.addresses.get(id),
            "virtualIpv6":virtual_ipv6,"publicIpv6":public_ipv6}),
        )
    }
}

struct Remote {
    connected_since: i64,
    ming: ming::State,
    client: Box<dyn WebClientService<Controller = BaseController> + Send>,
    identity: Option<(String, String)>,
    device_id: Option<String>,
    applied: HashMap<String, i32>,
    dns_tiers: HashMap<String, u8>,
    forwards: HashMap<String, Vec<manage::PortForwardConfig>>,
    tokens: HashMap<String, String>,
    addresses: HashMap<String, Vec<String>>,
    cross_networks: HashMap<Uuid, (String, manage::NetworkConfig)>,
}

impl Remote {
    fn accepts(&self, endpoint: &store::Endpoint, node: &store::device::Model) -> bool {
        if !self.ming.negotiated || self.device_id.as_deref() != Some(&node.id) {
            return endpoint.advertised_to(&node.id, &node.version);
        }
        endpoint.enabled
            && (matches!(endpoint.protocol.as_str(), "tcp" | "udp")
                || self
                    .ming
                    .capabilities
                    .iter()
                    .any(|cap| cap.strip_prefix("transport.") == Some(endpoint.protocol.as_str())))
    }

    async fn delete_cross_instances(&mut self, ids: &[Uuid]) -> Result<()> {
        self.client
            .delete_network_instance(
                BaseController::default(),
                manage::DeleteNetworkInstanceRequest {
                    inst_ids: ids.iter().copied().map(Into::into).collect(),
                },
            )
            .await?;
        for id in ids {
            self.cross_networks.remove(id);
        }
        Ok(())
    }

    async fn reconcile_cross_networks(
        &mut self,
        desired: HashMap<Uuid, (String, manage::NetworkConfig)>,
        running: &[String],
    ) -> Result<()> {
        let mut removed: Vec<_> = self
            .cross_networks
            .keys()
            .filter(|id| !desired.contains_key(id))
            .copied()
            .collect();
        removed.extend(
            running
                .iter()
                .filter_map(|id| Uuid::parse_str(id).ok())
                .filter(|id| {
                    cross_network::managed_instance(*id)
                        && !self.cross_networks.contains_key(id)
                        && !desired.contains_key(id)
                }),
        );
        if !removed.is_empty() {
            self.delete_cross_instances(&removed).await?;
        }
        for (id, (owner, config)) in desired {
            if self
                .cross_networks
                .get(&id)
                .is_some_and(|(_, previous)| previous == &config)
                && running.contains(&id.to_string())
            {
                continue;
            }
            self.client
                .run_network_instance(
                    BaseController::default(),
                    manage::RunNetworkInstanceRequest {
                        inst_id: Some(id.into()),
                        config: Some(config.clone()),
                        overwrite: true,
                        source: manage::ConfigSource::Web as i32,
                    },
                )
                .await?;
            self.cross_networks.insert(id, (owner, config));
        }
        Ok(())
    }

    async fn reconcile(
        &mut self,
        db: &DatabaseConnection,
        net: store::network::Model,
        node: store::device::Model,
        tier: u8,
        relays: &Relays,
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
            if store::address_hold::pending(db, &node.id).await? {
                store::address_hold::confirm_stopped(db, &node.id).await?;
            }
            return Ok(());
        }
        let forwards = crate::tunnels::forwards(db, &node).await?;
        let sites = store::site::Entity::find()
            .filter(store::site::Column::Network.eq(net.id))
            .filter(store::site::Column::Enabled.eq(true))
            .order_by_asc(store::site::Column::Priority)
            .order_by_asc(store::site::Column::Node)
            .all(db)
            .await?;
        let mut addresses = vec![];
        if !sites.is_empty() {
            let ready = store::device::Entity::find()
                .filter(store::device::Column::Network.eq(net.id))
                .filter(store::device::Column::Status.eq("approved"))
                .filter(store::device::Column::Running.eq(true))
                .filter(store::device::Column::Failed.eq(false))
                .filter(store::device::Column::Seen.gt(store::now() - 20))
                .all(db)
                .await?;
            for site in &sites {
                if site.node != node.id
                    && let Some(source) = ready.iter().find(|d| d.id == site.node)
                {
                    let mut endpoints = site.endpoints()?;
                    endpoints.sort_by_key(|endpoint| {
                        url::Url::parse(&endpoint.listen)
                            .ok()
                            .and_then(|url| url.host_str().map(|host| host.starts_with('[')))
                            .unwrap_or(false)
                    });
                    addresses.extend(
                        endpoints
                            .into_iter()
                            .filter(|ep| {
                                self.accepts(ep, &node)
                                    && (store::ming_transports(&source.version).is_none()
                                        || ep.advertised_to(&source.id, &source.version))
                            })
                            .map(|ep| ep.public),
                    );
                }
            }
        }
        if net.transports.is_some() {
            let live = relays
                .lock()
                .await
                .get(&net.id)
                .map(|r| r.running_listeners())
                .unwrap_or_default();
            let mut endpoints = net.extra()?;
            endpoints.sort_by_key(|endpoint| {
                url::Url::parse(&endpoint.listen)
                    .ok()
                    .and_then(|url| url.host_str().map(|host| host.starts_with('[')))
                    .unwrap_or(false)
            });
            for ep in endpoints.into_iter().filter(|ep| self.accepts(ep, &node)) {
                let requested = url::Url::parse(&ep.listen)?;
                if live.iter().any(|u| {
                    u.scheme() == requested.scheme()
                        && u.port_or_known_default() == requested.port_or_known_default()
                        && u.host_str() == requested.host_str()
                }) {
                    let ipv6 = requested
                        .host_str()
                        .is_some_and(|host| host.starts_with('['));
                    let mut public = url::Url::parse(&ep.public)?;
                    let host = net
                        .builtin_host(ipv6, public.host_str().unwrap_or_default())
                        .to_owned();
                    public.set_host(Some(&host))?;
                    addresses.push(public.to_string());
                }
            }
        }
        addresses.extend(net.default_peers()?);
        if self.addresses.get(&node.id) == Some(&addresses)
            && self.applied.get(&node.id) == Some(&net.revision)
            && self
                .dns_tiers
                .get(&node.id)
                .is_none_or(|previous| *previous == tier)
            && self.forwards.get(&node.id) == Some(&forwards)
            && node.running
            && !node.failed
        {
            if store::address_hold::pending(db, &node.id).await?
                && let Ok(Ok(response)) = tokio::time::timeout(
                    Duration::from_secs(3),
                    self.client.collect_network_info(
                        BaseController::default(),
                        manage::CollectNetworkInfoRequest { inst_ids: vec![id] },
                    ),
                )
                .await
                && let Some(info) = response.info.and_then(|mut data| data.map.remove(&node.id))
                && info.running
                && info.error_msg.is_none()
                && info
                    .my_node_info
                    .and_then(|info| info.virtual_ipv4)
                    .and_then(|ipv4| ipv4.address)
                    .is_some_and(|address| address.to_string() == node.ip)
            {
                store::address_hold::confirm(db, &net, &node).await?;
            }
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
        config.peer_urls.clone_from(&addresses);
        if let Some(site) = sites.iter().find(|s| s.node == node.id) {
            if site.dedicated {
                config.no_tun = Some(true);
            }
            for ep in site.endpoints()?.into_iter().filter(|ep| {
                ep.enabled
                    && (store::ming_transports(&node.version).is_none() || self.accepts(ep, &node))
            }) {
                if !config.listener_urls.contains(&ep.listen) {
                    config.listener_urls.push(ep.listen);
                }
                if !config.mapped_listeners.contains(&ep.public) {
                    config.mapped_listeners.push(ep.public);
                }
            }
        }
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
        self.addresses.insert(node.id.clone(), addresses);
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
        let reject = || {
            self.auth.send_replace(Authentication::Rejected);
            error::Error::Shutdown
        };
        if !self.secure || *self.auth.borrow() == Authentication::Rejected {
            return Err(reject());
        }
        let request = wire::HeartbeatRequest::decode(request.encode_to_vec().as_slice())
            .map_err(|_| reject())?;
        let mut remote = self.remote.lock().await;
        let identity = (
            store::identity(&request).map_err(|_| reject())?,
            request.user_token.clone(),
        );
        if remote.identity.get_or_insert_with(|| identity.clone()) != &identity {
            return Err(reject());
        }
        let pairs = if request.user_token.starts_with("site_") {
            store::site_heartbeat(&self.db, &request)
                .await
                .map(|pair| vec![pair])
        } else if request.user_token.starts_with("prok_") {
            store::pro_heartbeat_from(
                &self.db,
                &request,
                Some((self.source, &self.clients.registrations)),
            )
            .await
        } else {
            store::heartbeat_from(
                &self.db,
                &request,
                remote.device_id.as_deref(),
                Some((self.source, &self.clients.registrations)),
            )
            .await
            .map(|pair| {
                if pair.1.status != "deleted" {
                    remote.device_id = Some(pair.1.id.clone());
                }
                vec![pair]
            })
        }
        .map_err(|_| reject())?;
        let mut ids = Vec::new();
        let tier = self
            .clients
            .plan
            .lock()
            .await
            .as_ref()
            .map_or(1, |plan| plan.active_tier());
        let mut desired = HashMap::new();
        for (network, device) in pairs {
            if remote.device_id.as_deref() == Some(&device.id) {
                remote.ming.approved = device.status == "approved";
            }
            ids.push(device.id.clone());
            match cross_network::desired(&self.db, &network, &device).await {
                Ok(configs) => desired.extend(
                    configs
                        .into_iter()
                        .map(|(id, config)| (id, (device.id.clone(), config))),
                ),
                Err(error) => eprintln!(
                    "cross-network planning for device {} failed: {error}",
                    device.id
                ),
            }
            remote
                .reconcile(&self.db, network, device, tier, &self.clients.relays)
                .await
                .map_err(|_| error::Error::Shutdown)?;
        }
        let running: Vec<_> = request
            .running_network_instances
            .iter()
            .map(ToString::to_string)
            .collect();
        if let Ok(Err(_)) = tokio::time::timeout(
            Duration::from_secs(3),
            remote.reconcile_cross_networks(desired, &running),
        )
        .await
        {
            eprintln!("cross-network configuration failed");
        }
        let mut clients = self.clients.sessions.lock().await;
        clients.retain(|_, client| client.strong_count() > 0);
        for id in ids {
            clients.insert(id, Arc::downgrade(&self.remote));
        }
        self.auth.send_if_modified(|state| {
            let first = *state == Authentication::Pending;
            if first {
                *state = Authentication::Accepted;
            }
            first
        });
        Ok(web::HeartbeatResponse {
            heartbeat_interval_ms: Some(5000),
            heartbeat_timeout_ms: Some(10000),
        })
    }
}

pub async fn monitor_access(db: &DatabaseConnection, clients: &Clients) {
    let mut timer = tokio::time::interval(Duration::from_secs(1));
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut stops = JoinSet::new();
    let mut pending_cleanup = Instant::now();
    loop {
        timer.tick().await;
        while stops.try_join_next().is_some() {}
        if pending_cleanup <= Instant::now() {
            clients.metrics.lock().await.prune();
            if let Err(error) = store::expire_pending(db, store::now()).await {
                eprintln!("pending device cleanup failed: {error}");
            }
            if let Err(error) = store::expire_pro(db, store::now()).await {
                eprintln!("unattached device cleanup failed: {error}");
            }
            if let Err(error) = store::access::expire_unused_keys(db, store::now()).await {
                eprintln!("unused access key cleanup failed: {error}");
            }
            pending_cleanup = Instant::now() + Duration::from_secs(60);
        }
        match store::access::expire(db, store::now()).await {
            Ok(ids) => {
                for id in ids {
                    let clients = clients.clone();
                    stops.spawn(async move {
                        clients.stop_device(&id).await;
                    });
                }
            }
            Err(error) => eprintln!("device expiration failed: {error}"),
        }
    }
}

async fn session(
    db: DatabaseConnection,
    tunnel: Box<dyn Tunnel>,
    clients: Clients,
    source: IpAddr,
) -> Result<()> {
    let deadline = tokio::time::Instant::now() + LIMITS.heartbeat_timeout;
    let (tunnel, secure) = tokio::time::timeout_at(
        deadline,
        web_security::accept_or_upgrade_server_tunnel(tunnel),
    )
    .await??;
    let rpc = BidirectRpcManager::new().set_rx_timeout(Some(Duration::from_secs(45)));
    let client = rpc
        .rpc_client()
        .scoped_client::<WebClientServiceClientFactory<BaseController>>(1, 1, String::new());
    let remote = Mutex::new(Remote {
        connected_since: store::now(),
        ming: ming::State::default(),
        client,
        identity: None,
        device_id: None,
        applied: HashMap::new(),
        dns_tiers: HashMap::new(),
        forwards: HashMap::new(),
        tokens: HashMap::new(),
        addresses: HashMap::new(),
        cross_networks: HashMap::new(),
    });
    let (auth, mut accepted) = watch::channel(Authentication::Pending);
    let session = Session {
        db,
        secure,
        remote: remote.into(),
        clients,
        source,
        auth,
    };
    rpc.rpc_server().registry().register(
        ming_proto::v1::MingControlServiceServer::new(session.clone()),
        ming_proto::DOMAIN,
    );
    rpc.rpc_server()
        .registry()
        .register(WebServerServiceServer::new(session), "");
    rpc.run_with_tunnel(tunnel);
    let done = rpc.wait();
    tokio::pin!(done);
    tokio::select! {
        _ = &mut done => return Ok(()),
        _ = tokio::time::timeout_at(deadline, accepted.wait_for(|state| *state != Authentication::Pending)) => {}
    }
    if *accepted.borrow() == Authentication::Accepted {
        tokio::select! {
            _ = &mut done => return Ok(()),
            _ = accepted.wait_for(|state| *state == Authentication::Rejected) => {}
        }
    }
    rpc.stop().await;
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
    let mut sources: HashMap<IpAddr, Weak<Semaphore>> = HashMap::new();
    loop {
        let tunnel = listener.accept().await?;
        while sessions.try_join_next().is_some() {}
        if sessions.len() >= LIMITS.connections {
            continue;
        }
        let Some(source) = tunnel
            .info()
            .and_then(|info| info.resolved_remote_addr.or(info.remote_addr))
            .and_then(|addr| {
                let url = url::Url::parse(&addr.url).ok()?;
                let host = url.host_str()?.trim_matches(['[', ']']);
                host.parse::<IpAddr>().ok().map(|ip| ip.to_canonical())
            })
        else {
            continue;
        };
        sources.retain(|_, slots| slots.strong_count() > 0);
        let entry = sources.entry(source).or_default();
        let slots = entry.upgrade().unwrap_or_else(|| {
            let slots = Arc::new(Semaphore::new(LIMITS.connections_ip));
            *entry = Arc::downgrade(&slots);
            slots
        });
        if let Ok(permit) = slots.try_acquire_owned() {
            let db = db.clone();
            let clients = clients.clone();
            sessions.spawn(async move {
                let _permit = permit;
                session(db, tunnel, clients, source).await
            });
        }
    }
}
