use std::{collections::HashMap, sync::Arc};

use crate::{
    license, relay,
    store::{self, account, address_hold, audit, device, history, network, now, policy},
};
use anyhow::{Result, ensure};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use easytier::instance::factory::NativeCoreInstance;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, DatabaseTransaction, EntityTrait,
    IntoActiveModel, QueryFilter, QueryOrder, QuerySelect, Set, TransactionTrait,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{Mutex, Semaphore};
use uuid::Uuid;

mod cross_network;
mod login;
mod ming;
mod pending;
mod pro;
mod services;
mod settings;
mod sites;
mod source;
mod ssh;
mod subnet;
mod wireguard;
use ssh::terminal;
#[cfg(test)]
mod tests;

pub struct Hub {
    pub clients: crate::control::Clients,
    pub db: DatabaseConnection,
    pub host: Option<String>,
    pub config_port: u16,
    pub base: u16,
    relays: crate::control::Relays,
    ingress: Mutex<relay::Ingress>,
    gateways: Mutex<wireguard::Gateways>,
    sessions: Mutex<HashMap<String, Session>>,
    failures: Mutex<login::Failures>,
    login_slots: Semaphore,
    ssh: Option<ssh::Authority>,
    terminals: terminal::Sessions,
    pro: pro::Grants,
    invites: Mutex<HashMap<Uuid, ming::Invite>>,
    reports: Mutex<ming::Reports>,
    checks: Mutex<sites::Checks>,
    parcels: Mutex<HashMap<Uuid, pro::sharing::Parcel>>,
    lazycat: bool,
}

type Shared = Arc<Hub>;
#[derive(Clone)]
struct Session {
    name: String,
    hash: String,
    expires: i64,
}
type Reply = Result<Json<Value>, StatusCode>;

fn internal(error: impl std::fmt::Display) -> StatusCode {
    eprintln!("database operation failed: {error}");
    StatusCode::INTERNAL_SERVER_ERROR
}

fn port(peer: &str) -> Result<u16> {
    let url = url::Url::parse(peer)?;
    ensure!(
        matches!(
            url.scheme(),
            "tcp" | "udp" | "ws" | "wss" | "quic" | "wg" | "faketcp"
        ) && url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none(),
        "invalid peer"
    );
    url.port_or_known_default()
        .filter(|p| *p > 0)
        .ok_or_else(|| anyhow::anyhow!("missing port"))
}

async fn password_hash(password: String) -> Result<String> {
    ensure!(
        (12..=256).contains(&password.len()),
        "password must contain 12–256 bytes"
    );
    tokio::task::spawn_blocking(move || {
        minghub::password::hash(&password).map_err(|error| anyhow::anyhow!("{error}"))
    })
    .await?
}

impl Hub {
    pub async fn new(
        db: DatabaseConnection,
        host: Option<String>,
        config_port: u16,
        base: u16,
    ) -> Result<Shared> {
        if let Some(name) = &host {
            ensure!(
                name.bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b".-".contains(&byte))
                    && !name.is_empty(),
                "invalid MINGHUB_HOST"
            );
        }
        if account::Entity::find()
            .filter(account::Column::Role.eq("admin"))
            .one(&db)
            .await?
            .is_none()
        {
            let password = std::env::var("MINGHUB_ADMIN_PASSWORD").map_err(|_| {
                anyhow::anyhow!("set MINGHUB_ADMIN_PASSWORD for first start (12–256 bytes)")
            })?;
            account::ActiveModel {
                mask_addresses: Set(None),
                nickname: Set(None),
                name: Set("admin".into()),
                password: Set(password_hash(password).await?),
                workspace: Set("default".into()),
                role: Set("admin".into()),
            }
            .insert(&db)
            .await?;
        }
        let mut relays = HashMap::new();
        let mut ingress = relay::Ingress::default();
        for mut net in network::Entity::find()
            .filter(network::Column::Embedded.eq(true))
            .all(&db)
            .await?
        {
            let bound = port(&net.peer)?;
            if net.shared.is_none() {
                let mut row = net.into_active_model();
                row.shared = Set(Some(bound == base));
                net = row.update(&db).await?;
            }
            let instance = match relay::start(&net, bound).await {
                Err(error) if net.transports.is_some() => {
                    eprintln!(
                        "Optional relay listeners unavailable on network {}: {error}",
                        net.id
                    );
                    let mut base = net.clone();
                    base.transports = None;
                    relay::start(&base, bound).await?
                }
                result => result?,
            };
            if net.shared == Some(true) {
                ingress.attach(&net, bound, &instance).await?;
            }
            relays.insert(net.id, instance);
        }
        let clients = crate::control::Clients::default();
        *clients.relays.lock().await = relays;
        clients
            .set_plan(Some(license::plan(&db, host.as_deref()).await?))
            .await;
        Ok(Arc::new(Self {
            relays: clients.relays.clone(),
            clients,
            db,
            host,
            config_port,
            base,
            ingress: Mutex::new(ingress),
            gateways: Mutex::default(),
            sessions: Mutex::default(),
            failures: Mutex::default(),
            login_slots: Semaphore::new(3),
            ssh: ssh::Authority::load()?,
            terminals: Default::default(),
            pro: pro::Grants::new()?,
            invites: Mutex::default(),
            reports: Mutex::default(),
            checks: Mutex::default(),
            parcels: Mutex::default(),
            lazycat: [
                "LAZYCAT_APP_ID",
                "LAZYCAT_APP_DOMAIN",
                "LAZYCAT_APP_DEPLOY_ID",
            ]
            .iter()
            .any(|key| std::env::var(key).is_ok_and(|v| !v.trim().is_empty())),
        }))
    }

    pub async fn monitor_file_transfers(&self) {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            self.parcels
                .lock()
                .await
                .retain(|_, parcel| parcel.active());
        }
    }

    pub async fn stop(&self) {
        for (_, instance) in self.gateways.lock().await.drain() {
            instance.stop().await;
        }
        *self.ingress.lock().await = relay::Ingress::default();
        for (_, instance) in self.relays.lock().await.drain() {
            instance.stop().await;
        }
    }

    async fn user(&self, headers: &HeaderMap) -> Result<account::Model, StatusCode> {
        let session = self
            .sessions
            .lock()
            .await
            .get(bearer(headers)?)
            .filter(|session| session.expires > now())
            .cloned()
            .ok_or(StatusCode::UNAUTHORIZED)?;
        account::Entity::find_by_id(session.name)
            .one(&self.db)
            .await
            .map_err(internal)?
            .filter(|user| user.password == session.hash)
            .ok_or(StatusCode::UNAUTHORIZED)
    }
}

fn bearer(headers: &HeaderMap) -> Result<&str, StatusCode> {
    headers
        .get("authorization")
        .and_then(|header| header.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or(StatusCode::UNAUTHORIZED)
}

#[derive(Deserialize)]
struct NewPassword {
    current: String,
    replacement: String,
}

async fn update_password(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<NewPassword>,
) -> Reply {
    let actor = hub.user(&headers).await?;
    let _slot = hub
        .login_slots
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let hash = actor.password.clone();
    if input.current == input.replacement
        || !tokio::task::spawn_blocking(move || minghub::password::verify(&hash, &input.current))
            .await
            .map_err(internal)?
    {
        return Err(StatusCode::FORBIDDEN);
    }
    let replacement = password_hash(input.replacement)
        .await
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    let tx = hub.db.begin().await.map_err(internal)?;
    let mut row = account::Entity::find_by_id(actor.name.clone())
        .one(&tx)
        .await
        .map_err(internal)?
        .filter(|user| user.password == actor.password)
        .ok_or(StatusCode::UNAUTHORIZED)?
        .into_active_model();
    row.password = Set(replacement);
    row.update(&tx).await.map_err(internal)?;
    store::log(&tx, &actor, "修改密码".into())
        .await
        .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    hub.sessions
        .lock()
        .await
        .retain(|_, session| session.name != actor.name);
    Ok(Json(json!({})))
}

async fn renewal(State(hub): State<Shared>, headers: HeaderMap, Json(_): Json<Value>) -> Reply {
    let actor = hub.user(&headers).await?;
    if actor.role != "admin" {
        return Err(StatusCode::FORBIDDEN);
    }
    license::renewal(&hub.db, hub.host.as_deref())
        .await
        .map(Json)
        .map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)
}
async fn overview(State(hub): State<Shared>, headers: HeaderMap) -> Reply {
    let user = hub.user(&headers).await?;
    let workspace = &user.workspace;
    let tx = hub.db.begin().await.map_err(internal)?;
    let networks = network::Entity::find()
        .filter(network::Column::Workspace.eq(workspace))
        .order_by_asc(network::Column::Id)
        .all(&tx)
        .await
        .map_err(internal)?;
    let mut devices = device::Entity::find()
        .filter(device::Column::Status.ne("deleted"))
        .filter(device::Column::Network.is_in(networks.iter().map(|net| net.id)))
        .order_by_desc(device::Column::Seen)
        .all(&tx)
        .await
        .map_err(internal)?;
    let names: HashMap<_, _> = store::device_name::Entity::find()
        .all(&tx)
        .await
        .map_err(internal)?
        .into_iter()
        .map(|row| (row.node, row.name))
        .collect();
    if !matches!(user.role.as_str(), "admin" | "owner") {
        for node in &mut devices {
            node.source_ip = None;
        }
    }
    let metrics = if matches!(user.role.as_str(), "admin" | "owner") {
        hub.clients.metrics_overview(&devices).await
    } else {
        HashMap::new()
    };
    let connections = hub.clients.connections().await;
    let device_views = devices
        .iter()
        .map(|node| {
            let mut view = serde_json::to_value(node).map_err(internal)?;
            if let Some(since) = connections.get(&node.id) {
                view["connectedSince"] = json!(since);
            }
            if let Some(sample) = metrics.get(&node.id) {
                view["metrics"] = sample.clone();
            }
            if let Some(name) = names.get(&node.id) {
                view["displayName"] = json!(name);
            }
            Ok(view)
        })
        .collect::<Result<Vec<_>, StatusCode>>()?;
    let pending_addresses = address_hold::Entity::find()
        .filter(address_hold::Column::Network.is_in(networks.iter().map(|net| net.id)))
        .select_only()
        .column(address_hold::Column::Node)
        .distinct()
        .into_tuple::<String>()
        .all(&tx)
        .await
        .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    let checks = hub.checks.lock().await.snapshot(&networks);
    let deadlines: HashMap<_, _> = store::access::binding::Entity::find()
        .filter(store::access::binding::Column::Network.is_in(networks.iter().map(|net| net.id)))
        .all(&hub.db)
        .await
        .map_err(internal)?
        .into_iter()
        .filter_map(|b| b.expires.map(|end| (b.device, end)))
        .collect();
    let tunnels = if user.role == "viewer" {
        Vec::new()
    } else {
        store::service_tunnel::Entity::find()
            .filter(store::service_tunnel::Column::Network.is_in(networks.iter().map(|net| net.id)))
            .order_by_asc(store::service_tunnel::Column::Id)
            .all(&hub.db)
            .await
            .map_err(internal)?
    };
    let sites = store::site::Entity::find()
        .filter(store::site::Column::Network.is_in(networks.iter().map(|net| net.id)))
        .order_by_asc(store::site::Column::Priority)
        .all(&hub.db)
        .await
        .map_err(internal)?;
    let files = pro::sharing::settings(&hub.db, workspace).await?;
    let file_usage = if user.role == "admin" {
        pro::sharing::usage(&hub).await
    } else {
        Value::Null
    };
    let workspace_name = store::workspace_label::Entity::find_by_id(workspace.clone())
        .one(&hub.db)
        .await
        .map_err(internal)?
        .map(|row| row.name);
    let members = account::Entity::find()
        .filter(account::Column::Workspace.eq(workspace))
        .all(&hub.db)
        .await
        .map_err(internal)?;
    let audit = audit::Entity::find()
        .filter(audit::Column::Workspace.eq(workspace))
        .order_by_desc(audit::Column::Id)
        .limit(100)
        .all(&hub.db)
        .await
        .map_err(internal)?;
    let mut peers = HashMap::new();
    let mut policies = if user.role == "viewer" {
        Vec::new()
    } else {
        policy::Entity::find()
            .filter(policy::Column::Network.is_in(networks.iter().map(|net| net.id)))
            .all(&hub.db)
            .await
            .map_err(internal)?
    };
    let shared_listeners = hub.ingress.lock().await.running_listeners();
    let relays = hub.relays.lock().await.clone();
    for net in &networks {
        if let Some(instance) = relays.get(&net.id) {
            let mut listeners = instance.running_listeners();
            if net.shared == Some(true) {
                listeners.extend(shared_listeners.iter().cloned());
            }
            let snapshots = instance.peer_manager().list_peer_snapshots().await;
            let by_peer: HashMap<_, _> =
                snapshots.iter().map(|peer| (peer.peer_id, peer)).collect();
            let mut addresses = HashMap::new();
            let mut latencies = HashMap::new();
            for route in instance.peer_manager().list_route_snapshots().await {
                let Some(ip) = route.ipv4_addr.as_ref().and_then(|addr| addr.address) else {
                    continue;
                };
                let Some(peer) = by_peer.get(&route.peer_id) else {
                    continue;
                };
                addresses.insert(route.peer_id, ip.to_string());
                let latency = peer
                    .conns
                    .iter()
                    .filter(|conn| !conn.is_closed)
                    .filter_map(|conn| conn.stats.as_ref().map(|stats| stats.latency_us))
                    .filter(|latency| *latency > 0)
                    .min();
                if let Some(latency) = latency {
                    latencies.insert(ip.to_string(), latency);
                }
            }
            let connections: Vec<_> = snapshots
                .iter()
                .flat_map(|peer| &peer.conns)
                .filter(|conn| !conn.is_closed)
                .map(|conn| {
                    let stats = conn.stats.as_ref();
                    json!({
                        "id":conn.conn_id, "peer":conn.peer_id, "ip":addresses.get(&conn.peer_id),
                        "protocol":conn.tunnel.as_ref().map(|t|&t.tunnel_type),
                        "addressFamily":conn.tunnel.as_ref().and_then(relay::address_family),
                        "rx":stats.map(|s|s.rx_bytes),"tx":stats.map(|s|s.tx_bytes),
                        "latency":stats.map(|s|s.latency_us)
                    })
                })
                .collect();
            peers.insert(
                net.id,
                json!({"listeners":listeners.iter().filter(|l|l.scheme()!="ring").map(|l|l.as_str()).collect::<Vec<_>>(),"count":snapshots.len(),"connections":connections,"latencies":latencies}),
            );
        }
    }
    let plan = license::plan(&hub.db, hub.host.as_deref())
        .await
        .map_err(internal)?;
    for entry in &mut policies {
        entry.body =
            crate::policy::visible_policy(&entry.body, plan.active_tier()).map_err(internal)?;
    }
    let subscription = if user.role == "admin" {
        json!({"host":hub.host,"plan":plan,"used":license::seats(&hub.db).await.map_err(internal)?.len()})
    } else {
        Value::Null
    };
    let ssh_subject = hub
        .ssh
        .as_ref()
        .filter(|_| user.role != "viewer")
        .and_then(|_| terminal::subject(&user));
    Ok(Json(
        json!({"checks":checks,"fakeTcp":relay::fake_tcp_available(),"sites":sites,"files":{"mib":files.mib,"revision":files.revision,"usage":file_usage},"lazycat":hub.lazycat,"maskAddresses":user.mask_addresses,"workspaceName":workspace_name,"version":env!("CARGO_PKG_VERSION"),"tier":plan.active_tier(),"license":subscription,"user":user,"networks":networks,"devices":device_views,"pendingAddresses":pending_addresses,"pendingLimit":crate::admission::LIMITS.pending_network,"deadlines":deadlines,"members":members,"audit":audit,"peers":peers,"policies":policies,"tunnels":tunnels,"sshCa":hub.ssh.is_some(),"sshSubject":ssh_subject,"terminal":terminal::summary(&hub,&user).await,"host":hub.relay_host(&hub.db).await?,"defaultHost":hub.host,"port":hub.config_port,"now":now()}),
    ))
}

#[derive(Default, Deserialize)]
struct DeletedDevicesQuery {
    before: Option<Uuid>,
    q: Option<String>,
}

async fn deleted_devices(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<i32>,
    Query(query): Query<DeletedDevicesQuery>,
) -> Reply {
    use sea_orm::Condition;

    const PAGE_SIZE: u64 = 25;
    let actor = hub.user(&headers).await?;
    if !matches!(actor.role.as_str(), "admin" | "owner") {
        return Err(StatusCode::FORBIDDEN);
    }
    network::Entity::find_by_id(id)
        .filter(network::Column::Workspace.eq(&actor.workspace))
        .one(&hub.db)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let mut rows = device::Entity::find()
        .filter(device::Column::Network.eq(id))
        .filter(device::Column::Status.eq("deleted"))
        .order_by_desc(device::Column::Id)
        .limit(PAGE_SIZE + 1);
    if let Some(before) = query.before {
        rows = rows.filter(device::Column::Id.lt(before.to_string()));
    }
    if let Some(q) = query.q.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
        if q.len() > 255 {
            return Err(StatusCode::BAD_REQUEST);
        }
        rows = rows.filter(
            Condition::any()
                .add(device::Column::Hostname.contains(q))
                .add(device::Column::Machine.contains(q))
                .add(device::Column::Id.contains(q)),
        );
    }
    let mut rows = rows.all(&hub.db).await.map_err(internal)?;
    let next = if rows.len() > PAGE_SIZE as usize {
        rows.pop();
        rows.last().map(|node| node.id.clone())
    } else {
        None
    };
    let devices: Vec<_> = rows
        .into_iter()
        .map(|node| json!({"id": node.id, "machine": node.machine, "hostname": node.hostname}))
        .collect();
    Ok(Json(json!({"devices": devices, "next": next})))
}

async fn versions(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((id, target)): Path<(i32, String)>,
) -> Reply {
    let actor = hub.user(&headers).await?;
    if actor.role == "viewer" {
        return Err(StatusCode::FORBIDDEN);
    }
    network::Entity::find_by_id(id)
        .filter(network::Column::Workspace.eq(&actor.workspace))
        .one(&hub.db)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let mut rows = history::Entity::find()
        .filter(history::Column::Network.eq(id))
        .filter(history::Column::Target.eq(target))
        .order_by_desc(history::Column::Id)
        .limit(10)
        .all(&hub.db)
        .await
        .map_err(internal)?;
    let tier = license::plan(&hub.db, hub.host.as_deref())
        .await
        .map_err(internal)?
        .active_tier();
    for row in &mut rows {
        row.body = crate::policy::visible_policy(&row.body, tier).map_err(internal)?;
    }
    Ok(Json(json!(rows)))
}

#[derive(Deserialize)]
struct AuditQuery {
    actor: String,
    keyword: String,
    before: Option<i64>,
    through: Option<i64>,
    limit: Option<usize>,
}

async fn logs(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<AuditQuery>,
) -> Reply {
    let actor = hub.user(&headers).await?;
    let mut query = audit::Entity::find().filter(audit::Column::Workspace.eq(actor.workspace));
    if !input.actor.trim().is_empty() {
        query = query.filter(audit::Column::Actor.eq(input.actor.trim()));
    }
    if !input.keyword.trim().is_empty() {
        query = query.filter(audit::Column::Event.contains(input.keyword.trim()));
    }
    if let Some(before) = input.before {
        query = query.filter(audit::Column::Id.lt(before));
    }
    // Keep the first page stable when newer events arrive between requests.
    if let Some(through) = input.through {
        query = query.filter(audit::Column::Id.lte(through));
    }
    let limit = input.limit.unwrap_or(50).clamp(1, 100);
    let mut rows = query
        .order_by_desc(audit::Column::Id)
        .limit((limit + 1) as u64)
        .all(&hub.db)
        .await
        .map_err(internal)?;
    let more = rows.len() > limit;
    rows.truncate(limit);
    Ok(Json(json!({"rows":rows,"more":more})))
}

async fn retry(State(hub): State<Shared>, headers: HeaderMap, Path(id): Path<String>) -> Reply {
    let actor = hub.user(&headers).await?;
    if actor.role == "viewer" {
        return Err(StatusCode::FORBIDDEN);
    }
    let node = device::Entity::find_by_id(&id)
        .filter(device::Column::Status.ne("deleted"))
        .filter(device::Column::Status.eq("approved"))
        .one(&hub.db)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let net = network::Entity::find_by_id(node.network)
        .filter(network::Column::Workspace.eq(&actor.workspace))
        .one(&hub.db)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    hub.clients
        .retry(&id, &net.token)
        .await
        .map_err(|_| StatusCode::CONFLICT)?;
    store::log(&hub.db, &actor, format!("重新下发配置：{id}"))
        .await
        .map_err(internal)?;
    Ok(Json(json!({})))
}

async fn metrics_history(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Reply {
    let actor = hub.user(&headers).await?;
    if !matches!(actor.role.as_str(), "admin" | "owner") {
        return Err(StatusCode::FORBIDDEN);
    }
    let node = device::Entity::find_by_id(&id)
        .filter(device::Column::Status.eq("approved"))
        .one(&hub.db)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    network::Entity::find_by_id(node.network)
        .filter(network::Column::Workspace.eq(&actor.workspace))
        .one(&hub.db)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    Ok(Json(hub.clients.metrics_history(&id).await))
}

async fn inspect(State(hub): State<Shared>, headers: HeaderMap, Path(id): Path<String>) -> Reply {
    let actor = hub.user(&headers).await?;
    let node = device::Entity::find_by_id(id.clone())
        .filter(device::Column::Status.ne("deleted"))
        .one(&hub.db)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let net = network::Entity::find_by_id(node.network)
        .filter(network::Column::Workspace.eq(&actor.workspace))
        .one(&hub.db)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if node.status != "approved" || now() - node.seen >= 20 {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    hub.clients
        .inspect(&id, &net.token)
        .await
        .map(Json)
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
}

async fn network_secret(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<i32>,
) -> Reply {
    let actor = hub.user(&headers).await?;
    if !matches!(actor.role.as_str(), "admin" | "owner") {
        return Err(StatusCode::FORBIDDEN);
    }
    let net = network::Entity::find_by_id(id)
        .filter(network::Column::Workspace.eq(&actor.workspace))
        .filter(network::Column::Embedded.eq(true))
        .one(&hub.db)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    store::log(&hub.db, &actor, format!("查看网络密码：{}", net.name))
        .await
        .map_err(internal)?;
    Ok(Json(json!({"secret": net.secret})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Deadlines {
    join_until: Option<i64>,
    expires: Option<i64>,
}

async fn limited_access(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<i32>,
    Json(d): Json<Deadlines>,
) -> Reply {
    let actor = hub.user(&headers).await?;
    if actor.role == "viewer" {
        return Err(StatusCode::FORBIDDEN);
    }
    let tx = hub.db.begin().await.map_err(internal)?;
    let net = network::Entity::find_by_id(id)
        .filter(network::Column::Workspace.eq(&actor.workspace))
        .one(&tx)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let time = now();
    if (d.join_until.is_none() && d.expires.is_none())
        || [d.join_until, d.expires]
            .into_iter()
            .flatten()
            .any(|end| end <= time || end > 253402300799)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let key = store::access::issue(&tx, net.id, d.join_until, d.expires)
        .await
        .map_err(internal)?;
    store::log(&tx, &actor, format!("生成限时接入链接：{}", net.name))
        .await
        .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    Ok(Json(json!({"key":key})))
}

async fn access(State(hub): State<Shared>, headers: HeaderMap, Path(id): Path<i32>) -> Reply {
    let actor = hub.user(&headers).await?;
    if actor.role == "viewer" {
        return Err(StatusCode::FORBIDDEN);
    }
    let net = network::Entity::find_by_id(id)
        .filter(network::Column::Workspace.eq(&actor.workspace))
        .one(&hub.db)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    store::log(&hub.db, &actor, format!("查看接入密钥：{}", net.name))
        .await
        .map_err(internal)?;
    Ok(Json(json!({"key":net.token})))
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Change {
    FileLimit {
        mib: i32,
        revision: i32,
    },
    WorkspaceName {
        name: String,
    },
    SetDeviceNote {
        id: String,
        note: String,
    },
    SetDeviceName {
        id: String,
        name: String,
    },
    ServiceTunnel(services::Input),
    DeleteTunnel {
        id: i32,
        revision: i32,
    },
    RelayHost {
        host: String,
    },
    RelayFamilies {
        id: i32,
        revision: i32,
        ipv4: String,
        ipv6: String,
    },
    License {
        document: String,
    },
    Create {
        ipv4_cidr: Option<String>,
        #[serde(default)]
        network_name: String,
        #[serde(default)]
        network_secret: String,
        name: String,
        peer: String,
        #[serde(default)]
        shared: bool,
        #[serde(default = "default_ip_mode")]
        ip_mode: String,
        no_tun: bool,
        disable_p2p: bool,
    },
    Approve {
        id: String,
    },
    Assign {
        id: String,
        ip: std::net::Ipv4Addr,
        revision: i32,
    },
    DeleteDevice {
        id: String,
        revision: i32,
    },
    PurgeDevice {
        id: String,
    },
    Revoke {
        id: String,
    },
    Rotate {
        id: i32,
    },
    DeleteNetwork {
        id: i32,
    },
    Policy {
        id: i32,
        device: Option<String>,
        revision: i32,
        fields: serde_json::Map<String, Value>,
    },
    Configure {
        id: i32,
        no_tun: bool,
        disable_p2p: bool,
    },
    Invite {
        name: String,
        password: String,
        role: String,
    },
    Remove {
        name: String,
    },
}

fn default_ip_mode() -> String {
    "ipv4".to_owned()
}

async fn save_policy_history(
    tx: &DatabaseTransaction,
    actor: &account::Model,
    id: i32,
    revision: i32,
    target: &str,
    body: String,
) -> Result<()> {
    history::ActiveModel {
        network: Set(id),
        target: Set(target.to_owned()),
        revision: Set(revision),
        body: Set(body),
        replaced_by: Set(actor.name.clone()),
        time: Set(now()),
        ..Default::default()
    }
    .insert(tx)
    .await?;
    let obsolete = history::Entity::find()
        .filter(history::Column::Target.eq(target))
        .order_by_desc(history::Column::Id)
        .offset(10)
        .limit(1)
        .one(tx)
        .await?;
    if let Some(old) = obsolete {
        history::Entity::delete_by_id(old.id).exec(tx).await?;
    }
    Ok(())
}

async fn change(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Json(change): Json<Change>,
) -> Reply {
    apply(hub, headers, change, None).await
}
// The action dispatcher holds several transaction futures. Keep it off the
// caller's stack, including when an API test drives several actions in sequence.
fn apply(
    hub: Shared,
    headers: HeaderMap,
    change: Change,
    identity: Option<pro::sharing::Identity>,
) -> std::pin::Pin<Box<impl Future<Output = Reply> + Send>> {
    Box::pin(apply_change(hub, headers, change, identity))
}

async fn apply_change(
    hub: Shared,
    headers: HeaderMap,
    mut change: Change,
    identity: Option<pro::sharing::Identity>,
) -> Reply {
    let actor = hub.user(&headers).await?;
    if actor.role == "viewer" {
        return Err(StatusCode::FORBIDDEN);
    }
    let workspace = &actor.workspace;
    if let Change::License { document } = &mut change {
        if actor.role != "admin" {
            return Err(StatusCode::FORBIDDEN);
        }
        license::activate(document, hub.host.as_deref())
            .await
            .map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
    }
    let mut ingress = match &change {
        Change::Create { .. } | Change::DeleteNetwork { .. } => Some(hub.ingress.lock().await),
        _ => None,
    };
    let tx = hub.db.begin().await.map_err(internal)?;
    let mut started = None;
    let mut updated_plan = None;
    let mut created = None;
    let mut retired = None;
    let mut new_limit = None;
    let event = match change {
        Change::FileLimit { mib, revision } => {
            if actor.role != "admin" {
                return Err(StatusCode::FORBIDDEN);
            }
            if !(0..=pro::sharing::MAX_MIB).contains(&mib) {
                return Err(StatusCode::BAD_REQUEST);
            }
            let old = pro::sharing::settings(&tx, workspace).await?;
            if old.revision != revision {
                return Err(StatusCode::CONFLICT);
            }
            let row = store::file_limit::ActiveModel {
                workspace: Set(workspace.clone()),
                mib: Set(mib),
                revision: Set(revision + 1),
            };
            if revision == 0 {
                row.insert(&tx).await.map_err(internal)?;
            } else {
                row.update(&tx).await.map_err(internal)?;
            }
            new_limit = Some(mib);
            format!("鸣文件中转上限：{} → {mib} MiB", old.mib)
        }
        Change::ServiceTunnel(input) => services::save(&tx, workspace, input).await?,
        Change::DeleteTunnel { id, revision } => {
            services::remove(&tx, workspace, id, revision).await?
        }
        Change::RelayFamilies {
            id,
            revision,
            ipv4,
            ipv6,
        } => {
            if actor.role != "admin" {
                return Err(StatusCode::FORBIDDEN);
            }
            let net = network::Entity::find_by_id(id)
                .filter(network::Column::Workspace.eq(workspace))
                .filter(network::Column::Embedded.eq(true))
                .one(&tx)
                .await
                .map_err(internal)?
                .ok_or(StatusCode::NOT_FOUND)?;
            let changed = network::Entity::update_many()
                .col_expr(
                    network::Column::RelayIpv4,
                    sea_orm::sea_query::Expr::value(settings::family_host(&ipv4, false)?),
                )
                .col_expr(
                    network::Column::RelayIpv6,
                    sea_orm::sea_query::Expr::value(settings::family_host(&ipv6, true)?),
                )
                .col_expr(
                    network::Column::Revision,
                    sea_orm::sea_query::Expr::value(net.revision + 1),
                )
                .filter(network::Column::Id.eq(id))
                .filter(network::Column::Revision.eq(revision))
                .exec(&tx)
                .await
                .map_err(internal)?;
            if changed.rows_affected != 1 {
                return Err(StatusCode::CONFLICT);
            }
            format!("更新内置中继双栈地址：{}", net.name)
        }
        Change::RelayHost { host } => {
            if actor.role != "admin" {
                return Err(StatusCode::FORBIDDEN);
            }
            settings::set_relay_host(&tx, host, hub.host.as_deref()).await?
        }
        Change::License { document } => {
            if actor.role != "admin" {
                return Err(StatusCode::FORBIDDEN);
            }
            license::install(&tx, document, hub.host.as_deref())
                .await
                .map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
            updated_plan = Some(
                license::plan(&tx, hub.host.as_deref())
                    .await
                    .map_err(internal)?,
            );
            "导入授权".to_owned()
        }
        Change::Create {
            ipv4_cidr,
            network_name,
            network_secret,
            name,
            peer,
            shared,
            ip_mode,
            no_tun,
            disable_p2p,
        } => {
            let name = name.trim();
            if name.is_empty() || name.len() > 128 {
                return Err(StatusCode::BAD_REQUEST);
            }
            let embedded = peer.is_empty();
            let mesh = if network_name.is_empty() {
                format!("mh_{}", Uuid::new_v4().simple())
            } else {
                let network_name = if embedded {
                    network_name.trim()
                } else {
                    network_name.as_str()
                };
                if network_name.trim().is_empty()
                    || network_name.len() > 128
                    || (embedded && network_name.chars().any(char::is_control))
                    || (!embedded && network_secret.is_empty())
                {
                    return Err(StatusCode::BAD_REQUEST);
                }
                network_name.to_owned()
            };
            let secret = if network_secret.is_empty() {
                Uuid::new_v4().simple().to_string()
            } else if network_secret.trim().is_empty() || network_secret.chars().count() > 128 {
                return Err(StatusCode::BAD_REQUEST);
            } else {
                network_secret
            };
            let existing = network::Entity::find().all(&tx).await.map_err(internal)?;
            let reserved = address_hold::reserved_subnets(&tx, None)
                .await
                .map_err(internal)?;
            if existing.iter().any(|net| {
                (net.workspace == *workspace && net.name == name)
                    || (embedded && net.embedded && net.mesh == mesh)
            }) {
                return Err(StatusCode::CONFLICT);
            }
            let subnet = if let Some(cidr) = ipv4_cidr {
                let prefix = subnet::prefix(&cidr).ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
                if existing.iter().any(|net| net.subnet == prefix) || reserved.contains(&prefix) {
                    return Err(StatusCode::CONFLICT);
                }
                prefix
            } else {
                (1..=254)
                    .map(|index| format!("10.77.{index}"))
                    .find(|candidate| {
                        !reserved.contains(candidate)
                            && existing.iter().all(|net| net.subnet != *candidate)
                    })
                    .ok_or(StatusCode::CONFLICT)?
            };
            if shared && !embedded {
                return Err(StatusCode::BAD_REQUEST);
            }
            if !matches!(ip_mode.as_str(), "ipv4" | "ipv6" | "dual_stack") {
                return Err(StatusCode::BAD_REQUEST);
            }
            let peer = if embedded {
                let host = hub.relay_host(&tx).await?.ok_or(StatusCode::BAD_REQUEST)?;
                let mut used = existing
                    .iter()
                    .filter(|net| net.embedded)
                    .map(|net| port(&net.peer))
                    .collect::<Result<Vec<_>>>()
                    .map_err(internal)?;
                for other in existing.iter().filter(|n| n.embedded) {
                    for ep in other
                        .extra()
                        .map_err(internal)?
                        .iter()
                        .filter(|ep| ep.enabled)
                    {
                        used.push(port(&ep.listen).map_err(internal)?);
                    }
                }
                used.extend(
                    store::portal::Entity::find()
                        .all(&tx)
                        .await
                        .map_err(internal)?
                        .iter()
                        .map(|row| row.port as u16),
                );
                let shared_port = existing
                    .iter()
                    .find(|net| net.embedded && net.shared == Some(true))
                    .map(|net| port(&net.peer))
                    .transpose()
                    .map_err(internal)?;
                let port = shared_port
                    .filter(|_| shared)
                    .or_else(|| {
                        (hub.base..=u16::MAX).find(|candidate| {
                            !used.contains(candidate) && *candidate != hub.config_port
                        })
                    })
                    .ok_or(StatusCode::CONFLICT)?;
                format!("tcp://{host}:{port}")
            } else {
                peer
            };
            let port = port(&peer).map_err(|_| StatusCode::BAD_REQUEST)?;
            let net = network::ActiveModel {
                workspace: Set(workspace.clone()),
                name: Set(name.into()),
                mesh: Set(mesh),
                secret: Set(secret),
                token: Set(format!("dek_{}", Uuid::new_v4().simple())),
                subnet: Set(subnet),
                peer: Set(peer),
                embedded: Set(embedded),
                shared: Set(Some(shared)),
                ip_mode: Set(ip_mode),
                no_tun: Set(no_tun),
                disable_p2p: Set(disable_p2p),
                revision: Set(1),
                ..Default::default()
            }
            .insert(&tx)
            .await
            .map_err(internal)?;
            created = Some(net.id);
            if embedded {
                let instance = relay::start(&net, port).await.map_err(|error| {
                    eprintln!("{error}");
                    StatusCode::CONFLICT
                })?;
                if shared
                    && let Err(error) = ingress
                        .as_mut()
                        .unwrap()
                        .attach(&net, port, &instance)
                        .await
                {
                    instance.stop().await;
                    eprintln!("shared listener: {error}");
                    return Err(StatusCode::CONFLICT);
                }
                started = Some((net, instance));
            }
            format!("创建网络：{name}")
        }
        Change::DeleteNetwork { id } => {
            if !matches!(actor.role.as_str(), "admin" | "owner") {
                return Err(StatusCode::FORBIDDEN);
            }
            let net = network::Entity::find_by_id(id)
                .filter(network::Column::Workspace.eq(workspace))
                .one(&tx)
                .await
                .map_err(internal)?
                .ok_or(StatusCode::NOT_FOUND)?;
            let nodes = device::Entity::find()
                .filter(device::Column::Network.eq(id))
                .all(&tx)
                .await
                .map_err(internal)?;
            if !store::wireguard_ips(&tx, id)
                .await
                .map_err(internal)?
                .is_empty()
                || nodes.iter().any(|node| {
                    node.status == "approved" || (node.running && now() - node.seen < 20)
                })
            {
                return Err(StatusCode::CONFLICT);
            }
            store::access::invalidate(&tx, id, true)
                .await
                .map_err(internal)?;
            store::cross_network_rule::Entity::delete_many()
                .filter(
                    sea_orm::Condition::any()
                        .add(store::cross_network_rule::Column::LeftNetwork.eq(id))
                        .add(store::cross_network_rule::Column::RightNetwork.eq(id))
                        .add(
                            store::cross_network_rule::Column::Relay
                                .is_in(nodes.iter().map(|node| &node.id)),
                        ),
                )
                .exec(&tx)
                .await
                .map_err(internal)?;
            address_hold::Entity::delete_many()
                .filter(address_hold::Column::Network.eq(id))
                .exec(&tx)
                .await
                .map_err(internal)?;
            store::retired::Entity::delete_many()
                .filter(store::retired::Column::Network.eq(id))
                .exec(&tx)
                .await
                .map_err(internal)?;
            device::Entity::delete_many()
                .filter(device::Column::Network.eq(id))
                .exec(&tx)
                .await
                .map_err(internal)?;
            store::membership::Entity::delete_many()
                .filter(store::membership::Column::Node.is_in(nodes.iter().map(|node| &node.id)))
                .exec(&tx)
                .await
                .map_err(internal)?;
            policy::Entity::delete_many()
                .filter(policy::Column::Network.eq(id))
                .exec(&tx)
                .await
                .map_err(internal)?;
            history::Entity::delete_many()
                .filter(history::Column::Network.eq(id))
                .exec(&tx)
                .await
                .map_err(internal)?;
            store::service_tunnel::Entity::delete_many()
                .filter(store::service_tunnel::Column::Network.eq(id))
                .exec(&tx)
                .await
                .map_err(internal)?;
            store::site::Entity::delete_many()
                .filter(store::site::Column::Network.eq(id))
                .exec(&tx)
                .await
                .map_err(internal)?;
            network::Entity::delete_by_id(id)
                .exec(&tx)
                .await
                .map_err(internal)?;
            retired = Some(net.clone());
            format!("删除网络：{}", net.name)
        }
        Change::WorkspaceName { name } => {
            if !matches!(actor.role.as_str(), "admin" | "owner") {
                return Err(StatusCode::FORBIDDEN);
            }
            let name = name.trim();
            if name.chars().count() > 32 || name.chars().any(char::is_control) {
                return Err(StatusCode::BAD_REQUEST);
            }
            store::workspace_label::Entity::delete_by_id(workspace.clone())
                .exec(&tx)
                .await
                .map_err(internal)?;
            if !name.is_empty() {
                store::workspace_label::ActiveModel {
                    workspace: Set(workspace.clone()),
                    name: Set(name.to_owned()),
                }
                .insert(&tx)
                .await
                .map_err(internal)?;
            }
            "更新工作区名称".to_owned()
        }
        Change::SetDeviceNote { id, note } => {
            let note = note.trim();
            if note.chars().count() > 48 || note.chars().any(char::is_control) {
                return Err(StatusCode::BAD_REQUEST);
            }
            let node = device::Entity::find_by_id(id)
                .filter(device::Column::Status.ne("deleted"))
                .one(&tx)
                .await
                .map_err(internal)?
                .ok_or(StatusCode::NOT_FOUND)?;
            network::Entity::find_by_id(node.network)
                .filter(network::Column::Workspace.eq(workspace))
                .one(&tx)
                .await
                .map_err(internal)?
                .ok_or(StatusCode::NOT_FOUND)?;
            let mut row = node.into_active_model();
            row.note = Set((!note.is_empty()).then(|| note.to_owned()));
            let updated = row.update(&tx).await.map_err(internal)?;
            format!("更新设备备注：{} ({})", updated.hostname, updated.ip)
        }
        Change::SetDeviceName { id, name } => {
            let name = name.trim();
            if name.chars().count() > 64 || name.chars().any(char::is_control) {
                return Err(StatusCode::BAD_REQUEST);
            }
            let node = device::Entity::find_by_id(&id)
                .filter(device::Column::Status.ne("deleted"))
                .one(&tx)
                .await
                .map_err(internal)?
                .ok_or(StatusCode::NOT_FOUND)?;
            network::Entity::find_by_id(node.network)
                .filter(network::Column::Workspace.eq(workspace))
                .one(&tx)
                .await
                .map_err(internal)?
                .ok_or(StatusCode::NOT_FOUND)?;
            if name.is_empty() {
                store::device_name::Entity::delete_by_id(id)
                    .exec(&tx)
                    .await
                    .map_err(internal)?;
            } else {
                if let Some(mut label) = store::device_name::Entity::find_by_id(&id)
                    .one(&tx)
                    .await
                    .map_err(internal)?
                    .map(sea_orm::IntoActiveModel::into_active_model)
                {
                    label.name = Set(name.to_owned());
                    label.update(&tx).await.map_err(internal)?;
                } else {
                    store::device_name::ActiveModel {
                        node: Set(id),
                        name: Set(name.to_owned()),
                    }
                    .insert(&tx)
                    .await
                    .map_err(internal)?;
                }
            }
            format!("更新设备名称：{} ({})", name, node.ip)
        }
        Change::Assign { id, ip, revision } => {
            let node = device::Entity::find_by_id(id.clone())
                .filter(device::Column::Status.ne("deleted"))
                .one(&tx)
                .await
                .map_err(internal)?
                .ok_or(StatusCode::NOT_FOUND)?;
            let net = network::Entity::find_by_id(node.network)
                .filter(network::Column::Workspace.eq(workspace))
                .one(&tx)
                .await
                .map_err(internal)?
                .ok_or(StatusCode::NOT_FOUND)?;
            let ip = ip.to_string();
            let Some(last) = ip.strip_prefix(&format!("{}.", net.subnet)) else {
                return Err(StatusCode::BAD_REQUEST);
            };
            if net.revision != revision {
                return Err(StatusCode::PRECONDITION_FAILED);
            }
            if node.ip == ip {
                return Ok(Json(json!({})));
            }
            if matches!(last, "0" | "1" | "255")
                || store::wireguard_ips(&tx, net.id)
                    .await
                    .map_err(internal)?
                    .contains(&ip)
                || address_hold::Entity::find_by_id((net.id, ip.clone()))
                    .one(&tx)
                    .await
                    .map_err(internal)?
                    .is_some_and(|hold| hold.node != id)
            {
                return Err(StatusCode::UNPROCESSABLE_ENTITY);
            }
            if device::Entity::find()
                .filter(device::Column::Network.eq(net.id))
                .filter(device::Column::Ip.eq(&ip))
                .one(&tx)
                .await
                .map_err(internal)?
                .is_some()
            {
                return Err(StatusCode::CONFLICT);
            }
            if !store::unassigned(&node.ip)
                && (node.status == "approved" || node.running || node.failed)
            {
                address_hold::remember(&tx, &node).await.map_err(internal)?;
            }
            let policies = policy::Entity::find()
                .filter(policy::Column::Network.eq(net.id))
                .all(&tx)
                .await
                .map_err(internal)?;
            for entry in policies {
                let mut config: Value = serde_json::from_str(&entry.body).map_err(internal)?;
                if let Some(exits) = config["exit_nodes"].as_array_mut()
                    && exits.iter().any(|exit| exit == &node.ip)
                {
                    for exit in exits.iter_mut().filter(|exit| **exit == node.ip) {
                        *exit = json!(ip);
                    }
                    save_policy_history(
                        &tx,
                        &actor,
                        net.id,
                        revision,
                        &entry.target,
                        entry.body.clone(),
                    )
                    .await
                    .map_err(internal)?;
                    let mut row = entry.into_active_model();
                    row.body = Set(serde_json::to_string(&config).map_err(internal)?);
                    row.update(&tx).await.map_err(internal)?;
                }
            }
            let event = format!("分配地址：{id} · {} → {ip}", node.ip);
            let mut row = node.into_active_model();
            row.ip = Set(ip);
            row.update(&tx).await.map_err(internal)?;
            let mut network = net.into_active_model();
            network.revision = Set(revision + 1);
            network.update(&tx).await.map_err(internal)?;
            event
        }
        Change::DeleteDevice { id, revision } => {
            use sea_orm::sea_query::ExprTrait;
            use store::service_tunnel as tunnel;
            let node = device::Entity::find_by_id(&id)
                .filter(device::Column::Status.ne("deleted"))
                .one(&tx)
                .await
                .map_err(internal)?
                .ok_or(StatusCode::NOT_FOUND)?;
            let net = network::Entity::find_by_id(node.network)
                .filter(network::Column::Workspace.eq(workspace))
                .one(&tx)
                .await
                .map_err(internal)?
                .ok_or(StatusCode::NOT_FOUND)?;
            if node.status != "revoked"
                || net.revision != revision
                || store::site::Entity::find_by_id(&id)
                    .one(&tx)
                    .await
                    .map_err(internal)?
                    .is_some()
            {
                return Err(StatusCode::CONFLICT);
            }
            if tunnel::Entity::find()
                .filter(tunnel::Column::Network.eq(net.id))
                .filter(
                    tunnel::Column::Source
                        .eq(&id)
                        .or(tunnel::Column::Destination.eq(&id)),
                )
                .one(&tx)
                .await
                .map_err(internal)?
                .is_some()
            {
                return Err(StatusCode::UNPROCESSABLE_ENTITY);
            }
            for entry in policy::Entity::find()
                .filter(policy::Column::Network.eq(net.id))
                .filter(policy::Column::Target.ne(&id))
                .all(&tx)
                .await
                .map_err(internal)?
            {
                let config: Value = serde_json::from_str(&entry.body).map_err(internal)?;
                if config["exit_nodes"]
                    .as_array()
                    .is_some_and(|ips| ips.iter().any(|v| v == &node.ip))
                {
                    return Err(StatusCode::UNPROCESSABLE_ENTITY);
                }
            }
            policy::Entity::delete_by_id(&id)
                .exec(&tx)
                .await
                .map_err(internal)?;
            history::Entity::delete_many()
                .filter(history::Column::Target.eq(&id))
                .exec(&tx)
                .await
                .map_err(internal)?;
            let mut extra = net.extra().map_err(internal)?;
            for ep in &mut extra {
                ep.clients.retain(|c| c != &id);
            }
            for site in store::site::Entity::find()
                .filter(store::site::Column::Network.eq(net.id))
                .all(&tx)
                .await
                .map_err(internal)?
            {
                let mut endpoints = site.endpoints().map_err(internal)?;
                if endpoints.iter().any(|ep| ep.clients.contains(&id)) {
                    for ep in &mut endpoints {
                        ep.clients.retain(|c| c != &id);
                    }
                    let mut row = site.into_active_model();
                    row.endpoints = Set(Some(json!(endpoints)));
                    row.update(&tx).await.map_err(internal)?;
                }
            }
            let mut network = net.into_active_model();
            network.transports = Set(Some(json!(extra)));
            network.revision = Set(revision + 1);
            network.update(&tx).await.map_err(internal)?;
            let event = format!("删除设备：{} ({})", node.hostname, node.ip);
            // Keep the instance ID and machine binding so late heartbeats
            // still withdraw the old instance. Preserve addresses for an in-flight move.
            if address_hold::pending(&tx, &id).await.map_err(internal)? {
                address_hold::remember(&tx, &node).await.map_err(internal)?;
            }
            let mut row = node.into_active_model();
            row.ip = Set(format!("deleted:{id}"));
            row.status = Set("deleted".into());
            row.deleted_revision = Set(Some(revision + 1));
            row.note = Set(None);
            row.version = Set(String::new());
            row.os = Set(String::new());
            row.seen = Set(0);
            row.running = Set(false);
            row.failed = Set(false);
            row.update(&tx).await.map_err(internal)?;
            event
        }
        Change::PurgeDevice { id } => {
            if !matches!(actor.role.as_str(), "admin" | "owner") {
                return Err(StatusCode::FORBIDDEN);
            }
            let node = device::Entity::find_by_id(&id)
                .filter(device::Column::Status.eq("deleted"))
                .one(&tx)
                .await
                .map_err(internal)?
                .ok_or(StatusCode::NOT_FOUND)?;
            network::Entity::find_by_id(node.network)
                .filter(network::Column::Workspace.eq(workspace))
                .one(&tx)
                .await
                .map_err(internal)?
                .ok_or(StatusCode::NOT_FOUND)?;
            store::retired::purge(&tx, node).await.map_err(internal)?;
            format!("永久删除设备：{id}")
        }
        Change::Approve { ref id } | Change::Revoke { ref id } => {
            let node = device::Entity::find_by_id(id.clone())
                .filter(device::Column::Status.ne("deleted"))
                .one(&tx)
                .await
                .map_err(internal)?
                .ok_or(StatusCode::NOT_FOUND)?;
            let network = network::Entity::find_by_id(node.network)
                .filter(network::Column::Workspace.eq(workspace))
                .one(&tx)
                .await
                .map_err(internal)?
                .ok_or(StatusCode::NOT_FOUND)?;
            if store::site::Entity::find_by_id(id)
                .one(&tx)
                .await
                .map_err(internal)?
                .is_some()
            {
                return Err(StatusCode::CONFLICT);
            }
            let approve = matches!(change, Change::Approve { .. });
            if approve
                && store::access::binding::Entity::find_by_id(id)
                    .one(&tx)
                    .await
                    .map_err(internal)?
                    .is_some_and(|b| b.inactive(now()))
            {
                return Err(StatusCode::GONE);
            }
            if approve
                && !license::available(&tx, hub.host.as_deref(), &node.machine)
                    .await
                    .map_err(internal)?
            {
                return Err(StatusCode::PAYMENT_REQUIRED);
            }
            let needs_ip = approve && store::unassigned(&node.ip);
            let mut row = node.into_active_model();
            if needs_ip {
                row.ip = Set(Box::pin(store::allocate_ip(&tx, &network))
                    .await
                    .map_err(internal)?
                    .ok_or(StatusCode::INSUFFICIENT_STORAGE)?);
            }
            row.status = Set(if approve { "approved" } else { "revoked" }.into());
            let updated = row.update(&tx).await.map_err(internal)?;
            format!(
                "{}设备：{} ({})",
                if approve { "批准" } else { "撤销" },
                updated.hostname,
                updated.ip
            )
        }
        Change::Policy {
            id,
            device,
            revision,
            mut fields,
        } => {
            let net = network::Entity::find_by_id(id)
                .filter(network::Column::Workspace.eq(workspace))
                .one(&tx)
                .await
                .map_err(internal)?
                .ok_or(StatusCode::NOT_FOUND)?;
            if net.revision != revision {
                return Err(StatusCode::CONFLICT);
            }
            if let Some(identity) = identity {
                pro::sharing::merge(&tx, &actor, identity, id, &mut fields).await?;
            }
            if net.disable_p2p {
                fields.remove("p2p_only");
            }
            let tier = license::plan(&tx, hub.host.as_deref())
                .await
                .map_err(internal)?
                .active_tier();
            if (tier < 2 && fields.contains_key("enable_magic_dns"))
                || (tier < 3 && fields.contains_key("dns"))
            {
                return Err(StatusCode::FORBIDDEN);
            }
            let config = crate::policy::validate(&fields).map_err(|_| StatusCode::BAD_REQUEST)?;
            crate::policy::validate_gateway(&config, &net.subnet, device.is_some())
                .map_err(|_| StatusCode::BAD_REQUEST)?;
            if net.disable_p2p {
                crate::policy::validate_relay_only(&config).map_err(|_| StatusCode::BAD_REQUEST)?;
            }
            let member = match device {
                Some(node) => Some(
                    device::Entity::find_by_id(node)
                        .filter(device::Column::Status.ne("deleted"))
                        .filter(device::Column::Network.eq(id))
                        .one(&tx)
                        .await
                        .map_err(internal)?
                        .ok_or(StatusCode::NOT_FOUND)?,
                ),
                None => None,
            };
            let target = member
                .as_ref()
                .map_or_else(|| id.to_string(), |node| node.id.clone());
            services::check_policy(&tx, id, &target, &config.port_forwards).await?;
            for ip in &config.exit_nodes {
                let provider = device::Entity::find()
                    .filter(device::Column::Network.eq(id))
                    .filter(device::Column::Status.eq("approved"))
                    .filter(device::Column::Id.ne(&target))
                    .filter(device::Column::Ip.eq(ip))
                    .one(&tx)
                    .await
                    .map_err(internal)?
                    .ok_or(StatusCode::BAD_REQUEST)?;
                let entry = policy::Entity::find_by_id(provider.id)
                    .one(&tx)
                    .await
                    .map_err(internal)?
                    .ok_or(StatusCode::BAD_REQUEST)?;
                let settings: Value = serde_json::from_str(&entry.body).map_err(internal)?;
                if settings["enable_exit_node"] != true {
                    return Err(StatusCode::BAD_REQUEST);
                }
            }
            let previous = policy::Entity::find_by_id(target.clone())
                .one(&tx)
                .await
                .map_err(internal)?;
            let prior = previous
                .as_ref()
                .map(|entry| serde_json::from_str::<Value>(&entry.body))
                .transpose()
                .map_err(internal)?;
            if let Some(node) = member.as_ref()
                && prior.as_ref().and_then(|body| body["hostname"].as_str())
                    != config.hostname.as_deref()
            {
                settings::check_device_hostname(&tx, node, config.hostname.as_deref()).await?;
            }
            if let Some(prior) = prior {
                for (key, minimum) in [("enable_magic_dns", 2), ("dns", 3)] {
                    if tier < minimum
                        && let Some(value) = prior.get(key)
                    {
                        fields.insert(key.into(), value.clone());
                    }
                }
            }
            let fields = crate::policy::normalize(fields, &config);
            let serialized = serde_json::to_string(&fields).map_err(internal)?;
            if member.is_some() {
                let base = policy::Entity::find_by_id(id.to_string())
                    .one(&tx)
                    .await
                    .map_err(internal)?
                    .map_or_else(|| "{}".to_owned(), |row| row.body);
                crate::policy::validate_effective(&base, &serialized, net.disable_p2p)
                    .map_err(|_| StatusCode::BAD_REQUEST)?;
            } else {
                let network_target = id.to_string();
                let overrides = policy::Entity::find()
                    .filter(policy::Column::Network.eq(id))
                    .all(&tx)
                    .await
                    .map_err(internal)?;
                for row in overrides.iter().filter(|row| row.target != network_target) {
                    crate::policy::validate_effective(&serialized, &row.body, net.disable_p2p)
                        .map_err(|_| StatusCode::BAD_REQUEST)?;
                }
            }
            save_policy_history(
                &tx,
                &actor,
                id,
                revision,
                &target,
                previous.map_or_else(|| "{}".into(), |row| row.body),
            )
            .await
            .map_err(internal)?;
            policy::Entity::delete_by_id(target.clone())
                .exec(&tx)
                .await
                .map_err(internal)?;
            if !fields.is_empty() {
                policy::ActiveModel {
                    target: Set(target.clone()),
                    network: Set(id),
                    body: Set(serde_json::to_string(&fields).map_err(internal)?),
                }
                .insert(&tx)
                .await
                .map_err(internal)?;
            }
            let mut row = net.into_active_model();
            row.revision = Set(revision + 1);
            row.update(&tx).await.map_err(internal)?;
            format!("更新策略：{target} · 版本 {}", revision + 1)
        }
        Change::Rotate { id } | Change::Configure { id, .. } => {
            let net = network::Entity::find_by_id(id)
                .filter(network::Column::Workspace.eq(workspace))
                .one(&tx)
                .await
                .map_err(internal)?
                .ok_or(StatusCode::NOT_FOUND)?;
            let revision = net.revision;
            let mut row = net.into_active_model();
            let action = if let Change::Configure {
                no_tun,
                disable_p2p,
                ..
            } = change
            {
                row.no_tun = Set(no_tun);
                row.disable_p2p = Set(disable_p2p);
                row.revision = Set(revision + 1);
                if disable_p2p {
                    let rows = policy::Entity::find()
                        .filter(policy::Column::Network.eq(id))
                        .all(&tx)
                        .await
                        .map_err(internal)?;
                    for policy_row in rows {
                        let mut body: Value =
                            serde_json::from_str(&policy_row.body).map_err(internal)?;
                        if body
                            .as_object_mut()
                            .is_some_and(|fields| fields.remove("p2p_only").is_some())
                        {
                            let mut active = policy_row.into_active_model();
                            active.body = Set(serde_json::to_string(&body).map_err(internal)?);
                            active.update(&tx).await.map_err(internal)?;
                        }
                    }
                }
                "更新配置"
            } else {
                store::access::invalidate(&tx, id, false)
                    .await
                    .map_err(internal)?;
                row.token = Set(format!("dek_{}", Uuid::new_v4().simple()));
                "轮换接入密钥"
            };
            let updated = row.update(&tx).await.map_err(internal)?;
            format!("{action}：{}", updated.name)
        }
        Change::Invite {
            name,
            password,
            role,
        } => {
            if !matches!(actor.role.as_str(), "admin" | "owner")
                || (role == "owner" && actor.role != "admin")
            {
                return Err(StatusCode::FORBIDDEN);
            }
            if !matches!(role.as_str(), "viewer" | "operator" | "owner")
                || !settings::valid_name(&name)
                || name.eq_ignore_ascii_case("admin")
            {
                return Err(StatusCode::BAD_REQUEST);
            }
            let space = if role == "owner" {
                format!("ws-{}", Uuid::new_v4().simple())
            } else {
                workspace.clone()
            };
            let password = password_hash(password)
                .await
                .map_err(|_| StatusCode::BAD_REQUEST)?;
            account::ActiveModel {
                mask_addresses: Set(None),
                nickname: Set(None),
                name: Set(name.clone()),
                password: Set(password),
                workspace: Set(space),
                role: Set(role),
            }
            .insert(&tx)
            .await
            .map_err(|_| StatusCode::CONFLICT)?;
            format!("新建成员：{name}")
        }
        Change::Remove { name } => {
            if !matches!(actor.role.as_str(), "admin" | "owner") || name == actor.name {
                return Err(StatusCode::FORBIDDEN);
            }
            let removed = account::Entity::delete_by_id(name.clone())
                .filter(account::Column::Workspace.eq(workspace))
                .exec(&tx)
                .await
                .map_err(internal)?;
            if removed.rows_affected == 0 {
                return Err(StatusCode::NOT_FOUND);
            }
            store::enrollment::Entity::delete_many()
                .filter(store::enrollment::Column::Owner.eq(&name))
                .filter(store::enrollment::Column::Workspace.eq(workspace))
                .exec(&tx)
                .await
                .map_err(internal)?;
            hub.sessions
                .lock()
                .await
                .retain(|_, session| session.name != name);
            format!("移除成员：{name}")
        }
    };
    if let Err(error) = async {
        store::log(&tx, &actor, event).await?;
        tx.commit().await?;
        Ok::<(), anyhow::Error>(())
    }
    .await
    {
        if let Some((net, instance)) = started {
            if net.shared == Some(true) {
                ingress.as_mut().unwrap().detach(&net.mesh).await;
            }
            instance.stop().await;
        }
        return Err(internal(error));
    }
    if let Some(limit) = new_limit {
        hub.parcels
            .lock()
            .await
            .retain(|_, p| p.allowed(workspace, limit));
    }
    if updated_plan.is_some() {
        hub.clients.set_plan(updated_plan).await;
    }
    if let Some(net) = retired {
        if net.shared == Some(true) {
            ingress.as_mut().unwrap().detach(&net.mesh).await;
        }
        let instance = hub.relays.lock().await.remove(&net.id);
        if let Some(instance) = instance {
            instance.stop().await;
        }
    }
    if let Some((net, instance)) = started {
        hub.relays.lock().await.insert(net.id, instance);
    }
    Ok(Json(json!({"created": created})))
}

#[derive(rust_embed::RustEmbed)]
#[folder = "../../web/dist"]
struct Assets;

async fn asset(
    State(hub): State<Shared>,
    axum::extract::OriginalUri(uri): axum::extract::OriginalUri,
) -> Response {
    let base = hub.pro.base_path();
    let path = match uri.path().strip_prefix(&base).unwrap_or(uri.path()) {
        "" | "/" => "index.html",
        path => path.trim_start_matches('/'),
    };
    match Assets::get(path) {
        Some(file) => (
            [(
                "content-type",
                mime_guess::from_path(path)
                    .first_or_octet_stream()
                    .to_string(),
            )],
            if path == "index.html" {
                std::borrow::Cow::Owned(
                    String::from_utf8_lossy(&file.data)
                        .replacen(
                            "<head>",
                            &format!("<head><meta name=\"minghub-base\" content=\"{base}/\" />"),
                            1,
                        )
                        .into_bytes(),
                )
            } else {
                file.data
            },
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

pub fn router(hub: Shared) -> Router {
    let base = hub.pro.base_path();
    let application = Router::new()
        .route("/", get(asset))
        .route("/healthz", get(|| async { "ok" }))
        .route("/api/login", post(login::login))
        .route("/api/session", post(login::resume))
        .route("/api/logout", post(login::logout))
        .route("/api/password", post(update_password))
        .route("/api/license/renewal", post(renewal))
        .route("/api/overview", get(overview))
        .route(
            "/api/cross-network-rules",
            get(cross_network::list).post(cross_network::apply),
        )
        .route(
            "/api/cross-network-rules/preview",
            post(cross_network::preview),
        )
        .route(
            "/api/cross-network-rules/{id}/delete",
            post(cross_network::delete),
        )
        .route(
            "/api/cross-network-rules/{id}/enable",
            post(cross_network::enable),
        )
        .route(
            "/api/cross-network-rules/{id}/devices/{node}",
            get(cross_network::status),
        )
        .route("/api/address-privacy", post(settings::address_privacy))
        .route("/api/profile", post(settings::profile))
        .route(
            "/api/embedded",
            post(sites::embedded).layer(axum::extract::DefaultBodyLimit::max(96 * 1024)),
        )
        .route(
            "/api/sites",
            post(sites::manage).layer(axum::extract::DefaultBodyLimit::max(96 * 1024)),
        )
        .route(
            "/api/sites/check/{network}/{node}/{protocol}/{family}",
            post(sites::check_family),
        )
        .route(
            "/api/check/{id}/{protocol}/{family}",
            post(settings::check_family),
        )
        .route("/api/check/{id}/{protocol}", post(settings::check_protocol))
        .route("/api/check/{id}", post(settings::check))
        .route("/api/inspect/{id}", post(inspect))
        .route("/api/metrics/{id}", post(metrics_history))
        .route("/api/retry/{id}", post(retry))
        .route("/api/audit", post(logs))
        .route("/api/history/{id}/{target}", get(versions))
        .route("/api/deleted-devices/{id}", get(deleted_devices))
        .route("/api/pending-devices/{id}/reject", post(pending::reject))
        .route("/api/network-subnet/{id}/preview", post(subnet::preview))
        .route("/api/network-subnet/{id}/apply", post(subnet::apply))
        .route("/api/ming/invite/{id}", post(ming::invite))
        .route("/api/ming/redeem", post(ming::redeem))
        .route("/api/access/{id}", post(access))
        .route("/api/access/{id}/limited", post(limited_access))
        .route("/api/network-secret/{id}", post(network_secret))
        .route("/api/change", post(change))
        .route("/api/wireguard/{network}", post(wireguard::manage))
        .route("/api/wireguard/{network}", get(wireguard::list))
        .route("/api/ssh/{id}/certificate", post(ssh::issue))
        .route("/api/ssh/{id}/request", post(terminal::request))
        .route("/api/ssh/session/{id}", post(terminal::manage))
        .route("/api/ssh/stream", get(terminal::upgrade))
        .route_layer(axum::middleware::from_fn(
            |request: axum::extract::Request, next: axum::middleware::Next| async move {
                if bearer(request.headers()).is_ok_and(|token| token.starts_with("pro_")) {
                    return StatusCode::FORBIDDEN.into_response();
                }
                let mut response = next.run(request).await;
                response.headers_mut().insert(
                    "cache-control",
                    axum::http::HeaderValue::from_static("no-store"),
                );
                response
            },
        ))
        .nest("/api/v1", pro::router())
        .fallback(get(asset))
        .layer(axum::extract::DefaultBodyLimit::max(16384))
        .with_state(hub);
    if base.is_empty() {
        application
    } else {
        Router::new()
            .route("/healthz", get(|| async { "ok" }))
            .nest(&format!("{base}/"), application)
            .layer(axum::middleware::from_fn(
                move |request: axum::extract::Request, next: axum::middleware::Next| {
                    let base = base.clone();
                    async move {
                        if request.uri().path() == base {
                            let target = match request.uri().query() {
                                Some(query) => format!("{base}/?{query}"),
                                None => format!("{base}/"),
                            };
                            return axum::response::Redirect::permanent(&target).into_response();
                        }
                        next.run(request).await
                    }
                },
            ))
    }
}
