use super::*;
use store::site;

#[derive(Deserialize)]
pub(super) struct Edit {
    network: i32,
    revision: i32,
    op: String,
    #[serde(default)]
    node: String,
    #[serde(default)]
    priority: i32,
    #[serde(default)]
    tcp: String,
    #[serde(default)]
    udp: String,
    #[serde(default)]
    public_tcp: String,
    #[serde(default)]
    public_udp: String,
}

fn valid(raw: &str, scheme: &str, listen: bool) -> bool {
    let Ok(u) = url::Url::parse(raw) else {
        return false;
    };
    let Some(host) = u.host_str() else {
        return false;
    };
    let Some(port) = u.port() else { return false };
    port > 0
        && raw == format!("{scheme}://{host}:{port}")
        && if listen {
            host.parse::<std::net::Ipv4Addr>().is_ok()
        } else {
            settings::valid_host(host)
        }
}

pub(super) async fn manage(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Json(e): Json<Edit>,
) -> Reply {
    let actor = hub.user(&headers).await?;
    if actor.role != "admin" {
        return Err(StatusCode::FORBIDDEN);
    }
    let bad = StatusCode::BAD_REQUEST;
    let conflict = StatusCode::CONFLICT;
    let tx = hub.db.begin().await.map_err(internal)?;
    let net = network::Entity::find_by_id(e.network)
        .filter(network::Column::Workspace.eq(&actor.workspace))
        .one(&tx)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if net.revision != e.revision {
        return Err(conflict);
    }
    let mut node = e.node;
    let mut credential = None;
    let mut stop = false;
    let existing = site::Entity::find_by_id(&node)
        .filter(site::Column::Network.eq(net.id))
        .one(&tx)
        .await
        .map_err(internal)?;
    let issue = || format!("site_{}", Uuid::new_v4().simple());
    match e.op.as_str() {
        "add" | "update" => {
            if !valid(&e.tcp, "tcp", true)
                || !valid(&e.udp, "udp", true)
                || !valid(&e.public_tcp, "tcp", false)
                || !valid(&e.public_udp, "udp", false)
                || !(0..=999).contains(&e.priority)
            {
                return Err(bad);
            }
            if (e.op == "add") == existing.is_some() {
                return Err(conflict);
            }
            let sites = site::Entity::find()
                .filter(site::Column::Network.eq(net.id))
                .all(&tx)
                .await
                .map_err(internal)?;
            if (sites.len() >= 16 && existing.is_none())
                || sites.iter().any(|s| {
                    s.node != node && (s.public_tcp == e.public_tcp || s.public_udp == e.public_udp)
                })
            {
                return Err(conflict);
            }
            if node.is_empty() {
                node = Uuid::new_v4().to_string();
                let machine = format!("unbound:{node}");
                if !license::available(&tx, hub.host.as_deref(), &machine)
                    .await
                    .map_err(internal)?
                {
                    return Err(StatusCode::PAYMENT_REQUIRED);
                }
                let reserved = store::reserved_ips(&tx, net.id).await.map_err(internal)?;
                let occupied = device::Entity::find()
                    .filter(device::Column::Network.eq(net.id))
                    .all(&tx)
                    .await
                    .map_err(internal)?;
                let ip = (2..=254)
                    .map(|i| format!("{}.{i}", net.subnet))
                    .find(|v| !reserved.contains(v) && occupied.iter().all(|d| d.ip != *v))
                    .ok_or(conflict)?;
                device::ActiveModel {
                    id: Set(node.clone()),
                    network: Set(net.id),
                    machine: Set(machine),
                    ip: Set(ip),
                    hostname: Set(format!("relay-{}", &node[..8])),
                    status: Set("approved".into()),
                    os: Set("Linux".into()),
                    version: Set(String::new()),
                    running: Set(false),
                    failed: Set(false),
                    seen: Set(0),
                    ..Default::default()
                }
                .insert(&tx)
                .await
                .map_err(internal)?;
                credential = Some(issue());
            } else {
                device::Entity::find_by_id(&node)
                    .filter(device::Column::Network.eq(net.id))
                    .filter(device::Column::Status.eq("approved"))
                    .one(&tx)
                    .await
                    .map_err(internal)?
                    .ok_or(bad)?;
            }
            let digest = credential
                .as_deref()
                .map(store::site_digest)
                .or_else(|| existing.as_ref()?.digest.clone());
            let row = site::ActiveModel {
                node: Set(node.clone()),
                network: Set(net.id),
                enabled: Set(existing.as_ref().is_none_or(|s| s.enabled)),
                dedicated: Set(digest.is_some()),
                digest: Set(digest),
                priority: Set(e.priority),
                tcp: Set(e.tcp),
                udp: Set(e.udp),
                public_tcp: Set(e.public_tcp),
                public_udp: Set(e.public_udp),
            };
            if existing.is_none() {
                row.insert(&tx).await.map_err(internal)?;
            } else {
                row.update(&tx).await.map_err(internal)?;
            }
        }
        "revoke" => {
            let old = existing.ok_or(bad)?;
            site::Entity::delete_by_id(&node)
                .exec(&tx)
                .await
                .map_err(internal)?;
            if old.dedicated {
                stop = true;
                let mut device = device::Entity::find_by_id(&node)
                    .one(&tx)
                    .await
                    .map_err(internal)?
                    .ok_or(bad)?
                    .into_active_model();
                device.status = Set("revoked".into());
                device.update(&tx).await.map_err(internal)?;
            }
        }
        "pause" | "resume" | "rotate" => {
            let old = existing.ok_or(bad)?;
            let dedicated = old.dedicated;
            let mut row = old.into_active_model();
            if e.op == "rotate" {
                if !dedicated {
                    return Err(bad);
                }
                stop = true;
                let key = issue();
                row.digest = Set(Some(store::site_digest(&key)));
                credential = Some(key);
            } else {
                row.enabled = Set(e.op == "resume");
            }
            row.update(&tx).await.map_err(internal)?;
        }
        "probe_tcp" | "probe_udp" => {
            static SLOTS: Semaphore = Semaphore::const_new(2);
            let _slot = SLOTS
                .try_acquire()
                .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
            let old = existing.ok_or(bad)?;
            let mut target = net;
            target.peer = if e.op == "probe_tcp" {
                old.public_tcp
            } else {
                old.public_udp
            };
            tx.commit().await.map_err(internal)?;
            return settings::external_check(target).await;
        }
        _ => return Err(bad),
    }
    let mut network = net.into_active_model();
    network.revision = Set(e.revision + 1);
    network.update(&tx).await.map_err(internal)?;
    store::log(
        &tx,
        &actor,
        format!("管理中继：{} · {node} · {}", e.network, e.op),
    )
    .await
    .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    if stop {
        hub.clients.stop_site(&node).await;
    }
    Ok(Json(json!({"node":node,"credential":credential})))
}
