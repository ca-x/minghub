use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use sea_orm::DatabaseTransaction;
use sha2::{Digest, Sha256};
use std::{
    io,
    path::PathBuf,
    time::{Duration, Instant},
};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

const MIB: u64 = 1024 * 1024;
pub(super) const LEGACY_MIB: i32 = 64;
pub(in crate::api) const MAX_MIB: i32 = 8 * 1024;
const CAPACITY: u64 = 128 * 1024 * MIB;
const LEGACY_CHUNK: usize = 256 * 1024;
const RESUME_CHUNK: usize = 1024 * 1024;
pub(super) const MAX_REQUEST: usize = 1_410_000;
const OFFER: Duration = Duration::from_secs(300);
const RESUME: Duration = Duration::from_secs(1800);

pub(super) async fn limit_requests(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Result<Response, StatusCode> {
    static SLOTS: Semaphore = Semaphore::const_new(16);
    let _permit = SLOTS
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    Ok(next.run(request).await)
}

fn spool() -> PathBuf {
    std::env::var_os("MINGHUB_FILE_SPOOL").map_or_else(std::env::temp_dir, PathBuf::from)
}

fn storage_error(error: io::Error) -> StatusCode {
    if error.kind() == io::ErrorKind::StorageFull {
        StatusCode::INSUFFICIENT_STORAGE
    } else {
        internal(error)
    }
}

async fn free_space(path: PathBuf) -> Result<u64, StatusCode> {
    tokio::task::spawn_blocking(move || fs2::available_space(path))
        .await
        .map_err(internal)?
        .map_err(storage_error)
}

fn capacity(parcels: impl Iterator<Item = (u64, u64)>, disk_free: u64) -> (u64, u64) {
    let (used, outstanding) = parcels.fold((0, 0), |(used, outstanding), (size, offset)| {
        (used + size, outstanding + size - offset)
    });
    (
        used,
        (CAPACITY - used).min(disk_free.saturating_sub(outstanding)),
    )
}

pub(in crate::api) async fn usage(hub: &Shared) -> Value {
    let mut parcels = hub.parcels.lock().await;
    parcels.retain(|_, p| p.active());
    let free = free_space(spool()).await.unwrap_or(0);
    let (used, available) = capacity(parcels.values().map(|p| (p.size, p.offset)), free);
    json!({"reserved": used, "available": available, "capacity": CAPACITY})
}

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
    size: u64,
    digest: String,
    resumable: bool,
    accepted: bool,
    expires: Instant,
    file: tokio::fs::File,
    offset: u64,
    hash: Sha256,
}
impl Parcel {
    pub(in crate::api) fn active(&self) -> bool {
        self.expires > Instant::now()
    }

    pub(in crate::api) fn allowed(&self, workspace: &str, mib: i32) -> bool {
        self.tenant != workspace || self.size <= mib as u64 * MIB
    }

    fn renew(&mut self) {
        if self.resumable {
            self.expires = Instant::now() + RESUME;
        }
    }

    async fn read(&mut self, offset: u64, length: usize) -> Result<Vec<u8>, StatusCode> {
        self.file
            .seek(io::SeekFrom::Start(offset))
            .await
            .map_err(storage_error)?;
        let mut bytes = vec![0; length];
        self.file
            .read_exact(&mut bytes)
            .await
            .map_err(storage_error)?;
        Ok(bytes)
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
    size: u64,
    #[serde(default)]
    digest: String,
    #[serde(default)]
    offset: u64,
    #[serde(default)]
    chunk: String,
    #[serde(default)]
    chunk_digest: String,
    #[serde(default)]
    resumable: bool,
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
    let peer = if r.op == "offer" {
        let peer = member(&tx, &user, &r.peer, None).await?;
        if peer.network != local.network || peer.id == local.id {
            return Err(StatusCode::BAD_REQUEST);
        }
        Some(peer.id)
    } else {
        None
    };
    tx.commit().await.map_err(internal)?;
    let mut store = hub.parcels.lock().await;
    let limit = settings(&hub.db, &tenant).await?.mib as u64 * MIB;
    if limit == 0 {
        return Err(StatusCode::FORBIDDEN);
    }
    store.retain(|_, p| p.active());
    let matches = |p: &Parcel| {
        p.owner == user.name && p.tenant == tenant && (p.from == local.id || p.to == local.id)
    };
    let bad = StatusCode::BAD_REQUEST;
    let conflict = StatusCode::CONFLICT;
    if r.op == "list" {
        return Ok(Json(Value::Array(store.iter().filter(|(_,p)|matches(p)).map(|(id,p)|json!({"id":id,"from":p.from,"to":p.to,"name":p.name,"size":p.size,"digest":p.digest,"accepted":p.accepted,"offset":p.offset,"resumable":p.resumable})).collect())));
    }
    if let Some(peer) = peer {
        if r.size == 0
            || r.size > limit
            || (!r.resumable && r.size > LEGACY_MIB as u64 * MIB)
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
        let id = r.id.filter(|_| r.resumable).unwrap_or_else(Uuid::new_v4);
        let digest = r.digest.to_ascii_lowercase();
        if let Some(offer) = store.get(&id) {
            if offer.resumable
                && matches(offer)
                && offer.from == local.id
                && offer.to == peer
                && offer.size == r.size
                && offer.name == r.name
                && offer.digest == digest
            {
                return Ok(Json(json!({"id":id})));
            }
            return Err(conflict);
        }
        if store.len() >= 32 {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        let path = spool();
        // Capacity is checked under the same lock that inserts the reservation.
        let free = free_space(path.clone()).await?;
        if r.size > capacity(store.values().map(|p| (p.size, p.offset)), free).1 {
            return Err(StatusCode::INSUFFICIENT_STORAGE);
        }
        let file = tokio::task::spawn_blocking(move || tempfile::tempfile_in(path))
            .await
            .map_err(internal)?
            .map_err(storage_error)?;
        store.insert(
            id,
            Parcel {
                from: local.id,
                to: peer,
                owner: user.name,
                tenant,
                name: r.name,
                size: r.size,
                digest,
                resumable: r.resumable,
                accepted: false,
                expires: Instant::now() + OFFER,
                file: tokio::fs::File::from_std(file),
                offset: 0,
                hash: Sha256::new(),
            },
        );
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
            if !p.accepted {
                p.accepted = true;
                p.renew();
            }
            json!({})
        }
        "put" if !receiver && p.accepted && r.offset <= p.offset => {
            let bytes = STANDARD.decode(r.chunk).map_err(|_| bad)?;
            let end = r.offset + bytes.len() as u64;
            if bytes.is_empty()
                || bytes.len()
                    > if p.resumable {
                        RESUME_CHUNK
                    } else {
                        LEGACY_CHUNK
                    }
                || end > p.size
                || (p.resumable && r.chunk_digest != hex::encode(Sha256::digest(&bytes)))
            {
                return Err(bad);
            }
            if r.offset < p.offset {
                if !p.resumable || end > p.offset || p.read(r.offset, bytes.len()).await? != bytes {
                    return Err(conflict);
                }
                return Ok(Json(json!({"offset":p.offset})));
            }
            let mut hash = p.hash.clone();
            hash.update(&bytes);
            if end == p.size && hex::encode(hash.clone().finalize()) != p.digest {
                store.remove(&id);
                return Err(bad);
            }
            p.file
                .seek(io::SeekFrom::Start(r.offset))
                .await
                .map_err(storage_error)?;
            p.file.write_all(&bytes).await.map_err(storage_error)?;
            p.file.flush().await.map_err(storage_error)?;
            p.hash = hash;
            p.offset = end;
            p.renew();
            json!({"offset":p.offset})
        }
        "take" if receiver && p.accepted && p.size == p.offset && r.offset < p.size => {
            let resumable = p.resumable && r.resumable;
            let chunk = if resumable {
                RESUME_CHUNK
            } else {
                LEGACY_CHUNK
            };
            let end = (r.offset + chunk as u64).min(p.size);
            let bytes = p.read(r.offset, (end - r.offset) as usize).await?;
            if end == p.size && !resumable {
                store.remove(&id);
            } else {
                p.renew();
            }
            json!({"chunk":STANDARD.encode(&bytes),"chunk_digest":hex::encode(Sha256::digest(bytes))})
        }
        "complete"
            if receiver
                && p.resumable
                && p.accepted
                && p.size == p.offset
                && r.digest == p.digest =>
        {
            store.remove(&id);
            json!({})
        }
        _ => return Err(conflict),
    };
    Ok(Json(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_reserves_full_files_and_accounts_for_remaining_disk_writes() {
        let max = MAX_MIB as u64 * MIB;
        let full = [(max, 0); 16];
        assert_eq!(capacity(full.into_iter(), CAPACITY), (CAPACITY, 0));
        assert_eq!(
            capacity(full.into_iter().take(15), CAPACITY),
            (CAPACITY - max, max)
        );
        assert_eq!(capacity([(max, max / 2)].into_iter(), max), (max, max / 2));
        assert_eq!(capacity([(max, 0)].into_iter(), max / 2), (max, 0));
    }
}
