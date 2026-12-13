use std::{net::SocketAddr, time::Duration};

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
use tokio::{sync::Mutex, task::JoinSet};
use uuid::Uuid;

#[derive(Clone)]
struct Session {
    db: DatabaseConnection,
    secure: bool,
    remote: std::sync::Arc<Mutex<Remote>>,
}

struct Remote {
    client: Box<dyn WebClientService<Controller = BaseController> + Send>,
    device: Option<String>,
    applied: Option<i32>,
}

impl Remote {
    async fn reconcile(
        &mut self,
        db: &DatabaseConnection,
        net: store::network::Model,
        node: store::device::Model,
    ) -> Result<()> {
        ensure!(
            self.device.get_or_insert_with(|| node.id.clone()) == &node.id,
            "identity changed"
        );
        let id = Uuid::parse_str(&node.id)?.into();
        if node.status != "approved" {
            if node.running || node.failed || self.applied.is_some() {
                self.client
                    .delete_network_instance(
                        BaseController::default(),
                        manage::DeleteNetworkInstanceRequest { inst_ids: vec![id] },
                    )
                    .await?;
                self.applied = None;
            }
            return Ok(());
        }
        if self.applied == Some(net.revision) && node.running && !node.failed {
            return Ok(());
        }
        let base = store::policy::Entity::find_by_id(net.id.to_string())
            .one(db)
            .await?;
        let overrides = store::policy::Entity::find_by_id(node.id.clone())
            .one(db)
            .await?;
        let config = crate::policy::compose(
            &net,
            &node,
            base.as_ref().map_or("{}", |row| &row.body),
            overrides.as_ref().map_or("{}", |row| &row.body),
        )?;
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
        self.applied = Some(net.revision);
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
        let (network, device) = store::heartbeat(&self.db, &request)
            .await
            .map_err(|_| error::Error::Shutdown)?;
        remote
            .reconcile(&self.db, network, device)
            .await
            .map_err(|_| error::Error::Shutdown)?;
        Ok(web::HeartbeatResponse {
            heartbeat_interval_ms: Some(5000),
            heartbeat_timeout_ms: Some(10000),
        })
    }
}

async fn session(db: DatabaseConnection, tunnel: Box<dyn Tunnel>) -> Result<()> {
    let (tunnel, secure) = web_security::accept_or_upgrade_server_tunnel(tunnel).await?;
    let rpc = BidirectRpcManager::new().set_rx_timeout(Some(Duration::from_secs(45)));
    let client = rpc
        .rpc_client()
        .scoped_client::<WebClientServiceClientFactory<BaseController>>(1, 1, String::new());
    let remote = Mutex::new(Remote {
        client,
        device: None,
        applied: None,
    });
    rpc.rpc_server().registry().register(
        WebServerServiceServer::new(Session {
            db,
            secure,
            remote: remote.into(),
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

pub async fn serve(mut listener: RuntimeRpcListener, db: DatabaseConnection) -> Result<()> {
    let mut sessions = JoinSet::new();
    loop {
        while sessions.try_join_next().is_some() {}
        if sessions.len() >= 512 {
            sessions.join_next().await;
        }
        let tunnel = listener.accept().await?;
        sessions.spawn(session(db.clone(), tunnel));
    }
}
