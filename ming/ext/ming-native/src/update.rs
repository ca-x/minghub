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
#[cfg(test)]
mod tests {
    use super::*;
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
