use crate::{console::Console, link};
use anyhow::{Context, Result, ensure};
use easytier::{
    instance::factory::{NativeInstanceManager, native_instance_manager_with_runtime},
    proto::rpc::standalone::runtime_rpc_dialer,
    web_client::WebClient,
};
use serde_json::{Value, json};
use std::sync::Arc;
use uuid::Uuid;

struct Active {
    client: WebClient,
    manager: Arc<NativeInstanceManager>,
    endpoint: String,
    #[cfg(target_os = "android")]
    attached: Option<(Value, std::os::fd::OwnedFd)>,
}
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    #[serde(skip)]
    active: Option<Active>,
    #[serde(skip)]
    #[cfg(feature = "gui")]
    remember: bool,
    console: Console,
    saved: Option<(String, String)>,
}
pub fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().context("invalid")
}

impl State {
    #[cfg(feature = "gui")]
    pub async fn dispatch(&mut self, action: &str, args: &Value) -> Result<Value> {
        match action {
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
            "logout" if self.remember => {
                crate::vault::write(None).context("vault")?;
            }
            _ => {}
        }
        let old_refresh = self.console.refresh.clone();
        let result = self.run(action, args).await;
        if self.remember
            && (old_refresh != self.console.refresh
                || matches!(action, "connect" | "register" | "poll") && result.is_ok())
        {
            self.persist()?;
        }
        result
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
        #[cfg(all(target_os = "ios", feature = "gui"))]
        crate::ios::command(json!({"stop":true})).await?;
        if let Some(active) = self.active.take() {
            drop(active.client);
            #[cfg(target_os = "android")]
            let _ = crate::android::stop();
            active.manager.retain_network_instances(&[]).await?;
        }
        Ok(())
    }
    async fn start(&mut self, addr: (String, String), args: &Value) -> Result<Value> {
        let (endpoint, token) = link::parse(&format!("{}/{}", addr.0, addr.1))?;
        ensure!(endpoint.starts_with("tcp://"), "invalid");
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
            let client = WebClient::new(
                runtime_rpc_dialer(endpoint.parse()?),
                &token,
                machine,
                name,
                true,
                manager.clone(),
                None,
            );
            self.saved = Some((endpoint.clone(), token));
            self.active = Some(Active {
                client,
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
        let Some(active) = &mut self.active else {
            return Ok(json!({"state":"offline","saved":self.saved.is_some()}));
        };
        #[cfg(target_os = "android")]
        if !crate::android::available()? {
            self.stop().await?;
            return Ok(json!({"state":"offline","saved":true}));
        }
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
            let routes=info.routes.into_iter().map(|r|json!({"host":r.hostname,"ip":r.ipv4_addr.map(|ip|ip.to_string()),"subnets":r.proxy_cidrs})).collect::<Vec<_>>();
            rows.push(json!({"id":id.to_string(),"ip":ip,"running":info.running && info.error_msg.is_none(),"rx":rx,"tx":tx,"latency":latency,"routes":routes}));
        }
        let state = if !active.client.is_connected() {
            "connecting"
        } else if rows.is_empty() {
            "waiting"
        } else if rows.iter().all(|r| r["running"] == true) {
            "running"
        } else {
            "fault"
        };
        let result = json!({"state":state,"endpoint":active.endpoint,"rows":rows});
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
        if matches!(action, "connect" | "register" | "resume") {
            crate::android::consent().await?
        }
        match action {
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
            _ => self.console.call(action, args).await,
        }
    }
}
