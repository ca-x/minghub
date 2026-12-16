use super::*;
use ming_native::snapshot::Snapshot;

const MAX_STATUS: u64 = 4 * 1024 * 1024;

/// Capture the requesting principal before launching the elevated installer.
pub fn installer() -> Result<String> {
    #[cfg(unix)]
    {
        // SAFETY: getuid has no preconditions.
        let uid = unsafe { libc::getuid() };
        Ok(if uid == 0 {
            env::var("SUDO_UID")
                .ok()
                .and_then(|value| value.parse::<u32>().ok())
                .unwrap_or(uid)
                .to_string()
        } else {
            uid.to_string()
        })
    }
    #[cfg(windows)]
    {
        let output = std::process::Command::new(r"C:\Windows\System32\whoami.exe")
            .args(["/user", "/fo", "csv", "/nh"])
            .output()?;
        ensure!(
            output.status.success(),
            "cannot identify service status reader"
        );
        let sid = String::from_utf8(output.stdout)?
            .trim()
            .rsplit('"')
            .nth(1)
            .context("missing user SID")?
            .to_owned();
        check_sid(&sid)?;
        Ok(sid)
    }
}

#[cfg(windows)]
fn check_sid(sid: &str) -> Result<()> {
    ensure!(
        sid.strip_prefix("S-1-").is_some_and(|tail| {
            !tail.is_empty() && tail.split('-').all(|part| part.parse::<u32>().is_ok())
        }),
        "invalid user SID"
    );
    Ok(())
}

pub fn install(dir: &std::path::Path, owner: &str) -> Result<()> {
    let runtime = dir.join("runtime");
    fs::create_dir(&runtime)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let uid: u32 = owner.parse()?;
        fs::set_permissions(&runtime, fs::Permissions::from_mode(0o755))?;
        service::private_write(&dir.join("state/status-owner"), uid.to_string().as_bytes())?;
    }
    #[cfg(windows)]
    {
        check_sid(owner)?;
        let grant = format!("*{owner}:(OI)(CI)RX");
        let output = std::process::Command::new(r"C:\Windows\System32\icacls.exe")
            .arg(&runtime)
            .args([
                "/inheritance:r",
                "/grant:r",
                "*S-1-5-18:(OI)(CI)F",
                "*S-1-5-32-544:(OI)(CI)F",
            ])
            .output()?;
        ensure!(
            output.status.success(),
            "cannot restrict service status directory"
        );
        if !matches!(owner, "S-1-5-18" | "S-1-5-32-544") {
            let output = std::process::Command::new(r"C:\Windows\System32\icacls.exe")
                .arg(&runtime)
                .args(["/grant:r", &grant])
                .output()?;
            ensure!(
                output.status.success(),
                "cannot grant service status access"
            );
        }
    }
    Ok(())
}

pub fn read(dir: &std::path::Path) -> Result<Snapshot> {
    let path = dir.join("runtime");
    #[cfg(unix)]
    let source = {
        let socket = std::os::unix::net::UnixStream::connect(path.join("status.sock"))?;
        socket.set_read_timeout(Some(std::time::Duration::from_millis(700)))?;
        socket
    };
    #[cfg(windows)]
    let source = File::open(path.join("status.json"))?;
    let mut data = Vec::new();
    source.take(MAX_STATUS + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= MAX_STATUS, "status too large");
    Ok(serde_json::from_slice(&data)?)
}

pub struct Publisher {
    #[cfg(unix)]
    state: tokio::sync::watch::Sender<Vec<u8>>,
    #[cfg(unix)]
    task: tokio::task::JoinHandle<()>,
    #[cfg(windows)]
    path: PathBuf,
}

impl Publisher {
    pub fn start(dir: &std::path::Path) -> Result<Self> {
        let runtime = dir.join("runtime");
        #[cfg(windows)]
        return Ok(Self {
            path: runtime.join("status.json"),
        });
        #[cfg(unix)]
        {
            use std::os::unix::fs::{FileTypeExt, PermissionsExt};
            use tokio::{io::AsyncWriteExt, net::UnixListener};
            let owner: u32 = fs::read_to_string(dir.join("state/status-owner"))?.parse()?;
            let path = runtime.join("status.sock");
            if let Ok(meta) = fs::symlink_metadata(&path) {
                ensure!(
                    meta.file_type().is_socket(),
                    "unexpected service status path"
                );
                fs::remove_file(&path)?;
            }
            let listener = UnixListener::bind(&path)?;
            // The socket accepts connections to verify peer credentials. Only the
            // installer or root receives status bytes, and no requests are read.
            fs::set_permissions(path, fs::Permissions::from_mode(0o666))?;
            let (state, rx) = tokio::sync::watch::channel(Vec::<u8>::new());
            let task = tokio::spawn(async move {
                while let Ok((mut client, _)) = listener.accept().await {
                    if !client
                        .peer_cred()
                        .is_ok_and(|cred| matches!(cred.uid(), 0) || cred.uid() == owner)
                    {
                        continue;
                    }
                    let current = rx.borrow().clone();
                    let _ = tokio::time::timeout(
                        std::time::Duration::from_millis(500),
                        client.write_all(&current),
                    )
                    .await;
                }
            });
            Ok(Self { state, task })
        }
    }

    pub fn publish(&self, snapshot: &Snapshot) -> Result<()> {
        let bytes = serde_json::to_vec(snapshot)?;
        ensure!(bytes.len() as u64 <= MAX_STATUS, "status too large");
        #[cfg(unix)]
        self.state.send_replace(bytes);
        #[cfg(windows)]
        service::private_write(&self.path, &bytes)?;
        Ok(())
    }
}

#[cfg(unix)]
impl Drop for Publisher {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn status_is_readable_only_to_installer_or_root() -> Result<()> {
        // SAFETY: getuid has no preconditions.
        let uid = unsafe { libc::getuid() };
        for owner in [uid, uid.wrapping_add(1)] {
            // Unix sockets have a short path limit, including on macOS.
            let sandbox = tempfile::tempdir_in("/tmp")?;
            fs::create_dir(sandbox.path().join("state"))?;
            install(sandbox.path(), &owner.to_string())?;
            let publisher = Publisher::start(sandbox.path())?;
            publisher.publish(&Snapshot {
                state: "running".into(),
                name: Some("test".into()),
                ..Snapshot::default()
            })?;
            let result = read(sandbox.path());
            if owner == uid || uid == 0 {
                assert_eq!(result?.name.as_deref(), Some("test"));
            } else {
                assert!(result.is_err());
            }
        }
        Ok(())
    }
}
