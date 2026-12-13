use super::*;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use russh::{ChannelMsg, client, keys::PublicKeyOrCertificate};
use serde::Serialize;
use ssh_key::{Certificate, HashAlg, private::Ed25519Keypair};
use std::time::Duration;
use tokio::time::{Instant, timeout};

#[derive(Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Policy {
    subject: String,
    fingerprint: String,
    port: u16,
    approval: bool,
    record: bool,
}

#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Pending,
    Ready,
    Active,
    Closed,
}

#[derive(Serialize)]
struct Entry {
    id: Uuid,
    account: String,
    tunnel: i32,
    revision: i32,
    target: String,
    expires: i64,
    status: Status,
    record: bool,
    #[serde(skip)]
    workspace: String,
    #[serde(skip)]
    policy: Policy,
    #[serde(skip)]
    frames: Vec<(u64, String)>,
    #[serde(skip)]
    size: usize,
}

fn supervisor(actor: &account::Model) -> bool {
    matches!(actor.role.as_str(), "admin" | "owner")
}

pub(crate) fn subject(actor: &account::Model) -> Option<String> {
    use sha2::{Digest, Sha256};
    let salt = actor.password.split('$').nth(2)?;
    if salt.len() != 32 || !salt.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let identity = format!("minghub-web-ssh:{}:{}:{salt}", actor.workspace, actor.name);
    Some(hex::encode(&Sha256::digest(identity)[..16]))
}

impl Entry {
    fn keep(&self, time: i64) -> bool {
        self.expires > time && (self.status != Status::Closed || self.record)
    }

    fn visible(&self, actor: &account::Model) -> bool {
        actor.workspace == self.workspace
            && actor.role != "viewer"
            && ((actor.name == self.account
                && subject(actor).as_ref() == Some(&self.policy.subject))
                || supervisor(actor))
    }

    fn transition(&mut self, actor: &account::Model, action: &str) -> Result<(), StatusCode> {
        if !self.visible(actor) || self.expires <= now() {
            return Err(StatusCode::NOT_FOUND);
        }
        self.status = match (self.status, action) {
            (Status::Pending, "approve") if supervisor(actor) && self.account != actor.name => {
                Status::Ready
            }
            (Status::Ready, "start")
                if self.account == actor.name
                    && subject(actor).as_ref() == Some(&self.policy.subject) =>
            {
                Status::Active
            }
            (Status::Pending | Status::Ready | Status::Active, "close") => Status::Closed,
            _ => return Err(StatusCode::FORBIDDEN),
        };
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Sessions(Mutex<HashMap<Uuid, Entry>>);

pub(crate) async fn summary(hub: &Hub, actor: &account::Model) -> Value {
    if hub.ssh.is_none() || hub.pro.origin.is_none() || actor.role == "viewer" {
        return Value::Null;
    }
    let mut entries = hub.terminals.0.lock().await;
    entries.retain(|_, entry| entry.expires > now());
    let mut list: Vec<_> = entries
        .values()
        .filter(|entry| entry.visible(actor))
        .collect();
    list.sort_by_key(|entry| entry.expires);
    json!(list)
}

struct Target {
    row: tunnel::Model,
    grant: Grant,
    policy: Policy,
    address: std::net::SocketAddr,
}

async fn resolve(
    hub: &Hub,
    actor: &account::Model,
    id: i32,
    revision: i32,
) -> Result<Target, StatusCode> {
    if actor.role == "viewer" || hub.pro.origin.is_none() {
        return Err(StatusCode::FORBIDDEN);
    }
    let authority = hub.ssh.as_ref().ok_or(StatusCode::FORBIDDEN)?;
    let row = tunnel::Entity::find_by_id(id)
        .one(&hub.db)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if row.revision != revision || !row.enabled || row.proto != "tcp" {
        return Err(StatusCode::CONFLICT);
    }
    let net = network::Entity::find_by_id(row.network)
        .filter(network::Column::Workspace.eq(&actor.workspace))
        .filter(network::Column::Embedded.eq(true))
        .one(&hub.db)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let endpoints = device::Entity::find()
        .filter(device::Column::Network.eq(net.id))
        .filter(device::Column::Id.is_in([&row.source, &row.destination]))
        .filter(device::Column::Status.eq("approved"))
        .all(&hub.db)
        .await
        .map_err(internal)?;
    let destination = endpoints
        .iter()
        .find(|node| node.id == row.destination && endpoints.len() == 2)
        .ok_or(StatusCode::FORBIDDEN)?;
    let address = format!("{}:{}", destination.ip, row.service_port)
        .parse()
        .map_err(internal)?;
    let grants: Vec<Grant> =
        serde_json::from_slice(&tokio::fs::read(&authority.grants).await.map_err(internal)?)
            .map_err(internal)?;
    let subject = subject(actor).ok_or(StatusCode::FORBIDDEN)?;
    let grant = grants
        .into_iter()
        .find(|item| {
            item.account == actor.name
                && item.workspace == actor.workspace
                && item.destination.to_string() == row.destination
                && Some(&item.login) == row.ssh_user.as_ref()
                && !item.login.eq_ignore_ascii_case("root")
                && item.expires > now() as u64
                && item.web.as_ref().is_some_and(|web| {
                    web.subject == subject
                        && i32::from(web.port) == row.service_port
                        && web.fingerprint.starts_with("SHA256:")
                })
        })
        .ok_or(StatusCode::FORBIDDEN)?;
    let policy = grant.web.clone().ok_or(StatusCode::FORBIDDEN)?;
    Ok(Target {
        row,
        grant,
        policy,
        address,
    })
}

pub(crate) async fn request(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<i32>,
    Json(input): Json<Request>,
) -> Reply {
    let actor = hub.user(&headers).await?;
    let target = resolve(&hub, &actor, id, input.revision).await?;
    let entry = Entry {
        id: Uuid::new_v4(),
        account: actor.name.clone(),
        workspace: actor.workspace.clone(),
        tunnel: id,
        revision: input.revision,
        target: format!("{}@{}", target.grant.login, target.address),
        expires: (now() + 900).min(i64::try_from(target.grant.expires).unwrap_or(i64::MAX)),
        status: if target.policy.approval {
            Status::Pending
        } else {
            Status::Ready
        },
        record: target.policy.record,
        policy: target.policy,
        frames: Vec::new(),
        size: 0,
    };
    let response = json!(entry);
    store::log(
        &hub.db,
        &actor,
        format!("申请 SSH 会话：{} {}", entry.target, entry.id),
    )
    .await
    .map_err(internal)?;
    let mut entries = hub.terminals.0.lock().await;
    let time = now();
    entries.retain(|_, item| item.keep(time));
    if entries.len() >= 32
        || entries.values().any(|item| {
            item.tunnel == id
                && item.workspace == actor.workspace
                && item.account == actor.name
                && item.status != Status::Closed
        })
    {
        return Err(StatusCode::CONFLICT);
    }
    entries.insert(entry.id, entry);
    Ok(Json(response))
}

#[derive(Deserialize)]
pub(crate) struct Action {
    action: String,
}

pub(crate) async fn manage(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(input): Json<Action>,
) -> Reply {
    let actor = hub.user(&headers).await?;
    let mut sessions = hub.terminals.0.lock().await;
    let entry = sessions
        .get_mut(&id)
        .filter(|item| item.visible(&actor) && item.expires > now())
        .ok_or(StatusCode::NOT_FOUND)?;
    let (event, reply) = match input.action.as_str() {
        "replay" if supervisor(&actor) && entry.record && entry.status == Status::Closed => {
            ("回放 SSH 会话", json!({"frames":entry.frames}))
        }
        action @ ("approve" | "close") => {
            entry.transition(&actor, action)?;
            (
                if action == "approve" {
                    "批准 SSH 会话"
                } else {
                    "关闭 SSH 会话"
                },
                json!({}),
            )
        }
        _ => return Err(StatusCode::FORBIDDEN),
    };
    drop(sessions);
    store::log(&hub.db, &actor, format!("{event}：{id}"))
        .await
        .map_err(internal)?;
    Ok(Json(reply))
}

struct Pinned(String);

impl client::Handler for Pinned {
    type Error = russh::Error;
    async fn check_server_key(
        &mut self,
        host: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        Ok(
            matches!(host,PublicKeyOrCertificate::PublicKey{key,..} if key.fingerprint(HashAlg::Sha256).to_string()==self.0),
        )
    }
}

pub(crate) async fn upgrade(
    State(hub): State<Shared>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<Response, StatusCode> {
    let origin = hub
        .pro
        .origin
        .as_deref()
        .ok_or(StatusCode::FORBIDDEN)?
        .trim_end_matches('/');
    if hub.ssh.is_none()
        || headers.get("origin").and_then(|value| value.to_str().ok()) != Some(origin)
    {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(ws
        .max_frame_size(16384)
        .max_message_size(16384)
        .on_upgrade(move |mut socket| async move {
            if serve(&hub, &mut socket).await.is_err() {
                let _ = socket.send(Message::Text("failed".into())).await;
            }
            let _ = socket.send(Message::Close(None)).await;
        }))
}

#[derive(Deserialize)]
struct Hello {
    id: Uuid,
    token: String,
}

async fn serve(hub: &Shared, socket: &mut WebSocket) -> Result<()> {
    let Some(Ok(Message::Text(first))) = timeout(Duration::from_secs(5), socket.recv()).await?
    else {
        anyhow::bail!("missing authentication")
    };
    let Hello { id, token } = serde_json::from_str(&first)?;
    ensure!(!token.starts_with("pro_"), "not a browser token");
    let mut headers = HeaderMap::new();
    headers.insert("authorization", format!("Bearer {token}").parse()?);
    let actor = hub
        .user(&headers)
        .await
        .map_err(|_| anyhow::anyhow!("expired"))?;
    let (tunnel, revision, policy, expected) = {
        let mut sessions = hub.terminals.0.lock().await;
        let entry = sessions
            .get_mut(&id)
            .ok_or_else(|| anyhow::anyhow!("unknown session"))?;
        entry
            .transition(&actor, "start")
            .map_err(|_| anyhow::anyhow!("not approved"))?;
        (
            entry.tunnel,
            entry.revision,
            entry.policy.clone(),
            entry.target.clone(),
        )
    };
    let check = async || -> Result<Target> {
        let user = hub
            .user(&headers)
            .await
            .map_err(|_| anyhow::anyhow!("expired"))?;
        ensure!(
            user.name == actor.name && user.workspace == actor.workspace,
            "identity changed"
        );
        let target = resolve(hub, &user, tunnel, revision)
            .await
            .map_err(|_| anyhow::anyhow!("revoked"))?;
        ensure!(
            target.policy == policy
                && format!("{}@{}", target.grant.login, target.address) == expected,
            "policy changed"
        );
        ensure!(
            hub.terminals
                .0
                .lock()
                .await
                .get(&id)
                .is_some_and(|entry| entry.status == Status::Active && entry.expires > now()),
            "closed"
        );
        Ok(target)
    };
    let result = tokio::select! {
        result=async {
            let target=check().await?;
            store::log(&hub.db,&actor,format!("连接 SSH 会话：{expected} {id}")).await?;
            exchange(hub,id,target,socket).await
        }=>result,
        result=async {loop {tokio::time::sleep(Duration::from_secs(2)).await; timeout(Duration::from_secs(3),check()).await??;}}=>result,
    };
    if let Some(entry) = hub.terminals.0.lock().await.get_mut(&id) {
        entry.status = Status::Closed;
    }
    store::log(&hub.db, &actor, format!("结束 SSH 会话：{id}")).await?;
    result
}

async fn exchange(hub: &Hub, id: Uuid, mut target: Target, socket: &mut WebSocket) -> Result<()> {
    let relay = hub
        .relays
        .lock()
        .await
        .get(&target.row.network)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("relay unavailable"))?;
    let authority = hub
        .ssh
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("CA unavailable"))?;
    let mut seed = Zeroizing::new([0u8; 32]);
    getrandom::fill(seed.as_mut()).map_err(|_| anyhow::anyhow!("no entropy"))?;
    let identity = PrivateKey::from(Ed25519Keypair::from_seed(&seed));
    target.grant.public_key = identity.public_key().to_openssh()?;
    let (text, _, _) = sign(&authority.key, &target.grant, now() as u64)
        .map_err(|_| anyhow::anyhow!("signing failed"))?;
    let cert = Certificate::from_openssh(&text)?;
    let deadline = Duration::from_secs(10);
    let (session, mut channel) = timeout(deadline, async {
        while relay
            .peer_manager()
            .get_msg_dst_peer(&target.address.ip())
            .await
            .0
            .is_empty()
        {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let stream = relay
            .data_plane_tcp_connect(target.address, deadline)
            .await?;
        let mut session = client::connect_stream(
            Arc::new(client::Config::default()),
            stream,
            Pinned(target.policy.fingerprint),
        )
        .await?;
        ensure!(
            session
                .authenticate_openssh_cert(
                    target.grant.login,
                    russh::keys::PrivateKeyWithHashAlg::new(Arc::new(identity), None),
                    cert
                )
                .await?
                .success(),
            "login rejected"
        );
        let mut channel = session.channel_open_session().await?;
        channel
            .request_pty(true, "xterm-256color", 80, 24, 0, 0, &[])
            .await?;
        accepted(&mut channel).await?;
        channel.request_shell(true).await?;
        accepted(&mut channel).await?;
        Ok::<_, anyhow::Error>((session, channel))
    })
    .await??;
    socket.send(Message::Text("ready".into())).await?;
    let start = Instant::now();
    let idle = tokio::time::sleep(Duration::from_secs(300));
    tokio::pin!(idle);
    loop {
        tokio::select! {
            _=&mut idle=>break,
            incoming=socket.recv()=>match incoming {
                Some(Ok(Message::Binary(data)))=>{channel.data(&data[..]).await?;idle.as_mut().reset(Instant::now()+Duration::from_secs(300));},
                Some(Ok(Message::Text(text)))=>{
                    let [cols,rows]:[u32;2]=serde_json::from_str(&text)?;
                    channel.window_change(cols.clamp(20,300),rows.clamp(5,100),0,0).await?;
                },
                Some(Ok(Message::Ping(_) | Message::Pong(_)))=>{},
                _=>break,
            },
            message=channel.wait()=>match message {
                Some(ChannelMsg::Data{data}|ChannelMsg::ExtendedData{data,..})=>{
                    if target.policy.record {
                        use base64::{Engine,engine::general_purpose::STANDARD};
                        let mut entries=hub.terminals.0.lock().await;
                        let entry=entries.get_mut(&id).ok_or_else(||anyhow::anyhow!("expired"))?;
                        entry.size+=data.len()+48;
                        ensure!(entry.size<=1024*1024,"recording limit");
                        entry.frames.push((start.elapsed().as_millis() as u64,STANDARD.encode(&data)));
                    }
                    socket.send(Message::Binary(data.to_vec().into())).await?;
                },
                None|Some(ChannelMsg::Eof|ChannelMsg::Close|ChannelMsg::ExitStatus{..})=>break,
                _=>{},
            }
        }
    }
    session
        .disconnect(russh::Disconnect::ByApplication, "", "en")
        .await?;
    Ok(())
}

async fn accepted(channel: &mut russh::Channel<client::Msg>) -> Result<()> {
    loop {
        match channel.wait().await {
            Some(ChannelMsg::Success) => return Ok(()),
            Some(ChannelMsg::WindowAdjusted { .. } | ChannelMsg::XonXoff { .. }) => continue,
            _ => anyhow::bail!("SSH channel request rejected"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use russh::client::Handler;

    fn actor(name: &str, role: &str, workspace: &str) -> account::Model {
        account::Model {
            name: name.into(),
            nickname: None,
            workspace: workspace.into(),
            role: role.into(),
            password: format!("pbkdf2$120000${}$fixture", "ab".repeat(16)),
        }
    }

    #[test]
    fn approval_is_separate_scoped_and_single_use() {
        let user = actor("alice", "operator", "home");
        let admin = actor("bob", "admin", "home");
        let mut entry = Entry {
            id: Uuid::new_v4(),
            account: user.name.clone(),
            workspace: user.workspace.clone(),
            tunnel: 1,
            revision: 1,
            target: "ops@10.77.1.2:22".into(),
            expires: now() + 60,
            status: Status::Pending,
            record: true,
            policy: Policy {
                subject: subject(&user).unwrap(),
                fingerprint: "SHA256:fixture".into(),
                port: 22,
                approval: true,
                record: true,
            },
            frames: Vec::new(),
            size: 0,
        };
        assert!(entry.transition(&user, "start").is_err());
        for denied in [
            actor("alice", "admin", "home"),
            actor("bob", "viewer", "home"),
            actor("bob", "owner", "other"),
        ] {
            assert!(entry.transition(&denied, "approve").is_err());
        }
        entry.transition(&admin, "approve").unwrap();
        assert!(entry.transition(&admin, "start").is_err());
        entry.transition(&user, "start").unwrap();
        assert!(entry.transition(&user, "start").is_err());
        entry.transition(&admin, "close").unwrap();
        assert!(entry.keep(now()));
        assert!(!entry.keep(entry.expires));
        entry.record = false;
        assert!(!entry.keep(now()));
        assert!(entry.transition(&user, "start").is_err());
        entry.status = Status::Ready;
        entry.expires = now();
        assert!(entry.transition(&user, "start").is_err());
    }

    #[tokio::test]
    async fn only_pinned_host_can_connect() {
        let key = PrivateKey::from(Ed25519Keypair::from_seed(&[3; 32]))
            .public_key()
            .clone();
        let mut pin = Pinned(key.fingerprint(HashAlg::Sha256).to_string());
        let host = PublicKeyOrCertificate::PublicKey {
            key,
            hash_alg: None,
        };
        assert!(pin.check_server_key(&host).await.unwrap());
        assert!(!Pinned(String::new()).check_server_key(&host).await.unwrap());
    }
}
