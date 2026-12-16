use crate::engine::field;
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};
use tempfile::{NamedTempFile, TempPath};

const CAP: u64 = 8 * 1024 * 1024 * 1024;
fn chunk_size(args: &Value) -> u64 {
    if args["resumable"] == true {
        1024 * 1024
    } else {
        256 * 1024
    }
}

struct Draft {
    file: File,
    size: u64,
    digest: String,
    _owned_path: Option<TempPath>,
}
struct Inbox {
    node: String,
    size: u64,
    digest: String,
    offset: u64,
    hash: Sha256,
    file: Option<NamedTempFile>,
    path: Option<PathBuf>,
}
pub(super) enum Source {
    Local,
    AppCopy,
}

pub(super) struct Chunk {
    pub(super) data: String,
    pub(super) digest: String,
}
static FILE: Mutex<Option<Draft>> = Mutex::new(None);
static INBOX: LazyLock<Mutex<HashMap<String, Inbox>>> = LazyLock::new(Mutex::default);

pub fn open(args: &Value) -> Result<Value> {
    let launch = std::env::args().skip(1).collect::<Vec<_>>();
    let path = if args["launch"] == true {
        if launch.len() != 2 || launch[0] != "--send" {
            return Ok(Value::Null);
        }
        &launch[1]
    } else {
        field(args, "path")?
    };
    stage(Path::new(path), Source::Local, CAP)
}

pub(super) fn stage(path: &Path, source: Source, limit: u64) -> Result<Value> {
    ensure!(
        path.is_absolute() && path.symlink_metadata()?.is_file(),
        "invalid"
    );
    let owned_path = match source {
        Source::Local => None,
        Source::AppCopy => Some(TempPath::try_from_path(path)?),
    };
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    ensure!(size > 0 && size <= limit.min(CAP), "fileSize");
    let mut hash = Sha256::new();
    let read = io::copy(&mut (&mut file).take(size + 1), &mut hash)?;
    ensure!(read == size, "invalid");
    let digest = format!("{:x}", hash.finalize());
    let name = path.file_name().context("invalid")?.to_string_lossy();
    let meta = json!({"name":name,"size":size,"digest":digest});
    *FILE.lock().map_err(|_| anyhow::anyhow!("invalid"))? = Some(Draft {
        file,
        size,
        digest,
        _owned_path: owned_path,
    });
    Ok(meta)
}

pub(super) fn clear() -> Result<()> {
    clear_draft()?;
    INBOX
        .lock()
        .map_err(|_| anyhow::anyhow!("invalid"))?
        .clear();
    Ok(())
}

pub(super) fn clear_draft() -> Result<()> {
    *FILE.lock().map_err(|_| anyhow::anyhow!("invalid"))? = None;
    Ok(())
}

pub(super) fn discard(id: &str) -> Result<()> {
    INBOX
        .lock()
        .map_err(|_| anyhow::anyhow!("invalid"))?
        .remove(id);
    Ok(())
}

pub(super) fn discard_missing(node: &str, parcels: &[Value]) -> Result<()> {
    INBOX
        .lock()
        .map_err(|_| anyhow::anyhow!("invalid"))?
        .retain(|id, item| {
            item.node != node || parcels.iter().any(|p| p["id"].as_str() == Some(id))
        });
    Ok(())
}

pub(super) fn chunk(args: &Value) -> Result<Chunk> {
    let mut store = FILE.lock().map_err(|_| anyhow::anyhow!("invalid"))?;
    let draft = store.as_mut().context("invalid")?;
    let start = args["offset"].as_u64().context("invalid")?;
    ensure!(
        args["digest"] == draft.digest && start < draft.size,
        "invalid"
    );
    let mut bytes = vec![0; chunk_size(args).min(draft.size - start) as usize];
    draft.file.seek(SeekFrom::Start(start))?;
    draft.file.read_exact(&mut bytes)?;
    Ok(Chunk {
        data: STANDARD.encode(&bytes),
        digest: format!("{:x}", Sha256::digest(bytes)),
    })
}

pub(super) fn progress(id: &str) -> Result<Value> {
    Ok(INBOX
        .lock()
        .map_err(|_| anyhow::anyhow!("invalid"))?
        .get(id)
        .map_or_else(
            || json!({"offset":0}),
            |p| json!({"offset":p.offset,"path":p.path}),
        ))
}

fn downloads() -> Result<PathBuf> {
    #[cfg(any(target_os = "ios", target_os = "android"))]
    let root = nsh_core::data_dir();
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    let root = dirs::download_dir().or_else(|| dirs::home_dir().map(|p| p.join("Downloads")));
    let root = root.context("invalid")?.join("ming");
    std::fs::create_dir_all(&root)?;
    Ok(root)
}

pub fn receive(args: &Value, reply: &Value) -> Result<Value> {
    receive_into(args, reply, downloads)
}

fn receive_into(
    args: &Value,
    reply: &Value,
    target: impl FnOnce() -> Result<PathBuf>,
) -> Result<Value> {
    let id = field(args, "id")?;
    let node = field(args, "node")?;
    let offset = args["offset"].as_u64().context("invalid")?;
    let size = args["size"].as_u64().context("invalid")?;
    let digest = field(args, "digest")?;
    let name = field(args, "name")?;
    ensure!(
        size <= CAP
            && offset < size
            && !name.is_empty()
            && !name.starts_with('.')
            && !name.contains(['/', '\\', ':'])
            && !name.chars().any(char::is_control)
            && name.len() <= 240,
        "invalid"
    );
    let bytes = STANDARD.decode(field(reply, "chunk")?)?;
    ensure!(
        !bytes.is_empty() && bytes.len() as u64 <= chunk_size(args),
        "invalid"
    );
    if let Some(expected) = reply["chunk_digest"].as_str() {
        ensure!(
            format!("{:x}", Sha256::digest(&bytes)) == expected,
            "invalid"
        );
    } else {
        ensure!(args["resumable"] != true, "invalid");
    }
    let end = offset + bytes.len() as u64;
    ensure!(end <= size, "invalid");

    let mut inbox = INBOX.lock().map_err(|_| anyhow::anyhow!("invalid"))?;
    let entry = match inbox.entry(id.into()) {
        std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
        std::collections::hash_map::Entry::Vacant(entry) => {
            ensure!(offset == 0, "invalid");
            let file = tempfile::Builder::new()
                .prefix(".ming-part-")
                .tempfile_in(target()?)?;
            entry.insert(Inbox {
                node: node.into(),
                size,
                digest: digest.into(),
                offset: 0,
                hash: Sha256::new(),
                file: Some(file),
                path: None,
            })
        }
    };
    ensure!(
        entry.node == node
            && entry.offset == offset
            && entry.size == size
            && entry.digest == digest,
        "invalid"
    );
    let mut hash = entry.hash.clone();
    hash.update(&bytes);
    if end == size && format!("{:x}", hash.clone().finalize()) != digest {
        inbox.remove(id);
        anyhow::bail!("invalid");
    }
    let file = entry.file.as_mut().context("invalid")?;
    file.seek(SeekFrom::Start(offset))?;
    file.write_all(&bytes)?;
    if end == size {
        file.as_file().sync_all()?;
        let path = file.path().parent().context("invalid")?.join(format!(
            "{}-{name}",
            &uuid::Uuid::new_v4().simple().to_string()[..8]
        ));
        match entry
            .file
            .take()
            .context("invalid")?
            .persist_noclobber(&path)
        {
            Ok(_) => entry.path = Some(path),
            Err(error) => {
                entry.file = Some(error.file);
                return Err(error.error.into());
            }
        }
    }
    entry.offset = end;
    entry.hash = hash;
    Ok(json!({"offset":end,"path":entry.path}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_resume_retries_the_corrupt_chunk_without_saving_a_duplicate() -> Result<()> {
        let root = tempfile::tempdir()?;
        let left = b"first chunk";
        let right = b"second chunk";
        let id = uuid::Uuid::new_v4().to_string();
        let digest = format!(
            "{:x}",
            Sha256::new()
                .chain_update(left)
                .chain_update(right)
                .finalize()
        );
        let mut args = json!({"id":id,"node":"test-node","size":left.len()+right.len(),"digest":digest,
            "offset":0,"name":"payload.txt","resumable":true});
        let receive = |args: &Value, bytes: &[u8], digest: String| {
            receive_into(
                args,
                &json!({"chunk":STANDARD.encode(bytes), "chunk_digest":digest}),
                || Ok(root.path().to_owned()),
            )
        };
        receive(&args, left, format!("{:x}", Sha256::digest(left)))?;
        assert_eq!(progress(&id)?["offset"], left.len());
        args["offset"] = json!(left.len());
        assert!(receive(&args, right, "incorrect".into()).is_err());
        assert_eq!(progress(&id)?["offset"], left.len());
        let result = receive(&args, right, format!("{:x}", Sha256::digest(right)))?;
        assert_eq!(progress(&id)?, result);
        assert_eq!(
            std::fs::read(result["path"].as_str().unwrap())?,
            [left.as_slice(), right.as_slice()].concat()
        );
        assert_eq!(root.path().read_dir()?.count(), 1);
        discard(&id)?;
        Ok(())
    }
}
