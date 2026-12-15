use crate::engine::field;
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    path::Path,
    sync::Mutex,
};
const CAP: usize = 64 * 1024 * 1024;

struct Draft {
    bytes: Vec<u8>,
    digest: String,
}
static FILE: Mutex<Option<Draft>> = Mutex::new(None);
static INBOX: Mutex<Option<(String, Vec<u8>)>> = Mutex::new(None);

pub fn stage(name: String, bytes: Vec<u8>) -> Result<Value> {
    ensure!(!bytes.is_empty() && bytes.len() <= CAP, "fileSize");
    let digest = format!("{:x}", Sha256::digest(&bytes));
    let meta = json!({"name":name,"size":bytes.len(),"digest":digest});
    *FILE.lock().unwrap() = Some(Draft { bytes, digest });
    Ok(meta)
}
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
    let path = Path::new(path);
    ensure!(
        path.is_absolute() && path.symlink_metadata()?.is_file(),
        "invalid"
    );
    let mut bytes = vec![];
    std::fs::File::open(path)?
        .take(CAP as u64 + 1)
        .read_to_end(&mut bytes)?;
    stage(
        path.file_name()
            .context("invalid")?
            .to_string_lossy()
            .into(),
        bytes,
    )
}
pub fn clear() {
    *FILE.lock().unwrap() = None;
    *INBOX.lock().unwrap() = None;
}
pub fn chunk(args: &Value) -> Result<String> {
    let store = FILE.lock().unwrap();
    let d = store.as_ref().context("invalid")?;
    let start = args["offset"].as_u64().context("invalid")? as usize;
    ensure!(
        args["digest"] == d.digest && start < d.bytes.len(),
        "invalid"
    );
    Ok(STANDARD.encode(&d.bytes[start..(start + 262144).min(d.bytes.len())]))
}
pub fn receive(args: &Value, reply: &Value) -> Result<Value> {
    let id = field(args, "id")?;
    let offset = args["offset"].as_u64().context("invalid")? as usize;
    let size = args["size"].as_u64().context("invalid")? as usize;
    let mut inbox = INBOX.lock().unwrap();
    if offset == 0 {
        *inbox = Some((id.into(), vec![]))
    }
    let (current, bytes) = inbox.as_mut().context("invalid")?;
    let chunk = STANDARD.decode(field(reply, "chunk")?)?;
    ensure!(
        current == id
            && offset == bytes.len()
            && size <= CAP
            && !chunk.is_empty()
            && bytes.len() + chunk.len() <= size,
        "invalid"
    );
    bytes.extend(chunk);
    if bytes.len() < size {
        return Ok(json!({"offset":bytes.len()}));
    }
    ensure!(
        format!("{:x}", Sha256::digest(&bytes)) == field(args, "digest")?,
        "invalid"
    );
    let name = field(args, "name")?;
    ensure!(
        !name.starts_with('.')
            && !name.contains(['/', '\\', ':'])
            && !name.chars().any(char::is_control)
            && name.len() <= 240,
        "invalid"
    );
    #[cfg(any(target_os = "ios", target_os = "android"))]
    let root = nsh_core::data_dir();
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    let root = dirs::download_dir().or_else(|| dirs::home_dir().map(|p| p.join("Downloads")));
    let root = root.context("invalid")?.join("ming");
    std::fs::create_dir_all(&root)?;
    let path = root.join(format!(
        "{}-{name}",
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    ));
    let mut file = std::fs::File::create_new(&path)?;
    file.write_all(bytes)?;
    *inbox = None;
    Ok(json!({"offset":size,"path":path}))
}
