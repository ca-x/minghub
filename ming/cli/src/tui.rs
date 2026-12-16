use super::*;
use crossterm::{
    event::{
        self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEventKind,
        KeyModifiers,
    },
    execute,
};
use ming_native::{
    engine::State,
    link,
    snapshot::{Runtime, Snapshot},
};
use ratatui::{
    prelude::*,
    widgets::{Block, Paragraph, Tabs, Wrap},
};
use std::time::{Duration, Instant};

#[derive(Default, Clone, Copy, PartialEq)]
enum Mode {
    #[default]
    Home,
    Link,
    InstallLink,
    Confirm,
    Login,
    Network,
    Name,
    Delete,
    Stop,
    Ask(&'static str),
}
#[derive(Default)]
struct Ui {
    page: usize,
    mode: Mode,
    input: String,
    name: String,
    notice: String,
    account: String,
    rows: Vec<Value>,
    selected: usize,
    status: Value,
    daemon: Value,
    detail: Value,
    grant: Value,
    poll: Option<Instant>,
    scroll: u16,
    events: Vec<String>,
    saved: bool,
    help: bool,
    telemetry: bool,
    connection: Option<File>,
}
fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(512).collect()
}
fn value(v: &Value, k: &str) -> String {
    clean(v[k].as_str().unwrap_or("—"))
}
fn bytes(value: u64) -> String {
    for (exponent, unit) in [(4, "TiB"), (3, "GiB"), (2, "MiB"), (1, "KiB")] {
        let divisor = 1024_u64.pow(exponent);
        if value >= divisor {
            return format!("{:.1} {unit}", value as f64 / divisor as f64);
        }
    }
    format!("{value} B")
}

fn latency(value: Option<u64>) -> String {
    value.map_or_else(|| "—".into(), |us| format!("{:.1} ms", us as f64 / 1000.0))
}

impl Ui {
    fn body(&self) -> String {
        if self.help {
            return tr("1–4  切换页面    ← → / Tab / Shift+Tab  前后切换\n↑ ↓  选择网络    Enter  详情    Home / End  首尾\nE  设备名称    C  导入    R  重连    D  断开    A  网络授权\nS  保存连接    B  转后台    X  退出并清除\nI  切换语言    Esc  返回    Q  退出","1–4  Pages    ← → / Tab / Shift+Tab  Navigate\n↑ ↓  Select network    Enter  Details    Home / End  First / last\nE  Device name    C  Import    R  Reconnect    D  Disconnect    A  Authorize network\nS  Save    B  Background    X  Sign out and clear\nI  Language    Esc  Back    Q  Quit").into();
        }
        let mut text = String::new();
        match self.page {
            0 => {
                self.local_status(&mut text, &self.status);
                text.push_str(&format!("[E] {}\n", t("name")));
                if self.status["state"] == "tunRequired" {
                    if self.status["tunMissing"] == true {
                        text.push_str(t("tunMissing"));
                    } else {
                        text.push_str(t("tunHelp"));
                        text.push_str("\n[A] ");
                        text.push_str(t("authorizeTun"));
                    }
                    text.push('\n');
                }
                if self.connection.is_some() {
                    text.push_str(&format!(
                        "\n[S] {}   [B] {}   [F] {}\n",
                        t("saveLink"),
                        t("handoff"),
                        t("installService")
                    ));
                } else if self.saved {
                    text.push_str(t("savedLink"));
                    text.push('\n');
                }
                text.push_str(
                    tr("\n[C] 导入接入链接   [D] 断开   [R] 重连\n[L] 登录控制台    [X] 退出账号","\n[C] Import link   [D] Disconnect   [R] Reconnect\n[L] Sign in   [X] Sign out"),
                );
            }
            1 => {
                if self.account.is_empty() {
                    text.push_str(tr("[L] 登录 MingHub 控制台\n", "[L] Sign in to MingHub\n"))
                } else {
                    text.push_str(&format!(
                        "{}    [B] {}    [N] {}    [R] {}\n\n",
                        self.account,
                        t("register"),
                        t("create"),
                        t("refresh")
                    ));
                    for (i, net) in self.rows.iter().enumerate() {
                        text.push_str(&format!(
                            "{} {}    {}\n",
                            if self.selected == i { "▶" } else { " " },
                            value(net, "name"),
                            value(net, "ipv4_cidr")
                        ));
                    }
                    text.push_str(tr(
                        "\n[↑↓] 选择   [Enter] 详情   [J] 加入   [Delete] 删除\n",
                        "\n[↑↓] Select   [Enter] Details   [J] Join   [Delete] Delete\n",
                    ));
                    for node in self.detail["nodes"].as_array().into_iter().flatten() {
                        text.push_str(&format!(
                            "  {}   {}   {}\n",
                            value(node, "hostname"),
                            value(node, "ipv4_addr"),
                            t(&value(node, "status"))
                        ));
                    }
                    for route in self.detail["routes"].as_array().into_iter().flatten() {
                        text.push_str(&format!("  {}\n", value(route, "cidr")))
                    }
                }
            }
            2 => {
                self.local_status(&mut text, &self.daemon);
                if self.daemon["system"] == true {
                    text.push_str(&format!(
                        "{}\n{}   [U] {}\n",
                        t("systemService"),
                        if self.daemon["state"] == "stopped" {
                            format!("[S] {}", t("startService"))
                        } else {
                            format!("[D] {}", t("stopService"))
                        },
                        t("uninstall")
                    ));
                } else if self.daemon["state"] == "stopped" {
                    text.push_str(&format!("[F] {}\n", t("installService")));
                    text.push_str(tr("[S] 启动临时后台进程", "[S] Start a temporary daemon"))
                } else {
                    text.push_str(tr(
                        "\n[D] 停止服务    [R] 刷新\n退出界面后，后台服务继续运行。",
                        "\n[D] Stop    [R] Refresh\nThe daemon keeps running after you quit.",
                    ))
                }
            }
            _ => {
                text = format!(
                    "[U] {}\n[T] {} · {}\n{}\n\n{}",
                    t("updates"),
                    t("telemetry"),
                    t(if self.telemetry { "on" } else { "off" }),
                    t("reportHint"),
                    self.events
                        .iter()
                        .map(|k| t(k))
                        .collect::<Vec<_>>()
                        .join("\n")
                )
            }
        }
        if self.poll.is_some() {
            text.push_str(&format!(
                "\n\n{}  {}\n{}\n[Esc] {}",
                t("pending"),
                value(&self.grant, "code"),
                value(&self.grant, "url"),
                t("cancel")
            ))
        }
        text
    }
    fn local_status(&self, text: &mut String, value: &Value) {
        use std::fmt::Write as _;
        let Ok(snapshot) = serde_json::from_value::<Snapshot>(value.clone()) else {
            return;
        };
        let mode = match snapshot.runtime {
            Runtime::Foreground => "foreground",
            Runtime::Temporary => "localDaemon",
            Runtime::SystemService => "systemService",
        };
        let name = snapshot.name.as_deref().unwrap_or(&self.name);
        let _ = writeln!(
            text,
            "{} · {}   {}",
            t(&snapshot.state),
            t(mode),
            clean(name)
        );
        if let Some(pid) = snapshot.pid {
            let _ = writeln!(text, "PID {pid}");
        }
        if let Some(endpoint) = snapshot.endpoint {
            let _ = writeln!(text, "{}", clean(&endpoint));
        }
        if snapshot.legacy {
            let _ = writeln!(text, "{}", t("serviceReinstallStatus"));
        }
        for row in snapshot.rows {
            let _ = writeln!(
                text,
                "IPv4 {}   ↓ {}  ↑ {}   {}",
                row.ip.as_deref().unwrap_or("—"),
                bytes(row.rx),
                bytes(row.tx),
                latency(row.latency)
            );
            for peer in row.routes.into_iter().filter(|peer| peer.ip.is_some()) {
                let _ = writeln!(
                    text,
                    "  {}  {}  {}  {}  {}  {}  {}",
                    clean(&peer.host),
                    peer.ip.unwrap_or_default(),
                    t(if peer.direct { "pathDirect" } else { "pathVia" }),
                    peer.protocol.as_deref().unwrap_or("—"),
                    latency(peer.latency),
                    peer.loss
                        .map_or_else(|| "—".into(), |loss| format!("{:.1}%", loss * 100.0)),
                    clean(&peer.subnets.join(", "))
                );
            }
        }
    }
    fn render(&mut self, f: &mut Frame) {
        let width = f.area().width;
        let compact = width < 66;
        if width < 32 || f.area().height < 11 {
            f.render_widget(
                Paragraph::new(tr("请放大至 32×11", "Resize to 32×11")),
                f.area(),
            );
            return;
        }
        let pages = [t("connect"), t("networks"), t("daemon"), t("logs")];
        let heading = if compact {
            format!(" 鸣  {}/4  {}", self.page + 1, pages[self.page])
        } else {
            " 鸣 ".into()
        };
        let modal = matches!(
            self.mode,
            Mode::Confirm | Mode::Delete | Mode::Login | Mode::Network | Mode::Name | Mode::Ask(_)
        );

        let [top, body, prompt, footer] = Layout::vertical([
            Constraint::Length(if compact { 1 } else { 2 }),
            Constraint::Min(2),
            Constraint::Length(if modal {
                1
            } else if compact {
                3
            } else {
                4
            }),
            Constraint::Length(1),
        ])
        .areas(f.area());
        f.render_widget(
            Tabs::new(pages)
                .select(self.page)
                .highlight_style(Style::new().fg(Color::Black).bg(Color::Cyan).bold())
                .block(Block::default().title(heading)),
            top,
        );
        let hint = match self.mode {
            Mode::Home => self.notice.clone(),
            Mode::Ask(action) => format!(
                "{}\n{}",
                t(if action == "install" {
                    "installService"
                } else {
                    action
                }),
                t(match action {
                    "saveLink" => "saveLinkHelp",
                    "handoff" => "handoffHelp",
                    "install" => "installHelp",
                    "uninstall" => "uninstallHelp",
                    "logout" => "logoutHelp",
                    _ => "confirm",
                })
            ),
            Mode::Stop => tr(
                "确认停止后台服务？ [Y] 停止   [Esc] 取消",
                "Stop the daemon? [Y] Stop   [Esc] Cancel",
            )
            .into(),
            Mode::Link => format!(
                "{}   [Enter] {}\n{}",
                tr(
                    "粘贴 ming:// 或 tcp:// 接入链接",
                    "Paste a ming:// or tcp:// link"
                ),
                tr("预览", "Preview"),
                "•".repeat(self.input.len().min(32))
            ),
            Mode::InstallLink => format!(
                "{}\n{}   [Enter] {}\n{}",
                t("installService"),
                tr("粘贴可复用的 TCP 接入链接", "Paste a reusable TCP link"),
                tr("预览", "Preview"),
                "•".repeat(self.input.len().min(32))
            ),
            Mode::Confirm => format!(
                "{} ?\n{}",
                t("connect"),
                link::parse(&self.input).map(|p| p.0).unwrap_or_default()
            ),
            Mode::Name => format!("{}    {}\n{}▏", t("name"), self.name, self.input),
            Mode::Login => format!("{}   [Enter] {}\n{}", t("hub"), t("login"), self.input),
            Mode::Network => format!("{}   [Enter] {}\n{}", t("network"), t("create"), self.input),
            Mode::Delete => format!(
                "{} ?\n{}",
                t("delete"),
                value(&self.rows[self.selected], "name")
            ),
        };
        let (content, hint) = if modal {
            let keys = if matches!(self.mode, Mode::Confirm | Mode::Delete | Mode::Ask(_)) {
                tr("[Y] 确认   [Esc] 取消", "[Y] Confirm   [Esc] Cancel")
            } else {
                tr("[Enter] 提交   [Esc] 取消", "[Enter] Submit   [Esc] Cancel")
            };
            (hint, keys.into())
        } else {
            (self.body(), hint)
        };
        let paragraph = Paragraph::new(content)
            .wrap(Wrap { trim: false })
            .block(Block::bordered().border_style(Style::new().fg(Color::DarkGray)));
        let end = paragraph
            .line_count(body.width)
            .saturating_sub(body.height as usize)
            .min(u16::MAX as usize) as u16;
        self.scroll = if matches!(self.mode, Mode::Login | Mode::Network | Mode::Name) {
            end
        } else {
            self.scroll.min(end)
        };
        f.render_widget(paragraph.scroll((self.scroll, 0)), body);
        f.render_widget(
            Paragraph::new(hint)
                .wrap(Wrap { trim: false })
                .style(Style::new().fg(Color::Yellow)),
            prompt,
        );
        f.render_widget(
            Paragraph::new(if compact {
                tr(
                    "1–4 切页 I 语言 ? 帮助 Q 退",
                    "1-4 Pages I Language ? Help Q",
                )
            } else {
                tr(
                    " 1–4 切页  I 语言 中文 → EN  ? 帮助  Esc 取消  Q 退出",
                    " 1–4 Pages  I Language EN → ZH  ? Help  Esc Cancel  Q Quit",
                )
            })
            .fg(Color::Cyan),
            footer,
        );
    }
    fn log(&mut self, message: String) {
        self.notice = message.clone();
    }
    fn record(&mut self, key: &str) {
        self.notice = t(key).into();
        self.events.insert(0, key.into());
        self.events.truncate(100);
    }
    async fn report(&self, state: &mut State) -> Result<()> {
        if !self.telemetry || self.account.is_empty() {
            return Ok(());
        }
        let path = root()?.join("last-report");
        if fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .is_some_and(|at| at.elapsed().unwrap_or_default() < Duration::from_secs(86400))
        {
            return Ok(());
        }
        state.run("telemetry", &json!({"enabled":true})).await?;
        fs::write(path, [])?;
        Ok(())
    }
    async fn action(&mut self, state: &mut State, base: &mut Value, action: &str) -> Result<()> {
        match action {
            "updates" => {
                self.log(
                    check_update()
                        .await
                        .unwrap_or_else(|_| t("updateFailed").into()),
                );
                return Ok(());
            }
            "telemetry" => {
                let enabled = !self.telemetry;
                fs::write(root()?.join("telemetry"), if enabled { "1" } else { "0" })?;
                self.telemetry = enabled;
                self.log(format!(
                    "{} · {}",
                    t("telemetry"),
                    t(if enabled { "on" } else { "off" })
                ));
                let _ = self.report(state).await;
                return Ok(());
            }
            "rename" => {
                let input = std::mem::take(&mut self.input);
                let name = validate_name(&input)?;
                service::private_write(&root()?.join("name"), name.as_bytes())?;
                self.name = name.to_owned();
                base["name"] = json!(name);
                self.notice.clear();
                return Ok(());
            }
            "language" => {
                language::toggle()?;
                self.notice.clear();
                return Ok(());
            }
            "saveLink" => {
                service::private_write(
                    &root()?.join("connection"),
                    state.connection_link()?.as_bytes(),
                )?;
                self.saved = true;
                self.record("savedLink");
                return Ok(());
            }
            "handoff" | "install" => {
                let supplied = std::mem::take(&mut self.input);
                ensure!(
                    !daemon::running()? && !service::installed(),
                    "serviceFailed"
                );
                if action == "handoff"
                    && (self.status["authorized"] == true || self.status["state"] == "tunRequired")
                {
                    self.record("useSystem");
                    return Ok(());
                }
                let foreground = self.connection.is_some();
                let link = if action == "install" && !supplied.is_empty() {
                    supplied
                } else if foreground {
                    state.connection_link()?
                } else {
                    saved_link()?
                };
                if foreground {
                    self.status = state.run("disconnect", base).await?;
                    self.connection = None;
                }
                let result = if action == "install" {
                    elevate(
                        "install",
                        Some((
                            &link,
                            Uuid::parse_str(base["machine"].as_str().context("machine")?)?,
                            &self.name,
                        )),
                    )
                    .and_then(|_| service::snapshot())
                } else {
                    daemon::start(link, &self.name).await
                };
                match result {
                    Ok(snapshot) => {
                        self.daemon = snapshot;
                        self.page = 2;
                        self.record("daemonStarted");
                    }
                    Err(_) => {
                        if foreground && !daemon::running()? && !service::installed() {
                            self.connection = Some(daemon::connection_lock()?);
                            self.status = state.run("resume", base).await?;
                        }
                        bail!("serviceFailed");
                    }
                }
                return Ok(());
            }
            "startService" | "stopService" | "uninstall" => {
                let op = match action {
                    "startService" => "start",
                    "stopService" => "stop",
                    _ => "uninstall",
                };
                if op == "start" && self.connection.is_some() {
                    self.record("disconnectFirst");
                    return Ok(());
                }
                elevate(op, None).context("serviceFailed")?;
                self.daemon = daemon::managed_status()?;
                self.record(action);
                return Ok(());
            }
            "status" => self.daemon = daemon::managed_status()?,
            "start" => {
                if self.status["state"] != "offline" {
                    self.record("disconnectFirst");
                    return Ok(());
                }
                self.daemon = daemon::start(std::mem::take(&mut self.input), &self.name).await?;
                self.record("daemonStarted");
                return Ok(());
            }
            "stop" => {
                daemon::command("stop", &[]).await?;
                self.daemon = daemon::status()?;
                self.record("daemonStopped");
                return Ok(());
            }
            "connect" | "resume" | "register"
                if daemon::running()?
                    || (service::installed() && service::snapshot()?["state"] != "stopped") =>
            {
                self.input.clear();
                self.record("stopFirst");
                return Ok(());
            }
            _ => {}
        }
        let action = if action == "resume" && state.connection_link().is_err() {
            self.input = saved_link()?;
            "connect"
        } else {
            action
        };
        let mut args = base.clone();
        match action {
            "connect" => args["input"] = json!(std::mem::take(&mut self.input)),
            "login" => args["hub"] = json!(std::mem::take(&mut self.input)),
            "create" => args["network"] = json!(std::mem::take(&mut self.input)),
            "delete" | "detail" | "join" => args["id"] = self.rows[self.selected]["id"].clone(),
            _ => {}
        }
        let guard =
            if matches!(action, "connect" | "resume" | "register") && self.connection.is_none() {
                Some(daemon::connection_lock()?)
            } else {
                None
            };
        let result = state.run(action, &args).await?;
        if guard.is_some() {
            self.connection = guard;
        }
        if action == "disconnect" {
            self.connection = None;
        }
        match action {
            "login" => {
                self.grant = result;
                self.poll = Some(Instant::now() + Duration::from_secs(5))
            }
            "poll" => {
                self.account = clean(result["user"]["display_name"].as_str().unwrap_or("ming"));
                let _ = self.report(state).await;
                self.page = 1;
                self.poll = None
            }
            "detail" => self.detail = result,
            "logout" => {
                let file = root()?.join("connection");
                if file.try_exists()? {
                    fs::remove_file(file)?;
                }
                *self = Self {
                    name: self.name.clone(),
                    telemetry: self.telemetry,
                    ..Self::default()
                };
                self.status = result
            }
            "connect" | "resume" | "register" | "disconnect" | "status" | "authorizeTun" => {
                if action != "status" || result["state"] != self.status["state"] {
                    self.record(&value(&result, "state"))
                }
                self.status = result;
                return Ok(());
            }
            _ => {}
        }
        if matches!(action, "poll" | "networks" | "create" | "delete" | "join") {
            self.detail = Value::Null;
            self.selected = 0;
            self.rows = state
                .run("networks", base)
                .await?
                .as_array()
                .context("invalid")?
                .clone()
        }
        self.record(action);
        Ok(())
    }
    fn key(&mut self, key: KeyCode) -> Option<&'static str> {
        use KeyCode::*;
        let key = if self.mode == Mode::Home {
            match key {
                Char(c) => Char(c.to_ascii_lowercase()),
                k => k,
            }
        } else {
            key
        };
        if self.help {
            if matches!(key, Esc | Char('?') | F(1)) {
                self.help = false;
            }
            return None;
        }
        if matches!(key, PageUp | PageDown) {
            self.scroll = if key == PageDown {
                self.scroll.saturating_add(3)
            } else {
                self.scroll.saturating_sub(3)
            };
            return None;
        }
        if self.mode != Mode::Home || matches!(key, Delete | Char('l' | 'n')) {
            self.scroll = 0;
        }
        if key == Esc {
            self.mode = Mode::Home;
            self.input.clear();
            self.poll = None;
            self.grant = Value::Null;
            return None;
        }
        match self.mode {
            Mode::Ask(action) => {
                if matches!(key, Char('y' | 'Y')) {
                    self.mode = Mode::Home;
                    return Some(action);
                }
            }
            Mode::Stop => {
                if matches!(key, Char('y' | 'Y')) {
                    self.mode = Mode::Home;
                    return Some("stop");
                }
            }
            Mode::Confirm | Mode::Delete => {
                if matches!(key, Char('y' | 'Y')) {
                    let op = if self.mode == Mode::Confirm {
                        if self.page == 2 { "start" } else { "connect" }
                    } else {
                        "delete"
                    };
                    self.mode = Mode::Home;
                    return Some(op);
                }
            }
            Mode::Link | Mode::InstallLink | Mode::Login | Mode::Network | Mode::Name => {
                match key {
                    Char(c) if self.input.len() < 4096 && !c.is_control() => self.input.push(c),
                    Backspace => {
                        self.input.pop();
                    }
                    Enter => {
                        let mode = self.mode;
                        self.mode = Mode::Home;
                        match mode {
                            Mode::Link => {
                                if link::parse(&self.input).is_ok() {
                                    self.mode = Mode::Confirm
                                } else {
                                    self.input.clear();
                                    self.notice = tr("无效的接入链接", "Invalid link").into()
                                }
                            }
                            Mode::InstallLink => {
                                if link::parse(&self.input)
                                    .is_ok_and(|(endpoint, _)| endpoint.starts_with("tcp://"))
                                {
                                    self.mode = Mode::Ask("install");
                                } else {
                                    self.input.clear();
                                    self.notice = tr(
                                        "服务需要可复用的 TCP 接入链接",
                                        "A reusable TCP link is required",
                                    )
                                    .into();
                                    self.mode = Mode::InstallLink;
                                }
                            }
                            Mode::Name => return Some("rename"),
                            Mode::Login => return Some("login"),
                            Mode::Network => return Some("create"),
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            Mode::Home => match key {
                Char('u' | 'U') if self.page == 3 => return Some("updates"),
                Char('t' | 'T') if self.page == 3 => return Some("telemetry"),
                Char('e') if self.page == 0 => {
                    if self.connection.is_some() {
                        self.record("disconnectFirst");
                    } else {
                        self.input.clear();
                        self.mode = Mode::Name;
                    }
                }
                Char('i') => return Some("language"),
                Char('?') | F(1) => {
                    self.help = true;
                    self.scroll = 0;
                }
                Char(n @ '1'..='4') => {
                    self.page = (n as u8 - b'1') as usize;
                    self.scroll = 0;
                }
                Home | End if self.page == 1 && !self.rows.is_empty() => {
                    self.selected = if key == Home { 0 } else { self.rows.len() - 1 };
                    self.detail = Value::Null;
                    self.scroll = self.selected.saturating_sub(4) as u16;
                }
                Home => self.scroll = 0,
                End => self.scroll = u16::MAX,
                BackTab | Left => {
                    self.page = (self.page + 3) % 4;
                    self.scroll = 0
                }
                Char('b') if self.page == 0 && self.connection.is_some() => {
                    self.mode = Mode::Ask("handoff")
                }
                Char('s') if self.page == 0 && self.connection.is_some() => {
                    self.mode = Mode::Ask("saveLink")
                }
                Char('f')
                    if self.page == 0 && self.connection.is_some()
                        || self.page == 2
                            && self.daemon["state"] == "stopped"
                            && self.daemon["system"] != true =>
                {
                    self.input.clear();
                    self.mode = if self.connection.is_some() || self.saved {
                        Mode::Ask("install")
                    } else {
                        Mode::InstallLink
                    };
                }
                Char('u') if self.page == 2 && self.daemon["system"] == true => {
                    self.mode = Mode::Ask("uninstall")
                }
                Char('s')
                    if self.page == 2
                        && self.daemon["system"] == true
                        && self.daemon["state"] == "stopped" =>
                {
                    self.mode = Mode::Ask("startService")
                }
                Char('d') if self.page == 2 && self.daemon["system"] == true => {
                    self.mode = Mode::Ask("stopService")
                }
                Char('q' | 'Q') => return Some("quit"),
                Tab | Right => {
                    self.page = (self.page + 1) % 4;
                    self.scroll = 0
                }

                Char('s') if self.page == 2 && self.daemon["state"] == "stopped" => {
                    self.mode = Mode::Link
                }
                Char('r') if self.page == 2 => return Some("status"),
                Char('d') if self.page == 2 && self.daemon["state"] != "stopped" => {
                    self.mode = Mode::Stop
                }
                Char('a' | 'A')
                    if self.page == 0
                        && self.status["state"] == "tunRequired"
                        && self.status["tunMissing"] != true =>
                {
                    return Some("authorizeTun");
                }
                Char('c') if self.page == 0 => self.mode = Mode::Link,
                Char('l') if self.poll.is_none() && self.account.is_empty() => {
                    self.mode = Mode::Login
                }
                Char('x') if self.page == 0 => self.mode = Mode::Ask("logout"),
                Char('d') if self.page == 0 => return Some("disconnect"),
                Char('r') if self.page <= 1 => {
                    return Some(if self.page == 1 { "networks" } else { "resume" });
                }
                Char('b') if self.page == 1 => return Some("register"),
                Char('n') if self.page == 1 => self.mode = Mode::Network,
                Down | Up if self.page == 1 && !self.rows.is_empty() => {
                    let len = self.rows.len();
                    self.selected = (self.selected + if key == Down { 1 } else { len - 1 }) % len;
                    self.detail = Value::Null;
                    self.scroll = self.selected.saturating_sub(4) as u16;
                }
                Delete if self.page == 1 && !self.rows.is_empty() => self.mode = Mode::Delete,
                Enter if self.page == 1 && !self.rows.is_empty() => return Some("detail"),
                Char('j') if self.page == 1 && !self.rows.is_empty() => return Some("join"),
                _ => {}
            },
        }
        None
    }
}

struct Restore;
impl Drop for Restore {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), DisableBracketedPaste);
        ratatui::restore()
    }
}
fn saved_link() -> Result<String> {
    let file = root()?.join("connection");
    read_link(Some(file.to_str().context("path")?)).context("notSaved")
}
fn elevate(action: &str, setup: Option<(&str, Uuid, &str)>) -> Result<()> {
    ratatui::restore();
    let result = service::elevate(action, setup, false);
    crossterm::terminal::enable_raw_mode()?;
    execute!(
        io::stdout(),
        crossterm::terminal::EnterAlternateScreen,
        EnableBracketedPaste
    )?;
    result
}
pub async fn run() -> Result<()> {
    let mut args = identity()?;
    let mut state = State::default();
    let mut ui = Ui {
        name: value(&args, "name"),
        daemon: daemon::managed_status()?,
        status: json!({"state":"offline"}),
        saved: root()?.join("connection").is_file(),
        telemetry: fs::read_to_string(root()?.join("telemetry")).is_ok_and(|v| v == "1"),
        ..Default::default()
    };
    let session = match crate::session::SessionFile::open() {
        Ok(file) => Some(file),
        Err(_) => {
            ui.log(tr("无法保存登录状态，请检查配置目录或关闭另一个终端。", "Could not save sign-in. Check the configuration directory or close the other terminal.").into());
            None
        }
    };
    let mut saved_session = None;
    let mut restoring = false;
    if let Some(file) = &session {
        match file.read() {
            Ok(Some(data)) if state.restore_console(&data).is_ok() => {
                saved_session = Some(data);
                restoring = true;
                ui.poll = Some(Instant::now());
            }
            Ok(None) => {}
            _ => ui.log(
                tr(
                    "无法读取已保存的登录状态。",
                    "Could not read the saved sign-in.",
                )
                .into(),
            ),
        }
    }
    if ui.daemon["state"] != "stopped" {
        ui.page = 2
    }
    let mut terminal = ratatui::try_init()?;
    let _restore = Restore;
    execute!(io::stdout(), EnableBracketedPaste)?;
    let mut last = Instant::now() - Duration::from_secs(5);
    loop {
        terminal.draw(|frame| ui.render(frame))?;
        let action = if ui.mode == Mode::Home && ui.poll.is_some_and(|at| at <= Instant::now()) {
            ui.poll = Some(Instant::now() + Duration::from_secs(5));
            Some("poll")
        } else if last.elapsed() > Duration::from_secs(2) {
            last = Instant::now();
            Some("status")
        } else if event::poll(Duration::from_millis(120))? {
            match event::read()? {
                Event::Key(k) if k.kind != KeyEventKind::Release => {
                    if k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL) {
                        break;
                    }
                    ui.key(k.code)
                }
                Event::Paste(s)
                    if matches!(
                        ui.mode,
                        Mode::Link | Mode::InstallLink | Mode::Login | Mode::Network | Mode::Name
                    ) =>
                {
                    if s.len() <= 4096 {
                        ui.input = s.trim().chars().filter(|c| !c.is_control()).collect()
                    }
                    None
                }
                _ => None,
            }
        } else {
            None
        };
        if let Some(action) = action {
            if action == "quit" {
                break;
            }
            if action != "status" && action != "poll" {
                ui.notice = tr("正在处理…", "Working…").into();
                terminal.draw(|f| ui.render(f))?;
            }
            if action == "login" {
                restoring = false;
            }
            let result = ui.action(&mut state, &mut args, action).await;
            let expired = result
                .as_ref()
                .is_err_and(|error| error.to_string() == "sessionExpired");
            if let Some(file) = &session {
                let current = state.console_session()?;
                let clear = (action == "logout" && result.is_ok()) || expired;
                if (clear && saved_session.is_some())
                    || (current.is_some() && current != saved_session)
                {
                    let next = if clear { None } else { current };
                    if file.save(next.as_deref()).is_ok() {
                        saved_session = next;
                    } else {
                        ui.log(tr("无法保存登录状态。", "Could not save sign-in.").into());
                    }
                }
            }
            if action == "poll" && (result.is_ok() || expired) {
                restoring = false;
            }
            if expired {
                ui.account.clear();
                ui.rows.clear();
                ui.detail = Value::Null;
                ui.poll = None;
            }
            if matches!(
                action,
                "install" | "uninstall" | "startService" | "stopService"
            ) {
                terminal.clear()?;
            }
            if let Err(e) = result {
                if action == "poll" && e.to_string() == "pending" {
                    continue;
                }
                if action == "poll" {
                    ui.poll = restoring.then(|| Instant::now() + Duration::from_secs(15));
                }
                ui.log(
                    match e.to_string().as_str() {
                        "invalidName" => t("invalidName"),
                        "serviceFailed" => t("serviceFailed"),
                        "notSaved" => t("notSaved"),
                        "tunDenied" => t("tunDenied"),
                        "login" => tr("请先登录", "Sign in first"),
                        "sessionExpired" => tr(
                            "登录已失效，请重新登录。",
                            "Your sign-in expired. Sign in again.",
                        ),
                        "expired" => tr("接入码已过期", "Code expired"),
                        "denied" => tr("权限不足", "Access denied"),
                        "missingDevice" => tr(
                            "请先注册本机并等待心跳",
                            "Register this device and wait for a heartbeat",
                        ),
                        "conflict" => tr("设备已经绑定", "Device already assigned"),
                        _ => tr(
                            "操作失败，请检查输入和网络连接",
                            "Check the input and network connection",
                        ),
                    }
                    .into(),
                )
            }
        }
    }
    state.run("disconnect", &args).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;

    #[test]
    fn system_service_install_accepts_a_fresh_tcp_link() {
        let mut ui = Ui {
            page: 2,
            daemon: json!({"state":"stopped"}),
            ..Default::default()
        };
        assert!(ui.body().contains("[F]"));
        assert_eq!(ui.key(KeyCode::Char('f')), None);
        assert!(ui.mode == Mode::InstallLink);
        ui.input = "tcp://localhost:22020/dek_test".into();
        assert_eq!(ui.key(KeyCode::Enter), None);
        assert!(ui.mode == Mode::Ask("install"));
        assert_eq!(ui.key(KeyCode::Char('y')), Some("install"));
        assert_eq!(ui.input, "tcp://localhost:22020/dek_test");
        ui.saved = true;
        assert_eq!(ui.key(KeyCode::Char('f')), None);
        assert!(ui.mode == Mode::Ask("install") && ui.input.is_empty());
    }
    #[test]
    fn compact_confirmation_survives_resize() -> Result<()> {
        let mut ui = Ui {
            page: 2,
            mode: Mode::Confirm,
            input: "tcp://long.server-name.example.org:22020/dek_private".into(),
            ..Default::default()
        };
        for (width, height) in [(32, 11), (44, 14), (90, 28)] {
            let mut term = Terminal::new(TestBackend::new(width, height))?;
            term.draw(|f| ui.render(f))?;
            let text = term
                .backend()
                .buffer()
                .content
                .iter()
                .map(|c| c.symbol())
                .collect::<String>();
            for expected in ["[Y]", "[Esc]", "22020", "鸣"] {
                assert!(text.contains(expected), "{text}");
            }
            assert!(!text.contains("private"));
        }
        ui.key(KeyCode::Esc);
        assert!(ui.input.is_empty());
        Ok(())
    }
}
