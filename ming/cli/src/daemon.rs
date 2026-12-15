use super::*;
use ming_native::engine::State;
use std::{
    fs::OpenOptions,
    process::{Command, Stdio},
    time::Duration,
};
use tokio::time::sleep;

// Both a foreground TUI and the detached daemon use the same installation ID.
pub fn connection_lock() -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root()?.join("connection.lock"))?;
    file.try_lock()
        .context(tr("本机已有连接", "Device already in use"))?;
    Ok(file)
}
fn lock() -> Result<File> {
    Ok(OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root()?.join("daemon.lock"))?)
}
pub fn running() -> Result<bool> {
    match lock()?.try_lock() {
        Ok(()) => Ok(false),
        Err(fs::TryLockError::WouldBlock) => Ok(true),
        Err(e) => Err(e.into()),
    }
}
pub fn status() -> Result<Value> {
    if !running()? {
        return Ok(json!({"state":"stopped"}));
    }
    let file = root()?.join("status.json");
    match fs::read(file) {
        Ok(data) => Ok(serde_json::from_slice(&data)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            Ok(json!({"state":if running()? {"starting"} else {"stopped"}}))
        }
        Err(e) => Err(e.into()),
    }
}

pub async fn start(link: String) -> Result<Value> {
    ensure!(!running()?, tr("后台服务已在运行", "already running"));
    let mut cmd = Command::new(env::current_exe()?);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: setsid is async-signal-safe and allocates nothing after fork.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() == -1 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(())
                }
            });
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .args(["daemon", "run"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    child
        .stdin
        .take()
        .context(tr("标准输入不可用", "stdin unavailable"))?
        .write_all(link.as_bytes())?;
    for _ in 0..160 {
        if child.try_wait()?.is_some() {
            bail!(tr(
                "启动失败，请使用 daemon run 查看原因",
                "startup failed. Run daemon run for diagnostics"
            ))
        }
        let snapshot = status()?;
        if snapshot["pid"] == child.id() {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            return Ok(snapshot);
        }
        sleep(Duration::from_millis(100)).await;
    }
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    bail!(tr(
        "尚未确认启动，请先查看 daemon status",
        "startup not confirmed. Check daemon status before retrying"
    ))
}
async fn shutdown() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            tokio::select! {_=term.recv()=>{},_=tokio::signal::ctrl_c()=>{}}
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
async fn serve(link: String) -> Result<()> {
    let _connection = connection_lock()?;
    let guard = lock()?;
    guard
        .try_lock()
        .context(tr("后台服务已在运行", "already running"))?;
    let root = root()?;
    let status = root.join("status.json");
    let stop = root.join("stop");
    for path in [&stop, &status] {
        if path.exists() {
            fs::remove_file(path)?
        }
    }
    let mut state = State::default();
    let mut args = identity()?;
    args["input"] = Value::String(link);
    state.run("connect", &args).await.map_err(|e| {
        anyhow::anyhow!(match e.to_string().as_str() {
            "expired" => t("expired"),
            "denied" => t("denied"),
            _ => t("failed"),
        })
    })?;
    args["input"] = Value::Null;
    let signal = shutdown();
    tokio::pin!(signal);
    let result: Result<()> = async {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            tokio::select! {_=&mut signal=>break, _=tick.tick()=>{}}
            if stop.exists() {
                break;
            }
            let mut info = state.run("status", &args).await?;
            info["pid"] = json!(std::process::id());
            let tmp = root.join("next.json");
            fs::write(&tmp, serde_json::to_vec(&info)?)?;
            fs::rename(tmp, &status)?;
        }
        Ok(())
    }
    .await;
    state.run("disconnect", &args).await?;
    let _ = fs::remove_file(status);
    let _ = fs::remove_file(stop);
    result
}
pub async fn command(action: &str, rest: &[&str]) -> Result<()> {
    match (action, rest) {
        ("status", []) => println!("{}", status()?),
        ("stop", []) => {
            if running()? {
                fs::write(root()?.join("stop"), "")?;
                for _ in 0..100 {
                    if !running()? {
                        return Ok(());
                    }
                    sleep(Duration::from_millis(100)).await
                }
                bail!(tr("未确认停止", "shutdown not confirmed"))
            }
        }
        ("start" | "run", _) => {
            let link = read_link(match rest {
                [] => None,
                ["--config", file] => Some(file),
                _ => bail!(tr("请使用 --config FILE", "expected --config FILE")),
            })?;
            if action == "run" {
                serve(link).await?
            } else {
                println!("{}", start(link).await?)
            }
        }
        _ => bail!(tr("请查看 ming-cli --help", "see ming-cli --help")),
    }
    Ok(())
}
