use crate::{
    store::{device, network},
    wire,
};
use anyhow::{Result, ensure};
use easytier_core::config::api_input::NetworkConfigExt;
use easytier_proto::api::manage::NetworkConfig;
use prost::Message;
use serde_json::{Map, Value};

const ALLOWED: &[&str] = &[
    "hostname",
    "listener_urls",
    "mapped_listeners",
    "latency_first",
    "disable_udp_hole_punching",
    "disable_tcp_hole_punching",
    "disable_sym_hole_punching",
    "disable_relay_data",
    "lazy_p2p",
    "need_p2p",
    "enable_magic_dns",
    "use_smoltcp",
    "enable_kcp_proxy",
    "enable_quic_proxy",
    "disable_kcp_input",
    "disable_quic_input",
    "proxy_forward_by_system",
    "proxy_cidrs",
    "acl",
    "port_forwards",
    "enable_manual_routes",
    "routes",
    "exit_nodes",
    "mtu",
    "disable_ipv6",
    "enable_socks5",
    "socks5_port",
    "instance_recv_bps_limit",
    "disable_upnp",
    "dns",
];

pub fn validate(fields: &Map<String, Value>) -> Result<()> {
    ensure!(
        fields
            .iter()
            .all(|(key, value)| ALLOWED.contains(&key.as_str()) && !value.is_null()),
        "unsupported network field"
    );
    let mut config: NetworkConfig = serde_json::from_value(Value::Object(fields.clone()))?;
    config.advanced_settings = Some(true);
    config.networking_method = Some(wire::NetworkingMethod::Manual as i32);
    for rule in &config.port_forwards {
        ensure!(
            matches!(rule.proto.as_str(), "tcp" | "udp")
                && rule.socket_addrs().is_some()
                && (1..=65535).contains(&rule.bind_port)
                && (1..=65535).contains(&rule.dst_port),
            "invalid port forward"
        );
    }
    config.gen_config()?;
    Ok(())
}

pub fn compose(
    net: &network::Model,
    node: &device::Model,
    base: &str,
    overrides: &str,
) -> Result<NetworkConfig> {
    let mut fields: Map<String, Value> = serde_json::from_str(base)?;
    fields.extend(serde_json::from_str::<Map<String, Value>>(overrides)?);
    let extra: NetworkConfig = serde_json::from_value(Value::Object(fields))?;
    let config = wire::NetworkConfig {
        instance_id: Some(node.id.clone()),
        network_name: Some(net.mesh.clone()),
        network_secret: Some(net.secret.clone()),
        virtual_ipv4: Some(node.ip.clone()),
        dhcp: Some(false),
        network_length: Some(24),
        networking_method: Some(wire::NetworkingMethod::Manual as i32),
        peer_urls: vec![net.peer.clone()],
        advanced_settings: Some(true),
        no_tun: Some(net.no_tun),
        disable_p2p: Some(net.disable_p2p),
        bind_device: Some(false),
        ..wire::NetworkConfig::decode(extra.encode_to_vec().as_slice())?
    };
    Ok(NetworkConfig::decode(config.encode_to_vec().as_slice())?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn managed_fields_cannot_be_overridden() {
        for key in [
            "network_secret",
            "instance_id",
            "network_name",
            "virtual_ipv4",
            "peer_urls",
        ] {
            assert!(validate(&Map::from_iter([(key.to_owned(), json!("untrusted"))])).is_err());
        }
    }

    #[test]
    fn forwards_validate_before_publishing() {
        let mut policy = json!({"port_forwards":[{"bind_ip":"127.0.0.1","bind_port":8081,"dst_ip":"10.77.1.2","dst_port":80,"proto":"tcp"}]});
        validate(policy.as_object().unwrap()).unwrap();
        policy["port_forwards"][0]["dst_port"] = json!(70000);
        assert!(validate(policy.as_object().unwrap()).is_err());
    }
}
