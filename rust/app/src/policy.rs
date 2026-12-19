use std::{net::Ipv4Addr, ops::RangeInclusive};

use crate::{
    store::{device, network},
    wire,
};
use anyhow::{Result, ensure};
use easytier_core::config::api_input::NetworkConfigExt;
use easytier_proto::api::manage::NetworkConfig;
use prost::Message;
use serde_json::{Map, Value};

/// EasyTier compression enum values (`None = 1`, `Zstd = 2`, `Lzo = 3`).
const COMPRESSION_ALGORITHMS: RangeInclusive<i32> = 1..=3;
/// Lowest TUN MTU accepted by EasyTier, above the IPv4 minimum reassembly size.
const MIN_MTU: i32 = 576;
/// EasyTier stores MTU as a `u16`.
const MAX_MTU: i32 = 65535;
/// Streaming transport port bounds.
const PORT_RANGE: RangeInclusive<u32> = 1..=65535;
/// Canonical and legacy aliases accepted by EasyTier for data-plane encryption.
const ENCRYPTION_ALGORITHMS: &[&str] = &[
    "xor",
    "aes-gcm",
    "aes-256-gcm",
    "chacha20",
    "chacha20-poly1305",
    "openssl-aes-gcm",
    "openssl-aes-256-gcm",
    "openssl-chacha20",
];

const ALLOWED: &[&str] = &[
    "hostname",
    "listener_urls",
    "mapped_listeners",
    "latency_first",
    "prefer_peer_relay",
    "enable_udp_fec",
    "enable_udp_fec_kcp",
    "enable_udp_fec_quic",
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
    "enable_exit_node",
    "mtu",
    "disable_ipv6",
    "enable_socks5",
    "socks5_port",
    "instance_recv_bps_limit",
    "disable_upnp",
    "dns",
    "dev_name",
    "relay_all_peer_rpc",
    "multi_thread",
    "enable_relay_network_whitelist",
    "relay_network_whitelist",
    "disable_encryption",
    "enable_private_mode",
    "p2p_only",
    "data_compress_algo",
    "encryption_algorithm",
    "ipv6_public_addr_provider",
    "ipv6_public_addr_auto",
    "ipv6_public_addr_prefix",
    "enable_udp_broadcast_relay",
    "socket_mark",
    "dhcpv6",
    "dhcp_ipv6_cidr",
];

pub fn apply_dns_tier(config: &mut NetworkConfig, tier: u8) {
    if tier < 3 {
        config.dns = None;
    }
    if tier < 2 {
        config.enable_magic_dns = Some(false);
    }
}

pub fn visible_policy(body: &str, tier: u8) -> Result<String> {
    let mut fields: Map<String, Value> = serde_json::from_str(body)?;
    if tier < 3 {
        fields.remove("dns");
    }
    if tier < 2 {
        fields.remove("enable_magic_dns");
    }
    Ok(serde_json::to_string(&fields)?)
}

pub fn validate(fields: &Map<String, Value>) -> Result<NetworkConfig> {
    ensure!(
        fields
            .iter()
            .all(|(key, value)| ALLOWED.contains(&key.as_str())
                && (!value.is_null() || key == "instance_recv_bps_limit")),
        "unsupported network field"
    );
    let mut config: NetworkConfig = serde_json::from_value(Value::Object(fields.clone()))?;
    config.advanced_settings = Some(true);
    config.networking_method = Some(wire::NetworkingMethod::Manual as i32);
    validate_port_forwards(&config)?;
    validate_options(&config)?;
    config.gen_config()?;
    Ok(config)
}

fn validate_port_forwards(config: &NetworkConfig) -> Result<()> {
    for rule in &config.port_forwards {
        ensure!(
            matches!(rule.proto.as_str(), "tcp" | "udp")
                && rule.socket_addrs().is_some()
                && PORT_RANGE.contains(&rule.bind_port)
                && PORT_RANGE.contains(&rule.dst_port),
            "invalid port forward"
        );
    }
    Ok(())
}

fn validate_options(config: &NetworkConfig) -> Result<()> {
    if let Some(mtu) = config.mtu {
        ensure!((MIN_MTU..=MAX_MTU).contains(&mtu), "invalid mtu");
    }
    if let Some(port) = config.socks5_port {
        ensure!(
            port > 0 && u32::try_from(port).is_ok_and(|port| PORT_RANGE.contains(&port)),
            "invalid socks5 port"
        );
    }
    if let Some(algorithm) = config.data_compress_algo {
        ensure!(
            COMPRESSION_ALGORITHMS.contains(&algorithm),
            "invalid compression algorithm"
        );
    }
    if let Some(algorithm) = config.encryption_algorithm.as_deref() {
        ensure!(
            ENCRYPTION_ALGORITHMS.contains(&algorithm),
            "invalid encryption algorithm"
        );
    }
    for entry in &config.relay_network_whitelist {
        ensure!(
            !entry.is_empty() && !entry.chars().any(|c| c.is_whitespace() || c == ','),
            "invalid relay whitelist entry"
        );
    }
    validate_cross_field(config)
}

/// Constraints that must still hold after network policy and device overrides merge.
fn validate_cross_field(config: &NetworkConfig) -> Result<()> {
    if config.enable_socks5.unwrap_or_default() {
        ensure!(config.socks5_port.is_some(), "socks5 port required");
    }
    ensure!(
        !(config.dhcpv6 == Some(false) && config.dhcp_ipv6_cidr.is_some()),
        "dhcpv6 disabled with cidr"
    );
    ensure!(
        config.relay_network_whitelist.is_empty()
            || config.enable_relay_network_whitelist == Some(true),
        "enable relay whitelist"
    );
    Ok(())
}

fn canonical_encryption_algorithm(algorithm: &str) -> &str {
    match algorithm {
        "openssl-aes-gcm" => "aes-gcm",
        "openssl-aes-256-gcm" => "aes-256-gcm",
        "chacha20-poly1305" | "openssl-chacha20" => "chacha20",
        other => other,
    }
}

/// Rewrites enum and alias fields to their single canonical JSON representation.
pub fn normalize(mut fields: Map<String, Value>, config: &NetworkConfig) -> Map<String, Value> {
    if let Some(algorithm) = config.data_compress_algo {
        fields.insert("data_compress_algo".into(), Value::from(algorithm));
    }
    if let Some(algorithm) = config.encryption_algorithm.as_deref() {
        fields.insert(
            "encryption_algorithm".into(),
            Value::String(canonical_encryption_algorithm(algorithm).into()),
        );
    }
    fields
}

/// Rejects `p2p_only` on networks whose relay-only flag disables direct links.
pub fn validate_relay_only(config: &NetworkConfig) -> Result<()> {
    ensure!(
        config.p2p_only != Some(true),
        "p2p only conflicts with relay-only network"
    );
    Ok(())
}

fn validate_proxy_cidr(cidr: &str, mesh: u32) -> Result<()> {
    let (address, prefix) = cidr
        .split_once('/')
        .ok_or_else(|| anyhow::anyhow!("missing prefix"))?;
    let start = address.parse::<Ipv4Addr>()?;
    let prefix = prefix.parse::<u32>()?;
    ensure!((1..=32).contains(&prefix), "invalid prefix");
    let mask = u32::MAX << (32 - prefix);
    let end = u32::from(start) | !mask;
    ensure!(
        start.is_private()
            && Ipv4Addr::from(end).is_private()
            && u32::from(start) & mask == u32::from(start)
            && (end < mesh || u32::from(start) > mesh + 255),
        "invalid LAN subnet"
    );
    Ok(())
}

pub fn validate_gateway(config: &NetworkConfig, subnet: &str, device: bool) -> Result<()> {
    let provides = config.enable_exit_node.unwrap_or_default();
    ensure!(
        device || (!provides && config.exit_nodes.is_empty() && config.proxy_cidrs.is_empty()),
        "gateway policy is per-device"
    );
    ensure!(
        !provides || config.exit_nodes.is_empty(),
        "exit chain not allowed"
    );
    let mesh = u32::from(format!("{subnet}.0").parse::<Ipv4Addr>()?);
    for cidr in &config.proxy_cidrs {
        let (real, mapped) = match cidr.split_once("->") {
            Some((real, mapped)) => {
                ensure!(!mapped.contains("->"), "invalid proxy mapping");
                (real, Some(mapped))
            }
            None => (cidr.as_str(), None),
        };
        validate_proxy_cidr(real, mesh)?;
        if let Some(mapped) = mapped {
            validate_proxy_cidr(mapped, mesh)?;
        }
    }
    Ok(())
}

fn merge_fields(base: &str, overrides: &str, relay_only: bool) -> Result<Map<String, Value>> {
    let mut fields: Map<String, Value> = serde_json::from_str(base)?;
    let overrides: Map<String, Value> = serde_json::from_str(overrides)?;
    let disable_dhcpv6 = overrides.get("dhcpv6") == Some(&Value::Bool(false));
    let disable_whitelist =
        overrides.get("enable_relay_network_whitelist") == Some(&Value::Bool(false));
    fields.extend(overrides);
    // Older policies enabled SOCKS5 without a usable port. New writes pass validate() first.
    normalize_legacy_socks5(&mut fields);
    if disable_dhcpv6 {
        fields.remove("dhcp_ipv6_cidr");
    }
    if disable_whitelist {
        fields.remove("relay_network_whitelist");
    }
    // Stored JSON may come from a newer release; ignore keys this build does not
    // know instead of failing heartbeat delivery for the whole device.
    fields.retain(|key, _| ALLOWED.contains(&key.as_str()));
    if relay_only {
        for option in ["lazy_p2p", "need_p2p", "p2p_only"] {
            fields.insert(option.into(), Value::Bool(false));
        }
    }
    fields
        .entry("enable_private_mode".to_owned())
        .or_insert(Value::Bool(true));
    Ok(fields)
}

fn decode_effective(fields: Map<String, Value>) -> Result<NetworkConfig> {
    let mut config: NetworkConfig = serde_json::from_value(Value::Object(fields))?;
    config.advanced_settings = Some(true);
    config.networking_method = Some(wire::NetworkingMethod::Manual as i32);
    validate_cross_field(&config)?;
    Ok(config)
}

/// Validates the merged network policy and device override before persisting.
pub fn validate_effective(base: &str, overrides: &str, relay_only: bool) -> Result<NetworkConfig> {
    let fields = merge_fields(base, overrides, relay_only)?;
    let config = decode_effective(fields)?;
    if relay_only {
        validate_relay_only(&config)?;
    }
    Ok(config)
}

fn normalize_legacy_socks5(fields: &mut Map<String, Value>) {
    if fields.get("enable_socks5") == Some(&Value::Bool(true))
        && !fields
            .get("socks5_port")
            .is_some_and(|value| !value.is_null())
    {
        fields.remove("enable_socks5");
    }
}

pub fn compose(
    net: &network::Model,
    node: &device::Model,
    base: &str,
    overrides: &str,
) -> Result<NetworkConfig> {
    let fields = merge_fields(base, overrides, net.disable_p2p)?;
    let extra = decode_effective(fields)?;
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
    let config = NetworkConfig::decode(config.encode_to_vec().as_slice())?;
    validate_cross_field(&config)?;
    if net.disable_p2p {
        validate_relay_only(&config)?;
    }
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dns_entitlements_apply_to_history_and_delivery() -> Result<()> {
        let body = json!({"enable_magic_dns":true,"dns":{"domain":"home.arpa"},
            "enable_udp_fec":true,"prefer_peer_relay":true});
        for tier in 1..=3 {
            let mut config = validate(body.as_object().unwrap())?;
            apply_dns_tier(&mut config, tier);
            assert_eq!(config.enable_magic_dns, Some(tier >= 2));
            assert_eq!(config.dns.is_some(), tier == 3);
            let visible: Value = serde_json::from_str(&visible_policy(&body.to_string(), tier)?)?;
            assert_eq!(visible.get("enable_magic_dns").is_some(), tier >= 2);
            assert_eq!(visible.get("dns").is_some(), tier == 3);
            assert_eq!(visible["enable_udp_fec"], true);
        }
        Ok(())
    }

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
    fn gateway_routes_are_device_scoped_and_separate_from_mesh() {
        for (cidr, valid) in [
            ("192.168.1.0/24", true),
            ("192.168.1.0/24->10.0.0.0/24", true),
            ("192.168.1.0/24->10.77.1.0/24", false),
            ("192.168.1.0/24->0.0.0.0/0", false),
            ("10.77.1.0/24", false),
            ("10.0.0.0/8", false),
            ("0.0.0.0/0", false),
            ("192.168.1.2/24", false),
        ] {
            let config = NetworkConfig {
                proxy_cidrs: vec![cidr.into()],
                ..Default::default()
            };
            assert_eq!(validate_gateway(&config, "10.77.1", true).is_ok(), valid);
            assert!(validate_gateway(&config, "10.77.1", false).is_err());
        }
    }

    #[test]
    fn all_deliverable_options_validate() -> Result<()> {
        let policy = json!({
            "dev_name": "tun0",
            "relay_all_peer_rpc": true,
            "multi_thread": false,
            "enable_relay_network_whitelist": true,
            "relay_network_whitelist": ["home", "office-*"],
            "disable_encryption": false,
            "enable_private_mode": true,
            "p2p_only": true,
            "data_compress_algo": 2,
            "encryption_algorithm": "chacha20",
            "ipv6_public_addr_provider": true,
            "ipv6_public_addr_auto": true,
            "ipv6_public_addr_prefix": "2001:db8::/64",
            "enable_udp_broadcast_relay": true,
            "socket_mark": 42,
            "listener_urls": ["tcp://0.0.0.0:11010"],
            "mapped_listeners": ["tcp://203.0.113.1:11010"],
            "use_smoltcp": true,
            "disable_ipv6": false,
            "enable_kcp_proxy": true,
            "disable_kcp_input": true,
            "enable_quic_proxy": true,
            "disable_quic_input": true,
            "proxy_forward_by_system": true,
            "enable_socks5": true,
            "socks5_port": 1080,
            "mtu": 1400,
            "instance_recv_bps_limit": 1000000_u64,
            "disable_upnp": true,
            "disable_sym_hole_punching": true,
            "disable_relay_data": true,
            "dhcpv6": true,
            "dhcp_ipv6_cidr": "fd00:1234::/64"
        });
        let config = validate(policy.as_object().unwrap())?;
        assert_eq!(config.dev_name.as_deref(), Some("tun0"));
        assert_eq!(config.data_compress_algo, Some(2));
        assert_eq!(config.encryption_algorithm.as_deref(), Some("chacha20"));
        assert_eq!(config.socket_mark, Some(42));
        assert_eq!(config.mtu, Some(1400));
        assert_eq!(config.dhcpv6, Some(true));
        assert!(validate_relay_only(&config).is_err());
        let relay = NetworkConfig {
            p2p_only: Some(false),
            ..Default::default()
        };
        assert!(validate_relay_only(&relay).is_ok());

        for invalid in [
            json!({"encryption_algorithm": "rot13"}),
            json!({"data_compress_algo": 0}),
            json!({"data_compress_algo": 4}),
            json!({"relay_network_whitelist": ["home"]}),
            json!({"enable_relay_network_whitelist": true, "relay_network_whitelist": ["bad name"]}),
            json!({"mtu": 100}),
            json!({"enable_socks5": true}),
            json!({"socks5_port": 70000}),
            json!({"listener_urls": ["not a url"]}),
            json!({"ipv6_public_addr_prefix": "not-a-prefix"}),
            json!({"dhcpv6": true, "dhcp_ipv6_cidr": "not-a-cidr"}),
            json!({"dhcpv6": false, "dhcp_ipv6_cidr": "fd00::/64"}),
        ] {
            assert!(
                validate(invalid.as_object().unwrap()).is_err(),
                "accepted {invalid}"
            );
        }
        Ok(())
    }

    #[test]
    fn enum_aliases_normalize_to_one_representation() -> Result<()> {
        let string_form =
            json!({"data_compress_algo":"Zstd","encryption_algorithm":"chacha20-poly1305"});
        let config = validate(string_form.as_object().unwrap())?;
        let normalized = normalize(string_form.as_object().unwrap().clone(), &config);
        assert_eq!(normalized["data_compress_algo"], json!(2));
        assert_eq!(normalized["encryption_algorithm"], json!("chacha20"));
        let numeric_form = json!({"data_compress_algo":2,"encryption_algorithm":"chacha20"});
        let numeric_config = validate(numeric_form.as_object().unwrap())?;
        assert_eq!(
            normalize(numeric_form.as_object().unwrap().clone(), &numeric_config),
            normalized
        );
        Ok(())
    }

    #[test]
    fn null_limit_clears_inheritance() -> Result<()> {
        let base = r#"{"instance_recv_bps_limit":1024}"#;
        assert_eq!(
            validate_effective(base, "{}", false)?.instance_recv_bps_limit,
            Some(1024)
        );
        let fields = serde_json::from_str(r#"{"instance_recv_bps_limit":null}"#)?;
        let config = validate(&fields)?;
        let normalized = normalize(fields, &config);
        assert_eq!(
            normalized.get("instance_recv_bps_limit"),
            Some(&Value::Null)
        );
        assert_eq!(
            validate_effective(base, &serde_json::to_string(&normalized)?, false)?
                .instance_recv_bps_limit,
            None
        );
        assert!(validate(json!({"socks5_port":null}).as_object().unwrap()).is_err());
        Ok(())
    }

    #[test]
    fn effective_policy_checks_merged_fields_and_ignores_future_keys() -> Result<()> {
        let base =
            json!({"enable_relay_network_whitelist":true,"relay_network_whitelist":["home"]});
        assert!(validate_effective(&base.to_string(), "{}", false).is_ok());
        let disabled = validate_effective(
            &base.to_string(),
            r#"{"enable_relay_network_whitelist":false}"#,
            false,
        )?;
        assert_eq!(disabled.enable_relay_network_whitelist, Some(false));
        assert!(disabled.relay_network_whitelist.is_empty());
        let dhcp = json!({"dhcpv6":true,"dhcp_ipv6_cidr":"fd00::/64"}).to_string();
        let cleared = validate_effective(&dhcp, r#"{"dhcpv6":false}"#, false)?;
        assert_eq!(cleared.dhcpv6, Some(false));
        assert_eq!(cleared.dhcp_ipv6_cidr, None);
        assert!(
            validate_effective(
                &json!({"dhcpv6":false}).to_string(),
                r#"{"dhcp_ipv6_cidr":"fd00::/64"}"#,
                false
            )
            .is_err()
        );
        let socks = json!({"enable_socks5":true,"socks5_port":1080}).to_string();
        assert_eq!(
            validate_effective(&socks, r#"{"socks5_port":null}"#, false)?.enable_socks5,
            None
        );
        let legacy_socks = json!({"enable_socks5":true}).to_string();
        assert_eq!(
            validate_effective(&legacy_socks, "{}", false)?.enable_socks5,
            None
        );
        assert_eq!(
            validate_effective("{}", &legacy_socks, false)?.enable_socks5,
            None
        );
        let legacy = json!({"enable_socks5":true,"socks5_port":null});
        assert!(validate(legacy.as_object().unwrap()).is_err());
        assert_eq!(
            validate_effective("{}", &legacy.to_string(), false)?.enable_socks5,
            None
        );
        let effective = validate_effective(&base.to_string(), r#"{"future_option":true}"#, false)?;
        assert_eq!(effective.enable_relay_network_whitelist, Some(true));
        assert_eq!(effective.relay_network_whitelist, vec!["home".to_owned()]);
        Ok(())
    }

    #[test]
    fn private_mode_defaults_on_unless_explicitly_disabled() -> Result<()> {
        assert_eq!(
            validate_effective("{}", "{}", false)?.enable_private_mode,
            Some(true)
        );
        let base = json!({"enable_private_mode": false}).to_string();
        assert_eq!(
            validate_effective(&base, "{}", false)?.enable_private_mode,
            Some(false)
        );
        assert_eq!(
            validate_effective("{}", r#"{"enable_private_mode":false}"#, false)?
                .enable_private_mode,
            Some(false)
        );
        Ok(())
    }

    #[test]
    fn forwards_validate_before_publishing() {
        let mut policy = json!({"port_forwards":[{"bind_ip":"127.0.0.1","bind_port":8081,"dst_ip":"10.77.1.2","dst_port":80,"proto":"tcp"}]});
        validate(policy.as_object().unwrap()).unwrap();
        policy["port_forwards"][0]["dst_port"] = json!(70000);
        assert!(validate(policy.as_object().unwrap()).is_err());
    }
}
