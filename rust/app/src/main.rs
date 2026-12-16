#![forbid(unsafe_code)]

mod admission;
mod api;
mod control;
mod cross_network;
mod license;
mod policy;
mod relay;
mod store;
#[cfg(test)]
mod tests;
mod tunnels;

#[allow(dead_code, clippy::all)]
mod wire {
    include!(concat!(env!("OUT_DIR"), "/web.rs"));
    include!(concat!(env!("OUT_DIR"), "/api.manage.rs"));
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    use std::env;
    let url = env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite://minghub.db?mode=rwc".into());
    let db = store::open(&url).await?;
    let http = tokio::net::TcpListener::bind(
        env::var("MINGHUB_HTTP").unwrap_or_else(|_| "127.0.0.1:8080".into()),
    )
    .await?;
    let rpc = env::var("MINGHUB_CONTROL")
        .unwrap_or_else(|_| "0.0.0.0:22020".into())
        .parse::<std::net::SocketAddr>()?;
    let listener = control::listen(rpc).await?;
    let base: u16 = env::var("MINGHUB_RELAY_BASE")
        .unwrap_or_else(|_| "11010".into())
        .parse()?;
    anyhow::ensure!(base != 0 && rpc.port() != 0, "ports must be non-zero");
    let host = env::var("MINGHUB_HOST")
        .ok()
        .filter(|name| !name.is_empty());
    let hub = api::Hub::new(db.clone(), host, rpc.port(), base).await?;
    store::access::expire(&db, store::now()).await?;
    license::reconcile(&db, hub.host.as_deref()).await?;
    hub.sync_gateways().await?;
    eprintln!(
        "MingHub http://{} | EasyTier tcp://{rpc}",
        http.local_addr()?
    );
    let result = tokio::select! {
        _ = control::monitor_access(&hub.db,&hub.clients) => Ok(()),
        _ = license::monitor(&hub) => Ok(()),
        _ = hub.monitor_file_transfers() => Ok(()),
        result = control::serve(listener, db, hub.clients.clone()) => result,
        result = axum::serve(http, api::router(hub.clone()).into_make_service_with_connect_info::<std::net::SocketAddr>()) => result.map_err(Into::into),
        _ = shutdown() => Ok(()),
    };
    hub.stop().await;
    result
}

async fn shutdown() {
    #[cfg(unix)]
    if let Ok(mut signal) =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    {
        tokio::select! { _ = signal.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
        return;
    }
    let _ = tokio::signal::ctrl_c().await;
}
