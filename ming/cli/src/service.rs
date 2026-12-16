//! System services are explicit. Never launch a user-writable executable at boot.
use super::*;
use ming_native::snapshot::{Runtime, Snapshot};
use service_manager::ServiceStatus;
use std::{path::Path, sync::OnceLock, time::Duration};
#[cfg(windows)]
#[path = "windows_service.rs"]
mod windows;
#[cfg(unix)]
use service_manager::*;

pub static HOME: OnceLock<PathBuf> = OnceLock::new();
#[cfg(target_os = "linux")]
const DIR: &str = "/var/lib/ming-cli-service";
#[cfg(target_os = "macos")]
const DIR: &str = "/Library/Application Support/app.minghub.ming-cli";
#[cfg(windows)]
const DIR: &str = r"C:\Program Files\MingHub Network Service";

fn dir() -> PathBuf {
    PathBuf::from(DIR)
}
fn program() -> PathBuf {
    dir().join(if cfg!(windows) {
        "ming-cli.exe"
    } else {
        "ming-cli"
    })
}

#[cfg(unix)]
fn label() -> Result<ServiceLabel> {
    Ok(if cfg!(target_os = "macos") {
        "app.minghub.ming-cli"
    } else {
        "ming-cli"
    }
    .parse()?)
}
#[cfg(target_os = "linux")]
fn manager() -> impl ServiceManager {
    SystemdServiceManager::default()
}
#[cfg(target_os = "macos")]
fn manager() -> impl ServiceManager {
    LaunchdServiceManager::default()
}

#[cfg(target_os = "linux")]
const UNIT: &str = "[Unit]
Description=MingHub network client
Wants=network-online.target
After=network-online.target

[Service]
Type=exec
ExecStart=/var/lib/ming-cli-service/ming-cli --system-service
Restart=on-failure
RestartSec=8
TimeoutStopSec=20
UMask=0077
NoNewPrivileges=yes
CapabilityBoundingSet=CAP_NET_ADMIN
AmbientCapabilities=CAP_NET_ADMIN
ProtectSystem=strict
ReadWritePaths=/var/lib/ming-cli-service/state /var/lib/ming-cli-service/runtime
ProtectHome=yes

[Install]
WantedBy=multi-user.target
";
#[cfg(target_os = "macos")]
const UNIT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>Label</key><string>app.minghub.ming-cli</string>
<key>ProgramArguments</key><array><string>/Library/Application Support/app.minghub.ming-cli/ming-cli</string><string>--system-service</string></array>
<key>RunAtLoad</key><true/>
<key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
<key>ThrottleInterval</key><integer>10</integer>
</dict></plist>"#;

pub fn status() -> Result<ServiceStatus> {
    #[cfg(windows)]
    {
        windows::status()
    }
    #[cfg(unix)]
    {
        if !program().exists() {
            return Ok(ServiceStatus::NotInstalled);
        }
        #[cfg(target_os = "macos")]
        {
            // Query the system domain explicitly, including from a user session.
            let result = std::process::Command::new("/bin/launchctl")
                .args(["print", "system/app.minghub.ming-cli"])
                .output()?;
            ensure!(result.status.success(), "launchctl print failed");
            Ok(
                if String::from_utf8_lossy(&result.stdout)
                    .lines()
                    .any(|l| l.trim() == "state = running")
                {
                    ServiceStatus::Running
                } else {
                    ServiceStatus::Stopped(None)
                },
            )
        }
        #[cfg(target_os = "linux")]
        Ok(manager().status(ServiceStatusCtx { label: label()? })?)
    }
}
pub fn installed() -> bool {
    program().is_file()
}

#[cfg(target_os = "linux")]
const DEFINITION: &str = "/etc/systemd/system/ming-cli.service";
#[cfg(target_os = "macos")]
const DEFINITION: &str = "/Library/LaunchDaemons/app.minghub.ming-cli.plist";

pub fn control(action: &str) -> Result<()> {
    ensure!(
        installed() && dir().join("state/machine").is_file(),
        "missing service installation"
    );
    #[cfg(unix)]
    ensure!(
        fs::read_to_string(DEFINITION)?.contains(program().to_str().context("path")?),
        "unexpected service definition"
    );
    #[cfg(unix)]
    {
        let label = label()?;
        match action {
            "start" => manager().start(ServiceStartCtx { label })?,
            "stop" => manager().stop(ServiceStopCtx { label })?,
            "uninstall" => {
                if status()? == ServiceStatus::Running {
                    manager().stop(ServiceStopCtx {
                        label: label.clone(),
                    })?;
                }
                manager().uninstall(ServiceUninstallCtx { label })?;
            }
            _ => bail!("invalid action"),
        }
    }
    #[cfg(windows)]
    windows::control(action)?;
    if action == "uninstall" {
        cleanup()?;
    }
    Ok(())
}

fn cleanup() -> Result<()> {
    for name in [
        "connection",
        "machine",
        "wintun.dll",
        "ming-cli",
        "ming-cli.exe",
    ] {
        let path = dir().join(name);
        if path.try_exists()? {
            fs::remove_file(path)?;
        }
    }
    let state = dir().join("state");
    if state.try_exists()? {
        fs::remove_dir_all(state)?;
    }
    let runtime = dir().join("runtime");
    if runtime.try_exists()? {
        fs::remove_dir_all(runtime)?;
    }
    fs::remove_dir(dir())?;
    Ok(())
}

pub fn install(link: &str, machine: Uuid, name: &str, status_owner: &str) -> Result<()> {
    ensure!(
        ming_native::link::parse(link)?.0.starts_with("tcp://"),
        tr(
            "服务需要可复用的 TCP 接入链接",
            "A reusable TCP link is required"
        )
    );
    ensure!(!machine.is_nil(), "invalid");
    #[cfg(unix)]
    {
        ensure!(
            fs::metadata(env::current_exe()?)?.is_file()
                && std::os::unix::fs::MetadataExt::uid(&fs::metadata(
                    dir().parent().context("path")?
                )?) == 0,
            "untrusted system directory"
        );
        ensure!(
            !Path::new(DEFINITION).try_exists()?,
            "service definition already exists"
        );
        ensure!(manager().available()?, "service manager unavailable");
        #[cfg(target_os = "linux")]
        ensure!(
            manager().status(ServiceStatusCtx { label: label()? })? == ServiceStatus::NotInstalled,
            "service already installed"
        );
    }
    #[cfg(windows)]
    ensure!(
        status()? == ServiceStatus::NotInstalled,
        "service already installed"
    );
    // A fresh dedicated directory avoids following links or replacing unrelated files.
    fs::create_dir(dir()).context(tr(
        "需要管理员权限或服务已安装",
        "Administrator access required or service already installed",
    ))?;
    let staged = (|| -> Result<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir(), fs::Permissions::from_mode(0o755))?;
        }
        let state = dir().join("state");
        fs::create_dir(&state)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&state, fs::Permissions::from_mode(0o700))?;
        }
        #[cfg(windows)]
        windows::restrict(&state)?;
        private_write(&state.join("name"), validate_name(name)?.as_bytes())?;
        private_write(&state.join("connection"), link.as_bytes())?;
        private_write(&state.join("machine"), machine.to_string().as_bytes())?;
        service_status::install(&dir(), status_owner)?;
        fs::copy(env::current_exe()?, program())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(program(), fs::Permissions::from_mode(0o755))?;
        }
        #[cfg(windows)]
        fs::copy(
            env::current_exe()?.with_file_name("wintun.dll"),
            dir().join("wintun.dll"),
        )?;
        Ok(())
    })();
    if let Err(e) = staged {
        let _ = cleanup();
        return Err(e);
    }
    let registration = register();
    if let Err(e) = registration {
        #[cfg(unix)]
        if fs::read_to_string(DEFINITION).is_ok_and(|s| s == UNIT) {
            let _ = manager().uninstall(ServiceUninstallCtx { label: label()? });
            if fs::read_to_string(DEFINITION).is_ok_and(|s| s == UNIT) {
                fs::remove_file(DEFINITION)?;
            }
        }
        cleanup()?;
        return Err(e);
    }
    #[cfg(not(target_os = "macos"))]
    if let Err(e) = control("start") {
        let _ = control("uninstall");
        return Err(e);
    }
    Ok(())
}

fn register() -> Result<()> {
    #[cfg(unix)]
    manager().install(ServiceInstallCtx {
        label: label()?,
        program: program(),
        args: vec!["--system-service".into()],
        contents: Some(UNIT.into()),
        username: None,
        working_directory: None,
        environment: None,
        autostart: true,
        disable_restart_on_failure: false,
    })?;
    #[cfg(windows)]
    windows::install()?;

    Ok(())
}

pub fn private_write(file: &Path, bytes: &[u8]) -> Result<()> {
    let mut options = atomic_write_file::AtomicWriteFile::options();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut out = options.open(file)?;
    out.write_all(bytes)?;
    out.commit()?;
    Ok(())
}

pub async fn run() -> Result<()> {
    #[cfg(windows)]
    {
        windows::dispatch()
    }
    #[cfg(unix)]
    serve().await
}

async fn serve() -> Result<()> {
    HOME.set(dir().join("state"))
        .map_err(|_| anyhow::anyhow!("already started"))?;
    let link = read_link(Some(root()?.join("connection").to_str().context("config")?))?;
    let endpoint = ming_native::link::parse(&link)?.0;
    let publisher = service_status::Publisher::start(&dir())?;
    publisher.publish(&Snapshot {
        runtime: Runtime::SystemService,
        state: "connecting".into(),
        name: Some(device_name()?),
        endpoint: Some(endpoint.clone()),
        system: true,
        saved: true,
        ..Snapshot::default()
    })?;
    let url = url::Url::parse(&endpoint)?;
    let host = url.host_str().context("host")?.trim_matches(['[', ']']);
    let port = url.port().context("port")?;
    // Network targets do not guarantee a usable route or working DNS.
    loop {
        if tokio::time::timeout(
            Duration::from_secs(5),
            tokio::net::TcpStream::connect((host, port)),
        )
        .await
        .is_ok_and(|r| r.is_ok())
        {
            break;
        }
        tokio::select! {
        _=daemon::shutdown()=>return Ok(()),
        _=tokio::time::sleep(Duration::from_secs(5))=>{}
        }
    }
    daemon::serve(link, Some(publisher)).await
}
#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    #[test]
    fn service_waits_for_network_and_keeps_secrets_out_of_unit() {
        assert!(UNIT.contains("After=network-online.target"));
        assert!(UNIT.contains("Wants=network-online.target"));
        assert!(UNIT.contains(&format!(
            "ExecStart={} --system-service",
            program().display()
        )));
        assert!(!UNIT.contains("tcp://"));
        assert_eq!(label().unwrap().to_script_name(), "ming-cli");
    }
}

#[cfg(windows)]
pub static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn snapshot() -> Result<Value> {
    let state = match status()? {
        ServiceStatus::Running => {
            if let Ok(status) = service_status::read(&dir()) {
                return Ok(serde_json::to_value(status)?);
            }
            "running"
        }
        ServiceStatus::Stopped(_) => "stopped",
        ServiceStatus::NotInstalled => "notInstalled",
    };
    let system = state != "notInstalled";
    Ok(serde_json::to_value(Snapshot {
        runtime: if system {
            Runtime::SystemService
        } else {
            Runtime::Foreground
        },
        state: state.into(),
        system,
        legacy: system && !dir().join("runtime").is_dir(),
        ..Snapshot::default()
    })?)
}

// Elevation is requested only by an explicit UI action. Never put a link in
// process arguments, service definitions or environment variables.
pub fn elevate(action: &str, setup: Option<(&str, Uuid, &str)>, desktop: bool) -> Result<()> {
    ensure!(
        matches!(action, "install" | "uninstall" | "start" | "stop"),
        "invalid"
    );
    let exe = env::current_exe()?;
    let mut args = vec!["daemon".to_owned(), action.to_owned()];
    let staged = if let Some((link, id, name)) = setup {
        let file = tempfile::Builder::new()
            .prefix("ming-")
            .tempfile_in(root()?)?;
        private_write(file.path(), link.as_bytes())?;
        args.extend([
            "--config".into(),
            file.path().to_str().context("path")?.to_owned(),
            "--machine".into(),
            id.to_string(),
            "--device-hex".into(),
            hex::encode(validate_name(name)?),
            "--status-owner".into(),
            service_status::installer()?,
        ]);
        Some(file)
    } else {
        None
    };
    #[cfg(target_os = "linux")]
    if desktop {
        let ok = std::process::Command::new("/usr/bin/pkexec")
            .arg(exe)
            .args(args)
            .status()?
            .success();
        ensure!(ok, "authorization failed");
        return Ok(());
    }
    let result = runas::Command::new(exe).args(&args).gui(desktop).status()?;
    drop(staged);
    ensure!(result.success(), "authorization failed");
    Ok(())
}
