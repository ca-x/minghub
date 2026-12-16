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
    snapshot::{Peer, Runtime, Snapshot},
};
use ratatui::{
    prelude::*,
    widgets::{Block, Paragraph, Row, Table, TableState, Tabs, Wrap},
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
    Filter,
    Delete,
    Stop,
    Ask(&'static str),
}
#[derive(Clone, Default)]
struct Ui {
    page: usize,
    mode: Mode,
    input: String,
    cursor: usize,
    name: String,
    notice: String,
    notice_kind: Notice,
    notice_until: Option<Instant>,
    no_color: bool,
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
    connection: Option<std::sync::Arc<File>>,
    peer_filter: String,
    peer_selection: usize,
    show_peer: bool,
    working: Option<(&'static str, Instant)>,
}
#[derive(Clone, Copy, Default)]
enum Notice {
    #[default]
    Info,
    Success,
    Error,
}
#[derive(Clone, Copy)]
enum Intent {
    Action(&'static str),
    Mode(Mode),
    Help,
    Move,
    Peer,
}
struct Binding {
    key: KeyCode,
    caption: &'static str,
    label: &'static str,
    intent: Intent,
    primary: bool,
}
fn action_label(action: &str) -> &str {
    match action {
        "status" | "poll" | "networks" => "refresh",
        "rename" => "name",
        "install" => "installService",
        "stop" => "stopAction",
        "start" => "startTemporary",
        _ => action,
    }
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
            return self
                .bindings()
                .iter()
                .map(|key| format!("{}  {}", key.caption, t(key.label)))
                .chain([
                    format!("1–3 / Tab  {}", t("pages")),
                    format!("PgUp/PgDn  {}", t("scroll")),
                ])
                .collect::<Vec<_>>()
                .join("\n");
        }
        let mut text = String::new();
        match self.page {
            0 => {
                self.local_status(&mut text, &self.snapshot());
                if self.status["state"] == "tunRequired" {
                    if self.status["tunMissing"] == true {
                        text.push_str(t("tunMissing"));
                    } else {
                        text.push_str(t("tunHelp"));
                    }
                    text.push('\n');
                }
                if self.show_peer
                    && let Some(peer) = self.peers().get(self.peer_selection)
                {
                    text.push_str(&format!(
                        "\n{} · {}\n{} · {}\n{} · {}\n{}",
                        clean(&peer.host),
                        peer.ip.as_deref().unwrap_or("—"),
                        t(if peer.direct { "pathDirect" } else { "pathVia" }),
                        peer.protocol.as_deref().unwrap_or("—"),
                        latency(peer.latency),
                        peer.loss
                            .map_or_else(|| "—".into(), |loss| format!("{:.1}%", loss * 100.0)),
                        clean(&peer.subnets.join(", "))
                    ));
                }
            }
            1 => {
                if self.account.is_empty() {
                    text.push_str(t("login"));
                } else {
                    text.push_str(&self.account);
                    text.push_str("\n\n");
                    for (i, net) in self.rows.iter().enumerate() {
                        text.push_str(&format!(
                            "{} {}    {}\n",
                            if self.selected == i { "▶" } else { " " },
                            value(net, "name"),
                            value(net, "ipv4_cidr")
                        ));
                    }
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
            _ => {
                text = format!(
                    "{} · {}\n{} · {}\n{} · {}\n\n{}\n{}",
                    t("name"),
                    self.name,
                    t("daemon"),
                    if self.daemon["system"] == true {
                        t("systemService")
                    } else {
                        t("localDaemon")
                    },
                    t("telemetry"),
                    t(if self.telemetry { "on" } else { "off" }),
                    t("recentEvents"),
                    self.events
                        .iter()
                        .map(|k| t(k))
                        .collect::<Vec<_>>()
                        .join("\n")
                );
            }
        }
        if self.page == 1 && self.poll.is_some() && !self.grant.is_null() {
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
    fn snapshot(&self) -> Snapshot {
        let value = if self.connection.is_none()
            && (self.daemon["state"] != "stopped" || self.daemon["system"] == true)
        {
            &self.daemon
        } else {
            &self.status
        };
        serde_json::from_value(value.clone()).unwrap_or_default()
    }

    fn peers(&self) -> Vec<Peer> {
        let query = self.peer_filter.to_lowercase();
        let mut peers: Vec<_> = self
            .snapshot()
            .rows
            .into_iter()
            .flat_map(|row| row.routes)
            .filter(|peer| {
                peer.ip.as_ref().is_some_and(|ip| {
                    ip.contains(&query) || peer.host.to_lowercase().contains(&query)
                })
            })
            .collect();
        peers.sort_by(|a, b| a.host.cmp(&b.host).then_with(|| a.ip.cmp(&b.ip)));
        peers
    }

    fn local_status(&self, text: &mut String, snapshot: &Snapshot) {
        use std::fmt::Write as _;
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
        if let Some(endpoint) = &snapshot.endpoint {
            let _ = writeln!(text, "{}", clean(endpoint));
        }
        if snapshot.legacy {
            let _ = writeln!(text, "{}", t("serviceReinstallStatus"));
        }
        for row in &snapshot.rows {
            let _ = writeln!(
                text,
                "IPv4 {}   ↓ {}  ↑ {}   {}",
                row.ip.as_deref().unwrap_or("—"),
                bytes(row.rx),
                bytes(row.tx),
                latency(row.latency)
            );
        }
    }
    fn render(&mut self, f: &mut Frame) {
        if self
            .notice_until
            .is_some_and(|until| until <= Instant::now())
        {
            self.notice.clear();
            self.notice_until = None;
        }
        let width = f.area().width;
        let compact = width < 66;
        if width < 32 || f.area().height < 11 {
            f.render_widget(
                Paragraph::new(tr("请放大至 32×11", "Resize to 32×11")),
                f.area(),
            );
            return;
        }
        let pages = ["statusPage", "networks", "settings"]
            .iter()
            .enumerate()
            .map(|(index, key)| {
                let label = format!("{} {}", index + 1, t(key));
                if index == self.page {
                    format!("[{label}]")
                } else {
                    label
                }
            })
            .collect::<Vec<_>>();
        let heading = " 鸣台 ";
        let modal = matches!(
            self.mode,
            Mode::Confirm
                | Mode::Delete
                | Mode::Login
                | Mode::Network
                | Mode::Name
                | Mode::Filter
                | Mode::Ask(_)
        );

        let [top, body, prompt, footer] = Layout::vertical([
            Constraint::Length(2),
            Constraint::Min(2),
            Constraint::Length(if modal { 1 } else { 2 }),
            Constraint::Length(if compact { 2 } else { 3 }),
        ])
        .areas(f.area());
        f.render_widget(
            Tabs::new(pages)
                .select(self.page)
                .highlight_style(if self.no_color {
                    Style::new().bold()
                } else {
                    Style::new().fg(Color::Black).bg(Color::Cyan).bold()
                })
                .block(Block::default().title(heading)),
            top,
        );
        let hint = match self.mode {
            Mode::Home => self
                .working
                .filter(|(action, _)| *action != "status")
                .map_or_else(
                    || {
                        let label = match self.notice_kind {
                            Notice::Info => "noticeInfo",
                            Notice::Success => "noticeSuccess",
                            Notice::Error => "noticeError",
                        };
                        if self.notice.is_empty() {
                            String::new()
                        } else {
                            format!("{} · {}", t(label), self.notice)
                        }
                    },
                    |(action, since)| {
                        format!(
                            "{} · {} · {} s",
                            t("working"),
                            t(action_label(action)),
                            since.elapsed().as_secs()
                        )
                    },
                ),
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
                self.masked_input()
            ),
            Mode::InstallLink => format!(
                "{}\n{}   [Enter] {}\n{}",
                t("installService"),
                tr("粘贴可复用的 TCP 接入链接", "Paste a reusable TCP link"),
                tr("预览", "Preview"),
                self.masked_input()
            ),
            Mode::Confirm => format!(
                "{} ?\n{}",
                t("connect"),
                link::parse(&self.input).map(|p| p.0).unwrap_or_default()
            ),
            Mode::Filter => format!("{}\n{}▏", t("findPeer"), self.visible_input()),
            Mode::Name => format!("{}    {}\n{}▏", t("name"), self.name, self.visible_input()),
            Mode::Login => format!(
                "{}   [Enter] {}\n{}",
                t("hub"),
                t("login"),
                self.visible_input()
            ),
            Mode::Network => format!(
                "{}   [Enter] {}\n{}",
                t("network"),
                t("create"),
                self.visible_input()
            ),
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
        let paragraph = Paragraph::new(content).wrap(Wrap { trim: false }).block(
            Block::bordered().border_style(if self.no_color {
                Style::new()
            } else {
                Style::new().fg(Color::DarkGray)
            }),
        );
        let end = paragraph
            .line_count(body.width)
            .saturating_sub(body.height as usize)
            .min(u16::MAX as usize) as u16;
        self.scroll = if matches!(self.mode, Mode::Login | Mode::Network | Mode::Name) {
            end
        } else {
            self.scroll.min(end)
        };
        let peers = self.peers();
        if self.page == 0
            && self.mode == Mode::Home
            && !self.help
            && !self.show_peer
            && !peers.is_empty()
            && body.height >= 5
        {
            let [local, list] = Layout::vertical([
                Constraint::Length(if body.height <= 6 { 3 } else { 4 }),
                Constraint::Min(2),
            ])
            .areas(body);
            f.render_widget(Paragraph::new(self.body()).wrap(Wrap { trim: true }), local);
            let wide = body.width >= 66;
            let titles = if wide {
                vec![
                    t("name"),
                    "IPv4",
                    t("peerPath"),
                    t("peerProtocol"),
                    t("latency"),
                    t("packetLoss"),
                ]
            } else {
                vec![t("name"), "IPv4", t("peerPath")]
            };
            let widths = if wide {
                vec![
                    Constraint::Fill(1),
                    Constraint::Length(18),
                    Constraint::Length(8),
                    Constraint::Length(8),
                    Constraint::Length(9),
                    Constraint::Length(7),
                ]
            } else {
                vec![
                    Constraint::Fill(1),
                    Constraint::Length(15),
                    Constraint::Length(6),
                ]
            };
            let rows = peers.iter().map(|peer| {
                let mut values = vec![
                    clean(&peer.host),
                    peer.ip.clone().unwrap_or_default(),
                    t(if peer.direct { "pathDirect" } else { "pathVia" }).into(),
                ];
                if wide {
                    values.extend([
                        peer.protocol.clone().unwrap_or_else(|| "—".into()),
                        latency(peer.latency),
                        peer.loss
                            .map_or_else(|| "—".into(), |loss| format!("{:.1}%", loss * 100.0)),
                    ]);
                }
                Row::new(values)
            });
            self.peer_selection = self.peer_selection.min(peers.len() - 1);
            f.render_stateful_widget(
                Table::new(rows, widths)
                    .header(Row::new(titles).style(Style::new().bold()))
                    .highlight_symbol("▶ "),
                list,
                &mut TableState::default().with_selected(self.peer_selection),
            );
        } else {
            f.render_widget(paragraph.scroll((self.scroll, 0)), body);
        }
        let tone = if self.no_color || self.mode != Mode::Home {
            Style::new()
        } else {
            Style::new().fg(match self.notice_kind {
                Notice::Info => Color::Cyan,
                Notice::Success => Color::Green,
                Notice::Error => Color::Red,
            })
        };
        f.render_widget(
            Paragraph::new(hint).wrap(Wrap { trim: false }).style(tone),
            prompt,
        );
        let mut keys = self
            .bindings()
            .iter()
            .filter(|key| !compact || key.primary)
            .map(|key| format!("{} {}", key.caption, t(key.label)))
            .collect::<Vec<_>>();
        if self.help || self.show_peer {
            keys = vec![format!("Esc {}", t("back"))];
        }
        f.render_widget(
            Paragraph::new(keys.join("  ")).wrap(Wrap { trim: true }),
            footer,
        );
    }
    fn visible_input(&self) -> String {
        let (start, end) = self.input.split_at(self.cursor.min(self.input.len()));
        format!("{start}▏{end}")
    }

    fn masked_input(&self) -> String {
        let count = self.input.chars().count();
        format!("{}  {} {count}", "•".repeat(count.min(6)), t("inputCount"))
    }

    fn log(&mut self, message: String) {
        self.notice = message;
        self.notice_kind = Notice::Info;
        self.notice_until = None;
    }

    fn record(&mut self, key: &str) {
        self.notice = t(key).into();
        self.notice_kind = Notice::Success;
        self.notice_until = Some(Instant::now() + Duration::from_secs(4));
        self.event(key);
    }

    fn event(&mut self, key: &str) {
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
                            self.connection = Some(daemon::connection_lock()?.into());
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
            self.connection = guard.map(std::sync::Arc::new);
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
                    self.event(&value(&result, "state"))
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
    fn bindings(&self) -> Vec<Binding> {
        use KeyCode::*;
        let mut keys = Vec::new();
        let mut add = |key, caption, label, intent, primary| {
            keys.push(Binding {
                key,
                caption,
                label,
                intent,
                primary,
            })
        };
        add(Char('?'), "?", "help", Intent::Help, true);
        add(Char('q'), "Q", "quit", Intent::Action("quit"), true);
        if self.working.is_some_and(|(action, _)| action != "status") {
            return keys;
        }
        let active = self.daemon["state"] != "stopped";
        let system = self.daemon["system"] == true;
        let foreground = self.connection.is_some();
        match self.page {
            0 => {
                if !active && !foreground {
                    add(Char('c'), "C", "importLink", Intent::Mode(Mode::Link), true);
                    if self.saved {
                        add(Char('r'), "R", "resume", Intent::Action("resume"), true);
                    }
                }
                if active || foreground {
                    let intent = if active && system {
                        Intent::Mode(Mode::Ask("stopService"))
                    } else if active {
                        Intent::Mode(Mode::Stop)
                    } else {
                        Intent::Action("disconnect")
                    };
                    add(Char('d'), "D", "disconnect", intent, true);
                }
                if foreground {
                    add(
                        Char('s'),
                        "S",
                        "saveLink",
                        Intent::Mode(Mode::Ask("saveLink")),
                        false,
                    );
                    add(
                        Char('b'),
                        "B",
                        "handoff",
                        Intent::Mode(Mode::Ask("handoff")),
                        false,
                    );
                }
                if self.status["state"] == "tunRequired" && self.status["tunMissing"] != true {
                    add(
                        Char('a'),
                        "A",
                        "authorizeTun",
                        Intent::Action("authorizeTun"),
                        true,
                    );
                }
                if !self.peers().is_empty() {
                    add(Enter, "Enter", "detail", Intent::Peer, true);
                    add(Up, "↑", "selectUp", Intent::Move, false);
                    add(Down, "↓", "selectDown", Intent::Move, false);
                }
                if !self.peers().is_empty() || !self.peer_filter.is_empty() {
                    add(Char('/'), "/", "findPeer", Intent::Mode(Mode::Filter), true);
                }
            }
            1 => {
                if self.account.is_empty() && self.poll.is_none() {
                    add(Char('l'), "L", "login", Intent::Mode(Mode::Login), true);
                }
                if !self.account.is_empty() || self.saved {
                    add(
                        Char('x'),
                        "X",
                        "logout",
                        Intent::Mode(Mode::Ask("logout")),
                        false,
                    );
                }
                if !self.account.is_empty() {
                    add(Char('r'), "R", "refresh", Intent::Action("networks"), true);
                    add(Char('n'), "N", "create", Intent::Mode(Mode::Network), false);
                    if !active && !foreground {
                        add(
                            Char('b'),
                            "B",
                            "register",
                            Intent::Action("register"),
                            false,
                        );
                    }
                    if !self.rows.is_empty() {
                        add(Enter, "Enter", "detail", Intent::Action("detail"), true);
                        add(Up, "↑", "selectUp", Intent::Move, false);
                        add(Down, "↓", "selectDown", Intent::Move, false);
                        add(Char('j'), "J", "join", Intent::Action("join"), false);
                        add(Delete, "Del", "delete", Intent::Mode(Mode::Delete), false);
                    }
                }
            }
            _ => {
                add(Char('i'), "I", "language", Intent::Action("language"), true);
                add(Char('u'), "U", "updates", Intent::Action("updates"), false);
                add(
                    Char('t'),
                    "T",
                    "telemetry",
                    Intent::Action("telemetry"),
                    false,
                );
                if !active && !foreground {
                    add(Char('e'), "E", "name", Intent::Mode(Mode::Name), true);
                }
                if system {
                    add(
                        Char('f'),
                        "F",
                        "uninstall",
                        Intent::Mode(Mode::Ask("uninstall")),
                        false,
                    );
                    if !active && !foreground {
                        add(
                            Char('s'),
                            "S",
                            "startService",
                            Intent::Mode(Mode::Ask("startService")),
                            true,
                        );
                    }
                } else if !active {
                    let mode = if foreground || self.saved {
                        Mode::Ask("install")
                    } else {
                        Mode::InstallLink
                    };
                    add(Char('f'), "F", "installService", Intent::Mode(mode), true);
                    if !foreground {
                        add(
                            Char('s'),
                            "S",
                            "startTemporary",
                            Intent::Mode(Mode::Link),
                            false,
                        );
                    }
                }
            }
        }
        keys
    }
    fn key(&mut self, key: KeyCode) -> Option<&'static str> {
        use KeyCode::*;
        let key = if self.mode == Mode::Home {
            match key {
                Char(c) => Char(c.to_ascii_lowercase()),
                F(1) => Char('?'),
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
            if self.page == 0
                && self.mode == Mode::Home
                && !self.help
                && !self.show_peer
                && !self.peers().is_empty()
            {
                self.peer_selection = if key == PageDown {
                    self.peer_selection.saturating_add(5)
                } else {
                    self.peer_selection.saturating_sub(5)
                };
                return None;
            }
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
            self.show_peer = false;
            self.detail = Value::Null;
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
            Mode::Link
            | Mode::InstallLink
            | Mode::Login
            | Mode::Network
            | Mode::Name
            | Mode::Filter => match key {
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
                        Mode::Filter => {
                            self.peer_filter = std::mem::take(&mut self.input);
                            self.peer_selection = 0;
                        }
                        Mode::Name => return Some("rename"),
                        Mode::Login => return Some("login"),
                        Mode::Network => return Some("create"),
                        _ => {}
                    }
                }
                _ => {}
            },
            Mode::Home => {
                match key {
                    Char(n @ '1'..='3') => self.page = (n as u8 - b'1') as usize,
                    Tab | Right => self.page = (self.page + 1) % 3,
                    BackTab | Left => self.page = (self.page + 2) % 3,
                    _ => {
                        let binding = self
                            .bindings()
                            .into_iter()
                            .find(|binding| binding.key == key)?;
                        match binding.intent {
                            Intent::Action(action) => return Some(action),
                            Intent::Mode(mode) => {
                                self.input = if mode == Mode::Filter {
                                    self.peer_filter.clone()
                                } else {
                                    String::new()
                                };
                                self.cursor = self.input.len();
                                self.mode = mode;
                            }
                            Intent::Help => self.help = true,
                            Intent::Peer => self.show_peer = true,
                            Intent::Move if self.page == 0 => {
                                let len = self.peers().len();
                                self.peer_selection = (self.peer_selection
                                    + if key == Down { 1 } else { len - 1 })
                                    % len;
                            }
                            Intent::Move => {
                                let len = self.rows.len();
                                self.selected =
                                    (self.selected + if key == Down { 1 } else { len - 1 }) % len;
                                self.detail = Value::Null;
                                self.scroll = self.selected.saturating_sub(4) as u16;
                            }
                        }
                        return None;
                    }
                }
                self.scroll = 0;
                self.show_peer = false;
            }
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
    let args = identity()?;
    let mut state = State::default();
    let mut ui = Ui {
        name: value(&args, "name"),
        daemon: daemon::managed_status()?,
        status: json!({"state":"offline"}),
        saved: root()?.join("connection").is_file(),
        no_color: env::var_os("NO_COLOR").is_some(),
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
    let mut terminal = ratatui::try_init()?;
    let _restore = Restore;
    execute!(io::stdout(), EnableBracketedPaste)?;
    let mut last = Instant::now() - Duration::from_secs(5);
    let mut engine = Some((state, args));
    let mut task: Option<(usize, tokio::sync::oneshot::Receiver<Finished>)> = None;
    let mut queued = None;
    loop {
        if let Some((page, receiver)) = &mut task {
            match receiver.try_recv() {
                Ok(mut finished) => {
                    if ui.page != *page {
                        finished.ui.page = ui.page;
                        finished.ui.scroll = ui.scroll;
                    }
                    finished.ui.help = ui.help;
                    if finished.action == "status" {
                        ui.status = finished.ui.status;
                        ui.daemon = finished.ui.daemon;
                    } else {
                        ui = finished.ui;
                    }
                    ui.working = None;
                    complete(
                        &mut ui,
                        &finished.state,
                        finished.action,
                        finished.result,
                        &session,
                        &mut saved_session,
                        &mut restoring,
                    )?;
                    engine = Some((finished.state, finished.args));
                    task = None;
                }
                Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {
                    bail!("connection task stopped")
                }
                Err(tokio::sync::oneshot::error::TryRecvError::Empty) => {}
            }
        }
        terminal.draw(|frame| ui.render(frame))?;
        let action = if task.is_none() && queued.is_some() {
            queued.take()
        } else if task.is_none()
            && ui.mode == Mode::Home
            && ui.poll.is_some_and(|at| at <= Instant::now())
        {
            ui.poll = Some(Instant::now() + Duration::from_secs(5));
            Some("poll")
        } else if task.is_none() && last.elapsed() > Duration::from_secs(2) {
            last = Instant::now();
            Some("status")
        } else if event::poll(Duration::from_millis(100))? {
            match event::read()? {
                Event::Key(k) if k.kind != KeyEventKind::Release => {
                    if k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL) {
                        break;
                    }
                    if k.code == KeyCode::Char('u')
                        && k.modifiers.contains(KeyModifiers::CONTROL)
                        && matches!(
                            ui.mode,
                            Mode::Link
                                | Mode::InstallLink
                                | Mode::Login
                                | Mode::Network
                                | Mode::Name
                                | Mode::Filter
                        )
                    {
                        ui.input.clear();
                        ui.cursor = 0;
                        None
                    } else {
                        ui.key(k.code)
                    }
                }
                Event::Paste(s)
                    if matches!(
                        ui.mode,
                        Mode::Link
                            | Mode::InstallLink
                            | Mode::Login
                            | Mode::Network
                            | Mode::Name
                            | Mode::Filter
                    ) =>
                {
                    if s.len() <= 4096 {
                        ui.input = s.trim().chars().filter(|c| !c.is_control()).collect();
                        ui.cursor = ui.input.len();
                    }
                    None
                }
                _ => None,
            }
        } else {
            None
        };
        let Some(action) = action else { continue };
        if action == "quit" {
            break;
        }
        let Some((mut state, mut args)) = engine.take() else {
            queued = Some(action);
            continue;
        };
        if action == "login" {
            restoring = false;
        }
        if matches!(
            action,
            "install" | "uninstall" | "startService" | "stopService" | "authorizeTun"
        ) {
            ui.working = Some((action, Instant::now()));
            terminal.draw(|frame| ui.render(frame))?;
            let result = ui.action(&mut state, &mut args, action).await;
            ui.working = None;
            complete(
                &mut ui,
                &state,
                action,
                result,
                &session,
                &mut saved_session,
                &mut restoring,
            )?;
            terminal.clear()?;
            engine = Some((state, args));
        } else {
            let (send, receive) = tokio::sync::oneshot::channel();
            let mut job = ui.clone();
            if action != "status" {
                ui.connection = None;
            }
            ui.working = Some((action, Instant::now()));
            task = Some((ui.page, receive));
            tokio::spawn(async move {
                let result = job.action(&mut state, &mut args, action).await;
                let _ = send.send(Finished {
                    ui: job,
                    state,
                    args,
                    result,
                    action,
                });
            });
        }
    }
    // Leave the terminal immediately. A write may already have reached the Hub;
    // wait for its result so a rotated login token can still be checkpointed.
    drop(_restore);
    if let Some((_, receiver)) = task {
        let mut finished = receiver.await?;
        complete(
            &mut finished.ui,
            &finished.state,
            finished.action,
            finished.result,
            &session,
            &mut saved_session,
            &mut restoring,
        )?;
        engine = Some((finished.state, finished.args));
    }
    if let Some((mut state, args)) = engine {
        state.run("disconnect", &args).await?;
    }
    Ok(())
}

struct Finished {
    ui: Ui,
    state: State,
    args: Value,
    result: Result<()>,
    action: &'static str,
}

fn complete(
    ui: &mut Ui,
    state: &State,
    action: &str,
    result: Result<()>,
    session: &Option<crate::session::SessionFile>,
    saved_session: &mut Option<String>,
    restoring: &mut bool,
) -> Result<()> {
    let expired = result
        .as_ref()
        .is_err_and(|error| error.to_string() == "sessionExpired");
    if let Some(file) = session.as_ref() {
        let current = state.console_session()?;
        let clear = (action == "logout" && result.is_ok()) || expired;
        if (clear && saved_session.is_some()) || (current.is_some() && current != *saved_session) {
            let next = if clear { None } else { current };
            if file.save(next.as_deref()).is_ok() {
                *saved_session = next;
            } else {
                ui.log(tr("无法保存登录状态。", "Could not save sign-in.").into());
            }
        }
    }
    if action == "poll" && (result.is_ok() || expired) {
        *restoring = false;
    }
    if expired {
        ui.account.clear();
        ui.rows.clear();
        ui.detail = Value::Null;
        ui.poll = None;
    }
    if let Err(e) = result {
        if action == "poll" && e.to_string() == "pending" {
            return Ok(());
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
        );
        ui.notice_kind = Notice::Error;
    }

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
        assert!(ui.bindings().iter().any(|key| key.caption == "F"));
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
