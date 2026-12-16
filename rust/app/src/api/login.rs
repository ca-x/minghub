use super::{source::SourceIp, *};
use axum::http::header::{COOKIE, RETRY_AFTER, SET_COOKIE};
use std::net::IpAddr;

#[derive(Default)]
pub(super) struct Failures {
    attempts: HashMap<(IpAddr, String), Attempt>,
}

struct Attempt {
    count: u8,
    until: i64,
    last: i64,
}

impl Failures {
    fn wait(&self, key: &(IpAddr, String), time: i64) -> i64 {
        self.attempts
            .get(key)
            .map_or(0, |a| (a.until - time).max(0))
    }

    fn record(&mut self, key: (IpAddr, String), time: i64) -> i64 {
        self.attempts.retain(|_, a| a.last + 900 > time);
        if self.attempts.len() >= 4096 && !self.attempts.contains_key(&key) {
            // Keep active throttles even when flooded with new names.
            if let Some(key) = self
                .attempts
                .iter()
                .min_by_key(|(_, a)| (a.until > time, a.last))
                .map(|(k, _)| k.clone())
            {
                self.attempts.remove(&key);
            }
        }
        let a = self.attempts.entry(key).or_insert(Attempt {
            count: 0,
            until: 0,
            last: time,
        });
        a.count = a.count.saturating_add(1);
        a.last = time;
        let wait = if a.count < 3 {
            0
        } else {
            (5 << (a.count - 3).min(4)).min(60)
        };
        a.until = time + wait;
        wait
    }
}

fn throttled(seconds: i64) -> Response {
    (
        StatusCode::TOO_MANY_REQUESTS,
        [(RETRY_AFTER, seconds.to_string())],
        Json(json!({"captcha": true})),
    )
        .into_response()
}

// Only console requests opt into browser sharing. Default cookie path follows
// the login endpoint (/api or /prefix/api), including behind a reverse proxy.
fn cookie(headers: &HeaderMap, token: &str, reply: Json<Value>) -> Response {
    let secure = match headers
        .get("x-minghub-console")
        .and_then(|v| v.to_str().ok())
    {
        Some("https:") => "; Secure",
        Some("http:") => "",
        _ => return reply.into_response(),
    };
    let expire = if token.is_empty() { "; Max-Age=0" } else { "" };
    (
        [(
            SET_COOKIE,
            format!("minghub={token}; HttpOnly; SameSite=Strict{secure}{expire}"),
        )],
        reply,
    )
        .into_response()
}

#[derive(Deserialize)]
pub(super) struct Credentials {
    name: String,
    password: String,
}

pub(super) async fn login(
    State(hub): State<Shared>,
    headers: HeaderMap,
    SourceIp(source): SourceIp,
    Json(input): Json<Credentials>,
) -> Result<Response, StatusCode> {
    let name = input.name;
    if name.len() > 256 {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let key = (source, name.clone());
    let wait = hub.failures.lock().await.wait(&key, now());
    if wait > 0 {
        return Ok(throttled(wait));
    }
    let _slot = hub
        .login_slots
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let user = account::Entity::find_by_id(name.clone())
        .one(&hub.db)
        .await
        .map_err(internal)?;
    let valid = tokio::task::spawn_blocking(move || {
        user.filter(|user| minghub::password::verify(&user.password, &input.password))
    })
    .await
    .map_err(internal)?;
    let Some(user) = valid else {
        tokio::time::sleep(std::time::Duration::from_millis(700)).await;
        let wait = hub.failures.lock().await.record(key, now());
        return if wait > 0 {
            Ok(throttled(wait))
        } else {
            Err(StatusCode::UNAUTHORIZED)
        };
    };
    hub.failures.lock().await.attempts.remove(&key);
    store::log(&hub.db, &user, "登录".into())
        .await
        .map_err(internal)?;
    let token = Uuid::new_v4().simple().to_string();
    let mut sessions = hub.sessions.lock().await;
    sessions.retain(|_, session| session.expires > now());
    sessions.insert(
        token.clone(),
        Session {
            name: user.name,
            hash: user.password,
            expires: now() + 28800,
        },
    );
    Ok(cookie(&headers, &token, Json(json!({"token": token}))))
}

fn browser_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|line| line.split(';'))
        .find_map(|entry| entry.trim().strip_prefix("minghub="))
}

// A form or cross-origin navigation cannot set this custom header. All
// privileged endpoints, including device confirmation, still require Bearer.
pub(super) async fn resume(State(hub): State<Shared>, headers: HeaderMap) -> Reply {
    if !headers.contains_key("x-minghub-console") {
        return Err(StatusCode::FORBIDDEN);
    }
    let token = browser_token(&headers).ok_or(StatusCode::UNAUTHORIZED)?;
    let mut auth = HeaderMap::new();
    auth.insert(
        "authorization",
        format!("Bearer {token}")
            .parse()
            .map_err(|_| StatusCode::UNAUTHORIZED)?,
    );
    hub.user(&auth).await?;
    Ok(Json(json!({"token":token})))
}

pub(super) async fn logout(
    State(hub): State<Shared>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    let token = bearer(&headers)?;
    hub.sessions.lock().await.remove(token);
    let reply = Json(json!({}));
    Ok(if browser_token(&headers) == Some(token) {
        cookie(&headers, "", reply)
    } else {
        reply.into_response()
    })
}

#[test]
fn backoff_expires_and_isolates_accounts() {
    let mut failures = Failures::default();
    let alice = ("192.0.2.1".parse().unwrap(), "alice".into());
    let other_source = ("192.0.2.2".parse().unwrap(), "alice".into());
    let other_name = ("192.0.2.1".parse().unwrap(), "bob".into());
    for (i, wait) in [0, 0, 5, 10, 20, 40, 60, 60].into_iter().enumerate() {
        let time = i as i64 * 100;
        assert_eq!(failures.record(alice.clone(), time), wait);
        assert_eq!(failures.wait(&alice, time), wait);
        assert_eq!(failures.wait(&alice, time + wait), 0);
        assert_eq!(failures.wait(&other_source, time), 0);
        assert_eq!(failures.wait(&other_name, time), 0);
    }
    assert_eq!(failures.record(alice, 1600), 0);
}

#[tokio::test]
async fn cookie_requires_console_header_and_a_live_session() -> Result<()> {
    let db = store::open("sqlite::memory:").await?;
    account::ActiveModel {
        name: Set("admin".into()),
        role: Set("admin".into()),
        workspace: Set("test".into()),
        password: Set("fixture".into()),
        ..Default::default()
    }
    .insert(&db)
    .await?;
    let hub = Hub::new(db, None, 22020, 11010).await?;
    let state = State(hub.clone());
    let mut headers = HeaderMap::new();
    headers.insert(COOKIE, "other=x; minghub=browser".parse()?);
    hub.sessions.lock().await.insert(
        "browser".into(),
        Session {
            name: "admin".into(),
            hash: "fixture".into(),
            expires: now() + 600,
        },
    );
    assert_eq!(
        resume(state.clone(), headers.clone()).await.unwrap_err(),
        StatusCode::FORBIDDEN
    );
    assert!(hub.user(&headers).await.is_err());
    headers.insert("x-minghub-console", "https:".parse()?);
    let response = cookie(&headers, "browser", Json(json!({})));
    assert_eq!(
        response.headers()[SET_COOKIE],
        "minghub=browser; HttpOnly; SameSite=Strict; Secure"
    );
    let Json(result) = resume(state.clone(), headers.clone()).await.unwrap();
    assert_eq!(result["token"], "browser");
    hub.sessions
        .lock()
        .await
        .get_mut("browser")
        .unwrap()
        .expires = now();
    assert_eq!(
        resume(state.clone(), headers.clone()).await.unwrap_err(),
        StatusCode::UNAUTHORIZED
    );
    hub.sessions
        .lock()
        .await
        .get_mut("browser")
        .unwrap()
        .expires = now() + 600;
    headers.insert("authorization", "Bearer browser".parse()?);
    let response = logout(state.clone(), headers.clone()).await.unwrap();
    assert!(
        response.headers()[SET_COOKIE]
            .to_str()?
            .contains("Max-Age=0")
    );
    assert_eq!(
        resume(state, headers.clone()).await.unwrap_err(),
        StatusCode::UNAUTHORIZED
    );
    assert!(hub.user(&headers).await.is_err());
    Ok(())
}
