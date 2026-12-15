use super::*;
use crate::store::{portal, wg_client};
use base64::{Engine, engine::general_purpose::STANDARD};
use easytier::{
    common::config::{
        ConfigLoader, NetworkIdentity, TomlConfigLoader, VpnPortalClientConfig, VpnPortalConfig,
    },
    instance::factory::create_native_instance,
};
use easytier_core::{management::apply_config_patch, tunnel::ring::create_ring_tunnel_pair};
use easytier_proto::api::config::{ConfigPatchAction, InstanceConfigPatch, VpnPortalClientPatch};
use sea_orm::ConnectionTrait;

pub(super) type Gateways = HashMap<i32, Arc<NativeCoreInstance>>;

pub(super) async fn list(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(network): Path<i32>,
) -> Reply {
    let actor = hub.user(&headers).await?;
    if !matches!(actor.role.as_str(), "admin" | "owner") {
        return Err(StatusCode::FORBIDDEN);
    }
    network::Entity::find_by_id(network)
        .filter(network::Column::Workspace.eq(&actor.workspace))
        .filter(network::Column::Embedded.eq(true))
        .one(&hub.db)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let gateway = portal::Entity::find_by_id(network)
        .one(&hub.db)
        .await
        .map_err(internal)?;
    let rows = clients(&hub.db, network).await.map_err(internal)?;
    let instance = hub.gateways.lock().await.get(&network).cloned();
    let mut online = Vec::new();
    if let Some(ref instance) = instance {
        for client in instance.vpn_portal_info().await.clients {
            if client.state == easytier_core::gateway::vpn_portal::PortalClientState::Online {
                online.push(client.name);
            }
        }
    }
    let used = portal::Entity::find()
        .all(&hub.db)
        .await
        .map_err(internal)?;
    let suggested = (51820..=65535).find(|port| used.iter().all(|row| row.port != *port));
    Ok(Json(
        json!({"port":gateway.map(|row|row.port),"suggested":suggested,"clients":rows,"active":instance.is_some(),"online":online}),
    ))
}

async fn clients(db: &impl ConnectionTrait, id: i32) -> Result<Vec<wg_client::Model>> {
    Ok(wg_client::Entity::find()
        .filter(wg_client::Column::Network.eq(id))
        .all(db)
        .await?)
}

async fn start(
    net: &network::Model,
    gateway: &portal::Model,
    rows: &[wg_client::Model],
    relay: &NativeCoreInstance,
) -> Result<Arc<NativeCoreInstance>> {
    let config = TomlConfigLoader::default();
    config.set_inst_name(format!("wg-{}", net.id));
    config.set_hostname(Some(format!("minghub-wg-{}", net.id)));
    config.set_network_identity(NetworkIdentity::new(net.mesh.clone(), net.secret.clone()));
    config.set_dhcp(false);
    config.set_listeners(vec![]);
    let mut flags = config.get_flags();
    flags.no_tun = true;
    flags.private_mode = true;
    flags.relay_network_whitelist.clear();
    flags.bind_device = false;
    flags.enable_ipv6 = false;
    flags.disable_p2p = true;
    config.set_flags(flags);
    config.set_vpn_portal_config(VpnPortalConfig {
        enabled: Some(true),
        wireguard_listen: format!("0.0.0.0:{}", gateway.port).parse()?,
        wireguard_private_key: Some(gateway.secret.clone()),
        clients: rows
            .iter()
            .map(|row| {
                Ok(VpnPortalClientConfig {
                    name: row.id.clone(),
                    virtual_ip: format!("{}/24", row.ip).parse()?,
                    groups: vec![],
                })
            })
            .collect::<Result<_>>()?,
    });
    let instance = create_native_instance(config)?;
    instance.start().await?;
    let (server, client) = create_ring_tunnel_pair();
    let upstream = relay.peer_manager();
    let downstream = instance.peer_manager();
    if let Err(error) = tokio::try_join!(
        upstream.add_tunnel_as_server(server),
        downstream.add_client_tunnel(client)
    ) {
        instance.stop().await;
        return Err(error.into());
    }
    Ok(instance)
}

async fn sync(
    hub: &Hub,
    gateways: &mut Gateways,
    db: &impl ConnectionTrait,
    net: &network::Model,
) -> Result<()> {
    let rows: Vec<_> = clients(db, net.id)
        .await?
        .into_iter()
        .filter(|row| !row.paused)
        .collect();
    if rows.is_empty() {
        if let Some(instance) = gateways.remove(&net.id) {
            instance.stop().await;
        }
    } else if let Some(instance) = gateways.get(&net.id) {
        let current = instance.vpn_portal_info().await.clients;
        let mut changes = Vec::new();
        for old in &current {
            if !rows.iter().any(|row| row.id == old.name) {
                changes.push(VpnPortalClientPatch {
                    action: ConfigPatchAction::Remove as i32,
                    client: Some(easytier_proto::api::manage::VpnPortalClientConfig {
                        name: old.name.clone(),
                        ..Default::default()
                    }),
                });
            }
        }
        for row in rows {
            if !current.iter().any(|old| old.name == row.id) {
                changes.push(VpnPortalClientPatch {
                    action: ConfigPatchAction::Add as i32,
                    client: Some(easytier_proto::api::manage::VpnPortalClientConfig {
                        name: row.id,
                        virtual_ip: format!("{}/24", row.ip),
                        groups: vec![],
                    }),
                });
            }
        }
        if !changes.is_empty() {
            apply_config_patch(
                instance,
                InstanceConfigPatch {
                    vpn_portal_clients: changes,
                    ..Default::default()
                },
                None,
            )
            .await?;
        }
    } else {
        let gateway = portal::Entity::find_by_id(net.id)
            .one(db)
            .await?
            .ok_or_else(|| anyhow::anyhow!("missing portal"))?;
        let relay = hub
            .relays
            .lock()
            .await
            .get(&net.id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("missing relay"))?;
        gateways.insert(net.id, start(net, &gateway, &rows, &relay).await?);
    }
    Ok(())
}

impl Hub {
    pub async fn sync_gateways(&self) -> Result<()> {
        let mut gateways = self.gateways.lock().await;
        for gateway in portal::Entity::find().all(&self.db).await? {
            if let Some(net) = network::Entity::find_by_id(gateway.network)
                .one(&self.db)
                .await?
                && let Err(error) = sync(self, &mut gateways, &self.db, &net).await
            {
                if let Some(instance) = gateways.remove(&net.id) {
                    instance.stop().await;
                }
                eprintln!("WireGuard network {} unavailable: {error}", net.id);
            }
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Action {
    Add { name: String, port: u16 },
    Resume { id: String },
    Revoke { id: String },
    Config { id: String },
}

pub(super) async fn manage(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(network): Path<i32>,
    Json(action): Json<Action>,
) -> Reply {
    let actor = hub.user(&headers).await?;
    if !matches!(actor.role.as_str(), "admin" | "owner") {
        return Err(StatusCode::FORBIDDEN);
    }
    let mut gateways = hub.gateways.lock().await;
    let tx = hub.db.begin().await.map_err(internal)?;
    let net = network::Entity::find_by_id(network)
        .filter(network::Column::Workspace.eq(&actor.workspace))
        .filter(network::Column::Embedded.eq(true))
        .one(&tx)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let rows = clients(&tx, network).await.map_err(internal)?;
    let gateway = portal::Entity::find_by_id(network)
        .one(&tx)
        .await
        .map_err(internal)?;
    let mut response = json!({});
    let event = match action {
        Action::Add { name, port: listen } => {
            let name = name.trim();
            if name.is_empty()
                || name.len() > 96
                || name.chars().any(char::is_control)
                || listen < 1024
            {
                return Err(StatusCode::BAD_REQUEST);
            }
            if rows.iter().any(|row| row.name == name)
                || gateway
                    .as_ref()
                    .is_some_and(|item| item.port != i32::from(listen))
            {
                return Err(StatusCode::CONFLICT);
            }
            let id = format!("wg-{}", Uuid::new_v4().simple());
            if !license::available(&tx, hub.host.as_deref(), &id)
                .await
                .map_err(internal)?
            {
                return Err(StatusCode::PAYMENT_REQUIRED);
            }
            if gateway.is_none() {
                let ports = network::Entity::find()
                    .filter(network::Column::Embedded.eq(true))
                    .all(&tx)
                    .await
                    .map_err(internal)?;
                if ports.iter().any(|row| port(&row.peer).ok() == Some(listen)) {
                    return Err(StatusCode::CONFLICT);
                }
                let mut key = zeroize::Zeroizing::new([0u8; 32]);
                getrandom::fill(key.as_mut()).map_err(internal)?;
                portal::ActiveModel {
                    network: Set(network),
                    port: Set(listen.into()),
                    secret: Set(STANDARD.encode(key.as_ref())),
                }
                .insert(&tx)
                .await
                .map_err(|_| StatusCode::CONFLICT)?;
            }
            let occupied = device::Entity::find()
                .filter(device::Column::Network.eq(network))
                .all(&tx)
                .await
                .map_err(internal)?;
            let reserved = store::reserved_ips(&tx, network).await.map_err(internal)?;
            let ip = (2..=254)
                .rev()
                .map(|last| format!("{}.{last}", net.subnet))
                .find(|addr| {
                    !occupied.iter().any(|row| row.ip == *addr) && !reserved.contains(addr)
                })
                .ok_or(StatusCode::CONFLICT)?;
            wg_client::ActiveModel {
                id: Set(id),
                network: Set(network),
                name: Set(name.to_owned()),
                ip: Set(ip),
                paused: Set(false),
            }
            .insert(&tx)
            .await
            .map_err(internal)?;
            format!("添加 WireGuard 客户端：{name}")
        }
        Action::Resume { id } => {
            let row = rows
                .iter()
                .find(|row| row.id == id && row.paused)
                .ok_or(StatusCode::NOT_FOUND)?;
            if !license::available(&tx, hub.host.as_deref(), &id)
                .await
                .map_err(internal)?
            {
                return Err(StatusCode::PAYMENT_REQUIRED);
            }
            let mut client = row.clone().into_active_model();
            client.paused = Set(false);
            client.update(&tx).await.map_err(internal)?;
            format!("恢复 WireGuard 客户端：{}", row.name)
        }
        Action::Revoke { id } => {
            let row = rows
                .iter()
                .find(|row| row.id == id)
                .ok_or(StatusCode::NOT_FOUND)?;
            wg_client::Entity::delete_by_id(id)
                .exec(&tx)
                .await
                .map_err(internal)?;
            if rows.len() == 1 {
                portal::Entity::delete_by_id(network)
                    .exec(&tx)
                    .await
                    .map_err(internal)?;
            }
            format!("撤销 WireGuard 客户端：{}", row.name)
        }
        Action::Config { id } => {
            let row = rows
                .iter()
                .find(|row| row.id == id && !row.paused)
                .ok_or(StatusCode::NOT_FOUND)?;
            let instance = gateways.get(&network).ok_or(StatusCode::CONFLICT)?;
            let info = instance
                .vpn_portal_info()
                .await
                .clients
                .into_iter()
                .find(|item| item.name == id)
                .ok_or(StatusCode::CONFLICT)?;
            let host = hub.relay_host(&tx).await?.ok_or(StatusCode::CONFLICT)?;
            if !settings::valid_host(&host) {
                return Err(StatusCode::BAD_REQUEST);
            }
            let listen = gateway.ok_or(StatusCode::CONFLICT)?.port;
            let config = info
                .client_config
                .lines()
                .map(|line| {
                    if line.starts_with("Endpoint = ") {
                        format!("Endpoint = {host}:{listen}")
                    } else if line.starts_with("AllowedIPs = ") {
                        format!("AllowedIPs = {}.0/24", net.subnet)
                    } else {
                        line.to_owned()
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            if !config.lines().any(|line| line.starts_with("PrivateKey = "))
                || !config
                    .lines()
                    .any(|line| line == format!("Endpoint = {host}:{listen}"))
                || !config
                    .lines()
                    .any(|line| line == format!("AllowedIPs = {}.0/24", net.subnet))
            {
                return Err(StatusCode::CONFLICT);
            }
            response = json!({"config":config});
            format!("查看 WireGuard 配置：{}", row.name)
        }
    };
    store::log(&tx, &actor, event).await.map_err(internal)?;
    if response.get("config").is_none()
        && let Err(error) = sync(&hub, &mut gateways, &tx, &net).await
    {
        eprintln!("WireGuard update failed: {error}");
        return Err(StatusCode::CONFLICT);
    }
    if let Err(error) = tx.commit().await {
        if let Some(instance) = gateways.remove(&network) {
            instance.stop().await;
        }
        return Err(internal(error));
    }
    Ok(Json(response))
}
