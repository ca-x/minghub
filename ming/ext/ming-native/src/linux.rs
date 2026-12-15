//! Session-scoped TUN authorization. Only the headless network process gets
//! CAP_NET_ADMIN. The token travels over stdin, never in argv or unit metadata.
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdout, Command},
    time::timeout,
};

fn field<'a>(status: &'a str, key: &str) -> Option<&'a str> {
    status
        .lines()
        .find_map(|s| s.strip_prefix(key))?
        .split_whitespace()
        .next()
}
fn admin(status: &str) -> bool {
    field(status, "CapEff:")
        .and_then(|s| u64::from_str_radix(s, 16).ok())
        .is_some_and(|caps| caps & (1 << 12) != 0)
}
pub(crate) fn needs_permission() -> bool {
    !admin(&std::fs::read_to_string("/proc/self/status").unwrap_or_default())
}
pub(crate) struct Worker {
    child: Child,
    replies: Lines<BufReader<ChildStdout>>,
}
impl Worker {
    pub async fn launch() -> Result<Self> {
        let status = std::fs::read_to_string("/proc/self/status")?;
        let uid = field(&status, "Uid:").context("uid")?.parse::<u32>()?;
        let gid = field(&status, "Gid:").context("gid")?.parse::<u32>()?;
        ensure!(uid != 0 && gid != 0, "unprivileged session required");
        let exe = std::env::current_exe()?;
        #[cfg(feature = "gui")]
        let exe = exe.with_file_name("ming-cli");
        ensure!(exe.is_file(), "missing worker");
        let mut child = Command::new("/usr/bin/systemd-run")
            .args([
                "--system",
                "--quiet",
                "--collect",
                "--wait",
                "--pipe",
                "--service-type=exec",
                "--description=ming VPN (CAP_NET_ADMIN)",
                "--property=AmbientCapabilities=CAP_NET_ADMIN",
                "--property=CapabilityBoundingSet=CAP_NET_ADMIN",
                "--property=NoNewPrivileges=yes",
            ])
            .arg(format!("--uid={uid}"))
            .arg(format!("--gid={gid}"))
            .arg("--")
            .arg(exe)
            .arg("--tun-worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let mut replies = BufReader::new(child.stdout.take().context("stdout")?).lines();
        ensure!(
            timeout(Duration::from_secs(90), replies.next_line())
                .await??
                .as_deref()
                == Some("ready"),
            "authorization failed"
        );
        Ok(Self { child, replies })
    }
    pub async fn request(&mut self, args: &Value) -> Result<Value> {
        timeout(Duration::from_secs(12), async {
            let input = self.child.stdin.as_mut().context("worker closed")?;
            input.write_all(format!("{args}\n").as_bytes()).await?;
            let line = self.replies.next_line().await?.context("worker closed")?;
            Ok(serde_json::from_str(&line)?)
        })
        .await?
    }
    pub async fn stop(mut self) {
        self.child.stdin.take();
        let _ = timeout(Duration::from_secs(5), self.child.wait()).await;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn effective_capability_is_required() {
        assert!(admin("Uid:\t1000\t1000\nCapEff:\t0000000000001000\n"));
        assert!(!admin("CapPrm:\t1000\nCapEff:\t2000"));
        assert!(!admin(""));
    }
}
