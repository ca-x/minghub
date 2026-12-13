use crate::store::{device, service_tunnel};
use easytier::proto::api::manage::PortForwardConfig;
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder};

pub fn conflicts(rule: &PortForwardConfig, proto: &str, port: i32) -> bool {
    rule.proto == proto
        && rule.bind_port == port as u32
        && rule.socket_addrs().is_some_and(|(bind, _)| {
            bind.ip().is_unspecified() || bind.ip() == std::net::Ipv4Addr::LOCALHOST
        })
}

pub async fn forwards(
    db: &impl ConnectionTrait,
    source: &device::Model,
) -> anyhow::Result<Vec<PortForwardConfig>> {
    let tunnels = service_tunnel::Entity::find()
        .filter(service_tunnel::Column::Network.eq(source.network))
        .filter(service_tunnel::Column::Source.eq(&source.id))
        .filter(service_tunnel::Column::Enabled.eq(true))
        .order_by_asc(service_tunnel::Column::Id)
        .all(db)
        .await?;
    if tunnels.is_empty() || source.status != "approved" {
        return Ok(Vec::new());
    }
    let targets = device::Entity::find()
        .filter(device::Column::Network.eq(source.network))
        .filter(device::Column::Status.eq("approved"))
        .filter(device::Column::Id.is_in(tunnels.iter().map(|row| &row.destination)))
        .all(db)
        .await?;
    Ok(tunnels
        .into_iter()
        .filter_map(|row| {
            let target = targets.iter().find(|node| node.id == row.destination)?;
            Some(PortForwardConfig {
                bind_ip: "127.0.0.1".into(),
                bind_port: row.local_port as u32,
                dst_ip: target.ip.clone(),
                dst_port: row.service_port as u32,
                proto: row.proto,
                comment: None,
            })
        })
        .collect())
}
