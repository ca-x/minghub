use super::*;
use crate::wire::HeartbeatRequest;

#[tokio::test]
async fn console_subpath_routes_and_assets() -> Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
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
    let mut hub = Hub::new(db, None, 22020, 11010).await?;
    Arc::get_mut(&mut hub).unwrap().pro.origin = Some("https://example.org/console".into());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let server = tokio::spawn(async move { axum::serve(listener, router(hub)).await });
    let request = async |path: &str, method: &str| -> Result<String> {
        let mut stream = tokio::net::TcpStream::connect(address).await?;
        stream
            .write_all(format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").as_bytes())
            .await?;
        let mut response = String::new();
        stream.read_to_string(&mut response).await?;
        Ok(response)
    };
    let index = request("/console/", "GET").await?;
    assert!(index.starts_with("HTTP/1.1 200"), "{index}");
    assert!(index.contains("name=\"minghub-base\" content=\"/console/\""));
    let script = index
        .split("src=\"")
        .find_map(|part| {
            let path = part.split('"').next()?;
            path.ends_with(".js").then_some(path)
        })
        .expect("embedded script");
    assert!(script.starts_with("./assets/"), "{script}");
    assert!(
        request(
            &format!("/console/{}", script.trim_start_matches("./")),
            "GET"
        )
        .await?
        .starts_with("HTTP/1.1 200")
    );
    let redirect = request("/console?device=ABC", "GET").await?;
    assert!(redirect.starts_with("HTTP/1.1 308"));
    assert!(redirect.contains("location: /console/?device=ABC"));
    assert!(
        request("/console/api/overview", "GET")
            .await?
            .starts_with("HTTP/1.1 401")
    );
    assert!(
        request("/api/overview", "GET")
            .await?
            .starts_with("HTTP/1.1 404")
    );
    assert!(
        request("/console/api/ssh/stream", "GET")
            .await?
            .starts_with("HTTP/1.1 400")
    );
    let device = request("/console/api/v1/auth/device", "POST").await?;
    assert!(device.starts_with("HTTP/1.1 200"));
    assert!(device.contains("https://example.org/console/?device"));
    let root = request("/healthz", "GET").await?;
    assert!(root.starts_with("HTTP/1.1 200"));
    server.abort();
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn shared_networks_and_wireguard() -> Result<()> {
    use super::wireguard::{Action, list, manage};
    use base64::{Engine, engine::general_purpose::STANDARD};
    use boringtun::{
        noise::{Tunn, TunnResult},
        x25519::{PublicKey, StaticSecret},
    };
    use tokio::{
        net::UdpSocket,
        time::{Duration, timeout},
    };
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
    let base = std::net::TcpListener::bind("127.0.0.1:0")?
        .local_addr()?
        .port();
    let hub = Hub::new(db.clone(), Some("127.0.0.1".into()), 22020, base).await?;
    let state = State(hub.clone());
    hub.sessions.lock().await.insert(
        "test".into(),
        Session {
            name: "admin".into(),
            hash: "fixture".into(),
            expires: now() + 120,
        },
    );
    let mut headers = HeaderMap::new();
    headers.insert("authorization", "Bearer test".parse()?);
    for (name, mesh, secret) in [("first", "lab-mesh", ""), ("second", "", "shared-test-key")] {
        let _ = change(
            state.clone(),
            headers.clone(),
            Json(Change::Create {
                ipv4_cidr: None,
                network_name: mesh.into(),
                network_secret: secret.into(),
                name: name.into(),
                shared: true,
                ip_mode: "ipv4".into(),
                peer: String::new(),
                no_tun: false,
                disable_p2p: false,
            }),
        )
        .await
        .unwrap();
    }
    assert_eq!(
        change(
            state.clone(),
            headers.clone(),
            Json(Change::Create {
                ipv4_cidr: None,
                network_name: "lab-mesh".into(),
                network_secret: String::new(),
                name: "duplicate mesh".into(),
                shared: false,
                ip_mode: "ipv4".into(),
                peer: String::new(),
                no_tun: false,
                disable_p2p: false,
            }),
        )
        .await
        .unwrap_err(),
        StatusCode::CONFLICT
    );
    let networks = network::Entity::find().all(&db).await?;
    assert_eq!(networks.len(), 2);
    assert_eq!(networks[0].mesh, "lab-mesh");
    assert!(networks[1].mesh.starts_with("mh_"));
    let configure = || {
        Json(Change::RelayFamilies {
            id: networks[1].id,
            revision: networks[1].revision,
            ipv4: String::new(),
            ipv6: "::1".into(),
        })
    };
    let _ = change(state.clone(), headers.clone(), configure())
        .await
        .unwrap();
    assert_eq!(
        change(state.clone(), headers.clone(), configure())
            .await
            .unwrap_err(),
        StatusCode::CONFLICT
    );
    let Json(summary) = overview(state.clone(), headers.clone()).await.unwrap();
    assert!(summary["networks"][0]["relay_ipv6"].is_null());
    assert_eq!(summary["networks"][1]["relay_ipv6"], "[::1]");
    for net in &networks {
        let Json(result) = network_secret(state.clone(), headers.clone(), Path(net.id))
            .await
            .unwrap();
        assert_eq!(result["secret"], net.secret);
        let Json(summary) = overview(state.clone(), headers.clone()).await.unwrap();
        assert!(!summary.to_string().contains(&net.secret));
    }
    for scheme in ["tcp", "udp"] {
        let target = format!("{scheme}://127.0.0.1:{base}").parse()?;
        assert_eq!(crate::relay::check_peer(&networks[0], target).await?, "ok");
    }
    // Shared sockets belong to the ingress, not to the per-network instance.
    // Retrying only one transport must not overwrite the other observation.
    for scheme in ["tcp", "udp", "udp"] {
        let Json(result) = settings::check_protocol(
            state.clone(),
            headers.clone(),
            Path((networks[0].id, scheme.into())),
        )
        .await
        .unwrap();
        assert_eq!(result["bound"], true);
        assert_eq!(result["status"], "ok");
        let Json(data) = overview(state.clone(), headers.clone()).await.unwrap();
        let saved = &data["checks"][networks[0].id.to_string()]["builtin"];
        assert_eq!(saved["tcp"]["status"], "ok");
        assert_eq!(saved[scheme], result);
        assert!(data["checks"][networks[1].id.to_string()].is_null());
    }
    let mut wrong = networks[0].clone();
    wrong.secret.push_str("-wrong");
    let target = format!("tcp://127.0.0.1:{base}").parse()?;
    assert_eq!(crate::relay::check_peer(&wrong, target).await?, "handshake");
    assert_eq!(networks[0].peer, networks[1].peer);
    assert!(networks.iter().all(|net| !net.secret.is_empty()));
    assert!(networks.iter().any(|net| net.secret == "shared-test-key"));
    assert_ne!(networks[0].secret, networks[1].secret);
    use easytier::proto::rpc::standalone::runtime_udp_tunnel_dialer;
    use easytier_core::connectivity::protocol::raw::TunnelDialer;
    for index in [0, 1, 2] {
        let mut remote = networks[index % 2].clone();
        if index == 2 {
            remote.secret.clone_from(&networks[1].secret);
        }
        let client = crate::relay::start(&remote, base).await?;
        let dialer = runtime_udp_tunnel_dialer(format!("udp://127.0.0.1:{base}").parse()?);
        let tunnel = timeout(Duration::from_secs(3), dialer.connect()).await??;
        let accepted = timeout(
            Duration::from_secs(7),
            client.peer_manager().add_client_tunnel(tunnel),
        )
        .await;
        assert_eq!(matches!(accepted, Ok(Ok(_))), index != 2);
        client.stop().await;
    }
    let network = networks[0].id;
    let listen = UdpSocket::bind("127.0.0.1:0").await?.local_addr()?.port();
    let apply = |action| manage(state.clone(), headers.clone(), Path(network), Json(action));
    for name in ["phone", "tablet"] {
        let _ = apply(Action::Add {
            name: name.into(),
            port: listen,
        })
        .await
        .unwrap();
    }
    let Json(summary) = list(state.clone(), headers.clone(), Path(network))
        .await
        .unwrap();
    assert_eq!(summary["clients"].as_array().unwrap().len(), 2);
    assert!(!summary.to_string().contains("PrivateKey"));
    let id = summary["clients"][0]["id"].as_str().unwrap().to_owned();
    let mut paused = crate::store::wg_client::Entity::find_by_id(&id)
        .one(&db)
        .await?
        .unwrap()
        .into_active_model();
    paused.paused = Set(true);
    paused.update(&db).await?;
    hub.sync_gateways().await?;
    assert_eq!(
        apply(Action::Config { id: id.clone() }).await.unwrap_err(),
        StatusCode::NOT_FOUND
    );
    let _ = apply(Action::Resume { id: id.clone() }).await.unwrap();
    let Json(profile) = apply(Action::Config { id: id.clone() }).await.unwrap();
    let profile = profile["config"].as_str().unwrap();
    assert!(profile.contains(&format!("Endpoint = 127.0.0.1:{listen}")));
    let key = |tag: &str| -> [u8; 32] {
        STANDARD
            .decode(
                profile
                    .lines()
                    .find_map(|line| line.strip_prefix(tag))
                    .unwrap(),
            )
            .unwrap()
            .try_into()
            .unwrap()
    };
    let client = || {
        Tunn::new(
            StaticSecret::from(key("PrivateKey = ")),
            PublicKey::from(key("PublicKey = ")),
            None,
            None,
            1,
            None,
        )
    };
    let socket = UdpSocket::bind("127.0.0.1:0").await?;
    socket
        .connect((std::net::Ipv4Addr::LOCALHOST, listen))
        .await?;
    let mut buffer = [0; 2048];
    let mut output = [0; 2048];
    let mut peer = client();
    let TunnResult::WriteToNetwork(packet) = peer.format_handshake_initiation(&mut output, false)
    else {
        panic!()
    };
    socket.send(packet).await?;
    let size = timeout(Duration::from_secs(3), socket.recv(&mut buffer)).await??;
    let TunnResult::WriteToNetwork(packet) = peer.decapsulate(None, &buffer[..size], &mut output)
    else {
        panic!("WireGuard handshake")
    };
    socket.send(packet).await?;
    let _ = apply(Action::Revoke { id: id.clone() }).await.unwrap();
    assert_eq!(
        apply(Action::Config { id }).await.unwrap_err(),
        StatusCode::NOT_FOUND
    );
    let TunnResult::WriteToNetwork(packet) =
        client().format_handshake_initiation(&mut output, false)
    else {
        panic!()
    };
    socket.send(packet).await?;
    assert!(
        timeout(Duration::from_millis(450), socket.recv(&mut buffer))
            .await
            .is_err()
    );
    let _ = apply(Action::Revoke {
        id: summary["clients"][1]["id"].as_str().unwrap().into(),
    })
    .await
    .unwrap();
    assert!(hub.gateways.lock().await.is_empty());
    let _ = change(
        state.clone(),
        headers.clone(),
        Json(Change::DeleteNetwork { id: network }),
    )
    .await
    .unwrap();
    assert!(hub.relays.lock().await.contains_key(&networks[1].id));
    hub.stop().await;
    Ok(())
}

#[tokio::test]
async fn relay_host_defaults_permissions_and_persistence() -> Result<()> {
    let db = store::open("sqlite::memory:").await?;
    for role in ["admin", "operator", "owner"] {
        account::ActiveModel {
            name: Set(role.into()),
            password: Set("fixture".into()),
            role: Set(role.into()),
            workspace: Set("home".into()),
            ..Default::default()
        }
        .insert(&db)
        .await?;
    }
    let default = Some("relay.example.org".to_owned());
    let hub = Hub::new(db.clone(), default.clone(), 22020, 11010).await?;
    let mut headers = HeaderMap::new();
    let update = |host: &str| Json(Change::RelayHost { host: host.into() });
    for role in ["operator", "owner", "admin"] {
        hub.sessions.lock().await.insert(
            role.into(),
            Session {
                name: role.into(),
                hash: "fixture".into(),
                expires: now() + 60,
            },
        );
        headers.insert("authorization", format!("Bearer {role}").parse()?);
        if role != "admin" {
            assert_eq!(
                change(
                    State(hub.clone()),
                    headers.clone(),
                    update("other.example.org")
                )
                .await
                .unwrap_err(),
                StatusCode::FORBIDDEN
            );
        }
    }
    let Json(data) = overview(State(hub.clone()), headers.clone()).await.unwrap();
    assert_eq!(data["host"], "relay.example.org");
    for invalid in [
        "",
        "https://foo.com",
        "example.org:80",
        "a..b",
        "999.2.3.4",
        "0.0.0.0",
    ] {
        assert_eq!(
            change(State(hub.clone()), headers.clone(), update(invalid))
                .await
                .unwrap_err(),
            StatusCode::BAD_REQUEST
        );
    }
    let _ = change(
        State(hub.clone()),
        headers.clone(),
        update(" NEW.example.org "),
    )
    .await
    .unwrap();
    let restarted = Hub::new(db.clone(), default.clone(), 22020, 11010).await?;
    assert_eq!(
        restarted.relay_host(&db).await.unwrap().as_deref(),
        Some("new.example.org")
    );
    let _ = change(
        State(hub.clone()),
        headers.clone(),
        update("2001:4860:4860::8888"),
    )
    .await
    .unwrap();
    assert_eq!(
        hub.relay_host(&db).await.unwrap().as_deref(),
        Some("[2001:4860:4860::8888]")
    );
    let _ = change(State(hub), headers, update("relay.example.org"))
        .await
        .unwrap();
    assert_eq!(restarted.relay_host(&db).await.unwrap(), default);
    Ok(())
}

#[tokio::test]
async fn rename_preserves_admin_and_invalidates_sessions() -> Result<()> {
    let db = store::open("sqlite::memory:").await?;
    account::ActiveModel {
        name: Set("admin".into()),
        mask_addresses: Set(None),
        nickname: Set(None),
        role: Set("admin".into()),
        workspace: Set("test".into()),
        password: Set("fixture".into()),
    }
    .insert(&db)
    .await?;
    let hub = Hub::new(db.clone(), None, 22020, 11010).await?;
    hub.sessions.lock().await.insert(
        "session".into(),
        Session {
            name: "admin".into(),
            hash: "fixture".into(),
            expires: now() + 60,
        },
    );
    let mut headers = HeaderMap::new();
    headers.insert("authorization", "Bearer session".parse()?);
    for name in ["admin", "new-admin"] {
        let Json(result) = settings::profile(
            State(hub.clone()),
            headers.clone(),
            Json(settings::Profile {
                name: name.into(),
                nickname: "小岛".into(),
            }),
        )
        .await
        .unwrap();
        assert_eq!(result["renamed"], name != "admin");
    }
    assert_eq!(
        hub.user(&headers).await.unwrap_err(),
        StatusCode::UNAUTHORIZED
    );
    let _restarted = Hub::new(db.clone(), None, 22020, 11010).await?;
    let accounts = account::Entity::find().all(&db).await?;
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].name, "new-admin");
    assert_eq!(accounts[0].nickname.as_deref(), Some("小岛"));
    Ok(())
}

#[tokio::test]
async fn authorization_rotation_and_workspace_isolation() -> Result<()> {
    let db = store::open("sqlite::memory:").await?;
    for (name, role, workspace) in [
        ("admin", "admin", "home"),
        ("guest", "viewer", "home"),
        ("other", "owner", "office"),
    ] {
        account::ActiveModel {
            mask_addresses: Set(None),
            nickname: Set(None),
            name: Set(name.into()),
            role: Set(role.into()),
            workspace: Set(workspace.into()),
            password: Set("not-a-real-hash".into()),
        }
        .insert(&db)
        .await?;
    }
    let hub = Hub::new(db.clone(), None, 22020, 11010).await?;
    let state = State(hub.clone());
    let mut headers = HeaderMap::new();
    assert_eq!(
        overview(state.clone(), headers.clone()).await.unwrap_err(),
        StatusCode::UNAUTHORIZED
    );
    for name in ["admin", "guest", "other"] {
        hub.sessions.lock().await.insert(
            name.into(),
            Session {
                name: name.into(),
                hash: "not-a-real-hash".into(),
                expires: now() + 60,
            },
        );
    }
    headers.insert("authorization", "Bearer admin".parse()?);
    let label = |name: &str| Json(Change::WorkspaceName { name: name.into() });
    let _ = change(state.clone(), headers.clone(), label("  家庭网络  "))
        .await
        .unwrap();
    for (user, expected) in [("guest", json!("家庭网络")), ("other", Value::Null)] {
        let mut member = headers.clone();
        member.insert("authorization", format!("Bearer {user}").parse()?);
        assert_eq!(
            overview(state.clone(), member.clone()).await.unwrap().0["workspaceName"],
            expected
        );
        if user == "guest" {
            assert_eq!(
                network_secret(state.clone(), member.clone(), Path(1))
                    .await
                    .unwrap_err(),
                StatusCode::FORBIDDEN
            );
            for (masked, migrate) in [(true, false), (false, true)] {
                let _ = settings::address_privacy(
                    state.clone(),
                    member.clone(),
                    Json(settings::AddressPrivacy { masked, migrate }),
                )
                .await
                .unwrap();
            }
            assert_eq!(
                overview(state.clone(), member.clone()).await.unwrap().0["maskAddresses"],
                true
            );
            assert!(
                overview(state.clone(), headers.clone()).await.unwrap().0["maskAddresses"]
                    .is_null()
            );
            assert_eq!(
                change(state.clone(), member, label("")).await.unwrap_err(),
                StatusCode::FORBIDDEN
            );
        }
    }
    let _ = change(state.clone(), headers.clone(), label(""))
        .await
        .unwrap();
    assert!(overview(state.clone(), headers.clone()).await.unwrap().0["workspaceName"].is_null());
    let Json(empty) = change(
        state.clone(),
        headers.clone(),
        Json(serde_json::from_value(json!({
            "action":"create", "name":"offline", "peer":"tcp://127.0.0.1:11010",
            "no_tun":true, "disable_p2p":false
        }))?),
    )
    .await
    .unwrap();
    let empty_id = empty["created"].as_i64().unwrap() as i32;
    let net = network::Entity::find_by_id(empty_id)
        .one(&db)
        .await?
        .unwrap();
    let mut beat = HeartbeatRequest {
        machine_id: Some(Uuid::new_v4().into()),
        hostname: "retired".into(),
        user_token: net.token,
        ..Default::default()
    };
    let (_, node) = store::heartbeat(&db, &beat, None).await?;
    let delete = || {
        Json(Change::DeleteDevice {
            id: node.id.clone(),
            revision: net.revision,
        })
    };
    assert_eq!(
        change(state.clone(), headers.clone(), delete())
            .await
            .unwrap_err(),
        StatusCode::CONFLICT
    );
    let _ = change(
        state.clone(),
        headers.clone(),
        Json(Change::Revoke {
            id: node.id.clone(),
        }),
    )
    .await
    .unwrap();
    for (user, expected) in [
        ("guest", StatusCode::FORBIDDEN),
        ("other", StatusCode::NOT_FOUND),
    ] {
        let mut denied = headers.clone();
        denied.insert("authorization", format!("Bearer {user}").parse()?);
        assert_eq!(
            change(state.clone(), denied, delete()).await.unwrap_err(),
            expected
        );
    }
    let _ = change(state.clone(), headers.clone(), delete())
        .await
        .unwrap();
    assert_eq!(
        change(state.clone(), headers.clone(), delete())
            .await
            .unwrap_err(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        change(
            state.clone(),
            headers.clone(),
            Json(Change::Approve {
                id: node.id.clone()
            })
        )
        .await
        .unwrap_err(),
        StatusCode::NOT_FOUND
    );
    beat.running_network_instances = vec![Uuid::parse_str(&node.id)?.into()];
    let (_, late) = store::heartbeat(&db, &beat, None).await?;
    assert!(late.running && late.status == "deleted" && late.hostname.is_empty());
    assert!(
        overview(state.clone(), headers.clone()).await.unwrap().0["devices"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    beat.machine_id = Some(Uuid::new_v4().into());
    assert!(store::unassigned(
        &store::heartbeat(&db, &beat, None).await?.1.ip
    ));
    let Json(check) = settings::check(state.clone(), headers.clone(), Path(empty_id))
        .await
        .unwrap();
    assert_eq!(check["status"], "restricted");
    let _ = change(
        state.clone(),
        headers.clone(),
        Json(Change::DeleteNetwork { id: empty_id }),
    )
    .await
    .unwrap();
    assert!(
        network::Entity::find_by_id(empty_id)
            .one(&db)
            .await?
            .is_none()
    );
    let missing_secret: Change = serde_json::from_value(json!({
        "action": "create", "name": "test", "network_name": "remote-mesh",
        "peer": "tcp://relay.example.org:11010", "no_tun": false, "disable_p2p": false
    }))?;
    assert_eq!(
        change(state.clone(), headers.clone(), Json(missing_secret))
            .await
            .unwrap_err(),
        StatusCode::BAD_REQUEST
    );
    let create = Change::Create {
        ipv4_cidr: None,
        network_name: "remote-mesh".into(),
        network_secret: "external-test-key".into(),
        shared: false,
        ip_mode: "ipv4".into(),
        name: "test".into(),
        peer: "tcp://relay.example.org:11010".into(),
        no_tun: false,
        disable_p2p: false,
    };
    let Json(response) = change(state.clone(), headers.clone(), Json(create))
        .await
        .unwrap();
    let id = response["created"].as_i64().unwrap() as i32;
    let created = network::Entity::find_by_id(id).one(&db).await?.unwrap();
    assert_eq!(
        network_secret(state.clone(), headers.clone(), Path(id))
            .await
            .unwrap_err(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(created.mesh, "remote-mesh");
    assert_eq!(created.secret, "external-test-key");
    let Json(result) = access(state.clone(), headers.clone(), Path(id))
        .await
        .unwrap();
    let token = result["key"].as_str().unwrap();
    let Json(summary) = overview(state.clone(), headers.clone()).await.unwrap();
    assert!(!summary.to_string().contains(token));
    assert!(summary["networks"][0].get("secret").is_none());
    assert!(summary["user"].get("password").is_none());
    let heartbeat = HeartbeatRequest {
        machine_id: Some(Uuid::new_v4().into()),
        hostname: "aa".into(),
        user_token: token.into(),
        ..Default::default()
    };
    let (_, first) = store::heartbeat(&db, &heartbeat, None).await?;
    let set_note = |note: &str| {
        Json(Change::SetDeviceNote {
            id: first.id.clone(),
            note: note.into(),
        })
    };
    for (user, expected) in [
        ("guest", StatusCode::FORBIDDEN),
        ("other", StatusCode::NOT_FOUND),
    ] {
        let mut denied = headers.clone();
        denied.insert("authorization", format!("Bearer {user}").parse()?);
        assert_eq!(
            change(state.clone(), denied, set_note("test"))
                .await
                .unwrap_err(),
            expected
        );
    }
    assert_eq!(
        change(state.clone(), headers.clone(), set_note(&"a".repeat(49)))
            .await
            .unwrap_err(),
        StatusCode::BAD_REQUEST
    );
    let _ = change(state.clone(), headers.clone(), set_note("  客厅电脑  "))
        .await
        .unwrap();
    let (_, again) = store::heartbeat(&db, &heartbeat, None).await?;
    assert_eq!(again.note.as_deref(), Some("客厅电脑"));
    assert_eq!(again.hostname, first.hostname);
    let _ = change(state.clone(), headers.clone(), set_note(""))
        .await
        .unwrap();
    assert!(
        store::heartbeat(&db, &heartbeat, None)
            .await?
            .1
            .note
            .is_none()
    );
    assert_eq!(first.id, again.id);
    assert_eq!(first.ip, again.ip);
    let assign = |suffix, revision| Change::Assign {
        id: first.id.clone(),
        ip: std::net::Ipv4Addr::new(10, 77, 1, suffix),
        revision,
    };
    assert_eq!(
        change(state.clone(), headers.clone(), Json(assign(1, 1)))
            .await
            .unwrap_err(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let _ = change(state.clone(), headers.clone(), Json(assign(3, 1)))
        .await
        .unwrap();
    let (_, second) = store::heartbeat(
        &db,
        &HeartbeatRequest {
            machine_id: Some(Uuid::new_v4().into()),
            ..heartbeat.clone()
        },
        None,
    )
    .await?;
    assert!(store::unassigned(&second.ip));
    let _ = change(
        state.clone(),
        headers.clone(),
        Json(Change::Approve {
            id: second.id.clone(),
        }),
    )
    .await
    .unwrap();
    assert_eq!(
        change(state.clone(), headers.clone(), Json(assign(2, 2)))
            .await
            .unwrap_err(),
        StatusCode::CONFLICT
    );
    let path = || Path((id, id.to_string()));
    for device in [None, Some(first.id.clone())] {
        for body in [
            json!({"enable_magic_dns":true}),
            json!({"dns":{"domain":"home.arpa"}}),
        ] {
            let request = Json(Change::Policy {
                id,
                revision: 2,
                device: device.clone(),
                fields: body.as_object().unwrap().clone(),
            });
            assert_eq!(
                change(state.clone(), headers.clone(), request)
                    .await
                    .unwrap_err(),
                StatusCode::FORBIDDEN
            );
        }
    }
    for revision in 2..14 {
        let _ = change(
            state.clone(),
            headers.clone(),
            Json(Change::Policy {
                id,
                revision,
                device: None,
                fields: serde_json::Map::from_iter([(
                    "latency_first".into(),
                    json!(revision % 2 == 0),
                )]),
            }),
        )
        .await
        .unwrap();
    }
    let Json(rows) = versions(state.clone(), headers.clone(), path())
        .await
        .unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 10);
    assert_eq!(rows[0]["revision"], 13);
    assert_eq!(rows[0]["body"], r#"{"latency_first":true}"#);
    let gateway = |target: &str, revision, fields: Value| {
        Json(Change::Policy {
            id,
            revision,
            device: Some(target.into()),
            fields: fields.as_object().unwrap().clone(),
        })
    };
    let exit = json!({"exit_nodes":["10.77.1.3"]});
    let mut tunnel = json!({"action":"service_tunnel","network":id,"name":"SSH","source":first.id,
        "destination":second.id,"proto":"tcp","local_port":2222,"service_port":22,"ssh_user":"ops","enabled":true});
    let request = |body: &Value| Json(serde_json::from_value::<Change>(body.clone()).unwrap());
    assert_eq!(
        change(state.clone(), headers.clone(), request(&tunnel))
            .await
            .unwrap_err(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        change(
            state.clone(),
            headers.clone(),
            gateway(&second.id, 14, exit.clone())
        )
        .await
        .unwrap_err(),
        StatusCode::BAD_REQUEST
    );
    let _ = change(
        state.clone(),
        headers.clone(),
        Json(Change::Approve {
            id: first.id.clone(),
        }),
    )
    .await
    .unwrap();
    assert_eq!(
        change(
            state.clone(),
            headers.clone(),
            gateway(&second.id, 14, json!({"hostname":"AA"}))
        )
        .await
        .unwrap_err(),
        StatusCode::CONFLICT
    );
    let _ = change(
        state.clone(),
        headers.clone(),
        gateway(
            &first.id,
            14,
            json!({"hostname":"cc","enable_exit_node":true,"proxy_cidrs":["192.168.20.0/24"]}),
        ),
    )
    .await
    .unwrap();
    assert_eq!(
        change(
            state.clone(),
            headers.clone(),
            gateway(&second.id, 15, json!({"hostname":"CC"}))
        )
        .await
        .unwrap_err(),
        StatusCode::CONFLICT
    );
    for invalid in [
        json!({"hostname":"cc.home.arpa"}),
        json!({"hostname":"-nas"}),
        json!({"hostname":"nas-"}),
        json!({"hostname":"a".repeat(33)}),
        json!({"exit_nodes":["10.77.2.3"]}),
        json!({"exit_nodes":["10.77.1.2"]}),
        json!({"enable_exit_node":true,"exit_nodes":["10.77.1.3"]}),
    ] {
        assert_eq!(
            change(
                state.clone(),
                headers.clone(),
                gateway(&second.id, 15, invalid)
            )
            .await
            .unwrap_err(),
            StatusCode::BAD_REQUEST
        );
    }
    let _ = change(
        state.clone(),
        headers.clone(),
        gateway(&second.id, 15, exit),
    )
    .await
    .unwrap();
    let policy_change = |device: Option<&str>, revision: i32, fields: Value| {
        Json(Change::Policy {
            id,
            device: device.map(str::to_owned),
            revision,
            fields: fields.as_object().unwrap().clone(),
        })
    };
    let revision = network::Entity::find_by_id(id)
        .one(&db)
        .await?
        .unwrap()
        .revision;
    let legacy = json!({"enable_socks5":true,"socks5_port":null});
    for invalid in [json!({"enable_socks5":true}), legacy.clone()] {
        assert_eq!(
            change(
                state.clone(),
                headers.clone(),
                policy_change(Some(&second.id), revision, invalid)
            )
            .await
            .unwrap_err(),
            StatusCode::BAD_REQUEST
        );
    }
    let mut existing: policy::ActiveModel = policy::Entity::find_by_id(second.id.clone())
        .one(&db)
        .await?
        .unwrap()
        .into();
    existing.body = Set(legacy.to_string());
    existing.update(&db).await?;
    let _ = change(
        state.clone(),
        headers.clone(),
        policy_change(
            None,
            revision,
            json!({
                "instance_recv_bps_limit": 1024,
                "data_compress_algo": "Zstd",
                "encryption_algorithm": "chacha20-poly1305",
                "enable_relay_network_whitelist": true,
                "relay_network_whitelist": ["home"]
            }),
        ),
    )
    .await
    .unwrap();
    let stored: Value = serde_json::from_str(
        &policy::Entity::find_by_id(id.to_string())
            .one(&db)
            .await?
            .unwrap()
            .body,
    )?;
    assert_eq!(stored["data_compress_algo"], json!(2));
    assert_eq!(stored["encryption_algorithm"], json!("chacha20"));
    let revision = network::Entity::find_by_id(id)
        .one(&db)
        .await?
        .unwrap()
        .revision;
    let _ = change(
        state.clone(),
        headers.clone(),
        policy_change(
            Some(&second.id),
            revision,
            json!({"enable_relay_network_whitelist": false, "instance_recv_bps_limit": null}),
        ),
    )
    .await
    .unwrap();
    let network_body = policy::Entity::find_by_id(id.to_string())
        .one(&db)
        .await?
        .unwrap()
        .body;
    let device_body = policy::Entity::find_by_id(second.id.clone())
        .one(&db)
        .await?
        .unwrap()
        .body;
    let effective = crate::policy::validate_effective(&network_body, &device_body, false)?;
    assert_eq!(stored["instance_recv_bps_limit"], json!(1024));
    assert_eq!(effective.instance_recv_bps_limit, None);
    assert_eq!(effective.enable_relay_network_whitelist, Some(false));
    assert!(effective.relay_network_whitelist.is_empty());
    let revision = network::Entity::find_by_id(id)
        .one(&db)
        .await?
        .unwrap()
        .revision;
    let _ = change(
        state.clone(),
        headers.clone(),
        policy_change(
            Some(&second.id),
            revision,
            json!({"dhcp_ipv6_cidr": "fd00::/64"}),
        ),
    )
    .await
    .unwrap();
    let revision = network::Entity::find_by_id(id)
        .one(&db)
        .await?
        .unwrap()
        .revision;
    let history_before = history::Entity::find()
        .filter(history::Column::Network.eq(id))
        .all(&db)
        .await?
        .len();
    let network_before = policy::Entity::find_by_id(id.to_string()).one(&db).await?;
    assert_eq!(
        change(
            state.clone(),
            headers.clone(),
            policy_change(None, revision, json!({"dhcpv6": false})),
        )
        .await
        .unwrap_err(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        network::Entity::find_by_id(id)
            .one(&db)
            .await?
            .unwrap()
            .revision,
        revision
    );
    assert_eq!(
        history::Entity::find()
            .filter(history::Column::Network.eq(id))
            .all(&db)
            .await?
            .len(),
        history_before
    );
    assert_eq!(
        policy::Entity::find_by_id(id.to_string()).one(&db).await?,
        network_before
    );
    let _ = change(
        state.clone(),
        headers.clone(),
        policy_change(
            Some(&second.id),
            revision,
            json!({"data_compress_algo": "Zstd"}),
        ),
    )
    .await
    .unwrap();
    let stored: Value = serde_json::from_str(
        &policy::Entity::find_by_id(second.id.clone())
            .one(&db)
            .await?
            .unwrap()
            .body,
    )?;
    assert_eq!(stored["data_compress_algo"], json!(2));
    assert_eq!(
        change(
            state.clone(),
            headers.clone(),
            Json(Change::DeleteNetwork { id })
        )
        .await
        .unwrap_err(),
        StatusCode::CONFLICT
    );
    let _ = change(
        state.clone(),
        headers.clone(),
        Json(Change::Approve {
            id: second.id.clone(),
        }),
    )
    .await
    .unwrap();
    for user in [
        "-oOption",
        "foo bar",
        "user\n",
        "a;b",
        "$(id)",
        "user@host",
        "",
    ] {
        let mut invalid = tunnel.clone();
        invalid["ssh_user"] = json!(user);
        assert_eq!(
            change(state.clone(), headers.clone(), request(&invalid))
                .await
                .unwrap_err(),
            StatusCode::BAD_REQUEST
        );
    }
    let _ = change(state.clone(), headers.clone(), request(&tunnel))
        .await
        .unwrap();
    let Json(summary) = overview(state.clone(), headers.clone()).await.unwrap();
    let entry = &summary["tunnels"][0];
    assert_eq!(entry["ssh_user"], "ops");
    tunnel["name"] = json!("conflict");
    assert_eq!(
        change(state.clone(), headers.clone(), request(&tunnel))
            .await
            .unwrap_err(),
        StatusCode::CONFLICT
    );
    tunnel["id"] = entry["id"].clone();
    tunnel["revision"] = json!(1);
    tunnel["enabled"] = json!(false);
    let _ = change(state.clone(), headers.clone(), request(&tunnel))
        .await
        .unwrap();
    assert_eq!(
        change(state.clone(), headers.clone(), request(&tunnel))
            .await
            .unwrap_err(),
        StatusCode::CONFLICT
    );
    let remove = json!({"action":"delete_tunnel","id":entry["id"],"revision":2});
    let _ = change(state.clone(), headers.clone(), request(&remove))
        .await
        .unwrap();
    let _ = change(state.clone(), headers.clone(), Json(Change::Rotate { id }))
        .await
        .unwrap();
    assert!(store::heartbeat(&db, &heartbeat, None).await.is_err());
    headers.insert("authorization", "Bearer guest".parse()?);
    assert_eq!(
        change(state.clone(), headers.clone(), request(&tunnel))
            .await
            .unwrap_err(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        settings::check(state.clone(), headers.clone(), Path(id))
            .await
            .unwrap_err(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        versions(state.clone(), headers.clone(), path())
            .await
            .unwrap_err(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        access(state.clone(), headers.clone(), Path(id))
            .await
            .unwrap_err(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        change(state.clone(), headers.clone(), Json(Change::Rotate { id }))
            .await
            .unwrap_err(),
        StatusCode::FORBIDDEN
    );
    headers.insert("authorization", "Bearer other".parse()?);
    assert_eq!(
        versions(state.clone(), headers.clone(), path())
            .await
            .unwrap_err(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        inspect(state.clone(), headers.clone(), Path(first.id))
            .await
            .unwrap_err(),
        StatusCode::NOT_FOUND
    );
    let Json(isolated) = overview(state.clone(), headers.clone()).await.unwrap();
    assert_eq!(
        change(state.clone(), headers.clone(), request(&tunnel))
            .await
            .unwrap_err(),
        StatusCode::NOT_FOUND
    );
    for field in ["devices", "networks", "audit", "policies", "tunnels"] {
        assert_eq!(isolated[field], json!([]));
    }
    assert_eq!(
        access(state.clone(), headers.clone(), Path(id))
            .await
            .unwrap_err(),
        StatusCode::NOT_FOUND
    );
    let _ = login::logout(state.clone(), headers.clone()).await.unwrap();
    assert_eq!(
        overview(state, headers).await.unwrap_err(),
        StatusCode::UNAUTHORIZED
    );
    Ok(())
}

#[tokio::test]
async fn audit_cursor_preserves_filtered_pages_during_inserts() -> Result<()> {
    let db = store::open("sqlite::memory:").await?;
    let mut actor = account::ActiveModel {
        name: Set("admin".into()),
        role: Set("admin".into()),
        workspace: Set("test".into()),
        password: Set("fixture".into()),
        ..Default::default()
    }
    .insert(&db)
    .await?;
    let hub = Hub::new(db.clone(), None, 22020, 11010).await?;
    hub.sessions.lock().await.insert(
        "test".into(),
        Session {
            name: "admin".into(),
            hash: "fixture".into(),
            expires: now() + 120,
        },
    );
    let mut headers = HeaderMap::new();
    headers.insert("authorization", "Bearer test".parse()?);
    for event in ["match1", "match2", "other", "match3"] {
        store::log(&db, &actor, event.into()).await?;
    }
    actor.workspace = "elsewhere".into();
    store::log(&db, &actor, "match4".into()).await?;
    actor.workspace = "test".into();
    let read = async |before, through| {
        logs(
            State(hub.clone()),
            headers.clone(),
            Json(AuditQuery {
                actor: "admin".into(),
                keyword: "match".into(),
                before,
                through,
                limit: Some(2),
            }),
        )
        .await
        .unwrap()
        .0
    };
    let first = read(None, None).await;
    assert_eq!(first["rows"][0]["event"], "match3");
    assert_eq!(first["rows"][1]["event"], "match2");
    assert_eq!(first["more"], true);
    let through = first["rows"][0]["id"].as_i64();
    store::log(&db, &actor, "match5".into()).await?;
    let second = read(first["rows"][1]["id"].as_i64(), through).await;
    assert_eq!(second["rows"].as_array().unwrap().len(), 1);
    assert_eq!(second["rows"][0]["event"], "match1");
    assert_eq!(second["more"], false);
    assert_eq!(read(None, through).await, first);
    assert_eq!(read(None, None).await["rows"][0]["event"], "match5");
    Ok(())
}

#[tokio::test]
async fn dedicated_relay_is_bound_and_rotatable() -> Result<()> {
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
    let base = std::net::TcpListener::bind("127.0.0.1:0")?
        .local_addr()?
        .port();
    let hub = Hub::new(db.clone(), Some("127.0.0.1".into()), 22020, base).await?;
    let state = State(hub.clone());
    hub.sessions.lock().await.insert(
        "test".into(),
        Session {
            name: "admin".into(),
            hash: "fixture".into(),
            expires: now() + 120,
        },
    );
    let mut headers = HeaderMap::new();
    headers.insert("authorization", "Bearer test".parse()?);

    let create = |name: &str, shared| {
        change(
            state.clone(),
            headers.clone(),
            Json(Change::Create {
                network_name: String::new(),
                network_secret: String::new(),
                name: name.into(),
                shared,
                ip_mode: "ipv4".into(),
                peer: String::new(),
                no_tun: false,
                disable_p2p: false,
                ipv4_cidr: None,
            }),
        )
    };
    let Json(shared) = create("shared", true).await.unwrap();
    let Json(result) = create("sites", false).await.unwrap();
    let network = result["created"].clone();
    let Json(data) = overview(state.clone(), headers.clone()).await.unwrap();
    let relay = &data["peers"][network.to_string()];
    assert_eq!(relay["connections"], json!([]));
    let listeners = relay["listeners"].as_array().unwrap();
    let shared_listeners = data["peers"][shared["created"].to_string()]["listeners"]
        .as_array()
        .unwrap();
    let dedicated = network::Entity::find_by_id(network.as_i64().unwrap() as i32)
        .one(&db)
        .await?
        .unwrap();
    let dedicated_port = port(&dedicated.peer)?;
    assert_ne!(base, dedicated_port);
    for scheme in ["tcp", "udp"] {
        assert!(listeners.contains(&json!(format!("{scheme}://0.0.0.0:{dedicated_port}"))));
        assert!(shared_listeners.contains(&json!(format!("{scheme}://0.0.0.0:{base}"))));
    }
    let edit = |body: Value| {
        sites::manage(
            state.clone(),
            headers.clone(),
            Json(serde_json::from_value(body).unwrap()),
        )
    };
    let input = json!({"network":network,"revision":1,"op":"add","tcp":"tcp://0.0.0.0:11010","udp":"udp://0.0.0.0:11010","public_tcp":"tcp://a.example.org:1234","public_udp":"udp://a.example.org:1234"});
    let Json(site) = edit(input.clone()).await.unwrap();
    let registered = device::Entity::find_by_id(site["node"].as_str().unwrap())
        .one(&db)
        .await?
        .unwrap();
    let mut registered = registered.into_active_model();
    registered.os_version = Set(String::new());
    registered.os_distribution = Set(String::new());
    registered.update(&db).await?;
    let relay_device = device::Entity::find_by_id(site["node"].as_str().unwrap().to_owned())
        .one(&db)
        .await?
        .unwrap();
    let mut relay_device = relay_device.into_active_model();
    relay_device.os_version = Set(String::new());
    relay_device.os_distribution = Set(String::new());
    relay_device.update(&db).await?;
    assert_eq!(edit(input).await.unwrap_err(), StatusCode::CONFLICT);
    let mut heartbeat = crate::wire::HeartbeatRequest {
        machine_id: Some(Uuid::new_v4().into()),
        user_token: site["credential"].as_str().unwrap().into(),
        ..Default::default()
    };
    let (net, node) = store::site_heartbeat(&db, &heartbeat).await?;
    assert_eq!(node.id, site["node"]);
    let mut wrong = heartbeat.clone();
    wrong.machine_id = Some(Uuid::new_v4().into());
    assert!(store::site_heartbeat(&db, &wrong).await.is_err());
    wrong = heartbeat.clone();
    wrong.user_token = net.token;
    assert!(store::heartbeat(&db, &wrong, None).await.is_err());
    let Json(rotated) = edit(json!({"network":network,"node":node.id,"revision":2,"op":"rotate"}))
        .await
        .unwrap();
    assert!(store::site_heartbeat(&db, &heartbeat).await.is_err());
    heartbeat.user_token = rotated["credential"].as_str().unwrap().into();
    store::site_heartbeat(&db, &heartbeat).await?;
    let _ = edit(json!({"network":network,"node":node.id,"revision":3,"op":"revoke"}))
        .await
        .unwrap();
    assert!(store::site_heartbeat(&db, &heartbeat).await.is_err());
    Ok(())
}

#[tokio::test]
async fn deleted_devices_can_reenroll_with_the_same_key_and_be_purged() -> Result<()> {
    let db = store::open("sqlite::memory:").await?;
    for (name, role, workspace) in [
        ("admin", "admin", "home"),
        ("guest", "viewer", "home"),
        ("other", "owner", "office"),
    ] {
        account::ActiveModel {
            mask_addresses: Set(None),
            nickname: Set(None),
            name: Set(name.into()),
            role: Set(role.into()),
            workspace: Set(workspace.into()),
            password: Set("not-a-real-hash".into()),
        }
        .insert(&db)
        .await?;
    }
    let hub = Hub::new(db.clone(), None, 22020, 11010).await?;
    let state = State(hub.clone());
    let mut headers = HeaderMap::new();
    for name in ["admin", "guest", "other"] {
        hub.sessions.lock().await.insert(
            name.into(),
            Session {
                name: name.into(),
                hash: "not-a-real-hash".into(),
                expires: now() + 60,
            },
        );
    }
    headers.insert("authorization", "Bearer admin".parse()?);
    let Json(empty) = change(
        state.clone(),
        headers.clone(),
        Json(serde_json::from_value(json!({
            "action":"create", "name":"offline", "peer":"tcp://127.0.0.1:11010",
            "no_tun":true, "disable_p2p":false
        }))?),
    )
    .await
    .unwrap();
    let empty_id = empty["created"].as_i64().unwrap() as i32;
    let net = network::Entity::find_by_id(empty_id)
        .one(&db)
        .await?
        .unwrap();
    let mut beat = HeartbeatRequest {
        machine_id: Some(Uuid::new_v4().into()),
        hostname: "retired".into(),
        user_token: net.token.clone(),
        ..Default::default()
    };
    let (_, node) = store::heartbeat(&db, &beat, None).await?;
    let original_key = beat.user_token.clone();
    let delete = || {
        Json(Change::DeleteDevice {
            id: node.id.clone(),
            revision: net.revision,
        })
    };
    for action in [
        Change::Approve {
            id: node.id.clone(),
        },
        Change::Revoke {
            id: node.id.clone(),
        },
    ] {
        let _ = change(state.clone(), headers.clone(), Json(action))
            .await
            .unwrap();
    }
    let _ = change(state.clone(), headers.clone(), delete())
        .await
        .unwrap();
    assert_eq!(
        change(state.clone(), headers.clone(), delete())
            .await
            .unwrap_err(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        change(
            state.clone(),
            headers.clone(),
            Json(Change::Approve {
                id: node.id.clone()
            })
        )
        .await
        .unwrap_err(),
        StatusCode::NOT_FOUND
    );
    beat.running_network_instances = vec![Uuid::parse_str(&node.id)?.into()];
    let (_, late) = store::heartbeat(&db, &beat, None).await?;
    assert!(late.running && late.status == "deleted" && late.hostname.is_empty());
    assert!(
        overview(state.clone(), headers.clone()).await.unwrap().0["devices"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    beat.running_network_instances.clear();
    assert_eq!(
        store::heartbeat(&db, &beat, Some(&node.id)).await?.1.status,
        "deleted"
    );
    let expired = store::access::issue(&db, empty_id, Some(now()), None).await?;
    beat.user_token = expired;
    assert!(store::heartbeat(&db, &beat, None).await.is_err());
    beat.user_token = original_key.clone();
    let (_, pending) = store::heartbeat(&db, &beat, None).await?;
    assert_ne!(pending.id, node.id);
    assert_eq!(pending.status, "pending");
    assert!(store::unassigned(&pending.ip));
    assert_eq!(store::heartbeat(&db, &beat, None).await?.1.id, pending.id);
    let Json(list) = overview(state.clone(), headers.clone()).await.unwrap();
    assert_eq!(list["devices"].as_array().unwrap().len(), 1);
    assert_eq!(list["devices"][0]["id"], pending.id);
    let published = |headers: HeaderMap| {
        deleted_devices(
            state.clone(),
            headers,
            Path(empty_id),
            Query(DeletedDevicesQuery {
                q: Some("retired".into()),
                ..Default::default()
            }),
        )
    };
    let Json(deleted) = published(headers.clone()).await.unwrap();
    assert_eq!(deleted["devices"][0]["id"], node.id);
    assert_eq!(deleted["devices"][0]["hostname"], "retired");
    let purge = |id| Json(Change::PurgeDevice { id });
    assert_eq!(
        change(state.clone(), headers.clone(), purge(pending.id.clone()))
            .await
            .unwrap_err(),
        StatusCode::NOT_FOUND
    );
    for (user, expected) in [
        ("guest", StatusCode::FORBIDDEN),
        ("other", StatusCode::NOT_FOUND),
    ] {
        let mut denied = headers.clone();
        denied.insert("authorization", format!("Bearer {user}").parse()?);
        assert_eq!(published(denied.clone()).await.unwrap_err(), expected);
        assert_eq!(
            change(state.clone(), denied, purge(node.id.clone()))
                .await
                .unwrap_err(),
            expected
        );
    }
    beat.failed_network_instances = vec![Uuid::parse_str(&node.id)?.into()];
    let (_, retired) = store::heartbeat(&db, &beat, None).await?;
    assert!(retired.failed && retired.status == "deleted" && retired.id == node.id);
    let _ = change(state.clone(), headers.clone(), purge(node.id.clone()))
        .await
        .unwrap();
    assert!(
        device::Entity::find_by_id(&node.id)
            .one(&db)
            .await?
            .is_none()
    );
    assert!(
        published(headers.clone()).await.unwrap().0["devices"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let (_, retired) = store::heartbeat(&db, &beat, None).await?;
    assert!(retired.failed && retired.status == "deleted" && retired.id == node.id);
    beat.failed_network_instances.clear();
    let (_, withdrawn) = store::heartbeat(&db, &beat, Some(&node.id)).await?;
    assert_eq!(withdrawn.id, node.id);
    assert_eq!(withdrawn.status, "deleted");

    let revised = network::Entity::find_by_id(empty_id)
        .one(&db)
        .await?
        .unwrap();
    for action in [
        Change::Revoke {
            id: pending.id.clone(),
        },
        Change::DeleteDevice {
            id: pending.id.clone(),
            revision: revised.revision,
        },
        Change::PurgeDevice {
            id: pending.id.clone(),
        },
    ] {
        let _ = change(state.clone(), headers.clone(), Json(action))
            .await
            .unwrap();
    }
    let (_, pending_after_purge) = store::heartbeat(&db, &beat, None).await?;
    assert_ne!(pending_after_purge.id, pending.id);
    assert_eq!(pending_after_purge.status, "pending");
    let _ = change(
        state.clone(),
        headers.clone(),
        Json(Change::DeleteNetwork { id: empty_id }),
    )
    .await
    .unwrap();
    assert!(
        network::Entity::find_by_id(empty_id)
            .one(&db)
            .await?
            .is_none()
    );
    assert!(
        store::retired::Entity::find_by_id(node.id)
            .one(&db)
            .await?
            .is_none()
    );
    Ok(())
}

#[tokio::test]
async fn approved_device_address_changes_reserve_the_old_ip_until_confirmation() -> Result<()> {
    let db = store::open("sqlite::memory:").await?;
    let admin = account::ActiveModel {
        name: Set("admin".into()),
        role: Set("admin".into()),
        workspace: Set("lab".into()),
        password: Set("fixture".into()),
        ..Default::default()
    }
    .insert(&db)
    .await?;
    let hub = Hub::new(db.clone(), None, 22020, 11010).await?;
    hub.sessions.lock().await.insert(
        "session".into(),
        Session {
            name: admin.name,
            hash: admin.password,
            expires: now() + 60,
        },
    );
    let state = State(hub);
    let mut headers = HeaderMap::new();
    headers.insert("authorization", "Bearer session".parse()?);
    let net = network::ActiveModel {
        workspace: Set("lab".into()),
        name: Set("addresses".into()),
        mesh: Set("addresses".into()),
        secret: Set("fixture".into()),
        token: Set("dek_test".into()),
        peer: Set("tcp://127.0.0.1:11010".into()),
        subnet: Set("10.77.1".into()),
        revision: Set(1),
        ip_mode: Set("ipv4".into()),
        embedded: Set(false),
        no_tun: Set(true),
        disable_p2p: Set(false),
        ..Default::default()
    }
    .insert(&db)
    .await?;
    let request = || HeartbeatRequest {
        machine_id: Some(Uuid::new_v4().into()),
        hostname: "device".into(),
        user_token: net.token.clone(),
        ..Default::default()
    };
    let enroll_approved = async || {
        let (_, pending) = store::heartbeat(&db, &request(), None).await?;
        let _ = change(
            state.clone(),
            headers.clone(),
            Json(Change::Approve {
                id: pending.id.clone(),
            }),
        )
        .await
        .unwrap();
        Ok::<_, anyhow::Error>(
            device::Entity::find_by_id(pending.id)
                .one(&db)
                .await?
                .unwrap(),
        )
    };
    let first = enroll_approved().await?;
    let other = enroll_approved().await?;
    let mut node = first.clone().into_active_model();
    node.status = Set("approved".into());
    node.note = Set(Some("preserved".into()));
    node.running = Set(true);
    node.update(&db).await?;
    let original_policy = json!({"exit_nodes":[first.ip],"mtu":1300});
    let policy_id = net.id.to_string();
    policy::ActiveModel {
        target: Set(policy_id.clone()),
        network: Set(net.id),
        body: Set(original_policy.to_string()),
    }
    .insert(&db)
    .await?;
    store::wg_client::ActiveModel {
        id: Set("wireguard".into()),
        name: Set("reserved".into()),
        network: Set(net.id),
        ip: Set("10.77.1.254".into()),
        paused: Set(true),
    }
    .insert(&db)
    .await?;
    let assign = async |ip: &str, revision| {
        change(
            state.clone(),
            headers.clone(),
            Json(Change::Assign {
                id: first.id.clone(),
                ip: ip.parse().unwrap(),
                revision,
            }),
        )
        .await
    };
    for (ip, revision, status) in [
        ("10.77.2.5", 1, StatusCode::BAD_REQUEST),
        ("10.77.1.1", 1, StatusCode::UNPROCESSABLE_ENTITY),
        ("10.77.1.254", 1, StatusCode::UNPROCESSABLE_ENTITY),
        (other.ip.as_str(), 1, StatusCode::CONFLICT),
        ("10.77.1.40", 0, StatusCode::PRECONDITION_FAILED),
    ] {
        assert_eq!(assign(ip, revision).await.unwrap_err(), status);
    }
    let current = || device::Entity::find_by_id(&first.id).one(&db);
    assert_eq!(current().await?.unwrap().ip, first.ip);
    let _ = assign("10.77.1.40", 1).await.unwrap();
    let online = current().await?.unwrap();
    assert_eq!(online.ip, "10.77.1.40");
    assert!(online.running && online.status == "approved" && online.machine == first.machine);
    assert_eq!(online.note.as_deref(), Some("preserved"));
    assert_eq!(
        overview(state.clone(), headers.clone()).await.unwrap().0["pendingAddresses"],
        json!([first.id])
    );
    let next = enroll_approved().await?;
    assert_ne!(next.ip, first.ip, "unconfirmed address must not be reused");
    let saved = policy::Entity::find_by_id(&policy_id)
        .one(&db)
        .await?
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&saved.body)?,
        json!({"exit_nodes":["10.77.1.40"],"mtu":1300})
    );
    let saved_history = history::Entity::find()
        .filter(history::Column::Target.eq(policy_id))
        .one(&db)
        .await?
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&saved_history.body)?,
        original_policy
    );
    let mut node = online.clone().into_active_model();
    node.running = Set(false);
    node.seen = Set(0);
    node.update(&db).await?;
    let _ = assign("10.77.1.41", 2).await.unwrap();
    let offline = current().await?.unwrap();
    assert!(!offline.running && offline.status == "approved" && offline.machine == first.machine);
    assert_eq!(offline.ip, "10.77.1.41");
    let mut stale_net = net.clone();
    stale_net.revision = 2;
    address_hold::confirm(&db, &stale_net, &online).await?;
    assert!(address_hold::pending(&db, &first.id).await?);
    let current_net = network::Entity::find_by_id(net.id).one(&db).await?.unwrap();
    address_hold::confirm(&db, &current_net, &offline).await?;
    assert!(!address_hold::pending(&db, &first.id).await?);
    let reclaimed = enroll_approved().await?;
    assert_eq!(reclaimed.ip, first.ip);
    Ok(())
}
