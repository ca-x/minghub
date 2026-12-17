pub(super) mod sharing;
use super::{source::SourceIp, *};
use crate::admission::LIMITS;
use crate::store::{enrollment, membership, refresh_grant, registration};
use axum::{Form, routing::delete};
use std::net::IpAddr;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::HeartbeatRequest;

    #[test]
    fn public_urls_preserve_paths_and_reject_unsafe_inputs() {
        for (input, expected) in [
            ("https://example.org/", "https://example.org"),
            (
                "https://example.org/console/",
                "https://example.org/console",
            ),
            (
                "https://example.org/private/console",
                "https://example.org/private/console",
            ),
            (
                "http://localhost:8080/console",
                "http://localhost:8080/console",
            ),
        ] {
            assert_eq!(public_url(input).unwrap(), expected);
            let grants = Grants {
                origin: Some(expected.into()),
                challenges: Mutex::default(),
            };
            assert!(
                grants.matches_origin(
                    &url::Url::parse(input)
                        .unwrap()
                        .origin()
                        .ascii_serialization()
                )
            );
            assert!(!grants.matches_origin("https://attacker.example"));
            assert!(!grants.matches_origin("null"));
            assert!(!grants.matches_origin("https://example.org/console"));
        }
        for input in [
            "http://example.org/console",
            "https://user:password@example.org/console",
            "https://example.org/console?next=evil",
            "https://example.org/console#fragment",
            "https://example.org/a/../console",
            "https://example.org/%2fconsole",
            "https://example.org//console",
            "https://example.org/<script>",
            "https://example.org/healthz",
            "https://example.org/healthz/",
            "https://example.org/console//",
            "https://example.org///",
        ] {
            assert!(public_url(input).is_err(), "{input}");
        }
    }

    #[tokio::test]
    async fn device_grants_rotate_and_memberships_are_scoped() -> Result<()> {
        let file = std::env::temp_dir().join(format!("minghub-pro-{}.db", Uuid::new_v4()));
        let url = format!("sqlite://{}?mode=rwc", file.display());
        let db = store::open(&url).await?;
        account::ActiveModel {
            mask_addresses: Set(None),
            nickname: Set(None),
            name: Set("admin".into()),
            role: Set("admin".into()),
            workspace: Set("home".into()),
            password: Set("fixture".into()),
        }
        .insert(&db)
        .await?;
        let mut hub = Hub::new(db.clone(), None, 22020, 11010).await?;
        Arc::get_mut(&mut hub).unwrap().pro.origin = Some("https://example.org".into());
        let state = State(hub.clone());
        let mut headers = HeaderMap::new();
        headers.insert("authorization", "Bearer browser".parse()?);
        hub.sessions.lock().await.insert(
            "browser".into(),
            Session {
                name: "admin".into(),
                hash: "fixture".into(),
                expires: now() + 600,
            },
        );
        let Json(info) = start(state.clone(), SourceIp("192.0.2.1".parse()?))
            .await
            .unwrap();
        for _ in 1..LIMITS.challenges_ip {
            let _ = start(state.clone(), SourceIp("192.0.2.1".parse()?))
                .await
                .unwrap();
        }
        assert_eq!(
            start(state.clone(), SourceIp("192.0.2.1".parse()?))
                .await
                .unwrap_err(),
            StatusCode::TOO_MANY_REQUESTS
        );
        let _ = start(state.clone(), SourceIp("192.0.2.2".parse()?))
            .await
            .unwrap();
        let poll = || {
            Form(Poll {
                device_code: info["device_code"].as_str().unwrap().into(),
                grant_type: "urn:ietf:params:oauth:grant-type:device_code".into(),
            })
        };
        assert_eq!(
            exchange(state.clone(), poll()).await.unwrap_err().1["error"],
            "authorization_pending"
        );
        let _ = confirm(
            state.clone(),
            headers.clone(),
            Json(Decision {
                code: info["user_code"].as_str().unwrap().into(),
                approve: true,
            }),
        )
        .await
        .unwrap();
        let Json(session) = exchange(state.clone(), poll()).await.unwrap();
        assert!(exchange(state.clone(), poll()).await.is_err());
        drop(state);
        drop(hub);
        db.close().await?;
        let db = store::open(&url).await?;
        let state = State(Hub::new(db.clone(), None, 22020, 11010).await?);
        let request = || {
            Form(Refresh {
                refresh_token: session["refresh_token"].as_str().unwrap().into(),
            })
        };
        let Json(rotated) = refresh(state.clone(), request()).await.unwrap();
        assert!(refresh(state.clone(), request()).await.is_err());
        headers.insert(
            "authorization",
            format!("Bearer {}", rotated["access_token"].as_str().unwrap()).parse()?,
        );
        assert_eq!(
            networks(state.clone(), headers.clone(), Path("other".into()))
                .await
                .unwrap_err(),
            StatusCode::FORBIDDEN
        );
        let Json(key) = create_key(
            state.clone(),
            headers.clone(),
            Path("home".into()),
            Json(NewKey {
                display_name: "test".into(),
            }),
        )
        .await
        .unwrap();
        let heartbeat = HeartbeatRequest {
            machine_id: Some(Uuid::new_v4().into()),
            user_token: key["bootstrap_token"].as_str().unwrap().into(),
            ..Default::default()
        };
        assert!(store::pro_heartbeat(&db, &heartbeat).await?.is_empty());
        let Json(list) = devices(state.clone(), headers.clone(), Path("home".into()))
            .await
            .unwrap();
        let device_id = list[0]["id"].as_str().unwrap();
        let mut ids = Vec::new();
        for name in ["studio", "home"] {
            let Json(created) = change(
                state.clone(),
                headers.clone(),
                Json(Change::Create {
                    ipv4_cidr: None,
                    network_name: String::new(),
                    network_secret: String::new(),
                    shared: false,
                    ip_mode: "ipv4".into(),
                    name: name.into(),
                    peer: "tcp://localhost:11010".into(),
                    no_tun: true,
                    disable_p2p: false,
                }),
            )
            .await
            .unwrap();
            let net = serde_json::from_value(created["created"].clone())?;
            let Json(joined) = attach(
                state.clone(),
                headers.clone(),
                Path(("home".into(), net)),
                Json(Attach {
                    device_id: device_id.into(),
                }),
            )
            .await
            .unwrap();
            ids.push(joined["node"]["id"].as_str().unwrap().to_owned());
        }
        for _ in 1..LIMITS.pro_per_key {
            let mut candidate = heartbeat.clone();
            candidate.machine_id = Some(Uuid::new_v4().into());
            store::pro_heartbeat(&db, &candidate).await?;
        }
        let mut over_limit = heartbeat.clone();
        over_limit.machine_id = Some(Uuid::new_v4().into());
        assert!(store::pro_heartbeat(&db, &over_limit).await.is_err());
        store::expire_pro(&db, now() + LIMITS.pro_age + 1).await?;
        assert_eq!(registration::Entity::find().all(&db).await?.len(), 1);
        assert_eq!(license::seats(&db).await?.len(), 1);
        assert_eq!(store::pro_heartbeat(&db, &heartbeat).await?.len(), 2);
        let _ = detach(state, headers, Path(("home".into(), ids[0].clone())))
            .await
            .unwrap();
        assert_eq!(
            store::pro_heartbeat(&db, &heartbeat)
                .await?
                .iter()
                .filter(|(_, node)| node.status == "approved")
                .count(),
            1
        );
        db.close().await?;
        std::fs::remove_file(file)?;
        Ok(())
    }
}

struct Challenge {
    code: String,
    expires: i64,
    grant: Option<Session>,
    denied: bool,
    source: IpAddr,
}

pub(super) struct Grants {
    pub(super) origin: Option<String>,
    challenges: Mutex<HashMap<String, Challenge>>,
}

impl Grants {
    pub(super) fn base_path(&self) -> String {
        self.origin
            .as_deref()
            .and_then(|value| url::Url::parse(value).ok())
            .map(|value| value.path().trim_end_matches('/').to_owned())
            .unwrap_or_default()
    }

    pub(super) fn matches_origin(&self, origin: &str) -> bool {
        self.origin
            .as_deref()
            .and_then(|value| url::Url::parse(value).ok())
            .is_some_and(|value| value.origin().ascii_serialization() == origin)
    }

    pub(super) fn new() -> Result<Self> {
        let origin = std::env::var("MINGHUB_PUBLIC_URL")
            .ok()
            .filter(|value| !value.is_empty())
            .map(|value| public_url(&value))
            .transpose()?;
        Ok(Self {
            origin,
            challenges: Mutex::default(),
        })
    }
}

fn public_url(value: &str) -> Result<String> {
    let url = url::Url::parse(value)?;
    let path = url.path().strip_suffix('/').unwrap_or(url.path());
    ensure!(
        (url.scheme() == "https"
            || (url.scheme() == "http"
                && matches!(url.host_str(), Some("127.0.0.1" | "localhost"))))
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && path != "/healthz"
            && (path.is_empty()
                || path
                    .strip_prefix('/')
                    .unwrap_or(path)
                    .split('/')
                    .all(|segment| {
                        !segment.is_empty()
                            && segment
                                .bytes()
                                .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
                    }))
            && value.strip_suffix('/').unwrap_or(value)
                == format!("{}{path}", url.origin().ascii_serialization()),
        "MINGHUB_PUBLIC_URL must be an HTTPS URL (or local HTTP loopback) with an optional plain path and no credentials, query or fragment"
    );
    Ok(format!("{}{path}", url.origin().ascii_serialization()))
}

pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/auth/device", post(start))
        .route("/auth/device/confirm", post(confirm))
        .route("/auth/device/token", post(exchange))
        .route("/auth/device/refresh", post(refresh))
        .route("/auth/me", get(me))
        .route("/ming/telemetry", post(ming::report).get(ming::summary))
        .route("/releases/latest", get(release))
        .route("/regions", get(regions))
        .route("/tenants/{tenant}/networks", get(networks).post(create))
        .route("/tenants/{tenant}/networks/{net}", delete(remove_network))
        .route(
            "/tenants/{tenant}/files",
            post(sharing::files)
                .layer(axum::extract::DefaultBodyLimit::max(sharing::MAX_REQUEST))
                .layer(axum::middleware::from_fn(sharing::limit_requests)),
        )
        .route("/tenants/{tenant}/sharing", post(sharing::patch))
        .route("/tenants/{tenant}/devices", get(devices))
        .route(
            "/tenants/{tenant}/networks/{net}/nodes",
            get(nodes).post(attach),
        )
        .route(
            "/tenants/{tenant}/networks/{net}/subnet-routes",
            get(routes),
        )
        .route("/tenants/{tenant}/nodes/{id}/config", get(config))
        .route("/tenants/{tenant}/nodes/{id}/remove", post(detach))
        .route(
            "/tenants/{tenant}/device-enrollment-keys",
            get(keys).post(create_key),
        )
        .route(
            "/tenants/{tenant}/device-enrollment-keys/{key}/secret",
            get(secret),
        )
        .layer(axum::middleware::map_response(
            |mut response: Response| async move {
                response.headers_mut().insert(
                    "cache-control",
                    axum::http::HeaderValue::from_static("no-store"),
                );
                response
            },
        ))
}

async fn start(State(hub): State<Shared>, SourceIp(source): SourceIp) -> Reply {
    let origin = hub
        .pro
        .origin
        .as_deref()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?
        .trim_end_matches('/');
    let mut pending = hub.pro.challenges.lock().await;
    pending.retain(|_, challenge| challenge.expires > now());
    if pending.len() >= LIMITS.challenges
        || pending
            .values()
            .filter(|item| item.source == source)
            .count()
            >= LIMITS.challenges_ip
    {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    let device = Uuid::new_v4().simple().to_string();
    let code = Uuid::new_v4().simple().to_string()[..10].to_uppercase();
    if pending.values().any(|item| item.code == code) {
        return Err(StatusCode::CONFLICT);
    }
    pending.insert(
        device.clone(),
        Challenge {
            code: code.clone(),
            grant: None,
            denied: false,
            source,
            expires: now() + 600,
        },
    );
    Ok(Json(
        json!({"device_code":device,"user_code":code,"verification_uri":format!("{origin}/?device"),"verification_uri_complete":format!("{origin}/?device={code}"),"interval":5,"expires_in":600}),
    ))
}

#[derive(Deserialize)]
struct Decision {
    code: String,
    approve: bool,
}

async fn confirm(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<Decision>,
) -> Reply {
    let user = hub.user(&headers).await?;
    if bearer(&headers)?.starts_with("pro_") {
        return Err(StatusCode::FORBIDDEN);
    }
    let mut challenges = hub.pro.challenges.lock().await;
    let pending = challenges
        .values_mut()
        .find(|entry| {
            entry.code.eq_ignore_ascii_case(input.code.trim())
                && entry.expires > now()
                && entry.grant.is_none()
                && !entry.denied
        })
        .ok_or(StatusCode::NOT_FOUND)?;
    store::log(
        &hub.db,
        &user,
        if input.approve {
            "授权 Pro 客户端"
        } else {
            "拒绝 Pro 客户端"
        }
        .into(),
    )
    .await
    .map_err(internal)?;
    pending.denied = !input.approve;
    if input.approve {
        pending.grant = Some(Session {
            name: user.name,
            hash: user.password,
            expires: now() + 30 * 86400,
        });
    }
    Ok(Json(json!({})))
}

type OAuthReply = Result<Json<Value>, (StatusCode, Json<Value>)>;
fn oauth_error(error: &str) -> (StatusCode, Json<Value>) {
    (StatusCode::BAD_REQUEST, Json(json!({"error":error})))
}

async fn issue(hub: &Hub, tx: DatabaseTransaction, session: Session) -> OAuthReply {
    let issued = now();
    if session.expires <= issued {
        return Err(oauth_error("invalid_grant"));
    }
    let access = format!("pro_{}", Uuid::new_v4().simple());
    let refresh = Uuid::new_v4().simple().to_string();
    let lifetime = 3600.min(session.expires - issued);
    refresh_grant::Entity::delete_many()
        .filter(refresh_grant::Column::Expires.lte(issued))
        .exec(&tx)
        .await
        .map_err(|_| oauth_error("server_error"))?;
    refresh_grant::ActiveModel {
        digest: Set(store::token_digest(&refresh)),
        account: Set(session.name.clone()),
        credential_digest: Set(store::token_digest(&session.hash)),
        expires: Set(session.expires),
    }
    .insert(&tx)
    .await
    .map_err(|_| oauth_error("server_error"))?;
    tx.commit().await.map_err(|_| oauth_error("server_error"))?;
    let mut sessions = hub.sessions.lock().await;
    sessions.retain(|_, value| value.expires > now());
    sessions.insert(
        access.clone(),
        Session {
            expires: issued + lifetime,
            ..session
        },
    );
    Ok(Json(
        json!({"access_token":access,"refresh_token":refresh,"token_type":"Bearer","expires_in":lifetime}),
    ))
}

#[derive(Deserialize)]
struct Poll {
    device_code: String,
    grant_type: String,
}
async fn exchange(State(hub): State<Shared>, Form(input): Form<Poll>) -> OAuthReply {
    if input.grant_type != "urn:ietf:params:oauth:grant-type:device_code" {
        return Err(oauth_error("unsupported_grant_type"));
    }
    let session = {
        let mut pending = hub.pro.challenges.lock().await;
        let entry = pending
            .get_mut(&input.device_code)
            .ok_or_else(|| oauth_error("expired_token"))?;
        if entry.expires <= now() {
            return Err(oauth_error("expired_token"));
        }
        if entry.denied {
            return Err(oauth_error("access_denied"));
        }
        let session = entry
            .grant
            .take()
            .ok_or_else(|| oauth_error("authorization_pending"))?;
        pending.remove(&input.device_code);
        session
    };
    let tx = hub
        .db
        .begin()
        .await
        .map_err(|_| oauth_error("server_error"))?;
    let user = account::Entity::find_by_id(&session.name)
        .one(&tx)
        .await
        .map_err(|_| oauth_error("server_error"))?;
    if user.is_none_or(|user| user.password != session.hash) {
        return Err(oauth_error("invalid_grant"));
    }
    issue(&hub, tx, session).await
}

#[derive(Deserialize)]
struct Refresh {
    refresh_token: String,
}
async fn refresh(State(hub): State<Shared>, Form(input): Form<Refresh>) -> OAuthReply {
    let tx = hub
        .db
        .begin()
        .await
        .map_err(|_| oauth_error("server_error"))?;
    let grant = refresh_grant::Entity::find_by_id(store::token_digest(&input.refresh_token))
        .filter(refresh_grant::Column::Expires.gt(now()))
        .one(&tx)
        .await
        .map_err(|_| oauth_error("server_error"))?
        .ok_or_else(|| oauth_error("invalid_grant"))?;
    let user = account::Entity::find_by_id(&grant.account)
        .one(&tx)
        .await
        .map_err(|_| oauth_error("server_error"))?
        .filter(|user| store::token_digest(&user.password) == grant.credential_digest)
        .ok_or_else(|| oauth_error("invalid_grant"))?;
    refresh_grant::Entity::delete_by_id(grant.digest)
        .exec(&tx)
        .await
        .map_err(|_| oauth_error("server_error"))?;
    issue(
        &hub,
        tx,
        Session {
            name: user.name,
            hash: user.password,
            expires: grant.expires,
        },
    )
    .await
}

async fn me(State(hub): State<Shared>, headers: HeaderMap) -> Reply {
    let actor = hub.user(&headers).await?;
    Ok(Json(
        json!({"user":{"id":actor.name,"display_name":actor.name},"tenants":[{"id":actor.workspace,"name":actor.workspace}]}),
    ))
}

async fn release(State(hub): State<Shared>) -> Reply {
    let endpoint = hub
        .relay_host(&hub.db)
        .await?
        .map(|host| format!("tcp://{host}:{}", hub.config_port));
    Ok(Json(
        json!({"stable":{"version":"v2.7.1"},"web_config_server_url":endpoint}),
    ))
}

async fn regions(State(hub): State<Shared>, headers: HeaderMap) -> Reply {
    hub.user(&headers).await?;
    Ok(Json(
        json!([{"id":"local","code":"local","display_name":"MingHub","status":"active"}]),
    ))
}

async fn actor(
    hub: &Hub,
    headers: &HeaderMap,
    tenant: &str,
    write: bool,
) -> Result<account::Model, StatusCode> {
    let user = hub.user(headers).await?;
    if user.workspace != tenant || (write && user.role == "viewer") {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(user)
}

fn network_view(net: &network::Model) -> Value {
    json!({"id":net.id.to_string(),"name":net.name,"regions":["local"],"network_name":net.mesh,"ipv4_cidr":format!("{}.0/24",net.subnet),"lifecycle_state":"active"})
}

async fn networks(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(tenant): Path<String>,
) -> Reply {
    actor(&hub, &headers, &tenant, false).await?;
    let rows = network::Entity::find()
        .filter(network::Column::Workspace.eq(tenant))
        .all(&hub.db)
        .await
        .map_err(internal)?;
    let tier = license::plan(&hub.db, hub.host.as_deref())
        .await
        .map_err(internal)?
        .active_tier();
    let defaults = if tier >= 2 && !rows.is_empty() {
        policy::Entity::find()
            .filter(policy::Column::Network.is_in(rows.iter().map(|net| net.id)))
            .filter(policy::Column::Target.is_in(rows.iter().map(|net| net.id.to_string())))
            .all(&hub.db)
            .await
            .map_err(internal)?
            .into_iter()
            .filter(|row| row.target == row.network.to_string())
            .map(|row| (row.network, row.body))
            .collect::<std::collections::HashMap<_, _>>()
    } else {
        Default::default()
    };
    Ok(Json(Value::Array(
        rows.iter()
            .map(|net| {
                let mut view = network_view(net);
                if let Some(body) = defaults.get(&net.id)
                    && let Ok(fields) = serde_json::from_str::<Value>(body)
                    && fields["enable_magic_dns"] == true
                {
                    let zone = (tier >= 3)
                        .then(|| fields["dns"]["domain"].as_str())
                        .flatten()
                        .unwrap_or(easytier_core::config::toml::DEFAULT_ET_DNS_ZONE);
                    view["magic_dns_domain"] = json!(zone.trim_end_matches('.'));
                }
                view
            })
            .collect(),
    )))
}

#[derive(Deserialize)]
struct Create {
    name: String,
    regions: Vec<String>,
    ipv4_cidr: Option<String>,
}
async fn create(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(tenant): Path<String>,
    Json(input): Json<Create>,
) -> Reply {
    actor(&hub, &headers, &tenant, true).await?;
    if input.regions.iter().any(|region| region != "local") {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let Json(result) = change(
        State(hub.clone()),
        headers,
        Json(Change::Create {
            ipv4_cidr: input.ipv4_cidr,
            network_name: String::new(),
            network_secret: String::new(),
            shared: true,
            ip_mode: "ipv4".into(),
            name: input.name,
            peer: String::new(),
            no_tun: false,
            disable_p2p: false,
        }),
    )
    .await?;
    let id = serde_json::from_value(result["created"].clone()).map_err(internal)?;
    Ok(Json(network_view(&find_net(&hub, &tenant, id).await?)))
}

async fn remove_network(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((tenant, id)): Path<(String, i32)>,
) -> Reply {
    actor(&hub, &headers, &tenant, true).await?;
    change(State(hub), headers, Json(Change::DeleteNetwork { id })).await
}

async fn find_net(hub: &Hub, tenant: &str, id: i32) -> Result<network::Model, StatusCode> {
    network::Entity::find_by_id(id)
        .filter(network::Column::Workspace.eq(tenant))
        .one(&hub.db)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)
}

fn key_view(key: &enrollment::Model) -> Value {
    json!({"id":key.id,"display_name":key.name,"reusable":true,"lifecycle_state":"active"})
}

fn owned(user: &account::Model) -> sea_orm::Select<enrollment::Entity> {
    enrollment::Entity::find()
        .filter(enrollment::Column::Workspace.eq(&user.workspace))
        .filter(enrollment::Column::Owner.eq(&user.name))
}

async fn keys(State(hub): State<Shared>, headers: HeaderMap, Path(tenant): Path<String>) -> Reply {
    let user = actor(&hub, &headers, &tenant, true).await?;
    let rows = owned(&user).all(&hub.db).await.map_err(internal)?;
    Ok(Json(Value::Array(rows.iter().map(key_view).collect())))
}

#[derive(Deserialize)]
struct NewKey {
    display_name: String,
}
async fn create_key(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(tenant): Path<String>,
    Json(input): Json<NewKey>,
) -> Reply {
    let user = actor(&hub, &headers, &tenant, true).await?;
    if !(1..=128).contains(&input.display_name.trim().len()) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let tx = hub.db.begin().await.map_err(internal)?;
    let key = match owned(&user)
        .filter(enrollment::Column::Name.eq(&input.display_name))
        .one(&tx)
        .await
        .map_err(internal)?
    {
        Some(existing) => existing,
        None => enrollment::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            owner: Set(user.name.clone()),
            workspace: Set(tenant),
            name: Set(input.display_name),
            token: Set(format!("prok_{}", Uuid::new_v4().simple())),
        }
        .insert(&tx)
        .await
        .map_err(internal)?,
    };
    store::log(&tx, &user, "签发 Pro 接入密钥".into())
        .await
        .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    Ok(Json(
        json!({"enrollment_key":key_view(&key),"bootstrap_token":key.token}),
    ))
}

async fn secret(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((tenant, id)): Path<(String, String)>,
) -> Reply {
    let user = actor(&hub, &headers, &tenant, true).await?;
    let key = owned(&user)
        .filter(enrollment::Column::Id.eq(id))
        .one(&hub.db)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    store::log(&hub.db, &user, "查看 Pro 接入密钥".into())
        .await
        .map_err(internal)?;
    Ok(Json(json!({"bootstrap_token":key.token})))
}

fn connection(seen: i64) -> &'static str {
    if now() - seen < 20 {
        "online"
    } else {
        "offline"
    }
}

async fn devices(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(tenant): Path<String>,
) -> Reply {
    let user = actor(&hub, &headers, &tenant, false).await?;
    let ids = owned(&user)
        .all(&hub.db)
        .await
        .map_err(internal)?
        .into_iter()
        .map(|key| key.id);
    let rows = registration::Entity::find()
        .filter(registration::Column::Key.is_in(ids))
        .all(&hub.db)
        .await
        .map_err(internal)?;
    Ok(Json(Value::Array(rows.iter().map(|row|json!({"id":row.id,"machine_id":row.machine,"hostname":row.hostname,"os":row.os,"tenant_id":tenant,"enrollment_key_id":row.key,"approval_state":"approved","desired_state":"present","lifecycle_state":"active","permissions":{"can_manage_nodes":user.role!="viewer"},"connectivity_state":connection(row.seen)})).collect())))
}

async fn nodes(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((tenant, id)): Path<(String, i32)>,
) -> Reply {
    actor(&hub, &headers, &tenant, false).await?;
    find_net(&hub, &tenant, id).await?;
    let rows = device::Entity::find()
        .filter(device::Column::Network.eq(id))
        .filter(device::Column::Status.eq("approved"))
        .all(&hub.db)
        .await
        .map_err(internal)?;
    let bindings: HashMap<_, _> = membership::Entity::find()
        .filter(membership::Column::Node.is_in(rows.iter().map(|node| &node.id)))
        .all(&hub.db)
        .await
        .map_err(internal)?
        .into_iter()
        .map(|link| (link.node, link.registration))
        .collect();
    let exits = policy::Entity::find()
        .filter(policy::Column::Network.eq(id))
        .all(&hub.db)
        .await
        .map_err(internal)?
        .into_iter()
        .filter_map(|row| {
            (serde_json::from_str::<Value>(&row.body).ok()?["enable_exit_node"] == true)
                .then_some(row.target)
        })
        .collect::<std::collections::HashSet<_>>();
    let keys = owned(&hub.user(&headers).await?)
        .all(&hub.db)
        .await
        .map_err(internal)?;
    let mine = registration::Entity::find()
        .filter(registration::Column::Key.is_in(keys.into_iter().map(|k| k.id)))
        .all(&hub.db)
        .await
        .map_err(internal)?
        .into_iter()
        .map(|d| d.id)
        .collect::<std::collections::HashSet<_>>();
    Ok(Json(Value::Array(rows.iter().map(|node|json!({"id":node.id,"mine":bindings.get(&node.id).is_some_and(|d|mine.contains(d)),"seen":node.seen,"provides_exit":exits.contains(&node.id),"device_id":bindings.get(&node.id).unwrap_or(&node.id),"machine_id":node.machine,"hostname":node.hostname,"ipv4_addr":node.ip,"os":node.os,"status":connection(node.seen),"desired_state":"present","lifecycle_state":"active"})).collect())))
}

#[derive(Deserialize)]
struct Attach {
    device_id: String,
}
async fn attach(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((tenant, id)): Path<(String, i32)>,
    Json(input): Json<Attach>,
) -> Reply {
    let user = actor(&hub, &headers, &tenant, true).await?;
    let tx = hub.db.begin().await.map_err(internal)?;
    let net = network::Entity::find_by_id(id)
        .filter(network::Column::Workspace.eq(&tenant))
        .one(&tx)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let row = registration::Entity::find_by_id(input.device_id)
        .one(&tx)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    owned(&user)
        .filter(enrollment::Column::Id.eq(&row.key))
        .one(&tx)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    if !license::available(&tx, hub.host.as_deref(), &row.machine)
        .await
        .map_err(internal)?
    {
        return Err(StatusCode::PAYMENT_REQUIRED);
    }
    let peers = device::Entity::find()
        .filter(device::Column::Network.eq(id))
        .all(&tx)
        .await
        .map_err(internal)?;
    let node = if let Some(previous) = peers.iter().find(|node| node.machine == row.machine) {
        if previous.status == "deleted" {
            return Err(StatusCode::CONFLICT);
        }
        membership::Entity::find_by_id(previous.id.clone())
            .filter(membership::Column::Registration.eq(&row.id))
            .one(&tx)
            .await
            .map_err(internal)?
            .ok_or(StatusCode::CONFLICT)?;
        let mut update = previous.clone().into_active_model();
        update.status = Set("approved".into());
        update.update(&tx).await.map_err(internal)?
    } else {
        let reserved = store::reserved_ips(&tx, id).await.map_err(internal)?;
        let ip = (2..=254)
            .map(|last| format!("{}.{last}", net.subnet))
            .find(|ip| !reserved.contains(ip) && peers.iter().all(|node| &node.ip != ip))
            .ok_or(StatusCode::CONFLICT)?;
        let node = device::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            network: Set(id),
            machine: Set(row.machine),
            hostname: Set(row.hostname),
            note: Set(None),
            os: Set(row.os),
            os_version: Set(String::new()),
            os_distribution: Set(String::new()),
            version: Set(row.version),
            ip: Set(ip),
            status: Set("approved".into()),
            deleted_revision: Set(None),
            seen: Set(row.seen),
            created_at: Set(Some(now())),
            source_ip: Set(None),
            running: Set(false),
            failed: Set(false),
        }
        .insert(&tx)
        .await
        .map_err(internal)?;
        membership::ActiveModel {
            node: Set(node.id.clone()),
            registration: Set(row.id),
        }
        .insert(&tx)
        .await
        .map_err(internal)?;
        node
    };
    store::log(
        &tx,
        &user,
        format!("Pro 加入网络：{} · {}", net.name, node.id),
    )
    .await
    .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    Ok(Json(json!({"node":{"id":node.id}})))
}

async fn detach(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((tenant, id)): Path<(String, String)>,
) -> Reply {
    actor(&hub, &headers, &tenant, true).await?;
    change(State(hub), headers, Json(Change::Revoke { id })).await
}

async fn routes(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((tenant, id)): Path<(String, i32)>,
) -> Reply {
    actor(&hub, &headers, &tenant, false).await?;
    find_net(&hub, &tenant, id).await?;
    let rows = device::Entity::find()
        .filter(device::Column::Network.eq(id))
        .filter(device::Column::Status.eq("approved"))
        .all(&hub.db)
        .await
        .map_err(internal)?;
    let mut routes = Vec::new();
    for entry in policy::Entity::find()
        .filter(policy::Column::Network.eq(id))
        .all(&hub.db)
        .await
        .map_err(internal)?
    {
        let Some(node) = rows.iter().find(|node| node.id == entry.target) else {
            continue;
        };
        let fields: Value = serde_json::from_str(&entry.body).map_err(internal)?;
        for cidr in fields["proxy_cidrs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            routes.push(json!({"id":format!("{}:{cidr}",node.id),"cidr":cidr,"nodes":[{"id":node.id,"machine_id":node.machine,"hostname":node.hostname,"status":connection(node.seen)}]}));
        }
    }
    Ok(Json(json!({"routes":routes,"quota_used":routes.len()})))
}

async fn config(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path((tenant, id)): Path<(String, String)>,
) -> Reply {
    actor(&hub, &headers, &tenant, false).await?;
    let node = device::Entity::find_by_id(id.clone())
        .filter(device::Column::Status.ne("deleted"))
        .one(&hub.db)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let net = find_net(&hub, &tenant, node.network).await?;
    let mut base =
        json!({"no_tun":net.no_tun,"p2p_mode":if net.disable_p2p {"disabled"} else {"auto"}});
    let mut local = json!({"ipv4":node.ip,"hostname":node.hostname});
    let tier = license::plan(&hub.db, hub.host.as_deref())
        .await
        .map_err(internal)?
        .active_tier();
    let file_mib = sharing::settings(&hub.db, &tenant).await?.mib;
    let mut sharing = json!({"file_mib":file_mib.min(sharing::LEGACY_MIB),"file_resume_mib":file_mib,"network":node.network,"revision":net.revision,"dns_allowed":tier>=2});
    let mut subnets = Vec::new();
    for row in policy::Entity::find()
        .filter(policy::Column::Network.eq(node.network))
        .filter(policy::Column::Target.is_in([id.clone(), node.network.to_string()]))
        .all(&hub.db)
        .await
        .map_err(internal)?
    {
        let fields: Value = serde_json::from_str(&row.body).map_err(internal)?;
        let target = if row.target == id {
            for key in ["proxy_cidrs", "exit_nodes", "enable_exit_node"] {
                sharing[key] = fields[key].clone();
            }
            &mut local
        } else {
            &mut base
        };
        for name in [
            "hostname",
            "latency_first",
            "proxy_forward_by_system",
            "lazy_p2p",
            "need_p2p",
            "disable_sym_hole_punching",
        ] {
            if !fields[name].is_null() {
                target[name] = fields[name].clone();
            }
        }
        for (name, source, reverse) in [
            ("hole_punch_udp_enabled", "disable_udp_hole_punching", true),
            ("hole_punch_tcp_enabled", "disable_tcp_hole_punching", true),
            ("kcp_input_enabled", "disable_kcp_input", true),
            ("quic_input_enabled", "disable_quic_input", true),
            ("magic_dns_enabled", "enable_magic_dns", false),
            ("userspace_stack", "use_smoltcp", false),
            ("quic_proxy_enabled", "enable_quic_proxy", false),
            ("kcp_proxy_enabled", "enable_kcp_proxy", false),
        ] {
            if source == "enable_magic_dns" && tier < 2 {
                continue;
            }
            if let Some(value) = fields[source].as_bool() {
                target[name] = json!(value ^ reverse);
            }
        }
        for cidr in fields["proxy_cidrs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            subnets.push(json!({"id":format!("{id}:{cidr}"),"cidr":cidr}));
        }
    }
    let mut effective = base.clone();
    if let (Some(dest), Some(source)) = (effective.as_object_mut(), local.as_object()) {
        dest.extend(source.clone());
    }
    Ok(Json(
        json!({"sharing":sharing,"defaults":base,"override":local,"effective":effective,"assigned_subnet_routes":subnets,"config_scope":"node","apply_status":if node.failed {"failed"} else if node.running {"applied"} else {"pending"}}),
    ))
}
