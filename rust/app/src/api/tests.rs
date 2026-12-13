use super::*;
use crate::wire::HeartbeatRequest;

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
    let create = Change::Create {
        name: "test".into(),
        peer: "tcp://relay.example.org:11010".into(),
        no_tun: false,
        disable_p2p: false,
    };
    let Json(response) = change(state.clone(), headers.clone(), Json(create))
        .await
        .unwrap();
    let id = response["created"].as_i64().unwrap() as i32;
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
        user_token: token.into(),
        ..Default::default()
    };
    let (_, first) = store::heartbeat(&db, &heartbeat).await?;
    let (_, again) = store::heartbeat(&db, &heartbeat).await?;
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
        StatusCode::BAD_REQUEST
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
    )
    .await?;
    assert_eq!(second.ip, first.ip);
    assert_eq!(
        change(state.clone(), headers.clone(), Json(assign(2, 2)))
            .await
            .unwrap_err(),
        StatusCode::CONFLICT
    );
    let path = || Path((id, id.to_string()));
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
    let _ = change(
        state.clone(),
        headers.clone(),
        gateway(
            &first.id,
            14,
            json!({"enable_exit_node":true,"proxy_cidrs":["192.168.20.0/24"]}),
        ),
    )
    .await
    .unwrap();
    for invalid in [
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
    assert!(store::heartbeat(&db, &heartbeat).await.is_err());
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
    let _ = logout(state.clone(), headers.clone()).await.unwrap();
    assert_eq!(
        overview(state, headers).await.unwrap_err(),
        StatusCode::UNAUTHORIZED
    );
    Ok(())
}
