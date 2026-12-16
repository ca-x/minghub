use std::{collections::HashMap, net::Ipv4Addr};

use anyhow::{Context, Result, ensure};
use easytier::proto::api::manage::{NetworkConfig, NetworkingMethod};
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::store::{cross_network_rule as rules, device, network, site};

#[derive(Deserialize, Serialize)]
pub(crate) struct Side {
    pub(crate) network: i32,
    pub(crate) devices: Option<Vec<String>>,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    Relay,
    Direct,
    PreferDirect,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Settings {
    pub(crate) left: Side,
    pub(crate) right: Side,
    pub(crate) mode: Mode,
}

#[derive(Deserialize)]
pub(crate) struct Draft {
    #[serde(flatten)]
    pub(crate) settings: Settings,
    pub(crate) relay: String,
    pub(crate) port: u16,
    pub(crate) enabled: bool,
}

pub(crate) fn supported(node: &device::Model) -> bool {
    node.version
        .split_once(" ming/")
        .is_some_and(|(_, version)| {
            version.split_once('+').is_some_and(|(_, features)| {
                features
                    .split(',')
                    .any(|feature| feature == "cross-network")
            })
        })
}

pub(crate) async fn members(db: &impl ConnectionTrait, side: &Side) -> Result<Vec<device::Model>> {
    let mut query = device::Entity::find()
        .filter(device::Column::Network.eq(side.network))
        .filter(device::Column::Status.eq("approved"));
    if let Some(ids) = &side.devices {
        query = query.filter(device::Column::Id.is_in(ids));
    }
    Ok(query.all(db).await?.into_iter().filter(supported).collect())
}

pub(crate) async fn relay_address(
    db: &impl ConnectionTrait,
    workspace: &str,
    id: &str,
    port: u16,
) -> Result<Option<String>> {
    let Some(relay) = site::Entity::find_by_id(id)
        .filter(site::Column::Enabled.eq(true))
        .one(db)
        .await?
    else {
        return Ok(None);
    };
    let Some(node) = device::Entity::find_by_id(id)
        .filter(device::Column::Status.eq("approved"))
        .one(db)
        .await?
        .filter(supported)
    else {
        return Ok(None);
    };
    if network::Entity::find_by_id(node.network)
        .filter(network::Column::Workspace.eq(workspace))
        .one(db)
        .await?
        .is_none()
    {
        return Ok(None);
    }
    let endpoints = relay.endpoints()?;
    let tcp = endpoints
        .iter()
        .find(|ep| ep.enabled && ep.protocol == "tcp");
    let Some(endpoint) = tcp else { return Ok(None) };
    // The rule owns a separate socket on the same relay host.
    for existing in endpoints.iter().filter(|ep| ep.enabled) {
        if let Ok(listener) = url::Url::parse(&existing.listen)
            && listener.port() == Some(port)
            && matches!(existing.protocol.as_str(), "tcp" | "ws" | "wss" | "faketcp")
        {
            return Ok(None);
        }
    }
    let url = url::Url::parse(&endpoint.public)?;
    Ok(url.host_str().map(|host| format!("tcp://{host}:{port}")))
}

pub(crate) fn instance_id(rule: &rules::Model, node: &device::Model) -> Uuid {
    let versioned = Sha256::new()
        .chain_update(rule.id.as_bytes())
        .chain_update(node.id.as_bytes())
        .finalize();
    let mut bytes = [0; 16];
    bytes[..4].copy_from_slice(b"mhcx");
    bytes[4..].copy_from_slice(&versioned[..12]);
    uuid::Builder::from_custom_bytes(bytes).into_uuid()
}

pub(crate) fn managed_instance(id: Uuid) -> bool {
    id.get_version() == Some(uuid::Version::Custom) && id.as_bytes().starts_with(b"mhcx")
}

fn make_config(
    rule: &rules::Model,
    mode: Mode,
    node: &device::Model,
    address: &str,
    member: bool,
) -> Result<NetworkConfig> {
    let id = instance_id(rule, node);
    let is_relay = rule.relay == node.id;
    let prefix = rule
        .slot
        .checked_mul(2)
        .and_then(|v| u8::try_from(v).ok())
        .context("invalid rule subnet")?;
    let (virtual_ipv4, proxy_cidrs) = if member {
        let home: Ipv4Addr = node.ip.parse()?;
        let offset = u8::from(node.network == rule.right_network);
        (
            Ipv4Addr::new(198, 19, prefix + offset, home.octets()[3]),
            vec![format!("{home}/32")],
        )
    } else {
        (Ipv4Addr::new(198, 19, prefix, 1), vec![])
    };
    Ok(NetworkConfig {
        instance_id: Some(id.to_string()),
        network_name: Some(format!("mh_cross_{}_{}", rule.id, rule.revision)),
        network_secret: Some(rule.secret.clone()),
        virtual_ipv4: Some(virtual_ipv4.to_string()),
        hostname: Some(node.hostname.clone()),
        network_length: Some(23),
        dhcp: Some(false),
        networking_method: Some(NetworkingMethod::Manual as i32),
        no_tun: Some(!member),
        advanced_settings: Some(true),
        bind_device: Some(false),
        enable_private_mode: Some(true),
        disable_ipv6: Some(true),
        disable_upnp: Some(true),
        disable_p2p: Some((is_relay && !member) || mode == Mode::Relay),
        p2p_only: Some(member && mode == Mode::Direct),
        disable_relay_data: Some(!is_relay || mode == Mode::Direct),
        peer_urls: if is_relay {
            vec![]
        } else {
            vec![address.to_owned()]
        },
        listener_urls: if is_relay {
            vec![format!("tcp://0.0.0.0:{}", rule.port)]
        } else if mode != Mode::Relay {
            vec!["tcp://0.0.0.0:0".into(), "udp://0.0.0.0:0".into()]
        } else {
            vec![]
        },
        proxy_cidrs,
        ..Default::default()
    })
}

pub(crate) async fn desired(
    db: &impl ConnectionTrait,
    network: &network::Model,
    node: &device::Model,
) -> Result<HashMap<Uuid, NetworkConfig>> {
    if node.status != "approved" || !supported(node) {
        return Ok(HashMap::new());
    }
    let selected_rules = rules::Entity::find()
        .filter(rules::Column::Workspace.eq(&network.workspace))
        .filter(rules::Column::Enabled.eq(true))
        .filter(
            sea_orm::Condition::any()
                .add(rules::Column::LeftNetwork.eq(network.id))
                .add(rules::Column::RightNetwork.eq(network.id))
                .add(rules::Column::Relay.eq(&node.id)),
        )
        .all(db)
        .await?;
    let mut configs = HashMap::new();
    for rule in selected_rules {
        let settings: Settings = serde_json::from_value(rule.settings.clone())?;
        let side = if settings.left.network == node.network {
            Some(&settings.left)
        } else if settings.right.network == node.network {
            Some(&settings.right)
        } else {
            None
        };
        let member = !network.no_tun
            && side.is_some_and(|side| {
                side.devices
                    .as_ref()
                    .is_none_or(|ids| ids.contains(&node.id))
            });
        if !member && rule.relay != node.id {
            continue;
        }
        let port = u16::try_from(rule.port)?;
        let Some(address) = relay_address(db, &rule.workspace, &rule.relay, port).await? else {
            continue;
        };
        ensure!((0..128).contains(&rule.slot), "invalid rule subnet");
        let id = instance_id(&rule, node);
        configs.insert(
            id,
            make_config(&rule, settings.mode, node, &address, member)?,
        );
    }
    Ok(configs)
}
