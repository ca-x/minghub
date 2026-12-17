use super::*;
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};

pub(super) struct Invite {
    issuer: String,
    workspace: String,
    network: i32,
    digest: [u8; 32],
    timed_key: Option<String>,
    expires: Instant,
}

async fn lookup(
    db: &impl sea_orm::ConnectionTrait,
    actor: &account::Model,
    id: i32,
) -> Result<network::Model, StatusCode> {
    if actor.role == "viewer" {
        return Err(StatusCode::FORBIDDEN);
    }
    network::Entity::find_by_id(id)
        .filter(network::Column::Workspace.eq(&actor.workspace))
        .one(db)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)
}

#[derive(Default, Deserialize)]
pub(super) struct InviteInput {
    timed_key: Option<String>,
}

async fn validate_timed_key(
    tx: &DatabaseTransaction,
    id: i32,
    key: &str,
) -> Result<(), StatusCode> {
    if !key.starts_with("tmp_") || key.len() > 128 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let (network, grant) = store::access::resolve(tx, key)
        .await
        .map_err(|_| StatusCode::GONE)?;
    let grant = grant.ok_or(StatusCode::BAD_REQUEST)?;
    if network.id != id {
        return Err(StatusCode::NOT_FOUND);
    }
    if [grant.join_until, grant.expires]
        .into_iter()
        .flatten()
        .any(|end| end <= now())
    {
        return Err(StatusCode::GONE);
    }
    Ok(())
}

pub(super) async fn invite(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<i32>,
    input: Option<Json<InviteInput>>,
) -> Reply {
    let Json(input) = input.unwrap_or_default();
    let actor = hub.user(&headers).await?;
    let tx = hub.db.begin().await.map_err(internal)?;
    let net = lookup(&tx, &actor, id).await?;
    if let Some(key) = input.timed_key.as_deref() {
        validate_timed_key(&tx, id, key).await?;
    }
    let origin = hub
        .pro
        .origin
        .as_deref()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    hub.relay_host(&tx)
        .await?
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    store::log(&tx, &actor, format!("生成 Ming 接入码：{}", net.name))
        .await
        .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    let mut codes = hub.invites.lock().await;
    let now = Instant::now();
    codes.retain(|_, i| i.expires > now && !(i.network == id && i.issuer == actor.name));
    if codes.len() >= 4096 {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    let code = Uuid::new_v4();
    codes.insert(
        code,
        Invite {
            issuer: actor.name,
            workspace: actor.workspace,
            network: id,
            digest: Sha256::digest(net.token.as_bytes()).into(),
            timed_key: input.timed_key,
            expires: now + Duration::from_secs(120),
        },
    );
    let mut link = url::Url::parse("ming://join?v=1").unwrap();
    link.query_pairs_mut()
        .append_pair("hub", origin)
        .append_pair("code", &code.to_string());
    Ok(Json(json!({"link":link.as_str(),"ttl":120})))
}

#[derive(Deserialize)]
pub(super) struct Claim {
    code: Uuid,
}

pub(super) async fn redeem(State(hub): State<Shared>, Json(claim): Json<Claim>) -> Reply {
    let i = hub
        .invites
        .lock()
        .await
        .remove(&claim.code)
        .filter(|i| i.expires > Instant::now())
        .ok_or(StatusCode::GONE)?;
    let tx = hub.db.begin().await.map_err(internal)?;
    let actor = account::Entity::find_by_id(i.issuer)
        .one(&tx)
        .await
        .map_err(internal)?
        .filter(|a| a.workspace == i.workspace)
        .ok_or(StatusCode::GONE)?;
    let net = lookup(&tx, &actor, i.network).await?;
    if Sha256::digest(net.token.as_bytes())[..] != i.digest {
        return Err(StatusCode::GONE);
    }
    if let Some(key) = i.timed_key.as_deref() {
        validate_timed_key(&tx, net.id, key)
            .await
            .map_err(|_| StatusCode::GONE)?;
    }
    let token = match i.timed_key {
        Some(key) => key,
        None => store::access::issue(&tx, net.id, Some(now() + 600), None)
            .await
            .map_err(internal)?,
    };
    let host = hub
        .relay_host(&tx)
        .await?
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    store::log(&tx, &actor, format!("兑换 Ming 接入码：{}", net.name))
        .await
        .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    Ok(Json(
        json!({"name":net.name,"endpoint":format!("tcp://{host}:{}",hub.config_port),"token":token}),
    ))
}

#[tokio::test]
async fn ming_single_use_and_revocation() -> Result<()> {
    let db = store::open("sqlite::memory:").await?;
    let actor = account::ActiveModel {
        name: Set("admin".into()),
        role: Set("admin".into()),
        password: Set("fixture".into()),
        workspace: Set("lab".into()),
        ..Default::default()
    }
    .insert(&db)
    .await?;
    let mut hub = Hub::new(db, Some("localhost".into()), 22020, 11010).await?;
    Arc::get_mut(&mut hub).unwrap().pro.origin = Some("https://example.org/base".into());
    hub.sessions.lock().await.insert(
        "session".into(),
        Session {
            name: actor.name.clone(),
            hash: actor.password.clone(),
            expires: now() + 100,
        },
    );
    let mut headers = HeaderMap::new();
    headers.insert("authorization", "Bearer session".parse()?);
    let row = network::ActiveModel {
        workspace: Set("lab".into()),
        name: Set("test".into()),
        mesh: Set("lab".into()),
        secret: Set("hidden".into()),
        token: Set("dek_sensitive".into()),
        subnet: Set("10.77.1".into()),
        peer: Set("tcp://localhost:11010".into()),
        embedded: Set(false),
        shared: Set(None),
        ip_mode: Set("ipv4".into()),
        no_tun: Set(true),
        disable_p2p: Set(true),
        revision: Set(1),
        ..Default::default()
    }
    .insert(&hub.db)
    .await?;
    let issue = async |timed_key| {
        let Json(v) = invite(
            State(hub.clone()),
            headers.clone(),
            Path(row.id),
            Some(Json(InviteInput { timed_key })),
        )
        .await
        .unwrap();
        let link = v["link"].as_str().unwrap();
        assert!(!link.contains("sensitive"));
        let url = url::Url::parse(link).unwrap();
        assert_eq!(url.host_str(), Some("join"));
        let pairs = url.query_pairs().collect::<HashMap<_, _>>();
        assert_eq!(pairs["hub"], "https://example.org/base");
        Uuid::parse_str(&pairs["code"]).unwrap()
    };
    let claim = async |code| redeem(State(hub.clone()), Json(Claim { code })).await;
    let id = issue(None).await;
    let (a, b) = tokio::join!(claim(id), claim(id));
    assert_ne!(a.is_ok(), b.is_ok());
    let grant_reply = a.or(b).unwrap().0;
    let tx = hub.db.begin().await?;
    let (_, grant) = store::access::resolve(&tx, grant_reply["token"].as_str().unwrap()).await?;
    let grant = grant.unwrap();
    assert!(
        grant
            .join_until
            .is_some_and(|deadline| deadline > now() && deadline <= now() + 600)
    );
    assert_eq!(grant.expires, None);
    tx.commit().await?;
    let old = issue(None).await;
    let id = issue(None).await;
    assert_eq!(claim(old).await.unwrap_err(), StatusCode::GONE);
    hub.invites.lock().await.get_mut(&id).unwrap().expires = Instant::now();
    assert_eq!(claim(id).await.unwrap_err(), StatusCode::GONE);
    let timed_key = store::access::issue(&hub.db, row.id, Some(now() + 60), None).await?;
    let id = issue(Some(timed_key.clone())).await;
    assert_eq!(claim(id).await.unwrap().0["token"], timed_key);
    let id = issue(Some(timed_key.clone())).await;
    store::access::pass::Entity::delete_by_id(store::token_digest(&timed_key))
        .exec(&hub.db)
        .await?;
    assert_eq!(claim(id).await.unwrap_err(), StatusCode::GONE);
    let id = issue(None).await;
    let mut edit = row.clone().into_active_model();
    edit.token = Set("changed".into());
    edit.update(&hub.db).await?;
    assert_eq!(claim(id).await.unwrap_err(), StatusCode::GONE);
    let id = issue(None).await;
    let mut user = actor.into_active_model();
    user.workspace = Set("other".into());
    let user = user.update(&hub.db).await?;
    assert_eq!(claim(id).await.unwrap_err(), StatusCode::GONE);
    assert_eq!(
        invite(State(hub.clone()), headers.clone(), Path(row.id), None)
            .await
            .unwrap_err(),
        StatusCode::NOT_FOUND
    );
    let mut user = user.into_active_model();
    user.role = Set("viewer".into());
    user.update(&hub.db).await?;
    assert_eq!(
        invite(State(hub.clone()), headers, Path(row.id), None)
            .await
            .unwrap_err(),
        StatusCode::FORBIDDEN
    );
    Ok(())
}

// Report counts, never a device registry. UTC daily buckets expire on access.
#[derive(Clone, Debug, Hash, Eq, PartialEq, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Platform {
    client: String,
    version: String,
    os: String,
    arch: String,
}
impl Platform {
    fn valid(&self) -> bool {
        matches!(self.client.as_str(), "ming" | "ming-cli")
            && matches!(
                self.os.as_str(),
                "windows" | "linux" | "macos" | "android" | "ios"
            )
            && matches!(self.arch.as_str(), "x86_64" | "aarch64" | "arm" | "x86")
            && self.version.split('.').count() == 3
            && self.version.split('.').all(|n| {
                n.len() <= 5 && n.bytes().all(|b| b.is_ascii_digit()) && n.parse::<u16>().is_ok()
            })
    }
}
#[derive(Default)]
pub(super) struct Reports {
    day: i64,
    totals: HashMap<(String, Platform), u64>,
}
impl Reports {
    fn rotate(&mut self, timestamp: i64) {
        let day = timestamp.div_euclid(86400);
        if self.day != day {
            self.day = day;
            self.totals.clear();
        }
    }
}
pub(super) async fn report(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Json(platform): Json<Platform>,
) -> Reply {
    let user = hub.user(&headers).await?;
    if !platform.valid() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut reports = hub.reports.lock().await;
    reports.rotate(now());
    let key = (user.workspace, platform);
    if reports.totals.len() >= 4096 && !reports.totals.contains_key(&key) {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    let count = reports.totals.entry(key).or_default();
    *count = count.saturating_add(1);
    Ok(Json(json!({"ok":true})))
}
pub(super) async fn summary(State(hub): State<Shared>, headers: HeaderMap) -> Reply {
    let user = hub.user(&headers).await?;
    if user.role != "admin" {
        return Err(StatusCode::FORBIDDEN);
    }
    let mut reports = hub.reports.lock().await;
    reports.rotate(now());
    let rows = reports
        .totals
        .iter()
        .filter(|((workspace, _), _)| workspace == &user.workspace)
        .map(|((_, platform), count)| json!({"platform":platform,"count":count}))
        .collect::<Vec<_>>();
    Ok(Json(json!({"since":reports.day*86400,"reports":rows})))
}

#[cfg(test)]
mod telemetry_tests {
    use super::*;
    #[test]
    fn only_aggregate_platform_fields_and_expire_at_midnight() {
        let mut v = json!({"client":"ming","version":"0.1.0","os":"android","arch":"aarch64"});
        let p: Platform = serde_json::from_value(v.clone()).unwrap();
        assert!(p.valid());
        v["machine"] = json!("private");
        assert!(serde_json::from_value::<Platform>(v).is_err());
        let mut r = Reports::default();
        r.totals.insert(("test".into(), p), 1);
        r.rotate(86399);
        assert_eq!(r.totals.len(), 1);
        r.rotate(86400);
        assert!(r.totals.is_empty());
    }
}

#[cfg(test)]
#[tokio::test]
async fn report_visibility_is_scoped_to_workspace_admins() -> Result<()> {
    let db = store::open("sqlite::memory:").await?;
    for (name, role, workspace) in [
        ("one", "admin", "a"),
        ("two", "admin", "b"),
        ("reader", "viewer", "a"),
    ] {
        account::ActiveModel {
            name: Set(name.into()),
            role: Set(role.into()),
            workspace: Set(workspace.into()),
            password: Set("fixture".into()),
            ..Default::default()
        }
        .insert(&db)
        .await?;
    }
    let hub = Hub::new(db, None, 22020, 11010).await?;
    for name in ["one", "two", "reader"] {
        hub.sessions.lock().await.insert(
            name.into(),
            Session {
                name: name.into(),
                hash: "fixture".into(),
                expires: now() + 600,
            },
        );
    }
    let headers = |name: &str| {
        let mut h = HeaderMap::new();
        h.insert("authorization", format!("Bearer {name}").parse().unwrap());
        h
    };
    let state = State(hub);
    let platform = serde_json::from_value(
        json!({"client":"ming","version":"0.1.0","os":"linux","arch":"x86_64"}),
    )?;
    let _ = report(state.clone(), headers("reader"), Json(platform))
        .await
        .unwrap();
    assert_eq!(
        summary(state.clone(), headers("reader")).await.unwrap_err(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        summary(state.clone(), headers("one")).await.unwrap().0["reports"][0]["count"],
        1
    );
    assert_eq!(
        summary(state, headers("two")).await.unwrap().0["reports"],
        json!([])
    );
    Ok(())
}
