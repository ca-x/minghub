use anyhow::{Context, Result, ensure};
use url::Url;
use uuid::Uuid;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn subpath_and_secret() {
        let code = Uuid::new_v4();
        let link = format!("ming://join?v=1&hub=https%3A%2F%2Fexample.org%2Fbase&code={code}");
        assert_eq!(parse(&link).unwrap().0, "https://example.org/base");
        assert_eq!(
            parse("tcp://localhost:22020/dek_key").unwrap().0,
            "tcp://localhost:22020"
        );
        for bad in [
            link.replace("https", "http"),
            link.replace("v=1", "v=2"),
            format!("{link}&code={code}"),
            link.replace("join", "login"),
            link.replace("example", "admin@example"),
            "tcp://localhost:1/key/path".into(),
        ] {
            assert!(parse(&bad).is_err());
        }
    }
}

pub fn hub(raw: &str) -> Result<String> {
    let u = Url::parse(raw.trim())?;
    ensure!(
        u.host().is_some()
            && u.username().is_empty()
            && u.password().is_none()
            && u.query().is_none()
            && u.fragment().is_none()
            && (u.scheme() == "https"
                || (u.scheme() == "http"
                    && matches!(u.host_str(), Some("localhost" | "127.0.0.1")))),
        "invalid"
    );
    Ok(u.as_str().trim_end_matches('/').into())
}

pub fn parse(raw: &str) -> Result<(String, String)> {
    ensure!(raw.len() < 4096, "invalid");
    let mut u = Url::parse(raw.trim())?;
    ensure!(
        u.username().is_empty() && u.password().is_none() && u.fragment().is_none(),
        "invalid"
    );
    if u.scheme() == "tcp" {
        let token = u.path().strip_prefix('/').context("token")?.to_owned();
        ensure!(
            u.query().is_none()
                && u.host().is_some()
                && u.port().unwrap_or_default() > 0
                && !token.is_empty()
                && token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b)),
            "invalid"
        );
        u.set_path("");
        return Ok((u.to_string(), token));
    }
    ensure!(
        u.scheme() == "ming"
            && u.host_str() == Some("join")
            && u.port().is_none()
            && u.path().is_empty()
            && u.query_pairs().count() == 3,
        "invalid"
    );
    let get = |key: &str| {
        u.query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
            .context("missing")
    };
    ensure!(get("v")? == "1", "version");
    Ok((
        hub(&get("hub")?)?,
        Uuid::parse_str(&get("code")?)?.to_string(),
    ))
}

pub fn decode(bytes: Vec<u8>) -> Result<String> {
    ensure!(bytes.len() <= 16 * 1024 * 1024, "image");
    let img = image::load_from_memory(&bytes)?.into_luma8();
    let mut prepared = rqrr::PreparedImage::prepare(img);
    let grids = prepared.detect_grids();
    ensure!(grids.len() == 1, "qr");
    let raw = grids[0].decode()?.1;
    parse(&raw)?;
    Ok(raw)
}
