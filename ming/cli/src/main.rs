mod language;
use language::{message as tr, t};
mod daemon;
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
    let name =
        env::var("MING_DEVICE_NAME").unwrap_or_else(|_| format!("ming-cli-{}", env::consts::OS));
    ensure!(
        !name.trim().is_empty() && name.len() <= 100,
        tr("设备名无效", "invalid MING_DEVICE_NAME")
    );
    Ok(json!({"machine":id.to_string(),"name":name}))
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
    language::init(&mut args)?;
    let words: Vec<_> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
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
                "ming-cli [--lang zh-CN|en] [tui|check-update]\nming-cli daemon start|run [--config FILE]\nming-cli daemon status|stop\n\n{}",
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
