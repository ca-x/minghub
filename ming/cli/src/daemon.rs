use super::*;
use ming_native::{
    engine::State,
    snapshot::{Runtime, Snapshot},
};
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
pub fn managed_status() -> Result<Value> {
    if !running()? && service::installed() {
        return service::snapshot();
    }
    status()
}
pub fn status() -> Result<Value> {
    if !running()? {
        return Ok(json!({"state":"stopped"}));
    }
    let file = root()?.join("status.json");
    match fs::read(file) {
        Ok(data) => {
            let mut snapshot: Snapshot = serde_json::from_slice(&data)?;
            snapshot.runtime = Runtime::Temporary;
            Ok(serde_json::to_value(snapshot)?)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(if running()? {
            json!({"state":"starting","runtime":"temporary"})
        } else {
            json!({"state":"stopped"})
        }),
        Err(e) => Err(e.into()),
    }
}

pub async fn start(link: String, name: &str) -> Result<Value> {
    ensure!(!service::installed(), "serviceFailed");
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
        .env("MING_DEVICE_NAME", validate_name(name)?)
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
pub async fn shutdown() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            tokio::select! {_=term.recv()=>{},_=tokio::signal::ctrl_c()=>{}}
            return;
        }
    }
    #[cfg(windows)]
    if service::HOME.get().is_some() {
        while !service::STOP.load(std::sync::atomic::Ordering::Acquire) {
            sleep(Duration::from_millis(150)).await;
        }
        return;
    }
    let _ = tokio::signal::ctrl_c().await;
}
pub async fn serve(link: String, publisher: Option<service_status::Publisher>) -> Result<()> {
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
            let mut snapshot: Snapshot = serde_json::from_value(state.run("status", &args).await?)?;
            snapshot.name = args["name"].as_str().map(str::to_owned);
            if let Some(publisher) = &publisher {
                snapshot.runtime = Runtime::SystemService;
                snapshot.system = true;
                if let Err(error) = publisher.publish(&snapshot) {
                    eprintln!("service status unavailable: {error}");
                }
            } else {
                snapshot.runtime = Runtime::Temporary;
                snapshot.pid = Some(std::process::id());
                service::private_write(&status, &serde_json::to_vec(&snapshot)?)?;
            }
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
        ("install", _) => {
            ensure!(!running()?, "stop daemon first");
            let (config, machine, name, owner) = match rest {
                [
                    "--config",
                    path,
                    "--machine",
                    id,
                    "--device-hex",
                    encoded,
                    "--status-owner",
                    owner,
                ] => {
                    ensure!(encoded.len() <= 200, "invalidName");
                    let raw = hex::decode(encoded)?;
                    (
                        Some(*path),
                        Uuid::parse_str(id)?,
                        String::from_utf8(raw)?,
                        (*owner).to_owned(),
                    )
                }
                [] | ["--config", _] => (
                    rest.get(1).copied(),
                    Uuid::parse_str(identity()?["machine"].as_str().context("machine")?)?,
                    device_name()?,
                    service_status::installer()?,
                ),
                _ => bail!("--config FILE"),
            };
            service::install(&read_link(config)?, machine, &name, &owner)?;
        }
        ("uninstall", []) => service::control(action)?,
        ("upgrade", []) => service::upgrade().await?,
        ("start" | "stop", []) if service::installed() && !running()? => service::control(action)?,
        ("status", [] | ["--json"]) => {
            let mut snapshot = managed_status()?;
            if !io::stdout().is_terminal() || rest == ["--json"] {
                if snapshot["system"] == true && snapshot["state"] != "stopped" {
                    snapshot["connectionState"] = snapshot["state"].clone();
                    snapshot["state"] = json!("running");
                }
                println!("{snapshot}");
            } else {
                println!("{}", t(snapshot["state"].as_str().unwrap_or("unknown")));
                if let Some(name) = snapshot["name"].as_str() {
                    println!("{} · {name}", t("name"));
                }
                for row in snapshot["rows"].as_array().into_iter().flatten() {
                    if let Some(ip) = row["ip"].as_str() {
                        println!("IPv4 · {ip}");
                    }
                }
                if let Some(endpoint) = snapshot["endpoint"].as_str() {
                    println!("{} · {endpoint}", t("configServer"));
                }
                if snapshot["legacy"] == true {
                    println!("{}", t("serviceReinstallStatus"));
                }
            }
        }
        ("stop", []) => {
            if running()? {
                fs::write(root()?.join("stop"), "")?;
                for _ in 0..100 {
                    if !running()? {
                        break;
                    }
                    sleep(Duration::from_millis(100)).await
                }
                ensure!(!running()?, "{}", t("stopUnconfirmed"));
            }
        }
        ("start" | "run", _) => {
            ensure!(!service::installed(), "serviceFailed");
            let link = read_link(match rest {
                [] => None,
                ["--config", file] => Some(file),
                _ => bail!(tr("请使用 --config FILE", "expected --config FILE")),
            })?;
            if action == "run" {
                serve(link, None).await?
            } else {
                println!("{}", start(link, &device_name()?).await?)
            }
        }
        _ => bail!(tr("请查看 ming-cli --help", "see ming-cli --help")),
    }
    if io::stdout().is_terminal()
        && let Some(result) = match action {
            "install" => Some("installedService"),
            "upgrade" => Some("serviceUpgraded"),
            "stop" => Some("daemonStopped"),
            "uninstall" => Some("uninstalledService"),
            _ => None,
        }
    {
        println!("{}", t(result));
    }
    Ok(())
}
