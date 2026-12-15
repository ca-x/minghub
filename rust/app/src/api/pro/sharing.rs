use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use sea_orm::DatabaseTransaction;
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};

pub(in crate::api) async fn settings(
    db: &impl sea_orm::ConnectionTrait,
    workspace: &str,
) -> Result<store::file_limit::Model, StatusCode> {
    Ok(store::file_limit::Entity::find_by_id(workspace)
        .one(db)
        .await
        .map_err(internal)?
        .unwrap_or_else(|| store::file_limit::Model {
            workspace: workspace.into(),
            mib: 8,
            revision: 0,
        }))
}
pub(crate) struct Parcel {
    from: String,
    to: String,
    owner: String,
    tenant: String,
    name: String,
    size: usize,
    digest: String,
    accepted: bool,
    expires: Instant,
    data: Vec<u8>,
}
impl Parcel {
    pub(in crate::api) fn allowed(&self, workspace: &str, mib: i32) -> bool {
        self.tenant != workspace || self.size <= mib as usize * 1024 * 1024
    }
}
#[derive(Deserialize)]
pub(in crate::api) struct Identity {
    node: String,
    secret: String,
}
async fn member(
    tx: &DatabaseTransaction,
    user: &account::Model,
    id: &str,
    secret: Option<&str>,
) -> Result<device::Model, StatusCode> {
    let denied = StatusCode::FORBIDDEN;
    let d = device::Entity::find_by_id(id)
        .filter(device::Column::Status.eq("approved"))
        .one(tx)
        .await
        .map_err(internal)?
        .ok_or(denied)?;
    network::Entity::find_by_id(d.network)
        .filter(network::Column::Workspace.eq(&user.workspace))
        .one(tx)
        .await
        .map_err(internal)?
        .ok_or(denied)?;
    let m = membership::Entity::find_by_id(id)
        .one(tx)
        .await
        .map_err(internal)?
        .ok_or(denied)?;
    let reg = registration::Entity::find_by_id(m.registration)
        .filter(registration::Column::Machine.eq(&d.machine))
        .one(tx)
        .await
        .map_err(internal)?
        .ok_or(denied)?;
    let key = owned(user)
        .filter(enrollment::Column::Id.eq(reg.key))
        .one(tx)
        .await
        .map_err(internal)?
        .ok_or(denied)?;
    if secret.is_some_and(|s| s != key.token) {
        return Err(denied);
    }
    Ok(d)
}
#[derive(Deserialize)]
pub(super) struct Patch {
    #[serde(flatten)]
    identity: Identity,
    network: i32,
    revision: i32,
    fields: serde_json::Map<String, Value>,
}
pub(super) async fn patch(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(tenant): Path<String>,
    Json(p): Json<Patch>,
) -> Reply {
    actor(&hub, &headers, &tenant, true).await?;
    let change = Change::Policy {
        id: p.network,
        revision: p.revision,
        device: Some(p.identity.node.clone()),
        fields: p.fields,
    };
    apply(hub, headers, change, Some(p.identity)).await
}
pub(in crate::api) async fn merge(
    tx: &DatabaseTransaction,
    user: &account::Model,
    identity: Identity,
    id: i32,
    fields: &mut serde_json::Map<String, Value>,
) -> Result<(), StatusCode> {
    let d = member(tx, user, &identity.node, Some(&identity.secret)).await?;
    if d.network != id
        || fields.is_empty()
        || fields.keys().any(|k| {
            !matches!(
                k.as_str(),
                "proxy_cidrs" | "enable_exit_node" | "exit_nodes" | "enable_magic_dns"
            )
        })
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut merged: serde_json::Map<String, Value> = match policy::Entity::find_by_id(d.id)
        .one(tx)
        .await
        .map_err(internal)?
    {
        Some(old) => serde_json::from_str(&old.body).map_err(internal)?,
        None => Default::default(),
    };
    for (k, v) in std::mem::take(fields) {
        if v.is_null() {
            merged.remove(&k);
        } else {
            merged.insert(k, v);
        }
    }
    *fields = merged;
    Ok(())
}

#[derive(Deserialize)]
pub(super) struct Request {
    #[serde(flatten)]
    identity: Identity,
    op: String,
    #[serde(default)]
    peer: String,
    #[serde(default)]
    id: Option<Uuid>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    size: usize,
    #[serde(default)]
    digest: String,
    #[serde(default)]
    offset: usize,
    #[serde(default)]
    chunk: String,
}
pub(super) async fn files(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(tenant): Path<String>,
    Json(r): Json<Request>,
) -> Reply {
    let user = actor(&hub, &headers, &tenant, true).await?;
    let tx = hub.db.begin().await.map_err(internal)?;
    let local = member(&tx, &user, &r.identity.node, Some(&r.identity.secret)).await?;
    let limit = settings(&tx, &tenant).await?.mib as usize * 1024 * 1024;
    if limit == 0 {
        return Err(StatusCode::FORBIDDEN);
    }
    let mut store = hub.parcels.lock().await;
    store.retain(|_, p| p.expires > Instant::now());
    let matches = |p: &Parcel| {
        p.owner == user.name && p.tenant == tenant && (p.from == local.id || p.to == local.id)
    };
    let bad = StatusCode::BAD_REQUEST;
    let conflict = StatusCode::CONFLICT;
    if r.op == "list" {
        return Ok(Json(Value::Array(store.iter().filter(|(_,p)|matches(p)).map(|(id,p)|json!({"id":id,"from":p.from,"to":p.to,"name":p.name,"size":p.size,"digest":p.digest,"accepted":p.accepted,"offset":p.data.len()})).collect())));
    }
    if r.op == "offer" {
        if r.size == 0
            || r.size > limit
            || r.name.is_empty()
            || r.name.len() > 240
            || r.name.starts_with('.')
            || r.name.contains(['/', '\\', ':'])
            || r.name.chars().any(char::is_control)
            || r.digest.len() != 64
            || !r.digest.bytes().all(|c| c.is_ascii_hexdigit())
        {
            return Err(bad);
        }
        drop(store);
        let peer = member(&tx, &user, &r.peer, None).await?;
        if peer.network != local.network || peer.id == local.id {
            return Err(bad);
        }
        let mut store = hub.parcels.lock().await;
        if store.len() >= 32
            || store.values().map(|p| p.size).sum::<usize>() + r.size > 128 * 1024 * 1024
            || store
                .values()
                .filter(|p| p.tenant == tenant)
                .map(|p| p.size)
                .sum::<usize>()
                + r.size
                > limit * 4
        {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        let id = Uuid::new_v4();
        let expires = Instant::now() + Duration::from_secs(300);
        store.insert(
            id,
            Parcel {
                from: local.id,
                to: peer.id,
                owner: user.name,
                tenant,
                name: r.name,
                size: r.size,
                digest: r.digest,
                accepted: false,
                expires,
                data: Vec::with_capacity(r.size),
            },
        );
        let weak = Arc::downgrade(&hub);
        tokio::spawn(async move {
            tokio::time::sleep_until(expires.into()).await;
            if let Some(h) = weak.upgrade() {
                h.parcels.lock().await.remove(&id);
            }
        });
        return Ok(Json(json!({"id":id})));
    }
    let id = r.id.ok_or(bad)?;
    let p = store
        .get_mut(&id)
        .filter(|p| matches(p))
        .ok_or(StatusCode::NOT_FOUND)?;
    let receiver = p.to == local.id;
    let result = match r.op.as_str() {
        "cancel" => {
            store.remove(&id);
            json!({})
        }
        "accept" if receiver => {
            p.accepted = true;
            json!({})
        }
        "put" if !receiver && p.accepted && r.offset == p.data.len() => {
            let bytes = STANDARD.decode(r.chunk).map_err(|_| bad)?;
            if bytes.is_empty() || bytes.len() > 262144 || p.data.len() + bytes.len() > p.size {
                return Err(bad);
            }
            p.data.extend(bytes);
            if p.data.len() == p.size && format!("{:x}", Sha256::digest(&p.data)) != p.digest {
                store.remove(&id);
                return Err(bad);
            }
            json!({"offset":p.data.len()})
        }
        "take" if receiver && p.accepted && p.size == p.data.len() && r.offset < p.size => {
            let end = (r.offset + 262144).min(p.size);
            let chunk = STANDARD.encode(&p.data[r.offset..end]);
            if end == p.size {
                store.remove(&id);
            }
            json!({"chunk":chunk})
        }
        _ => return Err(conflict),
    };
    Ok(Json(result))
}
