mod language;
mod session;
use language::{message as tr, t};
mod daemon;
mod service;
mod service_status;
mod tui;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    env,
    fs::{self, File},
    io::{self, IsTerminal, Read, Write},
    path::PathBuf,
};
use uuid::Uuid;

fn root() -> Result<PathBuf> {
    if let Some(path) = service::HOME.get() {
        return Ok(path.clone());
    }
    let path = env::var_os("MING_CLI_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::data_local_dir().map(|p| p.join("ming-cli")))
        .context(tr("找不到数据目录", "no data directory"))?;
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(&path)?;
    Ok(path)
}
fn identity() -> Result<Value> {
    let file = root()?.join("machine");
    let id = match File::create_new(&file) {
        Ok(mut f) => {
            let id = Uuid::new_v4();
            writeln!(f, "{id}")?;
            id
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            Uuid::parse_str(fs::read_to_string(file)?.trim())?
        }
        Err(e) => return Err(e.into()),
    };
    let name = device_name()?;
    Ok(json!({"machine":id.to_string(),"name":name}))
}
static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();

fn validate_name(value: &str) -> Result<&str> {
    let name = value.trim();
    ensure!(
        !name.is_empty() && name.len() <= 100 && !name.chars().any(char::is_control),
        "invalidName"
    );
    Ok(name)
}

fn device_name() -> Result<String> {
    let stored = fs::read_to_string(root()?.join("name")).ok();
    let name = if service::HOME.get().is_some() {
        stored.context("missing service name")?
    } else {
        NAME.get()
            .cloned()
            .or_else(|| env::var("MING_DEVICE_NAME").ok())
            .or(stored)
            .or_else(|| {
                gethostname::gethostname()
                    .into_string()
                    .ok()
                    .filter(|hostname| validate_name(hostname).is_ok())
            })
            .unwrap_or_else(|| env::consts::OS.into())
    };
    Ok(validate_name(&name)?.to_owned())
}
fn read_link(path: Option<&str>) -> Result<String> {
    let mut data = String::new();
    if let Some(path) = path {
        let f = File::open(path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            ensure!(
                f.metadata()?.permissions().mode() & 0o077 == 0,
                tr(
                    "请将配置文件权限设为 0600",
                    "restrict config permissions to 0600"
                )
            );
        }
        f.take(4097).read_to_string(&mut data)?;
    } else {
        ensure!(
            !io::stdin().is_terminal(),
            tr(
                "请从标准输入提供链接或使用 --config FILE",
                "pipe a setup link on stdin or use --config FILE"
            )
        );
        io::stdin().take(4097).read_to_string(&mut data)?;
    }
    ensure!(
        data.len() <= 4096,
        tr("接入链接过长", "setup link too long")
    );
    ming_native::link::parse(&data)
        .map_err(|_| anyhow::anyhow!(tr("接入链接无效", "invalid setup link")))?;
    Ok(data.trim().into())
}

async fn check_update() -> Result<String> {
    let result = ming_native::update::check()
        .await
        .map_err(|_| anyhow::anyhow!("{}", t("updateFailed")))?;
    Ok(if let Some(version) = result["version"].as_str() {
        format!(
            "{} {version}\n{}",
            t("available"),
            result["url"].as_str().context("url")?
        )
    } else {
        t("current").into()
    })
}

#[tokio::main]
async fn main() -> Result<()> {
    let mut args: Vec<_> = env::args().skip(1).collect();
    if let Some(index) = args.iter().position(|v| v == "--name") {
        ensure!(index + 1 < args.len(), "--name NAME");
        let value = args.remove(index + 1);
        args.remove(index);
        let name = validate_name(&value).map_err(|_| anyhow::anyhow!("invalid --name"))?;
        let _ = NAME.set(name.to_owned());
    }
    language::init(&mut args)?;
    let words: Vec<_> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["--desktop-service", op] => {
            if *op == "install" {
                let mut bytes = Vec::new();
                io::stdin().take(8192).read_to_end(&mut bytes)?;
                let setup: Value = serde_json::from_slice(&bytes)?;
                let link = setup["input"].as_str().context("invalid")?;
                ensure!(
                    ming_native::link::parse(link)?.0.starts_with("tcp://"),
                    "invalid"
                );
                let id = Uuid::parse_str(setup["machine"].as_str().context("machine")?)?;
                service::elevate(
                    op,
                    Some((
                        link,
                        id,
                        validate_name(setup["name"].as_str().context("invalidName")?)?,
                    )),
                    true,
                )?;
            } else if *op != "status" {
                service::elevate(op, None, true)?;
            }
            let status = if *op == "status" && daemon::running()? {
                daemon::status()?
            } else {
                service::snapshot()?
            };
            println!("{status}");
            Ok(())
        }
        ["--system-service"] => service::run().await,
        #[cfg(target_os = "linux")]
        ["--tun-worker"] => tun_worker().await,
        [] | ["tui"] => tui::run().await,
        ["check-update"] => {
            println!("{}", check_update().await?);
            Ok(())
        }
        ["--version" | "-V"] => {
            println!("ming-cli {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["help" | "-h" | "--help"] => {
            println!(
                "ming-cli [--name NAME] [--lang zh-CN|en] [tui|check-update]\nming-cli daemon start|run [--config FILE]\nming-cli daemon install [--config FILE]\nming-cli daemon uninstall|status|stop\n\n{}",
                tr(
                    "从标准输入或私有文件读取接入链接，服务管理器请用 run。",
                    "Supply a setup URL via stdin or a private file. Use run under a service manager."
                )
            );
            Ok(())
        }
        ["daemon" | "deamon", action, rest @ ..] => daemon::command(action, rest).await,
        _ => bail!(tr("请查看 ming-cli --help", "see ming-cli --help")),
    }
}

#[cfg(target_os = "linux")]
async fn tun_worker() -> Result<()> {
    use tokio::io::{AsyncBufReadExt, BufReader};
    let status = fs::read_to_string("/proc/self/status")?;
    ensure!(
        status
            .lines()
            .find_map(|l| l.strip_prefix("CapEff:"))
            .and_then(|v| u64::from_str_radix(v.trim(), 16).ok())
            == Some(1 << 12),
        "CAP_NET_ADMIN required"
    );
    println!("ready");
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let Some(line) = lines.next_line().await? else {
        return Ok(());
    };
    let setup: Value = serde_json::from_str(&line)?;
    ensure!(
        setup["input"]
            .as_str()
            .is_some_and(|s| s.starts_with("tcp://")),
        "invalid"
    );
    let mut state = ming_native::engine::State::default();
    println!("{}", state.run("connect", &setup).await?);
    while let Some(line) = lines.next_line().await? {
        ensure!(line == "null", "invalid");
        println!("{}", state.run("status", &Value::Null).await?);
    }
    state.run("disconnect", &Value::Null).await?;
    Ok(())
}
