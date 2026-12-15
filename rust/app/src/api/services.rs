use super::*;
use crate::{store::service_tunnel as tunnel, tunnels::conflicts};
use easytier::proto::api::manage::PortForwardConfig;
use sea_orm::DatabaseTransaction;

#[derive(Deserialize)]
pub(super) struct Input {
    id: Option<i32>,
    revision: Option<i32>,
    network: i32,
    name: String,
    source: String,
    destination: String,
    proto: String,
    local_port: u16,
    service_port: u16,
    ssh_user: Option<String>,
    application: Option<String>,
    enabled: bool,
}

pub(super) async fn owned(
    tx: &DatabaseTransaction,
    workspace: &str,
    id: i32,
) -> Result<(), StatusCode> {
    network::Entity::find_by_id(id)
        .filter(network::Column::Workspace.eq(workspace))
        .one(tx)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    Ok(())
}

pub(super) async fn check_policy(
    tx: &DatabaseTransaction,
    network: i32,
    target: &str,
    rules: &[PortForwardConfig],
) -> Result<(), StatusCode> {
    if rules.is_empty() {
        return Ok(());
    }
    let mut query = tunnel::Entity::find()
        .filter(tunnel::Column::Network.eq(network))
        .filter(tunnel::Column::Enabled.eq(true));
    if target != network.to_string() {
        query = query.filter(tunnel::Column::Source.eq(target));
    }
    for row in query.all(tx).await.map_err(internal)? {
        if rules
            .iter()
            .any(|rule| conflicts(rule, &row.proto, row.local_port))
        {
            return Err(StatusCode::CONFLICT);
        }
    }
    Ok(())
}

pub(super) async fn save(
    tx: &DatabaseTransaction,
    workspace: &str,
    input: Input,
) -> Result<String, StatusCode> {
    owned(tx, workspace, input.network).await?;
    let name = input.name.trim();
    if name.is_empty()
        || name.chars().count() > 64
        || name.chars().any(char::is_control)
        || input.local_port < 1024
        || input.service_port == 0
        || input.source == input.destination
        || !matches!(input.proto.as_str(), "tcp" | "udp")
        || input.application.as_deref().is_some_and(|kind| {
            !matches!(kind, "HTTP" | "HTTPS" | "RDP")
                || input.proto != "tcp"
                || input.ssh_user.is_some()
        })
        || input.ssh_user.as_deref().is_some_and(|user| {
            input.proto != "tcp" || !settings::valid_name(user) || user.starts_with('-')
        })
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let rows = tunnel::Entity::find()
        .filter(tunnel::Column::Network.eq(input.network))
        .all(tx)
        .await
        .map_err(internal)?;
    let mut model = if let Some(id) = input.id {
        let previous = rows
            .iter()
            .find(|entry| entry.id == id)
            .ok_or(StatusCode::NOT_FOUND)?;
        if Some(previous.revision) != input.revision {
            return Err(StatusCode::CONFLICT);
        }
        previous.clone().into_active_model()
    } else {
        Default::default()
    };
    if rows.iter().any(|entry| {
        Some(entry.id) != input.id
            && (entry.name == name
                || (entry.source == input.source
                    && entry.proto == input.proto
                    && entry.local_port == i32::from(input.local_port)))
    }) {
        return Err(StatusCode::CONFLICT);
    }
    let endpoints = device::Entity::find()
        .filter(device::Column::Status.ne("deleted"))
        .filter(device::Column::Network.eq(input.network))
        .filter(device::Column::Id.is_in([&input.source, &input.destination]))
        .all(tx)
        .await
        .map_err(internal)?;
    if endpoints.len() != 2
        || (input.enabled && endpoints.iter().any(|node| node.status != "approved"))
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    if input.enabled {
        let policies = policy::Entity::find()
            .filter(policy::Column::Network.eq(input.network))
            .filter(policy::Column::Target.is_in([input.source.clone(), input.network.to_string()]))
            .all(tx)
            .await
            .map_err(internal)?;
        for entry in policies {
            let config: easytier::proto::api::manage::NetworkConfig =
                serde_json::from_str(&entry.body).map_err(internal)?;
            if config
                .port_forwards
                .iter()
                .any(|rule| conflicts(rule, &input.proto, i32::from(input.local_port)))
            {
                return Err(StatusCode::CONFLICT);
            }
        }
    }
    model.network = Set(input.network);
    model.name = Set(name.to_owned());
    model.source = Set(input.source);
    model.destination = Set(input.destination);
    model.proto = Set(input.proto);
    model.local_port = Set(input.local_port.into());
    model.service_port = Set(input.service_port.into());
    model.ssh_user = Set(input.ssh_user);
    model.application = Set(input.application);
    model.enabled = Set(input.enabled);
    model.revision = Set(if input.id.is_some() {
        input.revision.unwrap_or_default() + 1
    } else {
        1
    });
    model.save(tx).await.map_err(internal)?;
    Ok(format!(
        "{}：{name}",
        if input.enabled {
            "启用服务穿透"
        } else {
            "停用服务穿透"
        }
    ))
}

pub(super) async fn remove(
    tx: &DatabaseTransaction,
    workspace: &str,
    id: i32,
    revision: i32,
) -> Result<String, StatusCode> {
    let row = tunnel::Entity::find_by_id(id)
        .one(tx)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    owned(tx, workspace, row.network).await?;
    if row.revision != revision {
        return Err(StatusCode::CONFLICT);
    }
    tunnel::Entity::delete_by_id(id)
        .exec(tx)
        .await
        .map_err(internal)?;
    Ok(format!("删除服务穿透：{}", row.name))
}
