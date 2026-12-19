use crate::{
    console::Console,
    link,
    snapshot::{Instance, Peer, Snapshot},
};
use anyhow::{Context, Result, ensure};
use easytier::{
    common::os_info::collect_device_os_info,
    instance::factory::{
        NativeInstanceFactory, NativeInstanceManager, native_instance_manager_with_runtime,
    },
    proto::rpc::standalone::runtime_rpc_dialer,
    rpc_service::logger::NativeLoggerControl,
};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::time::Instant;
use uuid::Uuid;

use easytier_core::config::toml::ConfigLoader as _;
use easytier_core::management::{UnsupportedConfigFileStorage, WebClient, WebClientConfig};

const CROSS_NETWORK_TIMEOUT: Duration = Duration::from_secs(20);

mod protocol;

fn is_cross_network(id: Uuid, name: &str) -> bool {
    id.get_version() == Some(uuid::Version::Custom)
        && id.as_bytes().starts_with(b"mhcx")
        && name.starts_with("mh_cross_")
}

// EasyTier 2.7.1 has no heartbeat field for transport features. The version
// suffix is informational to older servers and never grants access.
fn client_version() -> String {
    let mut version = format!(
        "2.7.1 ming/{}+wg,ws,wss,quic,cross-network",
        env!("CARGO_PKG_VERSION")
    );
    if cfg!(target_os = "linux")
        && std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find_map(|l| l.strip_prefix("CapEff:"))
                    .and_then(|v| u64::from_str_radix(v.trim(), 16).ok())
            })
            .is_some_and(|v| v & (1 << 13) != 0)
    {
        version.push_str(",faketcp");
    }
    version
}

fn device_expiry(token: &str) -> Option<u64> {
    let (end, nonce) = token.strip_prefix("tmp_")?.split_once('_')?;
    Uuid::parse_str(nonce).ok()?;
    end.parse().ok().filter(|time| *time > 0)
}

fn unix_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

struct Active {
    reporting: tokio::sync::watch::Sender<protocol::Reporting>,
    protocol: tokio::sync::watch::Receiver<&'static str>,
    #[cfg(target_os = "linux")]
    needs_tun: bool,
    client: Arc<tokio::sync::Mutex<Option<WebClient<NativeInstanceFactory>>>>,
    connection_watch: tokio::task::JoinHandle<()>,
    manager: Arc<NativeInstanceManager>,
    endpoint: String,
    #[cfg(target_os = "android")]
    attached: Option<(Value, std::os::fd::OwnedFd)>,
}
#[cfg(feature = "gui")]
#[derive(serde::Serialize, serde::Deserialize)]
struct ConnectionProfile {
    id: Uuid,
    label: String,
    address: (String, String),
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    #[serde(skip)]
    active: Option<Active>,
    #[cfg(target_os = "linux")]
    #[serde(skip)]
    worker: Option<crate::linux::Worker>,
    #[serde(skip)]
    #[cfg(feature = "gui")]
    remember: bool,
    #[serde(skip)]
    #[cfg(feature = "gui")]
    service: Option<crate::desktop::Service>,
    console: Console,
    saved: Option<(String, String)>,
    #[cfg(feature = "gui")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    profiles: Vec<ConnectionProfile>,
}
pub fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().context("invalid")
}

impl State {
    /// Store only the console refresh capability, independent of the overlay link.
    #[cfg(not(feature = "gui"))]
    pub fn console_session(&self) -> Result<Option<String>> {
        if self.console.refresh.is_empty() {
            return Ok(None);
        }
        Ok(Some(serde_json::to_string(&self.console)?))
    }

    #[cfg(not(feature = "gui"))]
    pub fn restore_console(&mut self, data: &str) -> Result<()> {
        let console: Console = serde_json::from_str(data)?;
        ensure!(!console.refresh.is_empty(), "invalid");
        self.console = console;
        Ok(())
    }

    /// Export only the resolved TCP setup for an explicit local handoff.
    #[cfg(not(feature = "gui"))]
    pub fn connection_link(&self) -> Result<String> {
        let (address, token) = self.saved.as_ref().context("invalid")?;
        Ok(format!("{address}/{token}"))
    }

    #[cfg(feature = "gui")]
    pub async fn dispatch(&mut self, action: &str, args: &Value) -> Result<Value> {
        let remember = self.remember;
        match action {
            #[cfg(any(target_os = "linux", target_os = "macos", windows))]
            "daemon" => {
                let op = field(args, "op")?;
                if op == "install" {
                    let (endpoint, token) = self.saved.as_ref().context("invalid")?;
                    let setup = json!({"machine":field(args,"machine")?,"name":field(args,"name")?,"input":format!("{endpoint}/{token}")});
                    let result = crate::desktop::daemon(op, Some(setup))
                        .await
                        .context("serviceFailed")?;
                    if result["system"] == true {
                        self.stop().await?;
                    }
                    return Ok(result);
                }
                return crate::desktop::daemon(op, None)
                    .await
                    .context("serviceFailed");
            }
            "wifi" => return crate::desktop::wifi().await,
            "remote" => return crate::desktop::remote(args),
            "serve" => {
                if args["stop"] == true {
                    self.service = None;
                } else {
                    let snapshot = self.status().await?;
                    self.service = Some(crate::desktop::Service::start(args, &snapshot).await?);
                }
                return self.status().await;
            }
            "menu" => {
                return Ok(
                    json!({"enabled":crate::menu::set(args["enabled"].as_bool(),args["zh"]==true)?}),
                );
            }
            #[cfg(any(target_os = "linux", target_os = "macos", windows))]
            "openDownloads" => return crate::desktop::open_downloads(),
            "stagePath" => {
                let args = args.clone();
                return tokio::task::spawn_blocking(move || crate::files::open(&args)).await?;
            }
            "receiveProgress" => return crate::files::progress(field(args, "id")?),
            "discardReceived" => {
                crate::files::discard(field(args, "id")?)?;
                return Ok(json!({}));
            }
            "clearDraft" => {
                crate::files::clear_draft()?;
                return Ok(json!({}));
            }
            "clearFiles" | "logout" => {
                crate::files::clear()?;
                if action == "clearFiles" {
                    return Ok(json!({}));
                }
                if self.remember {
                    crate::vault::write(None).context("vault")?;
                }
            }
            "restore" => {
                ensure!(self.active.is_none(), "invalid");
                if let Some(data) = crate::vault::read().context("vault")? {
                    *self = serde_json::from_str(&data).context("vault")?;
                }
                self.remember = true;
                return Ok(
                    json!({"saved":self.saved.is_some(),"account":!self.console.refresh.is_empty()}),
                );
            }
            "remember" => {
                let enabled = args["enabled"].as_bool().context("invalid")?;
                if enabled {
                    self.persist()?
                } else {
                    crate::vault::write(None).context("vault")?
                }
                self.remember = enabled;
                return Ok(json!({}));
            }
            _ => {}
        }
        let changing_connection = matches!(action, "connect" | "register" | "switchProfile");
        if changing_connection {
            self.remember_profile("");
        }
        let old_refresh = self.console.refresh.clone();
        let mut result = self.run(action, args).await;
        if let Ok(status) = result.as_mut() {
            if matches!(action, "connect" | "register") {
                self.remember_profile(args["profileLabel"].as_str().unwrap_or("").trim());
            }
            if changing_connection
                || matches!(action, "status" | "disconnect" | "resume" | "authorizeTun")
            {
                self.remember_profile("");
                self.write_profile_view(status);
            }
        }
        if action == "logout" {
            self.remember = remember;
            return result;
        }
        if self.remember
            && (old_refresh != self.console.refresh
                || (changing_connection || action == "poll") && result.is_ok())
        {
            self.persist()?;
        }
        result
    }
    #[cfg(feature = "gui")]
    fn remember_profile(&mut self, label: &str) {
        let Some(address) = self.saved.as_ref() else {
            return;
        };
        if let Some(profile) = self
            .profiles
            .iter_mut()
            .find(|profile| &profile.address == address)
        {
            if !label.is_empty() {
                profile.label = label.chars().take(80).collect();
            }
            return;
        }
        let label = if label.is_empty() {
            address.0.clone()
        } else {
            label.chars().take(80).collect()
        };
        self.profiles.push(ConnectionProfile {
            id: Uuid::new_v4(),
            label,
            address: address.clone(),
        });
    }

    #[cfg(feature = "gui")]
    fn write_profile_view(&self, response: &mut Value) {
        response["profiles"] =
            json!(self.profiles.iter().map(|profile| {
            json!({"id": profile.id, "label": profile.label, "endpoint": profile.address.0})
        }).collect::<Vec<_>>());
        response["selectedProfile"] = json!(
            self.profiles
                .iter()
                .find(|profile| Some(&profile.address) == self.saved.as_ref())
                .map(|profile| profile.id)
        );
    }

    #[cfg(feature = "gui")]
    fn persist(&self) -> Result<()> {
        crate::vault::write(Some(&serde_json::to_string(self)?)).context("vault")
    }

    #[cfg(all(not(feature = "gui"), any(target_os = "ios", test)))]
    pub(crate) async fn attach(&self, fd: i32) -> Result<()> {
        let active = self.active.as_ref().context("vpn")?;
        #[cfg(target_os = "ios")]
        easytier::instance::factory::attach_mobile_tun_fd(&active.manager, fd, None).await?;
        #[cfg(not(target_os = "ios"))]
        let _ = (active, fd);
        Ok(())
    }
    async fn stop(&mut self) -> Result<()> {
        #[cfg(feature = "gui")]
        {
            self.service = None;
        }
        #[cfg(all(target_os = "ios", feature = "gui"))]
        crate::ios::command(json!({"stop":true})).await?;
        #[cfg(target_os = "linux")]
        if let Some(worker) = self.worker.take() {
            worker.stop().await;
        }
        if let Some(active) = self.active.take() {
            active.connection_watch.abort();
            active.client.lock().await.take();
            #[cfg(target_os = "android")]
            let _ = crate::android::stop();
            active.manager.retain_network_instances(&[]).await?;
        }
        Ok(())
    }
    async fn start(&mut self, addr: (String, String), args: &Value) -> Result<Value> {
        let (endpoint, token) = link::parse(&format!("{}/{}", addr.0, addr.1))?;
        ensure!(endpoint.starts_with("tcp://"), "invalid");
        let expires = device_expiry(&token);
        ensure!(expires.is_none_or(|end| end > unix_seconds()), "expired");
        let machine = Uuid::parse_str(field(args, "machine")?)?;
        let name = field(args, "name")?.trim();
        ensure!(!name.is_empty() && name.len() <= 100, "invalid");
        #[cfg(all(target_os = "ios", feature = "gui"))]
        {
            let result=crate::ios::command(json!({"input":format!("{endpoint}/{token}"),"machine":machine.to_string(),"name":name})).await?;
            self.saved = Some((endpoint, token));
            return Ok(result);
        }
        #[cfg(not(all(target_os = "ios", feature = "gui")))]
        {
            self.stop().await?;
            #[cfg(target_os = "android")]
            crate::android::start().await?;
            let manager = Arc::new(native_instance_manager_with_runtime(
                tokio::runtime::Handle::current(),
            ));
            let (sender, protocol) = tokio::sync::watch::channel("pending");
            let (reporting, options) = tokio::sync::watch::channel(protocol::Reporting::default());
            let client = WebClient::new(
                runtime_rpc_dialer(endpoint.parse()?),
                WebClientConfig {
                    token: token.clone(),
                    machine_id: machine,
                    hostname: name.into(),
                    secure_mode: true,
                    device_os: collect_device_os_info(),
                    easytier_version: client_version(),
                },
                manager.clone(),
                Arc::new(protocol::Hooks {
                    sender,
                    options,
                    manager: Arc::downgrade(&manager),
                }),
                Arc::new(UnsupportedConfigFileStorage),
                Arc::new(NativeLoggerControl),
            );
            // A partition can leave the overlay running after the control
            // channel is gone. Enforce the device deadline without UI polling.
            let client = Arc::new(tokio::sync::Mutex::new(Some(client)));
            let connection_watch = {
                let weak = Arc::downgrade(&client);
                let networks = Arc::downgrade(&manager);
                tokio::spawn(async move {
                    let mut disconnected_since = None;
                    loop {
                        let (Some(client), Some(manager)) = (weak.upgrade(), networks.upgrade())
                        else {
                            break;
                        };
                        let mut current = client.lock().await;
                        if expires.is_some_and(|end| unix_seconds() >= end) {
                            current.take();
                            drop(current);
                            let _ = manager.retain_network_instances(&[]).await;
                            break;
                        }
                        let Some(current_client) = current.as_ref() else {
                            break;
                        };
                        let connected = current_client.is_connected();
                        drop(current);
                        if connected {
                            disconnected_since = None;
                        } else if disconnected_since
                            .get_or_insert_with(Instant::now)
                            .elapsed()
                            >= CROSS_NETWORK_TIMEOUT
                        {
                            let expired: Vec<_> = manager
                                .instance_ids()
                                .into_iter()
                                .filter(|&id| {
                                    manager.config(id).is_some_and(|config| {
                                        is_cross_network(
                                            id,
                                            &config.get_network_identity().network_name,
                                        )
                                    })
                                })
                                .collect();
                            if !expired.is_empty() {
                                let _ = manager.delete_network_instances(expired).await;
                            }
                        }
                        drop((client, manager));
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                })
            };
            self.saved = Some((endpoint.clone(), token));
            self.active = Some(Active {
                reporting,
                protocol,
                #[cfg(target_os = "linux")]
                needs_tun: false,
                client,
                connection_watch,
                manager,
                endpoint,
                #[cfg(target_os = "android")]
                attached: None,
            });
            self.status().await
        }
    }
    #[cfg(all(target_os = "ios", feature = "gui"))]
    async fn status(&mut self) -> Result<Value> {
        let mut result = crate::ios::command(json!({})).await?;
        result["saved"] = json!(self.saved.is_some());
        Ok(result)
    }
    #[cfg(not(all(target_os = "ios", feature = "gui")))]
    async fn status(&mut self) -> Result<Value> {
        #[cfg(target_os = "linux")]
        if let Some(worker) = &mut self.worker {
            match worker.request(&Value::Null).await {
                Ok(mut result) => {
                    #[cfg(feature = "gui")]
                    if let Some(service) = &self.service {
                        result["service"] = json!(format!("{}:{}", service.ip, service.port));
                    }
                    result["authorized"] = json!(true);
                    return Ok(result);
                }
                Err(_) => {
                    self.stop().await?;
                    return Ok(json!({"state":"offline","saved":true,"errorHint":"tunDenied"}));
                }
            }
        }
        let Some(active) = &mut self.active else {
            return Ok(json!({"state":"offline","saved":self.saved.is_some()}));
        };
        #[cfg(target_os = "android")]
        if !crate::android::available()? {
            self.stop().await?;
            return Ok(json!({"state":"offline","saved":true}));
        }
        let connected = active
            .client
            .lock()
            .await
            .as_ref()
            .map(|client| client.is_connected());
        let Some(connected) = connected else {
            self.stop().await?;
            return Ok(json!({"state":"offline","saved":true,"errorHint":"expired"}));
        };
        let infos = active.manager.collect_network_infos().await?;
        #[cfg(any(target_os = "ios", target_os = "android"))]
        let tun = {
            use easytier::instance::factory::get_mobile_tun_config;
            let ids = infos.keys().copied().collect::<Vec<_>>();
            let cfg = get_mobile_tun_config(&active.manager, &ids).await;
            let config = json!({"ids":cfg.instance_ids,"addresses":cfg.addresses,"routes":cfg.routes,"dns":cfg.dns});
            #[cfg(target_os = "android")]
            if active.attached.as_ref().map(|a| &a.0) != Some(&config) {
                if cfg.addresses.is_empty() {
                    if active.attached.is_some() {
                        easytier::instance::factory::attach_mobile_tun_fd(&active.manager, 0, None)
                            .await?;
                        active.attached = None;
                    }
                } else {
                    let fd = crate::android::attach(&active.manager, &cfg)
                        .await
                        .context("vpn")?;
                    active.attached = Some((config.clone(), fd));
                }
            }
            (config, cfg.rejected)
        };
        let mut rows = vec![];
        for (id, info) in infos {
            if active.manager.config(id).is_some_and(|config| {
                is_cross_network(id, &config.get_network_identity().network_name)
            }) {
                continue;
            }
            let (mut rx, mut tx, mut latency) = (0u64, 0u64, None::<u64>);
            for stats in info
                .peers
                .iter()
                .flat_map(|p| &p.conns)
                .filter(|c| !c.is_closed)
                .filter_map(|c| c.stats.as_ref())
            {
                rx += stats.rx_bytes;
                tx += stats.tx_bytes;
                let us = stats.latency_us;
                if us > 0 {
                    latency = Some(latency.unwrap_or(us).min(us))
                }
            }
            let ip = info
                .my_node_info
                .and_then(|n| n.virtual_ipv4)
                .map(|ip| ip.to_string());
            let routes = info
                .routes
                .into_iter()
                .map(|route| {
                    let direct = info
                        .peers
                        .iter()
                        .find(|p| p.peer_id == route.peer_id)
                        .and_then(|p| {
                            let primary = p.default_conn_id.as_ref().map(ToString::to_string);
                            p.conns
                                .iter()
                                .filter(|c| !c.is_closed)
                                .max_by_key(|c| primary.as_ref() == Some(&c.conn_id))
                        });
                    Peer {
                        protocol: direct
                            .and_then(|c| c.tunnel.as_ref())
                            .map(|t| t.tunnel_type.to_uppercase()),
                        direct: direct.is_some(),
                        loss: direct.map(|c| f64::from(c.loss_rate)),
                        latency: direct.and_then(|c| c.stats.as_ref()).map(|s| s.latency_us),
                        host: route.hostname,
                        ip: route.ipv4_addr.map(|ip| ip.to_string()),
                        subnets: route.proxy_cidrs,
                    }
                })
                .collect();
            let config = active.manager.config(id);
            let network_name = config
                .as_ref()
                .map(|config| config.get_network_identity().network_name);
            let magic_dns_domain = config
                .as_ref()
                .filter(|config| config.get_flags().accept_dns)
                .and_then(|config| easytier_core::gateway::magic_dns::dns_domain(config).ok())
                .map(|domain| domain.to_string().trim_end_matches('.').to_owned());
            let magic_dns_name =
                config
                    .as_ref()
                    .zip(magic_dns_domain.as_ref())
                    .and_then(|(config, domain)| {
                        let hostname = config.get_hostname();
                        (!hostname.trim().is_empty()).then(|| format!("{hostname}.{domain}"))
                    });
            rows.push(Instance {
                id: id.to_string(),
                network_name,
                magic_dns_domain,
                ip,
                magic_dns_name,
                running: info.running && info.error_msg.is_none(),
                rx,
                tx,
                latency,
                routes,
            });
        }
        #[cfg(target_os = "linux")]
        {
            use easytier::common::config::ConfigLoader;
            let mut configs = active
                .manager
                .instance_ids()
                .into_iter()
                .filter_map(|id| active.manager.config(id))
                .peekable();
            if configs.peek().is_some() {
                active.needs_tun =
                    crate::linux::needs_permission() && configs.any(|c| !c.get_flags().no_tun);
            }
            if active.needs_tun && connected && !rows.iter().any(|r| r.running) {
                return Ok(
                    json!({"state":"tunRequired","saved":true,"endpoint":active.endpoint,"rows":rows,"tunMissing":!std::path::Path::new("/dev/net/tun").exists()}),
                );
            }
        }
        let state = if !connected {
            "connecting"
        } else if rows.is_empty() {
            "waiting"
        } else if rows.iter().all(|r| r.running) {
            "running"
        } else {
            "fault"
        };
        let mut result = serde_json::to_value(Snapshot {
            state: state.into(),
            saved: true,
            endpoint: Some(active.endpoint.clone()),
            rows,
            ..Snapshot::default()
        })?;
        result["protocol"] = json!(*active.protocol.borrow());
        result["reporting"] = json!(*active.reporting.borrow());
        #[cfg(feature = "gui")]
        let result = {
            let mut r = result;
            if let Some(service) = &self.service {
                if crate::desktop::contains(&r, service.ip) {
                    r["service"] = json!(format!("{}:{}", service.ip, service.port));
                } else {
                    self.service = None;
                }
            }
            r
        };

        #[cfg(any(target_os = "ios", target_os = "android"))]
        let result = {
            let mut result = result;
            result["tun"] = tun.0;
            if tun
                .1
                .iter()
                .any(|r| r.error != "TUN-enabled instance is not running")
            {
                result["state"] = json!("fault");
            }
            result
        };
        Ok(result)
    }
    pub async fn run(&mut self, action: &str, args: &Value) -> Result<Value> {
        #[cfg(target_os = "android")]
        if matches!(action, "connect" | "register" | "resume" | "switchProfile") {
            crate::android::consent().await?
        }
        match action {
            #[cfg(any(target_os = "linux", target_os = "macos", windows))]
            "reporting" => {
                let active = self.active.as_ref().context("missingDevice")?;
                ensure!(*active.protocol.borrow() == "ming-v1", "invalid");
                active.reporting.send_replace(protocol::Reporting {
                    details: args["details"].as_bool().context("invalid")?,
                    load: args["load"].as_bool().context("invalid")?,
                });
                self.status().await
            }
            "sharing" | "files" => {
                let mut body = args.clone();
                let token = &self.saved.as_ref().context("missingDevice")?.1;
                ensure!(self.console.registered(token), "missingDevice");
                body["secret"] = json!(token);
                #[cfg(feature = "gui")]
                if body["op"] == "put" && body["chunk"].is_null() {
                    let args = args.clone();
                    let chunk =
                        tokio::task::spawn_blocking(move || crate::files::chunk(&args)).await??;
                    body["chunk"] = json!(chunk.data);
                    body["chunk_digest"] = json!(chunk.digest);
                }
                let result = self.console.call(action, &body).await?;
                #[cfg(feature = "gui")]
                if body["op"] == "list"
                    && let Some(parcels) = result.as_array()
                {
                    crate::files::discard_missing(field(args, "node")?, parcels)?;
                }
                #[cfg(feature = "gui")]
                if body["op"] == "take" && body["save"] == true {
                    let args = args.clone();
                    return tokio::task::spawn_blocking(move || {
                        crate::files::receive(&args, &result)
                    })
                    .await?;
                }
                #[cfg(feature = "gui")]
                if matches!(body["op"].as_str(), Some("complete" | "cancel")) {
                    crate::files::discard(field(args, "id")?)?;
                }
                Ok(result)
            }
            #[cfg(target_os = "linux")]
            "authorizeTun" => {
                ensure!(self.active.as_ref().is_some_and(|a| a.needs_tun), "invalid");
                let (endpoint, token) = self.saved.as_ref().context("invalid")?;
                let setup = json!({"machine":field(args,"machine")?,"name":field(args,"name")?,"input":format!("{endpoint}/{token}")});
                let mut worker = crate::linux::Worker::launch().await.context("tunDenied")?;
                self.stop().await?;
                match worker.request(&setup).await {
                    Ok(status) => {
                        self.worker = Some(worker);
                        Ok(status)
                    }
                    Err(_) => {
                        worker.stop().await;
                        self.start(self.saved.clone().context("invalid")?, args)
                            .await?;
                        anyhow::bail!("tunDenied")
                    }
                }
            }
            "connect" => {
                let mut addr = link::parse(field(args, "input")?)?;
                if !addr.0.starts_with("tcp://") {
                    let v = self.console.redeem(&addr.0, &addr.1).await?;
                    addr = (
                        field(&v, "endpoint")?.to_string(),
                        field(&v, "token")?.to_string(),
                    );
                }
                self.start(addr, args).await
            }
            "register" => {
                let addr = self.console.register(args).await?;
                self.start(addr, args).await
            }
            #[cfg(feature = "gui")]
            "switchProfile" => {
                let id = Uuid::parse_str(field(args, "id")?)?;
                let profile = self
                    .profiles
                    .iter()
                    .find(|profile| profile.id == id)
                    .context("invalid")?;
                self.start(profile.address.clone(), args).await
            }
            "resume" => {
                self.start(self.saved.clone().context("invalid")?, args)
                    .await
            }
            "status" => self.status().await,
            "disconnect" => {
                self.stop().await?;
                self.status().await
            }
            "logout" => {
                self.stop().await?;
                *self = Self::default();
                self.status().await
            }
            _ => {
                let result = self.console.call(action, args).await;
                if result
                    .as_ref()
                    .is_err_and(|error| error.to_string() == "sessionExpired")
                {
                    self.console = Console::default();
                }
                result
            }
        }
    }
}
