use crate::engine::field;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{net::Ipv4Addr, time::Duration};
use tokio::{
    net::{TcpListener, TcpStream},
    task::{JoinHandle, JoinSet},
};

pub struct Service {
    pub ip: Ipv4Addr,
    pub port: u16,
    handle: JoinHandle<()>,
}
impl Drop for Service {
    fn drop(&mut self) {
        self.handle.abort()
    }
}
impl Service {
    pub async fn start(args: &Value, status: &Value) -> Result<Self> {
        let ip = field(args, "ip")?.parse::<Ipv4Addr>()?;
        let port = field(args, "port")?.parse::<u16>()?;
        ensure!(
            port > 0 && ip.is_private() && contains(status, ip),
            "invalid"
        );
        let listener = TcpListener::bind((ip, port)).await?;
        let handle = tokio::spawn(async move {
            let mut tasks = JoinSet::new();
            loop {
                tokio::select! {
                    result=listener.accept()=>{
                        let Ok((mut inbound,peer))=result else{break};
                        let std::net::IpAddr::V4(addr)=peer.ip() else{continue};
                        if tasks.len()>=32 || addr.octets()[..3]!=ip.octets()[..3] || addr==ip{continue}
                        tasks.spawn(async move{
                            let Ok(mut outbound)=TcpStream::connect((Ipv4Addr::LOCALHOST,port)).await else{return};
                            let _=tokio::time::timeout(Duration::from_secs(3600),tokio::io::copy_bidirectional(&mut inbound,&mut outbound)).await;
                        });
                    },
                    _=tasks.join_next(),if !tasks.is_empty()=>{}
                }
            }
        });
        Ok(Self { ip, port, handle })
    }
}
pub fn contains(status: &Value, ip: Ipv4Addr) -> bool {
    status["rows"].as_array().is_some_and(|rows| {
        rows.iter().any(|r| {
            r["running"] == true
                && r["ip"].as_str().and_then(|s| s.split('/').next()) == Some(&ip.to_string())
        })
    })
}

pub async fn wifi() -> Result<Value> {
    let (program, args) = match std::env::consts::OS {
        "linux" => (
            "nmcli",
            vec![
                "-t",
                "--escape",
                "no",
                "-f",
                "ACTIVE,SSID",
                "dev",
                "wifi",
                "list",
                "--rescan",
                "no",
            ],
        ),
        "macos" => ("/usr/sbin/networksetup", vec!["-getairportnetwork", "en0"]),
        "windows" => ("netsh.exe", vec!["wlan", "show", "interfaces"]),
        _ => return Ok(Value::Null),
    };
    let mut cmd = tokio::process::Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    let output = tokio::time::timeout(
        Duration::from_secs(4),
        cmd.args(args)
            .env("LC_ALL", "C")
            .kill_on_drop(true)
            .output(),
    )
    .await??;
    ensure!(output.status.success());
    let text = String::from_utf8(output.stdout)?;
    let name = text.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        match key.trim() {
            "yes" => Some(value),
            "Current Wi-Fi Network" | "SSID" => Some(value.trim()),
            _ => None,
        }
    });
    Ok(json!({"ssid":name.filter(|s|!s.is_empty() && !s.contains("<redacted>"))}))
}
pub fn open_downloads() -> Result<Value> {
    let root = dirs::download_dir()
        .or_else(|| dirs::home_dir().map(|path| path.join("Downloads")))
        .context("missing downloads directory")?
        .join("ming");
    ensure!(root.is_dir(), "missing downloads directory");
    let viewer = if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else if cfg!(windows) {
        "explorer.exe"
    } else {
        "xdg-open"
    };
    let mut child = std::process::Command::new(viewer).arg(root).spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(json!({}))
}
pub fn remote(args: &Value) -> Result<Value> {
    let ip = field(args, "ip")?.parse::<Ipv4Addr>()?;
    ensure!(ip.is_private(), "invalid");
    let ip = ip.to_string();
    let ssh = field(args, "protocol")? == "ssh";
    let (program, params) = match (std::env::consts::OS, ssh) {
        ("windows", true) => ("wt.exe", vec!["ssh.exe".into(), ip]),
        ("windows", false) => ("mstsc.exe", vec![format!("/v:{ip}")]),
        ("macos", true) => ("/usr/bin/open", vec![format!("ssh://{ip}")]),
        ("macos", false) => (
            "/usr/bin/open",
            vec![format!("rdp://full%20address=s:{ip}")],
        ),
        ("linux", true) => ("x-terminal-emulator", vec!["-e".into(), "ssh".into(), ip]),
        ("linux", false) => ("xdg-open", vec![format!("rdp://{ip}")]),
        _ => anyhow::bail!("invalid"),
    };
    let mut child = std::process::Command::new(program)
        .args(params)
        .spawn()
        .context("failed")?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(json!({}))
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub async fn daemon(action: &str, setup: Option<Value>) -> Result<Value> {
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;
    ensure!(
        matches!(
            action,
            "status" | "inspect" | "install" | "uninstall" | "start" | "stop" | "upgrade"
        ),
        "invalid"
    );
    let path = std::env::current_exe()?.with_file_name(if cfg!(windows) {
        "ming-cli.exe"
    } else {
        "ming-cli"
    });
    let mut cmd = tokio::process::Command::new(path);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    let mut child = cmd
        .args(["--desktop-service", action])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    if let Some(mut pipe) = child.stdin.take()
        && let Some(data) = setup
    {
        pipe.write_all(data.to_string().as_bytes()).await?;
    }
    let output = tokio::time::timeout(
        Duration::from_secs(if matches!(action, "status" | "inspect") {
            5
        } else {
            120
        }),
        child.wait_with_output(),
    )
    .await??;
    ensure!(output.status.success(), "serviceFailed");
    Ok(serde_json::from_slice(&output.stdout)?)
}
