use super::*;
use crate::store::enrollment;
use easytier::proto::rpc::standalone::runtime_udp_tunnel_dialer;
use easytier_core::connectivity::protocol::raw::TunnelDialer;
use sea_orm::sea_query::Expr;
use std::{net::Ipv4Addr, time::Duration};
use tokio::{net::TcpStream, time::timeout};

pub(super) fn valid_name(name: &str) -> bool {
    (1..=48).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-_".contains(&byte))
}

#[derive(Deserialize)]
pub(super) struct Profile {
    pub name: String,
    pub nickname: String,
}

pub(super) async fn profile(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<Profile>,
) -> Reply {
    let actor = hub.user(&headers).await?;
    let name = input.name.trim();
    let nickname = input.nickname.trim();
    if !valid_name(name)
        || (name.eq_ignore_ascii_case("admin") && actor.role != "admin")
        || nickname.chars().count() > 32
        || nickname.chars().any(char::is_control)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let renamed = name != actor.name;
    let tx = hub.db.begin().await.map_err(internal)?;
    let updated = account::Entity::update_many()
        .col_expr(account::Column::Name, Expr::value(name))
        .col_expr(account::Column::Nickname, Expr::value(nickname))
        .filter(account::Column::Name.eq(&actor.name))
        .filter(account::Column::Password.eq(&actor.password))
        .exec(&tx)
        .await
        .map_err(|_| StatusCode::CONFLICT)?;
    if updated.rows_affected != 1 {
        return Err(StatusCode::UNAUTHORIZED);
    }
    if renamed {
        enrollment::Entity::update_many()
            .col_expr(enrollment::Column::Owner, Expr::value(name))
            .filter(enrollment::Column::Owner.eq(&actor.name))
            .filter(enrollment::Column::Workspace.eq(&actor.workspace))
            .exec(&tx)
            .await
            .map_err(internal)?;
    }
    store::log(&tx, &actor, format!("更新个人资料：{name}"))
        .await
        .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    if renamed {
        hub.sessions
            .lock()
            .await
            .retain(|_, session| session.name != actor.name);
    }
    Ok(Json(json!({"renamed":renamed})))
}

const DEADLINE: Duration = Duration::from_secs(4);

async fn tcp(ip: Ipv4Addr, port: u16) -> bool {
    matches!(
        timeout(DEADLINE, TcpStream::connect((ip, port))).await,
        Ok(Ok(_))
    )
}

pub(super) async fn check(
    State(hub): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<i32>,
) -> Reply {
    static SLOTS: Semaphore = Semaphore::const_new(2);
    let user = hub.user(&headers).await?;
    if user.role == "viewer" {
        return Err(StatusCode::FORBIDDEN);
    }
    let _slot = SLOTS
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let net = network::Entity::find_by_id(id)
        .filter(network::Column::Workspace.eq(user.workspace))
        .filter(network::Column::Embedded.eq(true))
        .one(&hub.db)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let host = hub.host.as_deref().ok_or(StatusCode::BAD_REQUEST)?;
    let port = port(&net.peer).map_err(internal)?;
    let relays = hub.relays.lock().await;
    let listeners = relays
        .get(&id)
        .map(|relay| relay.running_listeners())
        .unwrap_or_default();
    drop(relays);
    let bound = |scheme| {
        listeners
            .iter()
            .any(|url| url.scheme() == scheme && url.port() == Some(port))
    };
    let ip = timeout(DEADLINE, tokio::net::lookup_host((host, port)))
        .await
        .ok()
        .and_then(Result::ok)
        .and_then(|mut addresses| {
            addresses.find_map(|addr| match addr.ip() {
                std::net::IpAddr::V4(ip)
                    if !ip.is_unspecified() && !ip.is_multicast() && !ip.is_broadcast() =>
                {
                    Some(ip)
                }
                _ => None,
            })
        });
    let mut result = json!({"ip":ip,"tcpBound":bound("tcp"),"udpBound":bound("udp"),"port":port});
    if let Some(ip) = ip {
        let dialer =
            runtime_udp_tunnel_dialer(format!("udp://{ip}:{port}").parse().map_err(internal)?);
        let (control, relay, udp) = tokio::join!(
            tcp(ip, hub.config_port),
            tcp(ip, port),
            timeout(DEADLINE, dialer.connect()),
        );
        result["control"] = json!(control);
        result["tcp"] = json!(relay);
        result["udp"] = json!(matches!(udp, Ok(Ok(_))));
    }
    Ok(Json(result))
}
