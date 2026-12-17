//! The server owns releases/latest, so only accept stable, versioned ming tags.
use anyhow::{Result, ensure};
use semver::Version;
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;

fn client_builder() -> Result<reqwest::ClientBuilder> {
    let builder = reqwest::Client::builder();
    if has_environment_proxy() {
        return Ok(builder);
    }
    #[cfg(target_os = "windows")]
    let proxy = windows_system_proxy();
    #[cfg(target_os = "macos")]
    let proxy = macos_system_proxy();
    #[cfg(target_os = "linux")]
    let proxy = linux_system_proxy();
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    let proxy: Option<(String, Option<String>)> = None;

    let Some((url, bypass)) = proxy else {
        return Ok(builder);
    };
    let proxy = reqwest::Proxy::all(url)?;
    let proxy = if let Some(bypass) = bypass.as_deref() {
        proxy.no_proxy(reqwest::NoProxy::from_string(bypass))
    } else {
        proxy
    };
    Ok(builder.proxy(proxy))
}

fn has_environment_proxy() -> bool {
    [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ]
    .into_iter()
    .any(|key| std::env::var_os(key).is_some())
}

#[cfg(target_os = "windows")]
fn windows_system_proxy() -> Option<(String, Option<String>)> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings")
        .ok()?;
    if key.get_value::<u32, _>("ProxyEnable").ok()? == 0 {
        return None;
    }
    let configured: String = key.get_value("ProxyServer").ok()?;
    let server = configured
        .split(';')
        .find_map(|entry| {
            entry
                .split_once('=')
                .filter(|(scheme, _)| *scheme == "https")
        })
        .map(|(_, value)| value)
        .or_else(|| {
            configured
                .split(';')
                .find_map(|entry| entry.split_once('=').map(|(_, v)| v))
        })
        .unwrap_or(&configured);
    let url = proxy_url(server)?;
    let bypass = key
        .get_value::<String, _>("ProxyOverride")
        .ok()
        .map(|value| value.replace(';', ","));
    Some((url, bypass))
}

#[cfg(target_os = "macos")]
fn macos_system_proxy() -> Option<(String, Option<String>)> {
    let output = std::process::Command::new("/usr/sbin/scutil")
        .arg("--proxy")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let values: std::collections::HashMap<_, _> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.split_once(':'))
        .map(|(key, value)| (key.trim().to_owned(), value.trim().to_owned()))
        .collect();
    for (enable, host, port) in [
        ("HTTPEnable", "HTTPProxy", "HTTPPort"),
        ("HTTPSEnable", "HTTPSProxy", "HTTPSPort"),
    ] {
        if values.get(enable).is_some_and(|value| value == "1") {
            let host = values.get(host)?.trim_matches('"');
            let port = values.get(port)?.parse::<u16>().ok()?;
            return Some((format!("http://{host}:{port}"), None));
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn linux_system_proxy() -> Option<(String, Option<String>)> {
    fn setting(key: &str) -> Option<String> {
        let output = std::process::Command::new("gsettings")
            .args(["get", "org.gnome.system.proxy", key])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        Some(
            String::from_utf8_lossy(&output.stdout)
                .trim()
                .trim_matches('\'')
                .to_owned(),
        )
    }
    fn scheme_setting(scheme: &str, key: &str) -> Option<String> {
        let schema = format!("org.gnome.system.proxy.{scheme}");
        let output = std::process::Command::new("gsettings")
            .args(["get", &schema, key])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        Some(
            String::from_utf8_lossy(&output.stdout)
                .trim()
                .trim_matches('\'')
                .to_owned(),
        )
    }
    if setting("mode").as_deref() != Some("manual") {
        return None;
    }
    let host = scheme_setting("https", "host")
        .filter(|host| !host.is_empty())
        .or_else(|| scheme_setting("http", "host").filter(|host| !host.is_empty()))?;
    let port = scheme_setting("https", "port")
        .and_then(|port| port.parse::<u16>().ok())
        .filter(|port| *port != 0)
        .or_else(|| {
            scheme_setting("http", "port")
                .and_then(|port| port.parse::<u16>().ok())
                .filter(|port| *port != 0)
        })?;
    let bypass = setting("ignore-hosts").and_then(|value| {
        serde_json::from_str::<Vec<String>>(&value.replace('\'', "\""))
            .ok()
            .map(|hosts| hosts.join(","))
    });
    Some((format!("http://{host}:{port}"), bypass))
}

fn proxy_url(server: &str) -> Option<String> {
    let server = server.trim();
    if server.is_empty() {
        return None;
    }
    if server.contains("://") {
        return Some(server.to_owned());
    }
    Some(format!("http://{server}"))
}

fn update_client() -> Result<reqwest::Client> {
    Ok(client_builder()?
        .user_agent("ming-update")
        .redirect(reqwest::redirect::Policy::limited(10))
        .timeout(Duration::from_secs(60))
        .build()?)
}

/// Installs NSH's update transport while leaving package signature and digest
/// verification in NSH. NSH's signed manifest remains the source of URLs.
#[cfg(feature = "gui")]
pub(crate) fn install_transport() {
    nsh_core::runtime::set_updater_transport(|url, from, mut sink| {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| error.to_string())?;
        runtime.block_on(async move {
            let client = update_client().map_err(|error| error.to_string())?;
            download(&client, url, from, &mut sink)
                .await
                .map_err(|error| error.to_string())
        })
    });
}

async fn download(
    client: &reqwest::Client,
    url: &str,
    from: u64,
    sink: &mut dyn FnMut(u64, &[u8], Option<u64>) -> Result<(), String>,
) -> Result<()> {
    let mut request = client
        .get(url)
        .header(reqwest::header::ACCEPT_ENCODING, "identity");
    if from > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={from}-"));
    }
    let mut response = request.send().await?;
    if response.status().as_u16() == 416 {
        return Ok(());
    }
    let status = response.status();
    ensure!(status.is_success(), "update download returned {status}");
    let offset = if status == reqwest::StatusCode::PARTIAL_CONTENT {
        response
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("bytes "))
            .and_then(|value| value.split_once('-'))
            .and_then(|(start, _)| start.parse::<u64>().ok())
            .ok_or_else(|| anyhow::anyhow!("invalid update content range"))?
    } else {
        0
    };
    let total = response
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.rsplit_once('/'))
        .and_then(|(_, total)| total.parse::<u64>().ok())
        .or_else(|| response.content_length());
    let mut position = offset;
    while let Some(chunk) = response.chunk().await? {
        sink(position, &chunk, total).map_err(anyhow::Error::msg)?;
        position = position
            .checked_add(chunk.len() as u64)
            .ok_or_else(|| anyhow::anyhow!("update offset overflow"))?;
    }
    Ok(())
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
}
impl Release {
    fn version(&self) -> Option<Version> {
        if self.draft || self.prerelease {
            return None;
        }
        let v = Version::parse(self.tag_name.strip_prefix("ming-v")?).ok()?;
        (v.pre.is_empty() && v.build.is_empty()).then_some(v)
    }
}
pub async fn check() -> Result<Value> {
    let current = Version::parse(env!("CARGO_PKG_VERSION"))?;
    let client = client_builder()?
        .user_agent("ming-update")
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()?;
    let mut latest = None;
    for page in 1..=5 {
        let response = client
            .get(format!(
                "https://api.github.com/repos/ca-x/minghub/releases?per_page=100&page={page}"
            ))
            .send()
            .await?
            .error_for_status()?;
        ensure!(response.status().is_success(), "update");
        let releases: Vec<Release> = response.json().await?;
        latest = latest
            .into_iter()
            .chain(releases.iter().filter_map(Release::version))
            .max();
        if releases.len() < 100 {
            break;
        }
    }
    let Some(v) = latest.filter(|v| *v > current) else {
        return Ok(json!({"current":current.to_string()}));
    };
    Ok(
        json!({"current":current.to_string(),"version":v.to_string(),
        "url":format!("https://github.com/ca-x/minghub/releases/tag/ming-v{v}"),
        "manifest":format!("https://github.com/ca-x/minghub/releases/download/ming-v{v}/latest.json")}),
    )
}
/// Reports whether this executable name and installation can be safely updated in place.
#[cfg(feature = "gui")]
pub(crate) fn install_mode() -> &'static str {
    use std::path::Path;

    match std::env::consts::OS {
        "windows" => match std::env::current_exe() {
            Ok(exe) if windows_update_name(&exe) => "desktop",
            Ok(_) => "renamedWindows",
            Err(_) => "manual",
        },
        "linux" => {
            let Ok(exe) = std::env::current_exe().and_then(|exe| exe.canonicalize()) else {
                return "manual";
            };
            let sandboxed = ["FLATPAK_ID", "SNAP", "APPIMAGE"]
                .into_iter()
                .any(|key| std::env::var_os(key).is_some());
            if sandboxed || Path::new("/.flatpak-info").exists() || !linux_portable_install(&exe) {
                "managed"
            } else {
                "desktop"
            }
        }
        "macos" => "desktop",
        _ => "manual",
    }
}

#[cfg(feature = "gui")]
fn windows_update_name(exe: &std::path::Path) -> bool {
    // NSH prefers the installed executable's exact relative path if it exists in the archive.
    exe.file_name() == Some(std::ffi::OsStr::new("ming.exe"))
}

#[cfg(feature = "gui")]
fn linux_portable_install(exe: &std::path::Path) -> bool {
    // Only complete, explicitly marked archives own a directory the updater may replace.
    ![
        "/usr",
        "/bin",
        "/sbin",
        "/opt",
        "/nix",
        "/snap",
        "/var/lib/flatpak",
    ]
    .into_iter()
    .any(|root| exe.starts_with(root))
        && exe
            .parent()
            .and_then(|root| std::fs::read(root.join(".ming-portable")).ok())
            .is_some_and(|marker| marker == b"app.minghub.ming\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "gui")]
    #[test]
    fn windows_updates_require_the_exact_packaged_name() {
        use std::path::Path;
        assert!(windows_update_name(Path::new("installed/ming.exe")));
        assert!(!windows_update_name(Path::new("installed/Custom Ming.exe")));
        assert!(!windows_update_name(Path::new("installed/MING.EXE")));
    }

    #[cfg(feature = "gui")]
    #[test]
    fn linux_updates_require_a_complete_portable_installation() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let exe = dir.path().join("ming");
        assert!(!linux_portable_install(&exe));
        std::fs::write(dir.path().join(".ming-portable"), b"app.minghub.ming\n")?;
        assert!(linux_portable_install(&exe));
        assert!(!linux_portable_install(std::path::Path::new(
            "/usr/bin/ming"
        )));
        Ok(())
    }

    #[test]
    fn selects_client_releases_numerically() {
        let mut v = Release {
            tag_name: String::new(),
            draft: false,
            prerelease: false,
        };
        let best = [
            "v90.0.0",
            "ming-v0.9.0",
            "ming-v0.10.0",
            "ming-v1.0.0-beta.1",
            "ming-v9.0.0+test",
            "ming-v1.2.3/other",
        ]
        .into_iter()
        .filter_map(|tag| {
            v.tag_name = tag.into();
            v.version()
        })
        .max()
        .unwrap();
        assert_eq!(best.to_string(), "0.10.0");
        v.tag_name = "ming-v2.0.0".into();
        v.draft = true;
        assert!(v.version().is_none());
        v.draft = false;
        v.prerelease = true;
        assert!(v.version().is_none());
    }

    #[test]
    fn proxy_urls_accept_hosts_and_explicit_schemes() {
        assert_eq!(
            proxy_url("proxy.example:8080").as_deref(),
            Some("http://proxy.example:8080")
        );
        assert_eq!(
            proxy_url("http://proxy.example:8080").as_deref(),
            Some("http://proxy.example:8080")
        );
        assert_eq!(proxy_url(" "), None);
    }

    #[tokio::test]
    async fn updater_download_preserves_range_offsets_and_total() -> Result<()> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await?;
            let mut request = vec![0; 1024];
            let size = socket.read(&mut request).await?;
            let request = String::from_utf8_lossy(&request[..size]);
            anyhow::ensure!(
                request.contains("range: bytes=3-\r\n") || request.contains("Range: bytes=3-\r\n")
            );
            socket.write_all(b"HTTP/1.1 206 Partial Content\r\ncontent-range: bytes 3-5/6\r\ncontent-length: 3\r\nconnection: close\r\n\r\ndef").await?;
            anyhow::Ok(())
        });
        let client = reqwest::Client::builder().no_proxy().build()?;
        let mut chunks = Vec::new();
        download(
            &client,
            &format!("http://{address}/update"),
            3,
            &mut |offset, bytes, total| {
                chunks.push((offset, bytes.to_vec(), total));
                Ok(())
            },
        )
        .await?;
        server.await??;
        assert_eq!(chunks, vec![(3, b"def".to_vec(), Some(6))]);
        Ok(())
    }
}
