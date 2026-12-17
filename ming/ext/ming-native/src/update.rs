//! The server owns releases/latest, so only accept stable, versioned ming tags.
use anyhow::{Result, ensure};
use semver::Version;
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;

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
    let client = reqwest::Client::builder()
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
}
