use super::*;
use anyhow::Result;
use easytier::{
    instance::factory::native_instance_manager_with_runtime,
    proto::rpc::standalone::runtime_rpc_dialer, web_client::WebClient,
};
use easytier_core::socket::SocketListener;
use sea_orm::{ActiveModelTrait, EntityTrait, IntoActiveModel, Set, TransactionTrait};
use std::{sync::Arc, time::Duration};
use store::{device, network};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn official_client_lifecycle() -> Result<()> {
    let db = store::open("sqlite::memory:").await?;
    let listener = control::listen("127.0.0.1:0".parse()?).await?;
    let endpoint = listener.local_url();
    let port = std::net::TcpListener::bind("127.0.0.1:0")?
        .local_addr()?
        .port();
    let net = network::ActiveModel {
        workspace: Set("home".into()),
        name: Set("test".into()),
        mesh: Set(Uuid::new_v4().to_string()),
        secret: Set(Uuid::new_v4().to_string()),
        token: Set(Uuid::new_v4().to_string()),
        subnet: Set("10.77.1".into()),
        peer: Set(format!("tcp://127.0.0.1:{port}")),
        embedded: Set(true),
        shared: Set(Some(true)),
        ip_mode: Set("ipv4".into()),
        no_tun: Set(true),
        disable_p2p: Set(true),
        revision: Set(1),
        ..Default::default()
    }
    .insert(&db)
    .await?;
    let relay = relay::start(&net, port).await?;
    let mut ingress = relay::Ingress::default();
    ingress.attach(&net, port, &relay).await?;
    let clients = control::Clients::default();
    let server = tokio::spawn(control::serve(listener, db.clone(), clients.clone()));
    let manager = Arc::new(native_instance_manager_with_runtime(
        tokio::runtime::Handle::current(),
    ));
    let client = WebClient::new(
        runtime_rpc_dialer(endpoint.clone()),
        &net.token,
        Uuid::new_v4(),
        "test-host",
        true,
        manager.clone(),
        None,
    );
    let pending = timeout(Duration::from_secs(15), async {
        loop {
            if let Some(row) = device::Entity::find().one(&db).await.unwrap() {
                break row;
            }
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("official heartbeat");
    assert!(client.is_connected());
    assert!(manager.instance_ids().is_empty());
    assert_eq!(pending.status, "pending");
    store::policy::ActiveModel {
        network: Set(net.id),
        target: Set(pending.id.clone()),
        body: Set(
            r#"{"enable_exit_node":true,"proxy_cidrs":["192.168.123.0/24"],"use_smoltcp":true}"#
                .into(),
        ),
    }
    .insert(&db)
    .await?;
    let mut row = pending.into_active_model();
    let tx = db.begin().await?;
    row.ip = Set(store::allocate_ip(&tx, &net).await?.unwrap());
    row.status = Set("approved".into());
    let approved = row.update(&tx).await?;
    tx.commit().await?;
    timeout(Duration::from_secs(20), async {
        while relay.peer_manager().list_peer_snapshots().await.is_empty() {
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("approved client reaches relay");
    assert_eq!(manager.instance_ids(), vec![Uuid::parse_str(&approved.id)?]);
    let second = Arc::new(native_instance_manager_with_runtime(
        tokio::runtime::Handle::current(),
    ));
    let temp = store::access::issue(
        &db,
        net.id,
        Some(store::now() + 60),
        Some(store::now() + 180),
    )
    .await?;
    let _second_client = WebClient::new(
        runtime_rpc_dialer(endpoint),
        &temp,
        Uuid::new_v4(),
        "second",
        true,
        second.clone(),
        None,
    );
    let other = timeout(Duration::from_secs(15), async {
        loop {
            if let Some(row) = device::Entity::find()
                .all(&db)
                .await
                .unwrap()
                .into_iter()
                .find(|node| node.hostname == "second")
            {
                break row;
            }
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("second heartbeat");
    assert!(store::unassigned(&other.ip));
    store::policy::ActiveModel {
        network: Set(net.id),
        target: Set(other.id.clone()),
        body: Set(serde_json::json!({"exit_nodes":[approved.ip]}).to_string()),
    }
    .insert(&db)
    .await?;
    let mut row = other.into_active_model();
    let tx = db.begin().await?;
    row.ip = Set(store::allocate_ip(&tx, &net).await?.unwrap());
    row.status = Set("approved".into());
    let other = row.update(&tx).await?;
    tx.commit().await?;
    assert_ne!(other.ip, approved.ip);
    timeout(Duration::from_secs(20), async {
        while relay.peer_manager().list_peer_snapshots().await.len() < 2 {
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("both clients reach relay");
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let deadline = Duration::from_secs(10);
    let mut socket = second
        .data_plane_tcp_bind(&Uuid::parse_str(&other.id)?, 0, deadline)
        .await?;
    let dest = std::net::SocketAddr::new(other.ip.parse()?, socket.local_addr().port());
    let sender = manager.instances().pop().expect("sender running");
    let receiver = second.instances().pop().expect("receiver running");
    timeout(deadline, async {
        while sender
            .peer_manager()
            .get_msg_dst_peer(&dest.ip())
            .await
            .0
            .is_empty()
        {
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("overlay route");
    assert!(
        !sender
            .peer_manager()
            .has_directly_connected_conn(receiver.peer_id())
    );
    let mut stream = sender.data_plane_tcp_connect(dest, deadline).await?;
    stream.write_all(b"minghub").await?;
    let (mut incoming, _) = timeout(deadline, socket.accept()).await??;
    let mut bytes = [0; 7];
    timeout(deadline, incoming.read_exact(&mut bytes)).await??;
    assert_eq!(&bytes, b"minghub");
    let gateway = sender.peer_id();
    timeout(deadline, async {
        while receiver
            .peer_manager()
            .get_msg_dst_peer_ipv4(&std::net::Ipv4Addr::new(192, 168, 123, 2))
            .await
            != (vec![gateway], false)
        {
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("advertised LAN route");
    assert_eq!(
        receiver
            .peer_manager()
            .get_msg_dst_peer_ipv4(&"203.0.113.1".parse()?)
            .await,
        (vec![gateway], true)
    );
    assert!(clients.inspect(&approved.id, "expired").await.is_err());
    let snapshot = clients.inspect(&approved.id, &net.token).await?;
    assert_eq!(snapshot["peer"], sender.peer_id());
    assert!(!snapshot["links"].as_array().unwrap().is_empty());
    assert!(
        snapshot["routes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|route| route["peer"] == receiver.peer_id() && route["via"] != receiver.peer_id())
    );
    assert!(!snapshot.to_string().contains(&net.secret));
    drop((incoming, stream, receiver, sender));
    let local = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?;
    let udp = second
        .data_plane_udp_bind(&Uuid::parse_str(&other.id)?, 0, deadline)
        .await?;
    let udp_local = std::net::UdpSocket::bind("127.0.0.1:0")?.local_addr()?;
    store::service_tunnel::ActiveModel {
        network: Set(net.id),
        name: Set("test udp".into()),
        source: Set(approved.id.clone()),
        destination: Set(other.id.clone()),
        proto: Set("udp".into()),
        local_port: Set(udp_local.port().into()),
        service_port: Set(udp.local_addr().port().into()),
        enabled: Set(true),
        revision: Set(1),
        ..Default::default()
    }
    .insert(&db)
    .await?;
    let tunnel = store::service_tunnel::ActiveModel {
        network: Set(net.id),
        name: Set("test tcp".into()),
        source: Set(approved.id.clone()),
        destination: Set(other.id.clone()),
        proto: Set("tcp".into()),
        local_port: Set(local.port().into()),
        service_port: Set(dest.port().into()),
        enabled: Set(true),
        revision: Set(1),
        ..Default::default()
    }
    .insert(&db)
    .await?;
    let mut forwarded = timeout(Duration::from_secs(25), async {
        loop {
            if let Ok(stream) = tokio::net::TcpStream::connect(local).await {
                break stream;
            }
            sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("client binds loopback");
    forwarded.write_all(b"forward").await?;
    let (mut incoming, _) = timeout(deadline, socket.accept()).await??;
    timeout(deadline, incoming.read_exact(&mut bytes)).await??;
    assert_eq!(&bytes, b"forward");
    let datagram = tokio::net::UdpSocket::bind("127.0.0.1:0").await?;
    datagram.send_to(b"request", udp_local).await?;
    let (size, peer) = timeout(deadline, udp.recv_from(&mut bytes)).await??;
    assert_eq!(&bytes[..size], b"request");
    udp.send_to(b"respond", peer).await?;
    let size = timeout(deadline, datagram.recv(&mut bytes)).await??;
    assert_eq!(&bytes[..size], b"respond");
    drop((incoming, forwarded, socket));
    let mut tunnel = tunnel.into_active_model();
    tunnel.enabled = Set(false);
    tunnel.update(&db).await?;
    timeout(Duration::from_secs(20), async {
        while tokio::net::TcpStream::connect(local).await.is_ok() {
            sleep(Duration::from_millis(300)).await;
        }
    })
    .await
    .expect("disabled listener removed");
    let mut row = approved.into_active_model();
    row.status = Set("revoked".into());
    row.update(&db).await?;
    timeout(Duration::from_secs(15), async {
        while !manager.instance_ids().is_empty() {
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("revoked instance removed");
    let expired = store::access::expire(&db, store::now() + 180).await?;
    assert_eq!(expired, vec![other.id.clone()]);
    clients.stop_device(&other.id).await;
    timeout(Duration::from_secs(10), async {
        while !second.instance_ids().is_empty() {
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("expiration withdraws the official client instance");
    assert_eq!(
        device::Entity::find_by_id(other.id)
            .one(&db)
            .await?
            .unwrap()
            .status,
        "revoked"
    );
    server.abort();
    relay.stop().await;
    Ok(())
}
