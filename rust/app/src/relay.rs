use crate::store::network;
use anyhow::{Result, ensure};
use easytier::proto::rpc::standalone::{runtime_rpc_listener, runtime_udp_tunnel_listener};
use easytier::{
    common::config::{ConfigLoader, NetworkIdentity, TomlConfigLoader},
    instance::factory::{NativeCoreInstance, create_native_instance},
};
use easytier_core::{
    packet::PacketType,
    socket::SocketListener,
    tunnel::{Tunnel, wrapper::TunnelWrapper},
};
use easytier_proto::peer_rpc::HandshakeRequest;
use futures_util::{StreamExt, stream};
use prost::Message;
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};
use subtle::ConstantTimeEq;
use tokio::{
    sync::RwLock,
    task::JoinSet,
    time::{Duration, timeout},
};

struct Route {
    digest: [u8; 32],
    instance: Weak<NativeCoreInstance>,
}

type Routes = Arc<RwLock<HashMap<String, Route>>>;

#[derive(Default)]
pub struct Ingress {
    routes: Routes,
    listeners: JoinSet<()>,
    port: Option<u16>,
    sockets: HashMap<&'static str, tokio::task::AbortHandle>,
}

impl Ingress {
    pub fn running_listeners(&self) -> Vec<url::Url> {
        let Some(port) = self.port else { return vec![] };
        self.sockets
            .iter()
            .filter(|(_, task)| !task.is_finished())
            .filter_map(|(scheme, _)| format!("{scheme}://0.0.0.0:{port}").parse().ok())
            .collect()
    }

    pub async fn attach(
        &mut self,
        net: &network::Model,
        port: u16,
        instance: &Arc<NativeCoreInstance>,
    ) -> Result<()> {
        if let Some(bound) = self.port {
            ensure!(bound == port, "shared port mismatch");
        } else {
            let addr = ([0, 0, 0, 0], port).into();
            let mut tcp = runtime_rpc_listener(addr);
            let mut udp = runtime_udp_tunnel_listener(format!("udp://{addr}").parse()?, addr);
            tcp.listen().await?;
            udp.listen().await?;
            self.sockets.insert(
                "tcp",
                self.listeners.spawn(accept(tcp, self.routes.clone())),
            );
            self.sockets.insert(
                "udp",
                self.listeners.spawn(accept(udp, self.routes.clone())),
            );
            self.port = Some(port);
        }
        let digest =
            easytier_core::config::NetworkIdentity::new(net.mesh.clone(), net.secret.clone())
                .secret_digest()
                .ok_or_else(|| anyhow::anyhow!("missing network identity"))?;
        self.routes.write().await.insert(
            net.mesh.clone(),
            Route {
                digest,
                instance: Arc::downgrade(instance),
            },
        );
        Ok(())
    }

    pub async fn detach(&mut self, mesh: &str) {
        let mut routes = self.routes.write().await;
        routes.remove(mesh);
        if routes.is_empty() {
            self.listeners.shutdown().await;
            self.sockets.clear();
            self.port = None;
        }
    }
}

async fn accept(mut listener: impl SocketListener<Accepted = Box<dyn Tunnel>>, routes: Routes) {
    let mut pending = JoinSet::new();
    loop {
        while pending.try_join_next().is_some() {}
        if pending.len() >= 128 {
            pending.join_next().await;
        }
        match listener.accept().await {
            Ok(tunnel) => {
                let table = routes.clone();
                pending.spawn(async move {
                    let _ = timeout(Duration::from_secs(6), dispatch(tunnel, table)).await;
                });
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    }
}

async fn dispatch(tunnel: Box<dyn Tunnel>, routes: Routes) -> Result<()> {
    let (mut reader, writer) = tunnel.split();
    let packet = reader
        .next()
        .await
        .ok_or_else(|| anyhow::anyhow!("closed"))??;
    ensure!(
        packet
            .peer_manager_header()
            .is_some_and(|header| header.packet_type == PacketType::HandShake as u8),
        "expected handshake"
    );
    let hello = HandshakeRequest::decode(packet.payload())?;
    let instance = routes
        .read()
        .await
        .get(&hello.network_name)
        .filter(|route| bool::from(route.digest.ct_eq(&hello.network_secret_digest)))
        .and_then(|route| route.instance.upgrade())
        .ok_or_else(|| anyhow::anyhow!("unknown identity"))?;
    let replay = stream::iter([Ok(packet)]).chain(reader);
    let wrapped = TunnelWrapper::new(replay, writer, tunnel.info());
    instance
        .peer_manager()
        .add_tunnel_as_server(Box::new(wrapped))
        .await?;
    Ok(())
}

pub fn fake_tcp_available() -> bool {
    cfg!(target_os = "linux")
        && std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find_map(|l| l.strip_prefix("CapEff:"))
                    .and_then(|v| u64::from_str_radix(v.trim(), 16).ok())
            })
            .is_some_and(|v| v & (1 << 13) != 0)
}

pub(crate) fn address_family(
    tunnel: &easytier_proto::proto::common::TunnelInfo,
) -> Option<&'static str> {
    [&tunnel.resolved_remote_addr, &tunnel.remote_addr]
        .into_iter()
        .flatten()
        .find_map(|address| {
            let url = url::Url::parse(&address.url).ok()?;
            let ip = url
                .host_str()?
                .trim_matches(['[', ']'])
                .parse::<std::net::IpAddr>()
                .ok()?;
            Some(if ip.to_canonical().is_ipv4() {
                "IPv4"
            } else {
                "IPv6"
            })
        })
}

pub async fn start(network: &network::Model, port: u16) -> Result<Arc<NativeCoreInstance>> {
    let config = TomlConfigLoader::default();
    config.set_inst_name(network.mesh.clone());
    config.set_hostname(Some(format!("minghub-relay-{}", network.id)));
    config.set_network_identity(NetworkIdentity::new(
        network.mesh.clone(),
        network.secret.clone(),
    ));
    config.set_dhcp(false);
    config.set_ipv4(Some(format!("{}.1/24", network.subnet).parse()?));
    let mut requested = if network.shared == Some(true) {
        vec![]
    } else {
        vec![
            format!("tcp://0.0.0.0:{port}").parse()?,
            format!("udp://0.0.0.0:{port}").parse()?,
        ]
    };
    for ep in network.extra()?.into_iter().filter(|e| e.enabled) {
        ensure!(
            ep.protocol != "faketcp" || fake_tcp_available(),
            "FakeTCP requires Linux CAP_NET_RAW"
        );
        requested.push(ep.listen.parse::<url::Url>()?);
    }
    config.set_listeners(requested.clone());
    let mut flags = config.get_flags();
    flags.no_tun = true;
    flags.private_mode = true;
    flags.relay_network_whitelist.clear();
    flags.bind_device = false;
    // Bind only configured addresses. EasyTier's IPv6 flag also opens shadow listeners.
    flags.enable_ipv6 = false;
    config.set_flags(flags);
    let instance = create_native_instance(config)?;
    instance.start().await?;
    let listeners = instance.running_listeners();
    if !requested.iter().all(|endpoint| {
        listeners.iter().any(|url| {
            url.scheme() == endpoint.scheme()
                && url.port_or_known_default() == endpoint.port_or_known_default()
                && url.host_str() == endpoint.host_str()
        })
    }) {
        instance.stop().await;
        anyhow::bail!("relay failed to bind requested listeners");
    }
    Ok(instance)
}

/// Use a short-lived client without TUN, routes, listeners or peer discovery.
pub async fn check_peer(net: &network::Model, target: url::Url) -> Result<&'static str> {
    use easytier::proto::rpc::standalone::{runtime_rpc_dialer, runtime_udp_tunnel_dialer};
    use easytier_core::connectivity::protocol::raw::TunnelDialer;

    let config = TomlConfigLoader::default();
    config.set_hostname(Some("minghub-check".into()));
    config.set_network_identity(NetworkIdentity::new(net.mesh.clone(), net.secret.clone()));
    config.set_dhcp(false);
    config.set_listeners(vec![]);
    let mut flags = config.get_flags();
    flags.no_tun = true;
    flags.disable_p2p = true;
    flags.bind_device = false;
    flags.private_mode = true;
    flags.relay_network_whitelist.clear();
    config.set_flags(flags);
    if !matches!(target.scheme(), "tcp" | "udp") {
        use easytier_core::connectivity::manual::ManualConnectorStatus;
        if !matches!(target.scheme(), "wg" | "ws" | "wss" | "quic")
            && !(target.scheme() == "faketcp" && fake_tcp_available())
        {
            return Ok("unsupported");
        }
        let client = create_native_instance(config)?;
        client.start().await?;
        let status = if client.add_connector(target.clone()).is_err() {
            "unsupported"
        } else {
            let connected = || {
                client
                    .list_connectors()
                    .iter()
                    .any(|c| c.url == target && c.status == ManualConnectorStatus::Connected)
            };
            let probe = async {
                while !connected() {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
                connected()
            };
            match timeout(Duration::from_secs(8), probe).await {
                Ok(true) => "ok",
                Ok(false) => "handshake",
                Err(_) => "timeout",
            }
        };
        client.stop().await;
        return Ok(status);
    }
    let connect = async {
        if target.scheme() == "tcp" {
            runtime_rpc_dialer(target).connect().await
        } else {
            runtime_udp_tunnel_dialer(target).connect().await
        }
    };
    let tunnel = match timeout(Duration::from_secs(4), connect).await {
        Ok(Ok(tunnel)) => tunnel,
        Ok(Err(error)) => {
            return Ok(
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::ConnectionRefused)
                {
                    "refused"
                } else {
                    "unreachable"
                },
            );
        }
        Err(_) => return Ok("timeout"),
    };
    let client = create_native_instance(config)?;
    client.start().await?;
    let result = timeout(
        Duration::from_secs(5),
        client.peer_manager().add_client_tunnel(tunnel),
    )
    .await;
    // A private relay can send its hello before rejecting the client's secret.
    let connected = if let Ok(Ok((peer, _))) = result {
        tokio::time::sleep(Duration::from_secs(1)).await;
        client.peer_manager().has_directly_connected_conn(peer)
    } else {
        false
    };
    client.stop().await;
    Ok(if connected { "ok" } else { "handshake" })
}

#[cfg(test)]
fn relay_fixture() -> network::Model {
    network::Model {
        id: 1,
        workspace: "test".into(),
        name: "relay".into(),
        mesh: uuid::Uuid::new_v4().to_string(),
        secret: uuid::Uuid::new_v4().to_string(),
        token: String::new(),
        subnet: "10.0.0".into(),
        peer: String::new(),
        embedded: false,
        transports: None,
        shared: None,
        no_tun: true,
        disable_p2p: true,
        revision: 1,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn optional_relay_transports() -> Result<()> {
    let net = relay_fixture();
    let config = TomlConfigLoader::default();
    config.set_network_identity(NetworkIdentity::new(net.mesh.clone(), net.secret.clone()));
    config.set_dhcp(false);
    let mut flags = config.get_flags();
    flags.no_tun = true;
    flags.bind_device = false;
    flags.private_mode = true;
    flags.disable_p2p = true;
    config.set_flags(flags);
    let protocols = ["wg", "ws", "wss", "quic"];
    config.set_listeners(
        protocols
            .iter()
            .map(|p| format!("{p}://127.0.0.1:0").parse().unwrap())
            .collect(),
    );
    let server = create_native_instance(config)?;
    server.start().await?;
    let listeners = server.running_listeners();
    let results = futures_util::future::join_all(
        listeners
            .iter()
            .filter(|u| protocols.contains(&u.scheme()))
            .map(|u| check_peer(&net, u.clone())),
    )
    .await;
    server.stop().await;
    assert_eq!(results.len(), protocols.len(), "{listeners:?}");
    assert!(
        results.iter().all(|r| matches!(r, Ok("ok"))),
        "{listeners:?} {results:?}"
    );
    Ok(())
}

#[tokio::test]
async fn ipv6_listener_can_be_checked_without_an_ipv4_shadow() -> Result<()> {
    let port = std::net::TcpListener::bind("[::1]:0")?.local_addr()?.port();
    let endpoint = format!("tcp://[::1]:{port}");
    let config = TomlConfigLoader::default();
    let net = relay_fixture();
    config.set_network_identity(NetworkIdentity::new(net.mesh.clone(), net.secret.clone()));
    let mut flags = config.get_flags();
    flags.no_tun = true;
    flags.enable_ipv6 = false;
    flags.private_mode = true;
    config.set_flags(flags);
    config.set_listeners(vec![endpoint.parse()?]);
    let relay = create_native_instance(config)?;
    relay.start().await?;
    let result = check_peer(&net, endpoint.parse()?).await;
    relay.stop().await;
    assert_eq!(result?, "ok");
    Ok(())
}
