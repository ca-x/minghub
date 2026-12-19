use super::*;
use crate::store::{enrollment, relay_address};
use easytier::proto::rpc::standalone::runtime_udp_tunnel_dialer;
use easytier_core::connectivity::protocol::raw::TunnelDialer;
use sea_orm::sea_query::Expr;
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Duration,
};
use tokio::{net::TcpStream, time::timeout};

pub(super) fn valid_name(name: &str) -> bool {
    (1..=48).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-_".contains(&byte))
}

pub(super) fn family_host(input: &str, ipv6: bool) -> Result<Option<String>, StatusCode> {
    let host = input.trim().to_ascii_lowercase();
    if host.is_empty() {
        return Ok(None);
    }
    if !valid_host(&host) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let bare = host
        .strip_prefix('[')
        .and_then(|part| part.strip_suffix(']'))
        .unwrap_or(&host);
    match bare.parse::<IpAddr>() {
        Ok(IpAddr::V6(ip)) if ipv6 && ip.to_ipv4_mapped().is_none() => Ok(Some(format!("[{ip}]"))),
        Ok(IpAddr::V4(ip)) if !ipv6 => Ok(Some(ip.to_string())),
        Err(_) if !host.contains(['[', ']', ':']) => Ok(Some(host)),
        _ => Err(StatusCode::BAD_REQUEST),
    }
}

pub(super) fn valid_host(host: &str) -> bool {
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        return !ip.is_unspecified() && !ip.is_multicast() && !ip.is_broadcast();
    }
    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<Ipv6Addr>() {
        return !ip.is_unspecified() && !ip.is_multicast() && !ip.is_unicast_link_local();
    }
    host.len() <= 253
        && host
            .rsplit('.')
            .next()
            .is_some_and(|label| label.bytes().any(|byte| byte.is_ascii_alphabetic()))
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
        && matches!(url::Host::parse(host), Ok(url::Host::Domain(_)))
}

pub(super) async fn check_device_hostname(
    tx: &sea_orm::DatabaseTransaction,
    node: &device::Model,
    hostname: Option<&str>,
) -> Result<(), StatusCode> {
    let policies = policy::Entity::find()
        .filter(policy::Column::Network.eq(node.network))
        .all(tx)
        .await
        .map_err(internal)?;
    let mut overrides = HashMap::new();
    for row in policies {
        let fields: Value = serde_json::from_str(&row.body).map_err(internal)?;
        if let Some(name) = fields["hostname"].as_str() {
            overrides.insert(row.target, name.to_owned());
        }
    }
    if let Some(label) = hostname
        && (!(1..=32).contains(&label.len())
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'))
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let inherited = overrides.get(&node.network.to_string()).map(String::as_str);
    let desired = hostname.or(inherited).unwrap_or(&node.hostname);
    let peers = device::Entity::find()
        .filter(device::Column::Network.eq(node.network))
        .filter(device::Column::Status.eq("approved"))
        .filter(device::Column::Id.ne(&node.id))
        .all(tx)
        .await
        .map_err(internal)?;
    if !desired.is_empty()
        && peers.iter().any(|peer| {
            let name = overrides
                .get(&peer.id)
                .map(String::as_str)
                .or(inherited)
                .unwrap_or(&peer.hostname);
            name.eq_ignore_ascii_case(desired)
        })
    {
        return Err(StatusCode::CONFLICT);
    }
    Ok(())
}

impl Hub {
    pub(super) async fn relay_host(
        &self,
        db: &impl sea_orm::ConnectionTrait,
    ) -> Result<Option<String>, StatusCode> {
        let saved = relay_address::Entity::find_by_id(1)
            .one(db)
            .await
            .map_err(internal)?;
        Ok(saved.map(|row| row.host).or_else(|| self.host.clone()))
    }
}

pub(super) async fn set_relay_host(
    tx: &sea_orm::DatabaseTransaction,
    input: String,
    default: Option<&str>,
) -> Result<String, StatusCode> {
    let input = input.trim().to_ascii_lowercase();
    if !valid_host(&input) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let host = input
        .trim_matches(['[', ']'])
        .parse::<Ipv6Addr>()
        .map_or(input.clone(), |ip| format!("[{ip}]"));
    relay_address::Entity::delete_by_id(1)
        .exec(tx)
        .await
        .map_err(internal)?;
    if !default.is_some_and(|name| name.eq_ignore_ascii_case(&host)) {
        relay_address::ActiveModel {
            id: Set(1),
            host: Set(host.clone()),
        }
        .insert(tx)
        .await
        .map_err(internal)?;
    }
    for net in network::Entity::find()
        .filter(network::Column::Embedded.eq(true))
        .all(tx)
        .await
        .map_err(internal)?
    {
        let peer = format!("tcp://{host}:{}", port(&net.peer).map_err(internal)?);
        if net.peer != peer {
            let revision = net.revision;
            let mut extra = net.extra().map_err(internal)?;
            for ep in &mut extra {
                let port = url::Url::parse(&ep.public)
                    .map_err(internal)?
                    .port_or_known_default()
                    .ok_or(StatusCode::BAD_REQUEST)?;
                ep.public = format!("{}://{host}:{port}", ep.protocol);
            }
            let mut row = net.into_active_model();
            if !extra.is_empty() {
                row.transports = Set(Some(json!(extra)));
            }
            row.peer = Set(peer);
            row.revision = Set(revision + 1);
            row.update(tx).await.map_err(internal)?;
        }
    }
    Ok(format!("更新中继地址：{host}"))
}

#[derive(Deserialize)]
pub(super) struct AddressPrivacy {
    pub masked: bool,
    #[serde(default)]
    pub migrate: bool,
}

pub(super) async fn address_privacy(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<AddressPrivacy>,
) -> Reply {
    let actor = hub.user(&headers).await?;
    let mut update = account::Entity::update_many()
        .col_expr(account::Column::MaskAddresses, Expr::value(input.masked))
        .filter(account::Column::Name.eq(actor.name));
    if input.migrate {
        update = update.filter(account::Column::MaskAddresses.is_null());
    }
    update.exec(&hub.db).await.map_err(internal)?;
    Ok(Json(json!({})))
}

#[derive(Deserialize)]
pub(super) struct Profile {
    pub name: String,
    pub nickname: String,
}

pub(super) async fn profile(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<Profile>,
) -> Reply {
    let actor = hub.user(&headers).await?;
    let name = input.name.trim();
    let nickname = input.nickname.trim();
    if !valid_name(name)
        || (name.eq_ignore_ascii_case("admin") && actor.role != "admin")
        || nickname.chars().count() > 32
        || nickname.chars().any(char::is_control)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let renamed = name != actor.name;
    let tx = hub.db.begin().await.map_err(internal)?;
    let updated = account::Entity::update_many()
        .col_expr(account::Column::Name, Expr::value(name))
        .col_expr(account::Column::Nickname, Expr::value(nickname))
        .filter(account::Column::Name.eq(&actor.name))
        .filter(account::Column::Password.eq(&actor.password))
        .exec(&tx)
        .await
        .map_err(|_| StatusCode::CONFLICT)?;
    if updated.rows_affected != 1 {
        return Err(StatusCode::UNAUTHORIZED);
    }
    if renamed {
        enrollment::Entity::update_many()
            .col_expr(enrollment::Column::Owner, Expr::value(name))
            .filter(enrollment::Column::Owner.eq(&actor.name))
            .filter(enrollment::Column::Workspace.eq(&actor.workspace))
            .exec(&tx)
            .await
            .map_err(internal)?;
    }
    store::log(&tx, &actor, format!("更新个人资料：{name}"))
        .await
        .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    if renamed {
        hub.sessions
            .lock()
            .await
            .retain(|_, session| session.name != actor.name);
    }
    Ok(Json(json!({"renamed":renamed})))
}

const DEADLINE: Duration = Duration::from_secs(4);

async fn tcp(ip: Ipv4Addr, port: u16) -> bool {
    matches!(
        timeout(DEADLINE, TcpStream::connect((ip, port))).await,
        Ok(Ok(_))
    )
}

// Only dial a resolved public address. Never resolve the hostname again in the dialer.
fn public_v4(ip: Ipv4Addr) -> bool {
    !matches!(
        ip.octets(),
        [0 | 10 | 127 | 224..=255, ..]
            | [100, 64..=127, ..]
            | [169, 254, ..]
            | [172, 16..=31, ..]
            | [192, 0, 0 | 2, _]
            | [192, 88, 99, _]
            | [192, 168, ..]
            | [198, 18 | 19, ..]
            | [198, 51, 100, _]
            | [203, 0, 113, _]
    )
}

fn public_v6(ip: Ipv6Addr) -> bool {
    let segments = ip.segments();
    // Require global unicast and exclude translation, transition and documentation ranges.
    segments[0] & 0xe000 == 0x2000
        && segments[0] != 0x2002
        && segments[0] != 0x3fff
        && !(segments[0] == 0x2001 && (segments[1] < 0x200 || segments[1] == 0xdb8))
}

fn builtin_family_enabled(net: &network::Model, family: &str) -> bool {
    matches!(
        (net.ip_mode.as_str(), family),
        ("ipv4", "ipv4") | ("ipv6", "ipv6") | ("dual_stack", "ipv4" | "ipv6")
    )
}

fn protocol_family_enabled(net: &network::Model, protocol: &str, family: &str) -> Result<bool> {
    if matches!(protocol, "tcp" | "udp") {
        return Ok(builtin_family_enabled(net, family));
    }
    Ok(net.extra()?.iter().any(|endpoint| {
        endpoint.enabled
            && endpoint.protocol == protocol
            && url::Url::parse(&endpoint.listen)
                .ok()
                .and_then(|url| url.host_str().map(|host| host.starts_with('[')))
                .is_some_and(|ipv6| (family == "ipv6") == ipv6)
    }))
}

#[derive(Clone, Copy)]
enum ProbeScope {
    Public,
    Builtin,
}

fn probe_target(
    addresses: &[SocketAddr],
    ipv6: bool,
    scope: ProbeScope,
) -> Result<SocketAddr, &'static str> {
    let mut present = false;
    for address in addresses {
        let ip = address.ip().to_canonical();
        if ip.is_ipv6() != ipv6 {
            continue;
        }
        present = true;
        let allowed = match (scope, ip) {
            (ProbeScope::Public, IpAddr::V4(ip)) => public_v4(ip),
            (ProbeScope::Public, IpAddr::V6(ip)) => public_v6(ip),
            (ProbeScope::Builtin, IpAddr::V4(ip)) => {
                !ip.is_unspecified() && !ip.is_multicast() && !ip.is_broadcast()
            }
            (ProbeScope::Builtin, IpAddr::V6(ip)) => {
                !ip.is_unspecified() && !ip.is_multicast() && !ip.is_unicast_link_local()
            }
        };
        if allowed {
            return Ok(SocketAddr::new(ip, address.port()));
        }
    }
    Err(if present {
        "restricted"
    } else {
        "missing_family"
    })
}

async fn probe_family(
    net: &network::Model,
    protocol: &str,
    address: Result<SocketAddr, &'static str>,
) -> Value {
    let addr = match address {
        Ok(addr) => addr,
        Err(reason) => return json!({"status":reason}),
    };
    let start = std::time::Instant::now();
    let status = match format!("{protocol}://{addr}").parse() {
        Ok(target) => relay::check_peer(net, target)
            .await
            .unwrap_or("unreachable"),
        Err(_) => "unsupported",
    };
    json!({"status":status,"ip":addr.ip(),"elapsedMs":start.elapsed().as_millis()})
}

async fn probe_endpoint(
    net: &network::Model,
    protocol: &str,
    host: &str,
    port: u16,
    scope: ProbeScope,
) -> Value {
    let start = std::time::Instant::now();
    let resolve = async |ipv6: bool| {
        let target = match scope {
            ProbeScope::Builtin => net.builtin_host(ipv6, host),
            ProbeScope::Public => host,
        };
        match timeout(
            DEADLINE,
            tokio::net::lookup_host((target.trim_matches(['[', ']']), port)),
        )
        .await
        {
            Ok(Ok(addresses)) => probe_target(&addresses.take(64).collect::<Vec<_>>(), ipv6, scope),
            _ => Err("dns"),
        }
    };
    let (ipv4, ipv6) = tokio::join!(
        async { probe_family(net, protocol, resolve(false).await).await },
        async { probe_family(net, protocol, resolve(true).await).await }
    );
    let primary = if ipv6["status"] == "ok"
        || ipv4["status"] == "missing_family" && ipv6["status"] != "missing_family"
    {
        &ipv6
    } else {
        &ipv4
    };
    json!({"status":primary["status"],"ip":primary["ip"],
        "elapsedMs":start.elapsed().as_millis(),"families":{"ipv4":ipv4,"ipv6":ipv6}})
}

pub(super) async fn external_check(net: &network::Model) -> Reply {
    let url = url::Url::parse(&net.peer).map_err(internal)?;
    if !matches!(
        url.scheme(),
        "tcp" | "udp" | "ws" | "wss" | "wg" | "quic" | "faketcp"
    ) {
        return Ok(Json(json!({"status":"unsupported"})));
    }
    let port = port(&net.peer).map_err(internal)?;
    let host = url.host_str().ok_or(StatusCode::BAD_REQUEST)?;
    Ok(Json(
        probe_endpoint(net, url.scheme(), host, port, ProbeScope::Public).await,
    ))
}

pub(super) async fn check_protocol(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((id, scheme)): Path<(i32, String)>,
) -> Reply {
    if !matches!(
        scheme.as_str(),
        "tcp" | "udp" | "wg" | "ws" | "wss" | "quic" | "faketcp"
    ) {
        return Err(StatusCode::BAD_REQUEST);
    }
    check_inner(hub, headers, id, Some(scheme)).await
}

pub(super) async fn check_family(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((id, scheme, family)): Path<(i32, String, String)>,
) -> Reply {
    if !matches!(
        scheme.as_str(),
        "tcp" | "udp" | "wg" | "ws" | "wss" | "quic" | "faketcp"
    ) || !matches!(family.as_str(), "ipv4" | "ipv6")
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    check_inner_family(hub, headers, id, Some(scheme), Some(family)).await
}

pub(super) async fn check(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<i32>,
) -> Reply {
    check_inner(hub, headers, id, None).await
}

async fn check_inner(hub: Shared, headers: HeaderMap, id: i32, scheme: Option<String>) -> Reply {
    check_inner_family(hub, headers, id, scheme, None).await
}

async fn check_inner_family(
    hub: Shared,
    headers: HeaderMap,
    id: i32,
    scheme: Option<String>,
    family: Option<String>,
) -> Reply {
    static SLOTS: Semaphore = Semaphore::const_new(2);
    let user = hub.user(&headers).await?;
    if user.role == "viewer" {
        return Err(StatusCode::FORBIDDEN);
    }
    let _slot = SLOTS
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let net = network::Entity::find_by_id(id)
        .filter(network::Column::Workspace.eq(&user.workspace))
        .one(&hub.db)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if !net.embedded {
        if scheme.is_some() {
            return Err(StatusCode::BAD_REQUEST);
        }
        if !matches!(user.role.as_str(), "admin" | "owner") {
            return Err(StatusCode::FORBIDDEN);
        }
        let response = external_check(&net).await?;
        return Ok(response);
    }
    let host = hub
        .relay_host(&hub.db)
        .await?
        .ok_or(StatusCode::BAD_REQUEST)?;
    let mut port = port(&net.peer).map_err(internal)?;
    let mut listen_port = port;
    if let Some(p) = scheme.as_deref().filter(|p| !matches!(*p, "tcp" | "udp")) {
        let mut endpoints = net
            .extra()
            .map_err(internal)?
            .into_iter()
            .filter(|e| e.enabled && e.protocol == p)
            .collect::<Vec<_>>();
        endpoints.sort_by_key(|ep| {
            url::Url::parse(&ep.listen)
                .ok()
                .and_then(|url| url.host_str().map(|host| host.starts_with('[')))
                .unwrap_or(false)
        });
        let ep = endpoints
            .into_iter()
            .find(|ep| {
                family.as_deref().is_none_or(|family| {
                    let ipv6 = url::Url::parse(&ep.listen)
                        .ok()
                        .and_then(|url| url.host_str().map(|host| host.starts_with('[')))
                        .unwrap_or(false);
                    (family == "ipv6") == ipv6
                })
            })
            .ok_or(StatusCode::BAD_REQUEST)?;
        port = super::port(&ep.public).map_err(internal)?;
        listen_port = super::port(&ep.listen).map_err(internal)?;
    }
    let mut listeners = hub
        .relays
        .lock()
        .await
        .get(&id)
        .map(|r| r.running_listeners())
        .unwrap_or_default();
    if net.shared == Some(true) {
        listeners.extend(hub.ingress.lock().await.running_listeners());
    }
    let bound = |scheme: &str| {
        listeners.iter().any(|url| {
            url.scheme() == scheme
                && url.port_or_known_default() == Some(listen_port)
                && family.as_deref().is_none_or(|family| {
                    let ipv6 = url.host_str().is_some_and(|host| host.starts_with('['));
                    (family == "ipv6") == ipv6
                })
        })
    };
    if let Some(protocol) = scheme {
        let mut result = probe_endpoint(&net, &protocol, &host, port, ProbeScope::Builtin).await;
        for family_name in ["ipv4", "ipv6"] {
            if !protocol_family_enabled(&net, &protocol, family_name).map_err(internal)? {
                result["families"][family_name] = json!({"status":"unconfigured"});
            }
        }
        result["bound"] = json!(bound(&protocol));
        result["tcpBound"] = json!(bound("tcp"));
        result["udpBound"] = json!(bound("udp"));
        result["port"] = json!(port);
        if let Some(family) = family.as_deref() {
            let ip_family = if family == "ipv6" { "ipv6" } else { "ipv4" };
            let other_family = if family == "ipv6" { "ipv4" } else { "ipv6" };
            if !protocol_family_enabled(&net, &protocol, family).map_err(internal)? {
                result["families"][ip_family] = json!({"status":"unconfigured"});
            }
            let selected = result["families"][ip_family].clone();
            result["families"][other_family] = json!({"status":"unconfigured"});
            result["status"] = selected["status"].clone();
            result["ip"] = selected["ip"].clone();
            result["elapsedMs"] = selected["elapsedMs"].clone();
            result["family"] = json!(family);
        }
        if let Some(ip) = result["families"]["ipv4"]["ip"]
            .as_str()
            .and_then(|ip| ip.parse().ok())
        {
            result["control"] = json!(tcp(ip, hub.config_port).await);
        }
        return Ok(hub.checks.lock().await.record(
            &net,
            "builtin",
            &family
                .as_deref()
                .map_or(protocol.clone(), |family| format!("{protocol}/{family}")),
            result,
        ));
    }
    let ip = timeout(
        DEADLINE,
        tokio::net::lookup_host((net.builtin_host(false, &host), port)),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .and_then(|mut addresses| {
        addresses.find_map(|addr| match addr.ip() {
            std::net::IpAddr::V4(ip)
                if !ip.is_unspecified() && !ip.is_multicast() && !ip.is_broadcast() =>
            {
                Some(ip)
            }
            _ => None,
        })
    });
    let mut result = json!({"ip":ip,"tcpBound":bound("tcp"),"udpBound":bound("udp"),"port":port});
    if let Some(ip) = ip {
        let dialer =
            runtime_udp_tunnel_dialer(format!("udp://{ip}:{port}").parse().map_err(internal)?);
        let (control, relay, udp) = tokio::join!(
            tcp(ip, hub.config_port),
            tcp(ip, port),
            timeout(DEADLINE, dialer.connect()),
        );
        result["control"] = json!(control);
        result["tcp"] = json!(relay);
        result["udp"] = json!(matches!(udp, Ok(Ok(_))));
    }
    Ok(Json(result))
}

#[test]
fn relay_hosts_are_scoped_by_family() {
    assert_eq!(family_host("", true).unwrap(), None);
    assert!(family_host("192.0.2.1", true).is_err());
    assert!(family_host("::1", false).is_err());
    assert!(family_host("[::ffff:127.0.0.1]", true).is_err());
    assert!(family_host("a.test:123", false).is_err());
    let mut net = relay::relay_fixture();
    net.embedded = true;
    net.ip_mode = "dual_stack".into();
    net.peer = "tcp://relay.example.org:1234".into();
    assert_eq!(net.default_peers().unwrap(), [net.peer.clone()]);
    net.relay_ipv6 = family_host("2001:db8::1", true).unwrap();
    for shared in [true, false] {
        net.shared = Some(shared);
        assert_eq!(
            net.default_peers().unwrap(),
            [
                "tcp://relay.example.org:1234",
                "udp://relay.example.org:1234",
                "tcp://[2001:db8::1]:1234",
                "udp://[2001:db8::1]:1234"
            ]
        );
    }
    net.ip_mode = "ipv4".into();
    assert!(
        net.default_peers()
            .unwrap()
            .iter()
            .all(|url| !url.contains('['))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn relay_checks_use_explicit_ipv6_with_ipv4_only_default() -> Result<()> {
    let mut net = relay::relay_fixture();
    net.embedded = true;
    net.ip_mode = "dual_stack".into();
    net.relay_ipv6 = family_host("::1", true).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")?
        .local_addr()?
        .port();
    let quic = std::net::UdpSocket::bind("[::1]:0")?.local_addr()?.port();
    net.peer = format!("tcp://127.0.0.1:{port}");
    net.transports = Some(
        json!([{"protocol":"quic","listen":format!("quic://[::1]:{quic}"),"public":format!("quic://127.0.0.1:{quic}"),"enabled":true}]),
    );
    let instance = relay::start(&net, port).await?;
    for (scheme, target) in [("tcp", port), ("udp", port), ("quic", quic)] {
        let result = probe_endpoint(&net, scheme, "127.0.0.1", target, ProbeScope::Builtin).await;
        assert_eq!(
            result["families"]["ipv6"]["status"], "ok",
            "{scheme}: {result}"
        );
        if scheme != "quic" {
            assert_eq!(
                result["families"]["ipv4"]["status"], "ok",
                "{scheme}: {result}"
            );
        }
    }
    net.relay_ipv6 = Some("missing.invalid".into());
    let result = probe_endpoint(&net, "tcp", "127.0.0.1", port, ProbeScope::Builtin).await;
    instance.stop().await;
    assert_eq!(result["families"]["ipv4"]["status"], "ok");
    assert_ne!(result["families"]["ipv6"]["status"], "ok");
    Ok(())
}

#[test]
fn dual_stack_targets_preserve_public_probe_restrictions() {
    let addresses = [
        "[::ffff:127.0.0.1]:5000".parse().unwrap(),
        "[fc00::1]:5000".parse().unwrap(),
        "[2001:db8::1]:5000".parse().unwrap(),
        "8.8.8.8:5000".parse().unwrap(),
        "[2001:4860::1]:5000".parse().unwrap(),
    ];
    assert_eq!(
        probe_target(&addresses, false, ProbeScope::Public),
        Ok(addresses[3])
    );
    assert_eq!(
        probe_target(&addresses, true, ProbeScope::Public),
        Ok(addresses[4])
    );
    assert_eq!(
        probe_target(&addresses[..3], true, ProbeScope::Public),
        Err("restricted")
    );
    assert_eq!(
        probe_target(&addresses[3..4], true, ProbeScope::Public),
        Err("missing_family")
    );
}
