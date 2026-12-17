use super::*;
use store::{Endpoint, site};

// Diagnostics are observations, not configuration. Never carry a result to a
// new revision, reuse it as a routing signal or retain it across restarts.
#[derive(Default)]
pub(super) struct Checks(HashMap<(i32, String, String), Observation>);
struct Observation {
    workspace: String,
    revision: i32,
    result: Value,
    time: i64,
}
impl Checks {
    pub(super) fn record(
        &mut self,
        net: &network::Model,
        node: &str,
        protocol: &str,
        mut result: Value,
    ) -> Json<Value> {
        let time = now();
        result["checkedAt"] = json!(time);
        let key = (net.id, node.to_owned(), protocol.to_owned());
        if self.0.len() >= 4096
            && !self.0.contains_key(&key)
            && let Some(old) = self
                .0
                .iter()
                .min_by_key(|(_, v)| v.time)
                .map(|(k, _)| k.clone())
        {
            self.0.remove(&old);
        }
        if self
            .0
            .get(&key)
            .is_none_or(|prior| prior.revision <= net.revision)
        {
            self.0.insert(
                key,
                Observation {
                    workspace: net.workspace.clone(),
                    revision: net.revision,
                    result: result.clone(),
                    time,
                },
            );
        }
        Json(result)
    }
    pub(super) fn snapshot(&self, nets: &[network::Model]) -> Value {
        let mut data = json!({});
        for ((id, node, scheme), entry) in &self.0 {
            if nets.iter().any(|n| {
                n.id == *id && n.workspace == entry.workspace && n.revision == entry.revision
            }) {
                data[id.to_string()][node][scheme] = entry.result.clone();
            }
        }
        data
    }
}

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
    endpoints: Option<Vec<Endpoint>>,
}

fn valid(raw: &str, scheme: &str, listen: bool) -> bool {
    let Ok(u) = url::Url::parse(raw) else {
        return false;
    };
    let Some(host) = u.host_str() else {
        return false;
    };
    let Some(port) = u.port_or_known_default() else {
        return false;
    };
    port > 0
        && raw.eq_ignore_ascii_case(&format!("{scheme}://{host}:{port}"))
        && raw.starts_with(&format!("{scheme}://"))
        && if listen {
            host.trim_matches(['[', ']'])
                .parse::<std::net::IpAddr>()
                .is_ok()
                && (scheme != "faketcp" || !host.starts_with('['))
        } else {
            settings::valid_host(host)
                || (host.starts_with('[')
                    && host
                        .trim_matches(['[', ']'])
                        .parse::<std::net::Ipv6Addr>()
                        .is_ok_and(|ip| {
                            !ip.is_unspecified()
                                && !ip.is_multicast()
                                && !ip.is_unicast_link_local()
                        }))
        }
}

fn socket(raw: &str) -> Option<(bool, String, u16)> {
    let u = url::Url::parse(raw).ok()?;
    Some((
        matches!(u.scheme(), "udp" | "quic" | "wg"),
        u.host_str()?.to_ascii_lowercase(),
        u.port_or_known_default()?,
    ))
}

fn endpoint_is_ipv6(endpoint: &Endpoint) -> bool {
    url::Url::parse(&endpoint.listen)
        .ok()
        .and_then(|url| url.host_str().map(|host| host.starts_with('[')))
        .unwrap_or(false)
}

fn validate(endpoints: &[Endpoint]) -> bool {
    let mut transports = std::collections::HashSet::new();
    endpoints.len() <= 14
        && endpoints.iter().any(|e| e.enabled)
        && endpoints.iter().enumerate().all(|(i, e)| {
            let valid_protocol = matches!(
                e.protocol.as_str(),
                "tcp" | "udp" | "wg" | "ws" | "wss" | "quic" | "faketcp"
            );
            let family = url::Url::parse(&e.listen)
                .ok()
                .and_then(|u| u.host_str().map(|host| host.starts_with('[')));
            valid_protocol
                && valid(&e.listen, &e.protocol, true)
                && valid(&e.public, &e.protocol, false)
                && e.clients.len() <= 253
                && family.is_some_and(|family| transports.insert((e.protocol.as_str(), family)))
                && (!e.enabled
                    || !endpoints[..i].iter().filter(|a| a.enabled).any(|a| {
                        let (udp, host, port) = socket(&a.listen).unwrap();
                        let (udp2, host2, port2) = socket(&e.listen).unwrap();
                        socket(&a.public) == socket(&e.public)
                            || (udp == udp2
                                && port == port2
                                && host.starts_with('[') == host2.starts_with('[')
                                && (host == host2
                                    || matches!(host.as_str(), "0.0.0.0" | "[::]")
                                    || matches!(host2.as_str(), "0.0.0.0" | "[::]")))
                    }))
        })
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
            let endpoints = if let Some(list) = e.endpoints {
                list
            } else {
                if let Some(old) = existing.as_ref()
                    && old
                        .endpoints()
                        .map_err(internal)?
                        .iter()
                        .any(|ep| !matches!(ep.protocol.as_str(), "tcp" | "udp") || !ep.enabled)
                {
                    return Err(conflict);
                }
                [("tcp", e.tcp, e.public_tcp), ("udp", e.udp, e.public_udp)]
                    .into_iter()
                    .filter(|(_, l, u)| !l.is_empty() || !u.is_empty())
                    .map(|(p, listen, public)| Endpoint {
                        protocol: p.into(),
                        listen,
                        public,
                        enabled: true,
                        clients: vec![],
                    })
                    .collect()
            };
            if !validate(&endpoints) || !(0..=999).contains(&e.priority) {
                return Err(bad);
            }
            let approved = device::Entity::find()
                .filter(device::Column::Network.eq(net.id))
                .filter(device::Column::Status.eq("approved"))
                .all(&tx)
                .await
                .map_err(internal)?;
            if endpoints
                .iter()
                .flat_map(|e| &e.clients)
                .any(|id| id == &node || !approved.iter().any(|d| d.id == *id))
            {
                return Err(bad);
            }
            if let Some(source) = approved.iter().find(|d| d.id == node)
                && store::ming_transports(&source.version).is_some()
                && endpoints
                    .iter()
                    .any(|ep| ep.enabled && !ep.advertised_to(&node, &source.version))
            {
                return Err(bad);
            }
            let pair = |scheme: &str| {
                endpoints
                    .iter()
                    .find(|p| p.protocol == scheme && p.enabled)
                    .map(|p| (p.listen.clone(), p.public.clone()))
                    .unwrap_or_default()
            };
            let (tcp, public_tcp) = pair("tcp");
            let (udp, public_udp) = pair("udp");
            if (e.op == "add") == existing.is_some() {
                return Err(conflict);
            }
            let sites = site::Entity::find()
                .filter(site::Column::Network.eq(net.id))
                .all(&tx)
                .await
                .map_err(internal)?;
            if sites.len() >= 16 && existing.is_none() {
                return Err(conflict);
            }
            for other in sites.iter().filter(|s| s.node != node) {
                for old in other
                    .endpoints()
                    .map_err(internal)?
                    .iter()
                    .filter(|ep| ep.enabled)
                {
                    if endpoints
                        .iter()
                        .any(|ep| ep.enabled && socket(&old.public) == socket(&ep.public))
                    {
                        return Err(conflict);
                    }
                }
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
                .map(store::token_digest)
                .or_else(|| existing.as_ref()?.digest.clone());
            let row = site::ActiveModel {
                node: Set(node.clone()),
                network: Set(net.id),
                enabled: Set(existing.as_ref().is_none_or(|s| s.enabled)),
                dedicated: Set(digest.is_some()),
                digest: Set(digest),
                priority: Set(e.priority),
                endpoints: Set(Some(json!(endpoints))),
                tcp: Set(tcp),
                udp: Set(udp),
                public_tcp: Set(public_tcp),
                public_udp: Set(public_udp),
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
                row.digest = Set(Some(store::token_digest(&key)));
                credential = Some(key);
            } else {
                row.enabled = Set(e.op == "resume");
            }
            row.update(&tx).await.map_err(internal)?;
        }
        op if op.starts_with("probe_") => {
            static SLOTS: Semaphore = Semaphore::const_new(2);
            let _slot = SLOTS
                .try_acquire()
                .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
            let old = existing.ok_or(bad)?;
            let mut target = net;
            if !old.enabled {
                return Err(bad);
            }
            target.peer = old
                .endpoints()
                .map_err(internal)?
                .into_iter()
                .find(|ep| ep.enabled && ep.protocol == op[6..])
                .ok_or(bad)?
                .public;
            tx.commit().await.map_err(internal)?;
            let start = std::time::Instant::now();
            let Json(mut result) = settings::external_check(&target).await?;
            result["elapsedMs"] = json!(start.elapsed().as_millis());
            return Ok(hub
                .checks
                .lock()
                .await
                .record(&target, &node, &op[6..], result));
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
        hub.clients.stop_device(&node).await;
    }
    Ok(Json(json!({"node":node,"credential":credential})))
}

pub(super) async fn check_family(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((network_id, node, protocol, family)): Path<(i32, String, String, String)>,
) -> Reply {
    if !matches!(
        protocol.as_str(),
        "tcp" | "udp" | "wg" | "ws" | "wss" | "quic" | "faketcp"
    ) || !matches!(family.as_str(), "ipv4" | "ipv6")
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    static SLOTS: Semaphore = Semaphore::const_new(4);
    let _slot = SLOTS
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let actor = hub.user(&headers).await?;
    if actor.role == "viewer" {
        return Err(StatusCode::FORBIDDEN);
    }
    let net = network::Entity::find_by_id(network_id)
        .filter(network::Column::Workspace.eq(&actor.workspace))
        .one(&hub.db)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let site = site::Entity::find_by_id(&node)
        .filter(site::Column::Network.eq(network_id))
        .one(&hub.db)
        .await
        .map_err(internal)?
        .filter(|site| site.enabled)
        .ok_or(StatusCode::NOT_FOUND)?;
    let ipv6 = family == "ipv6";
    let endpoint = site
        .endpoints()
        .map_err(internal)?
        .into_iter()
        .find(|endpoint| {
            endpoint.enabled && endpoint.protocol == protocol && endpoint_is_ipv6(endpoint) == ipv6
        });
    let Some(endpoint) = endpoint else {
        return Ok(hub.checks.lock().await.record(
            &net,
            &node,
            &format!("{protocol}/{family}"),
            json!({"status":"unconfigured","family":family}),
        ));
    };
    let mut target = net;
    target.peer = endpoint.public;
    let start = std::time::Instant::now();
    let Json(mut result) = settings::external_check(&target).await?;
    let other = if ipv6 { "ipv4" } else { "ipv6" };
    let selected = result["families"][&family].clone();
    result["families"][other] = json!({"status":"unconfigured"});
    result["status"] = selected["status"].clone();
    result["ip"] = selected["ip"].clone();
    result["elapsedMs"] = json!(start.elapsed().as_millis());
    result["family"] = json!(family);
    Ok(hub
        .checks
        .lock()
        .await
        .record(&target, &node, &format!("{protocol}/{family}"), result))
}

#[derive(Deserialize)]
pub(super) struct Builtin {
    network: i32,
    revision: i32,
    endpoints: Vec<Endpoint>,
}

pub(super) async fn embedded(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Json(edit): Json<Builtin>,
) -> Reply {
    let actor = hub.user(&headers).await?;
    if actor.role != "admin" {
        return Err(StatusCode::FORBIDDEN);
    }
    // Do not lose the running listener set if the browser disconnects mid-change.
    tokio::spawn(reconfigure(hub, actor, edit))
        .await
        .map_err(internal)?
}

async fn reconfigure(hub: Shared, actor: account::Model, edit: Builtin) -> Reply {
    let bad = StatusCode::BAD_REQUEST;
    let conflict = StatusCode::CONFLICT;
    let mut ingress = hub.ingress.lock().await;
    let tx = hub.db.begin().await.map_err(internal)?;
    let net = network::Entity::find_by_id(edit.network)
        .filter(network::Column::Workspace.eq(&actor.workspace))
        .filter(network::Column::Embedded.eq(true))
        .one(&tx)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if net.revision != edit.revision {
        return Err(conflict);
    }
    let host = hub.relay_host(&tx).await?.ok_or(bad)?;
    let base = port(&net.peer).map_err(internal)?;
    let mut all = edit.endpoints.clone();
    for protocol in ["tcp", "udp"] {
        all.push(Endpoint {
            protocol: protocol.into(),
            listen: format!("{protocol}://0.0.0.0:{base}"),
            public: format!("{protocol}://{host}:{base}"),
            enabled: true,
            clients: vec![],
        });
    }
    if !validate(&all) {
        return Err(bad);
    }
    let approved = device::Entity::find()
        .filter(device::Column::Network.eq(net.id))
        .filter(device::Column::Status.eq("approved"))
        .all(&tx)
        .await
        .map_err(internal)?;
    for ep in &edit.endpoints {
        let (_, ip, local) = socket(&ep.listen).ok_or(bad)?;
        if !matches!(ip.as_str(), "0.0.0.0" | "[::]")
            || local < 1024
            || socket(&ep.public).ok_or(bad)?.1 != host.to_ascii_lowercase()
            || ep
                .clients
                .iter()
                .any(|id| !approved.iter().any(|d| d.id == *id))
            || (ep.enabled && ep.protocol == "faketcp" && !relay::fake_tcp_available())
        {
            return Err(bad);
        }
    }
    // Stage the revision and audit together. Restore the previous runtime on
    // bind failure or commit failure before releasing the lifecycle lock.
    let mut row = net.clone().into_active_model();
    row.transports = Set(Some(json!(edit.endpoints)));
    row.revision = Set(net.revision + 1);
    let next = row.update(&tx).await.map_err(internal)?;
    store::log(&tx, &actor, format!("内置中继协议：{}", net.id))
        .await
        .map_err(internal)?;
    commit_embedded_replacement(&hub, &mut ingress, tx, &net, &next).await?;
    Ok(Json(json!({"revision":next.revision})))
}

pub(super) async fn commit_embedded_replacement(
    hub: &Hub,
    ingress: &mut relay::Ingress,
    tx: DatabaseTransaction,
    net: &network::Model,
    next: &network::Model,
) -> Result<(), StatusCode> {
    let base = port(&net.peer).map_err(internal)?;
    let mut relays = hub.relays.lock().await;
    if let Some(old) = relays.remove(&net.id) {
        old.stop().await;
    }
    let install = async |cfg: &network::Model,
                         ingress: &mut relay::Ingress|
           -> anyhow::Result<Arc<NativeCoreInstance>> {
        let instance = relay::start(cfg, base).await?;
        if cfg.shared == Some(true)
            && let Err(err) = ingress.attach(cfg, base, &instance).await
        {
            instance.stop().await;
            return Err(err);
        }
        Ok(instance)
    };
    let failure = match install(next, ingress).await {
        Ok(instance) => match tx.commit().await {
            Ok(()) => {
                relays.insert(net.id, instance);
                return Ok(());
            }
            Err(err) => {
                instance.stop().await;
                internal(err)
            }
        },
        Err(err) => {
            eprintln!("Relay update rejected: {err}");
            drop(tx);
            StatusCode::CONFLICT
        }
    };
    let restored = match install(net, ingress).await {
        Ok(instance) => instance,
        Err(err) => {
            eprintln!("Restoring default listeners after error: {err}");
            let mut fallback = net.clone();
            fallback.transports = None;
            install(&fallback, ingress).await.map_err(internal)?
        }
    };
    relays.insert(net.id, restored);
    Err(failure)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn endpoint(scheme: &str, port: u16) -> Endpoint {
        Endpoint {
            protocol: scheme.into(),
            listen: format!("{scheme}://0.0.0.0:{port}"),
            public: format!("{scheme}://relay.example.org:{port}"),
            enabled: true,
            clients: vec![],
        }
    }

    #[test]
    fn transports_are_independent_and_capability_scoped() {
        let tcp = endpoint("tcp", 11010);
        let udp = endpoint("udp", 11010);
        assert!(validate(std::slice::from_ref(&tcp)));
        assert!(validate(std::slice::from_ref(&udp)));
        assert!(validate(&[tcp.clone(), udp.clone()]));
        assert!(!validate(&[tcp, endpoint("wss", 11010)]));
        assert!(!validate(&[udp, endpoint("quic", 11010)]));
        assert!(!validate(&[endpoint("http", 80)]));
        let mut ws = endpoint("ws", 11011);
        ws.clients.push("selected".into());
        assert!(!ws.advertised_to("unknown", "2.7.1"));
        assert!(ws.advertised_to("selected", "2.7.1"));
        assert!(ws.advertised_to("new", "2.7.1 ming/0.1.1+wg,ws,wss,quic"));
        assert!(!ws.advertised_to("selected", "2.7.1 ming/0.1.1+wss"));
        ws.enabled = false;
        assert!(!ws.advertised_to("new", "2.7.1 ming/0.1.1+ws"));
        assert!(!validate(&[ws]));
    }

    #[test]
    fn one_protocol_can_have_ipv4_and_ipv6_endpoints() {
        let ipv4 = endpoint("tcp", 11010);
        let ipv6 = Endpoint {
            protocol: "tcp".into(),
            listen: "tcp://[::]:11010".into(),
            public: "tcp://[2001:4860:4860::8888]:11010".into(),
            enabled: true,
            clients: vec![],
        };
        assert!(validate(&[ipv4.clone(), ipv6.clone()]));
        assert!(!validate(&[ipv4.clone(), ipv4]));
        assert!(!validate(&[ipv6.clone(), ipv6]));
    }

    #[tokio::test]
    async fn old_site_migration_preserves_credentials_and_addresses() -> Result<()> {
        use sea_orm::ConnectionTrait;
        let file = std::env::temp_dir().join(format!("minghub-{}.db", Uuid::new_v4()));
        let url = format!("sqlite://{}?mode=rwc", file.display());
        let db = sea_orm::Database::connect(&url).await?;
        db.execute_unprepared("CREATE TABLE relay_sites (node TEXT PRIMARY KEY,network INTEGER,priority INTEGER,tcp TEXT,udp TEXT,public_tcp TEXT,public_udp TEXT,enabled BOOLEAN,dedicated BOOLEAN,digest TEXT UNIQUE)").await?;
        db.execute_unprepared("INSERT INTO relay_sites VALUES ('fixture',1,4,'tcp://0.0.0.0:1234','udp://0.0.0.0:1234','tcp://a.example:2222','udp://a.example:2222',1,1,'digest')").await?;
        db.close().await?;
        for _ in 0..2 {
            let db = store::open(&url).await?;
            let site = site::Entity::find_by_id("fixture").one(&db).await?.unwrap();
            assert_eq!(site.digest.as_deref(), Some("digest"));
            let ep = site.endpoints()?;
            assert_eq!(ep.len(), 2);
            assert_eq!(ep[0].public, "tcp://a.example:2222");
            assert_eq!(ep[1].public, "udp://a.example:2222");
            assert!(!json!(site).to_string().contains("digest"));
            db.close().await?;
        }
        std::fs::remove_file(file)?;
        Ok(())
    }
}
