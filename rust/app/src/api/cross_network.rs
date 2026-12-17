use super::*;
use crate::{
    cross_network::{self, Draft, Side},
    store::{cross_network_rule as rule, site},
};
use sea_orm::Condition;

async fn admin(hub: &Hub, headers: &HeaderMap) -> Result<account::Model, StatusCode> {
    let actor = hub.user(headers).await?;
    if !matches!(actor.role.as_str(), "admin" | "owner") {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(actor)
}

async fn preview_side(
    tx: &DatabaseTransaction,
    actor: &account::Model,
    side: &Side,
) -> Result<Value, StatusCode> {
    let net = network::Entity::find_by_id(side.network)
        .filter(network::Column::Workspace.eq(&actor.workspace))
        .filter(network::Column::NoTun.eq(false))
        .one(tx)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let members = cross_network::members(tx, side).await.map_err(internal)?;
    let display_names: HashMap<_, _> = store::device_name::Entity::find()
        .filter(store::device_name::Column::Node.is_in(members.iter().map(|node| &node.id)))
        .all(tx)
        .await
        .map_err(internal)?
        .into_iter()
        .map(|row| (row.node, row.name))
        .collect();
    if side
        .devices
        .as_ref()
        .is_some_and(|ids| ids.is_empty() || ids.len() != members.len())
    {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    Ok(json!({"network":net.id,"subnet":net.subnet,"name":net.name,
        "devices":members.iter().map(|node| json!({"id":node.id,"hostname":node.hostname,"displayName":display_names.get(&node.id),"ip":node.ip})).collect::<Vec<_>>() }))
}

async fn preview_rule(
    tx: &DatabaseTransaction,
    actor: &account::Model,
    draft: &Draft,
    current: Option<&str>,
) -> Result<Value, StatusCode> {
    let left = &draft.settings.left;
    let right = &draft.settings.right;
    if left.network == right.network || draft.port < 1024 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let left_preview = preview_side(tx, actor, left).await?;
    let right_preview = preview_side(tx, actor, right).await?;
    if left_preview["subnet"] == right_preview["subnet"] {
        return Err(StatusCode::CONFLICT);
    }
    let address = cross_network::relay_address(tx, &actor.workspace, &draft.relay, draft.port)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
    let mut conflicting = rule::Entity::find()
        .filter(rule::Column::Workspace.eq(&actor.workspace))
        .filter(
            Condition::any()
                .add(
                    Condition::all()
                        .add(rule::Column::LeftNetwork.eq(left.network.min(right.network)))
                        .add(rule::Column::RightNetwork.eq(left.network.max(right.network))),
                )
                .add(
                    Condition::all()
                        .add(rule::Column::Relay.eq(&draft.relay))
                        .add(rule::Column::Port.eq(i32::from(draft.port))),
                ),
        );
    if let Some(current) = current {
        conflicting = conflicting.filter(rule::Column::Id.ne(current));
    }
    if conflicting.one(tx).await.map_err(internal)?.is_some() {
        return Err(StatusCode::CONFLICT);
    }
    let same_port = rule::Entity::find()
        .filter(rule::Column::Port.eq(i32::from(draft.port)))
        .all(tx)
        .await
        .map_err(internal)?;
    for other in same_port
        .into_iter()
        .filter(|other| Some(other.id.as_str()) != current)
    {
        if cross_network::relay_address(tx, &other.workspace, &other.relay, draft.port)
            .await
            .map_err(internal)?
            .as_ref()
            == Some(&address)
        {
            return Err(StatusCode::CONFLICT);
        }
    }
    Ok(json!({"left":left_preview,"right":right_preview,"relayAddress":address}))
}

pub(super) async fn list(State(hub): State<Shared>, headers: HeaderMap) -> Reply {
    let actor = admin(&hub, &headers).await?;
    let networks = network::Entity::find()
        .filter(network::Column::Workspace.eq(&actor.workspace))
        .all(&hub.db)
        .await
        .map_err(internal)?;
    let ids = networks.iter().map(|net| net.id).collect::<Vec<_>>();
    let nodes = device::Entity::find()
        .filter(device::Column::Network.is_in(ids.clone()))
        .filter(device::Column::Status.eq("approved"))
        .all(&hub.db)
        .await
        .map_err(internal)?
        .into_iter()
        .filter(cross_network::supported)
        .collect::<Vec<_>>();
    let relays = site::Entity::find()
        .filter(site::Column::Network.is_in(ids))
        .filter(site::Column::Enabled.eq(true))
        .all(&hub.db)
        .await
        .map_err(internal)?
        .into_iter()
        .filter(|site| nodes.iter().any(|node| node.id == site.node))
        .collect::<Vec<_>>();
    let rules = rule::Entity::find()
        .filter(rule::Column::Workspace.eq(&actor.workspace))
        .order_by_asc(rule::Column::Slot)
        .all(&hub.db)
        .await
        .map_err(internal)?;
    Ok(Json(
        json!({"networks":networks,"devices":nodes,"relays":relays,"rules":rules}),
    ))
}

#[derive(Deserialize)]
pub(super) struct Edit {
    id: Option<String>,
    revision: Option<i32>,
    #[serde(flatten)]
    draft: Draft,
}

pub(super) async fn preview(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Json(edit): Json<Edit>,
) -> Reply {
    let actor = admin(&hub, &headers).await?;
    let tx = hub.db.begin().await.map_err(internal)?;
    Ok(Json(
        preview_rule(&tx, &actor, &edit.draft, edit.id.as_deref()).await?,
    ))
}

pub(super) async fn apply(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Json(edit): Json<Edit>,
) -> Reply {
    let actor = admin(&hub, &headers).await?;
    let tx = hub.db.begin().await.map_err(internal)?;
    let previous = if let Some(id) = edit.id.as_deref() {
        let current = rule::Entity::find_by_id(id)
            .filter(rule::Column::Workspace.eq(&actor.workspace))
            .one(&tx)
            .await
            .map_err(internal)?
            .ok_or(StatusCode::NOT_FOUND)?;
        if Some(current.revision) != edit.revision {
            return Err(StatusCode::CONFLICT);
        }
        Some(current)
    } else {
        None
    };
    preview_rule(&tx, &actor, &edit.draft, edit.id.as_deref()).await?;
    let record = if let Some(old) = previous.as_ref() {
        old.clone().into_active_model()
    } else {
        let used = rule::Entity::find()
            .select_only()
            .column(rule::Column::Slot)
            .into_tuple::<i32>()
            .all(&tx)
            .await
            .map_err(internal)?;
        let slot = (0..128)
            .find(|slot| !used.contains(slot))
            .ok_or(StatusCode::CONFLICT)?;
        rule::ActiveModel {
            id: Set(Uuid::new_v4().simple().to_string()),
            slot: Set(slot),
            workspace: Set(actor.workspace.clone()),
            ..Default::default()
        }
    };
    let mut record = record;
    let draft = edit.draft;
    let left = draft.settings.left.network;
    let right = draft.settings.right.network;
    record.left_network = Set(left.min(right));
    record.right_network = Set(left.max(right));
    record.relay = Set(draft.relay);
    record.port = Set(draft.port.into());
    record.enabled = Set(draft.enabled);
    record.settings = Set(serde_json::to_value(draft.settings).map_err(internal)?);
    record.secret = Set(Uuid::new_v4().simple().to_string());
    record.revision = Set(previous.as_ref().map_or(1, |old| old.revision + 1));
    let saved = if previous.is_some() {
        record.update(&tx).await
    } else {
        record.insert(&tx).await
    }
    .map_err(internal)?;
    store::log(
        &tx,
        &actor,
        format!("保存跨网互通规则：{} · {} ↔ {}", saved.id, left, right),
    )
    .await
    .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    Ok(Json(json!(saved)))
}

#[derive(Deserialize)]
pub(super) struct Delete {
    revision: i32,
}

pub(super) async fn delete(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(edit): Json<Delete>,
) -> Reply {
    let actor = admin(&hub, &headers).await?;
    let tx = hub.db.begin().await.map_err(internal)?;
    let result = rule::Entity::delete_by_id(&id)
        .filter(rule::Column::Workspace.eq(&actor.workspace))
        .filter(rule::Column::Revision.eq(edit.revision))
        .exec(&tx)
        .await
        .map_err(internal)?;
    if result.rows_affected == 0 {
        return Err(StatusCode::CONFLICT);
    }
    store::log(&tx, &actor, format!("删除跨网互通规则：{id}"))
        .await
        .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    Ok(Json(json!({})))
}

pub(super) async fn status(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((id, node)): Path<(String, String)>,
) -> Reply {
    let actor = admin(&hub, &headers).await?;
    let rule = rule::Entity::find_by_id(id)
        .filter(rule::Column::Workspace.eq(&actor.workspace))
        .one(&hub.db)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let node = device::Entity::find_by_id(node)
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
    let instance = cross_network::instance_id(&rule, &node);
    let mut desired = cross_network::desired(&hub.db, &net, &node)
        .await
        .map_err(internal)?;
    let Some(config) = desired.remove(&instance) else {
        return Ok(Json(json!({"state":"unassigned"})));
    };
    if store::now() - node.seen >= 20 {
        return Ok(Json(json!({"state":"offline"})));
    }
    match hub
        .clients
        .inspect_instance(&node.id, &net.token, instance, Some(&config))
        .await
    {
        Ok(snapshot) if snapshot["running"] == true => {
            Ok(Json(json!({"state":"applied","snapshot":snapshot})))
        }
        _ => Ok(Json(json!({"state":"pending"}))),
    }
}

#[derive(Deserialize)]
pub(super) struct Enable {
    revision: i32,
    enabled: bool,
}

pub(super) async fn enable(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(edit): Json<Enable>,
) -> Reply {
    let actor = admin(&hub, &headers).await?;
    let tx = hub.db.begin().await.map_err(internal)?;
    let previous = rule::Entity::find_by_id(&id)
        .filter(rule::Column::Workspace.eq(&actor.workspace))
        .filter(rule::Column::Revision.eq(edit.revision))
        .one(&tx)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::CONFLICT)?;
    if edit.enabled {
        let draft = Draft {
            settings: serde_json::from_value(previous.settings.clone()).map_err(internal)?,
            relay: previous.relay.clone(),
            port: previous.port.try_into().map_err(internal)?,
            enabled: true,
        };
        preview_rule(&tx, &actor, &draft, Some(&id)).await?;
    }
    let mut row = previous.into_active_model();
    row.enabled = Set(edit.enabled);
    row.revision = Set(edit.revision + 1);
    row.secret = Set(Uuid::new_v4().simple().to_string());
    row.update(&tx).await.map_err(internal)?;
    let operation = if edit.enabled { "启用" } else { "停用" };
    store::log(&tx, &actor, format!("{operation}跨网互通规则：{id}"))
        .await
        .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    Ok(Json(json!({})))
}
