use super::*;
use anyhow::Result;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::{sleep, timeout};

// Only run against the disposable server started by test-hub.sh.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn live_hub() -> Result<()> {
    let hub = std::env::var("MING_TEST_URL")?;
    let http = reqwest::Client::new();
    let admin: Value = http
        .post(format!("{hub}/api/login"))
        .json(&json!({"name":"admin","password":std::env::var("MINGHUB_ADMIN_PASSWORD")?}))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let post = async |path: &str, data: Value| -> Result<Value> {
        Ok(http
            .post(format!("{hub}/api/{path}"))
            .bearer_auth(admin["token"].as_str().unwrap())
            .json(&data)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    };
    let created=post("change",json!({"action":"create","name":"QA","peer":"","shared":true,"no_tun":true,"disable_p2p":true})).await?;
    let id = created["created"].to_string();
    let invitation = post(&format!("ming/invite/{id}"), json!({})).await?;
    let mut session = engine::State::default();
    let args = json!({"machine":uuid::Uuid::new_v4().to_string(),"name":"ming-test","input":invitation["link"],"hub":hub,"id":id});
    session.run("connect", &args).await?;
    assert!(session.run("connect", &args).await.is_err());
    let device = timeout(Duration::from_secs(15), async {
        loop {
            let overview: Value = http
                .get(format!("{hub}/api/overview"))
                .bearer_auth(admin["token"].as_str().unwrap())
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            if let Some(d) = overview["devices"][0]["id"].as_str() {
                break d.to_owned();
            }
            sleep(Duration::from_millis(300)).await
        }
    })
    .await?;
    post("change", json!({"action":"approve","id":device})).await?;
    timeout(Duration::from_secs(28), async {
        while session.run("status", &args).await.unwrap()["state"] != "running" {
            sleep(Duration::from_millis(400)).await
        }
    })
    .await?;
    session.run("disconnect", &args).await?;
    let grant = session.run("login", &args).await?;
    assert_eq!(
        session.run("poll", &args).await.unwrap_err().to_string(),
        "pending"
    );
    post(
        "v1/auth/device/confirm",
        json!({"code":grant["code"],"approve":true}),
    )
    .await?;
    session.run("poll", &args).await?;
    let snapshot = serde_json::to_value(&session)?;
    assert!(snapshot["console"].get("access").is_none());
    assert!(snapshot["console"].get("code").is_none());
    session = serde_json::from_value(snapshot)?;
    session.run("poll", &args).await?;
    assert_eq!(session.run("networks", &args).await?[0]["name"], "QA");
    let stats_url = format!("{hub}/api/v1/ming/telemetry");
    let stats = || {
        http.get(&stats_url)
            .bearer_auth(admin["token"].as_str().unwrap())
    };
    assert!(session.run("telemetry", &args).await.is_err());
    assert_eq!(
        stats().send().await?.json::<Value>().await?["reports"],
        json!([])
    );
    session.run("telemetry", &json!({"enabled":true})).await?;
    let totals = stats().send().await?.json::<Value>().await?;
    assert_eq!(totals["reports"][0]["count"], 1);
    assert_eq!(
        totals["reports"][0]["platform"].as_object().unwrap().len(),
        4
    );
    assert_eq!(http.get(&stats_url).send().await?.status(), 401);
    for cidr in ["8.8.8.0/24", "10.0.1.1/24", "10.0.1.0/16"] {
        assert_eq!(
            session
                .run("create", &json!({"network":"Invalid","cidr":cidr}))
                .await
                .unwrap_err()
                .to_string(),
            "badCidr"
        );
    }
    let second = session
        .run(
            "create",
            &json!({"network":"Second","cidr":"172.23.8.0/24"}),
        )
        .await?;
    assert_eq!(second["ipv4_cidr"], "172.23.8.0/24");
    assert_eq!(
        session
            .run(
                "create",
                &json!({"network":"Overlap","cidr":"172.23.8.0/24"})
            )
            .await
            .unwrap_err()
            .to_string(),
        "conflict"
    );
    let mut args = args;
    args["id"] = second["id"].clone();
    session.run("register", &args).await?;
    timeout(Duration::from_secs(18), async {
        loop {
            match session.run("join", &args).await {
                Ok(_) => break,
                Err(e) if e.to_string() == "missingDevice" => {
                    sleep(Duration::from_millis(350)).await
                }
                Err(e) => panic!("{e}"),
            }
        }
    })
    .await?;
    let detail = session.run("detail", &args).await?;
    assert!(detail["nodes"].as_array().unwrap().len() == 1);
    args["node"] = detail["nodes"][0]["id"].clone();
    assert_eq!(detail["local"], args["node"]);
    let managed = session.run("devices", &args).await?;
    assert_eq!(managed[0]["machine_id"], args["machine"]);
    args["device"] = managed[0]["id"].clone();
    session.run("join", &args).await?;
    let config = session.run("config", &args).await?;
    assert_eq!(config["config_scope"], "node");
    assert!(config["effective"].is_object());
    session.run("remove", &args).await?;
    session.run("delete", &args).await?;
    assert_eq!(
        session
            .run("networks", &args)
            .await?
            .as_array()
            .unwrap()
            .len(),
        1
    );
    session.run("logout", &args).await?;
    Ok(())
}

#[test]
fn scanned_camera_frame_accepts_only_setup_codes() -> Result<()> {
    for value in [
        "tcp://127.0.0.1:22020/dek_fixture",
        "ming://join?v=1&hub=https%3A%2F%2Fexample.org&code=305a4a04-3636-4d86-88c2-31295eec6698",
        "https://example.org",
    ] {
        let code = qrcode::QrCode::new(value)?
            .render::<image::Luma<u8>>()
            .min_dimensions(420, 420)
            .build();
        let mut jpeg = std::io::Cursor::new(Vec::new());
        code.write_to(&mut jpeg, image::ImageFormat::Jpeg)?;
        let decoded = link::decode(jpeg.into_inner());
        if value.starts_with("https") {
            assert!(decoded.is_err())
        } else {
            assert_eq!(decoded?, value)
        }
    }
    assert!(link::decode(vec![0; 4096]).is_err());
    Ok(())
}
