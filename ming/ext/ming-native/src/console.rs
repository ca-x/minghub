use crate::{engine::field, link};
use anyhow::{Context, Result, bail, ensure};
use reqwest::{Client, Method, redirect::Policy};
use serde_json::{Value, json};
use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Console {
    base: String,
    #[serde(skip)]
    code: String,
    #[serde(skip)]
    access: String,
    pub(super) refresh: String,
    #[serde(skip)]
    deadline: Option<Instant>,
    tenant: String,
    key: String,
    #[serde(default)]
    binding: String,
}

fn http() -> Result<Client> {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    if let Some(client) = CLIENT.get() {
        return Ok(client.clone());
    }
    let client = Client::builder()
        .timeout(Duration::from_secs(12))
        .redirect(Policy::none())
        .build()?;
    Ok(CLIENT.get_or_init(|| client).clone())
}
fn segment(s: &str) -> Result<String> {
    ensure!(!s.is_empty() && !matches!(s, "." | ".."), "invalid");
    Ok(url::form_urlencoded::byte_serialize(s.as_bytes())
        .collect::<String>()
        .replace('+', "%20"))
}
impl Console {
    pub fn registered(&self, token: &str) -> bool {
        use sha2::{Digest, Sha256};
        !self.key.is_empty() && self.binding == format!("{:x}", Sha256::digest(token.as_bytes()))
    }
    pub async fn redeem(&self, hub: &str, code: &str) -> Result<Value> {
        let r = http()?
            .post(format!("{hub}/api/ming/redeem"))
            .json(&json!({"code":code}))
            .send()
            .await?;
        ensure!(r.status().as_u16() != 410, "expired");
        Ok(r.error_for_status()?.json().await?)
    }
    async fn token(&mut self, refresh: bool) -> Result<()> {
        let (path, form) = if refresh {
            ("refresh", vec![("refresh_token", self.refresh.as_str())])
        } else {
            (
                "token",
                vec![
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                    ("device_code", &self.code),
                ],
            )
        };
        let data: Value = http()?
            .post(format!("{}/auth/device/{path}", self.base))
            .form(&form)
            .send()
            .await?
            .json()
            .await?;
        match data["error"].as_str() {
            Some("authorization_pending") => bail!("pending"),
            Some("access_denied") => bail!("denied"),
            Some("invalid_grant") if refresh => bail!("sessionExpired"),
            Some("expired_token") => bail!("expired"),
            Some("server_error" | "temporarily_unavailable") => bail!("failed"),
            Some(_) => bail!("login"),
            _ => {}
        }
        self.access = field(&data, "access_token")?.into();
        self.refresh = field(&data, "refresh_token")?.into();
        self.deadline = Some(
            Instant::now()
                + Duration::from_secs(
                    data["expires_in"].as_u64().unwrap_or(300).clamp(30, 86400) - 20,
                ),
        );
        Ok(())
    }
    async fn api(&mut self, method: Method, path: &str, body: Value) -> Result<Value> {
        ensure!(!self.access.is_empty() || !self.refresh.is_empty(), "login");
        if self.deadline.is_none_or(|t| t <= Instant::now()) {
            self.token(true).await?
        }
        let client = http()?;
        let url = format!("{}/{}", self.base, path);
        let request = |access: &str| {
            let req = client.request(method.clone(), &url).bearer_auth(access);
            if body.is_null() { req } else { req.json(&body) }
        };
        let mut res = request(&self.access).send().await?;
        if res.status().as_u16() == 401 && !self.refresh.is_empty() {
            // Hub access tokens are short-lived and may be lost at server restart.
            self.token(true).await?;
            res = request(&self.access).send().await?;
        }
        ensure!(res.status().as_u16() != 409, "conflict");
        ensure!(
            res.status().as_u16() != 422 || body["ipv4_cidr"].is_null(),
            "badCidr"
        );
        ensure!(res.status().as_u16() != 401, "login");
        ensure!(res.status().as_u16() != 403, "denied");
        ensure!(res.status().as_u16() != 507, "fileCapacity");
        if res.status().as_u16() == 404 && body["op"] == "complete" {
            return Ok(json!({}));
        }
        Ok(res.error_for_status()?.json().await?)
    }
    async fn get(&mut self, path: &str) -> Result<Value> {
        self.api(Method::GET, path, Value::Null).await
    }
    pub async fn register(&mut self, args: &Value) -> Result<(String, String)> {
        let release = self.get("releases/latest").await?;
        let endpoint = field(&release, "web_config_server_url")?;
        let key = self
            .api(
                Method::POST,
                &format!("tenants/{}/device-enrollment-keys", self.tenant),
                json!({"display_name":format!("ming-{}",field(args,"machine")?)}),
            )
            .await?;
        self.key = field(&key["enrollment_key"], "id")?.into();
        use sha2::{Digest, Sha256};
        let token = field(&key, "bootstrap_token")?;
        self.binding = format!("{:x}", Sha256::digest(token.as_bytes()));
        Ok((endpoint.into(), token.into()))
    }
    pub async fn call(&mut self, action: &str, args: &Value) -> Result<Value> {
        let tenant = format!("tenants/{}", self.tenant);
        let networks = format!("{tenant}/networks");
        match action {
            "login" => {
                let origin = link::hub(field(args, "hub")?)?;
                let base = format!("{origin}/api/v1");
                let data: Value = http()?
                    .post(format!("{base}/auth/device"))
                    .send()
                    .await?
                    .error_for_status()?
                    .json()
                    .await?;
                let uri = field(&data, "verification_uri_complete")?;
                ensure!(uri.starts_with(&format!("{origin}/?device=")), "invalid");
                *self = Self {
                    base,
                    code: field(&data, "device_code")?.into(),
                    ..Default::default()
                };
                Ok(
                    json!({"url":uri,"code":data["user_code"],"interval":data["interval"],"ttl":data["expires_in"]}),
                )
            }
            "poll" => {
                if self.access.is_empty() && self.refresh.is_empty() {
                    self.token(false).await?
                }
                let me = self.get("auth/me").await?;
                self.tenant = segment(field(&me["tenants"][0], "id")?)?;
                Ok(me)
            }
            "telemetry" => {
                // A report must never refresh credentials or replay a session.
                ensure!(
                    args["enabled"] == true
                        && !self.access.is_empty()
                        && self.deadline.is_some_and(|d| d > Instant::now()),
                    "disabled"
                );
                let report = json!({"client":if cfg!(feature="gui"){"ming"}else{"ming-cli"},"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"arch":std::env::consts::ARCH});
                http()?
                    .post(format!("{}/ming/telemetry", self.base))
                    .timeout(Duration::from_secs(3))
                    .bearer_auth(&self.access)
                    .json(&report)
                    .send()
                    .await?
                    .error_for_status()?;
                Ok(json!({}))
            }
            "files"|"sharing" => self.api(Method::POST,&format!("{tenant}/{action}"),args.clone()).await,
            "devices" => self.get(&format!("{tenant}/devices")).await,
            "networks" => self.get(&networks).await,
            "create" => {
                self.api(
                    Method::POST,
                    &networks,
                    json!({"name":field(args,"network")?,"regions":["local"],"ipv4_cidr":args["cidr"].as_str().filter(|v|!v.is_empty())}),
                )
                .await
            }
            "config" => {
                self.get(&format!(
                    "{tenant}/nodes/{}/config",
                    segment(field(args, "node")?)?
                ))
                .await
            }
            "remove" => {
                self.api(
                    Method::POST,
                    &format!("{tenant}/nodes/{}/remove", segment(field(args, "node")?)?),
                    json!({}),
                )
                .await
            }
            "nodes" => {
                let id = segment(field(args, "id")?)?;
                self.get(&format!("{networks}/{id}/nodes")).await
            }
            "delete" | "detail" | "join" => {
                let net = format!("{networks}/{}", segment(field(args, "id")?)?);
                if action == "delete" {
                    return self.api(Method::DELETE, &net, Value::Null).await;
                }
                let nodes = format!("{net}/nodes");
                if action == "detail" {
                    let peers = self.get(&nodes).await?;
                    let routes = self.get(&format!("{net}/subnet-routes")).await?;
                    let local = peers
                        .as_array()
                        .context("invalid")?
                        .iter()
                        .find(|p| p["machine_id"] == args["machine"])
                        .map(|p| p["id"].clone());
                    return Ok(json!({"nodes":peers,"routes":routes["routes"],"local":local}));
                }
                if let Some(device)=args["device"].as_str().filter(|id|!id.is_empty()){
                    return self.api(Method::POST,&nodes,json!({"device_id":device})).await;
                }
                let devices = self.get(&format!("{tenant}/devices")).await?;
                let device = devices
                    .as_array()
                    .context("invalid")?
                    .iter()
                    .find(|d| {
                        d["machine_id"] == args["machine"]
                            && d["enrollment_key_id"] == self.key
                            && !self.key.is_empty()
                    })
                    .context("missingDevice")?;
                self.api(Method::POST, &nodes, json!({"device_id":device["id"]}))
                    .await
            }
            _ => bail!("invalid"),
        }
    }
}
