use super::*;
use crate::wire::HeartbeatRequest;

#[tokio::test]
async fn authorization_rotation_and_workspace_isolation() -> Result<()> {
    let db = store::open("sqlite::memory:").await?;
    for (name, role, workspace) in [
        ("admin", "admin", "home"),
        ("guest", "viewer", "home"),
        ("other", "owner", "office"),
    ] {
        account::ActiveModel {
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
    let _ = change(
        state.clone(),
        headers.clone(),
        Json(Change::Approve { id: first.id }),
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
    let _ = change(state.clone(), headers.clone(), Json(Change::Rotate { id }))
        .await
        .unwrap();
    assert!(store::heartbeat(&db, &heartbeat).await.is_err());
    headers.insert("authorization", "Bearer guest".parse()?);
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
    let Json(isolated) = overview(state.clone(), headers.clone()).await.unwrap();
    for field in ["devices", "networks", "audit", "policies"] {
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
