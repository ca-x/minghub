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
    if let Ok(expected) = std::env::var("MING_EXPECT_PROTOCOL") {
        let actual = timeout(Duration::from_secs(12), async {
            loop {
                let snapshot = session.run("status", &args).await.unwrap();
                if matches!(snapshot["protocol"].as_str(), Some("legacy" | "ming-v1")) {
                    break snapshot["protocol"].clone();
                }
                sleep(Duration::from_millis(100)).await;
            }
        })
        .await?;
        eprintln!("negotiation: {actual}");
        assert_eq!(actual, expected);
    }
    timeout(Duration::from_secs(28), async {
        while session.run("status", &args).await.unwrap()["state"] != "running" {
            sleep(Duration::from_millis(400)).await
        }
    })
    .await?;

    // A second, dedicated relay joins an existing network and advertises both
    // protocols. The original relay stays in the list throughout the changes.
    let network = created["created"].clone();
    let overview = async || -> Result<Value> {
        Ok(http
            .get(format!("{hub}/api/overview"))
            .bearer_auth(admin["token"].as_str().unwrap())
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    };
    let revision = overview().await?["networks"][0]["revision"]
        .as_i64()
        .unwrap();
    if std::env::var("MING_EXPECT_PROTOCOL").as_deref() == Ok("ming-v1") {
        let metrics = async || -> Result<Value> {
            let data = overview().await?;
            Ok(data["devices"]
                .as_array()
                .unwrap()
                .iter()
                .find(|node| node["id"] == device)
                .unwrap()["metrics"]
                .clone())
        };
        assert!(metrics().await?.is_null());
        for (details, load) in [(false, true), (true, true), (true, false), (false, false)] {
            session
                .run("reporting", &json!({"details":details,"load":load}))
                .await?;
            timeout(Duration::from_secs(7), async {
                loop {
                    let sample = metrics().await.unwrap();
                    if sample["details"]["cores"].is_number() == details
                        && sample["load"]["cpu"].is_number() == load
                    {
                        break;
                    }
                    sleep(Duration::from_millis(150)).await;
                }
            })
            .await?;
            let points = post(&format!("metrics/{device}"), json!({})).await?;
            assert_eq!(!points.as_array().unwrap().is_empty(), load);
        }
    }
    let tcp = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?;
    let udp = std::net::UdpSocket::bind("127.0.0.1:0")?.local_addr()?;
    let relay=post("sites",json!({"network":network,"revision":revision,"op":"add","tcp":format!("tcp://{tcp}"),"udp":format!("udp://{udp}"),"public_tcp":format!("tcp://{tcp}"),"public_udp":format!("udp://{udp}"),"priority":1})).await?;
    let token = relay["credential"].as_str().unwrap();
    assert!(!overview().await?.to_string().contains(token));
    let mut site = engine::State::default();
    let setup = json!({"machine":uuid::Uuid::new_v4().to_string(),"name":"site","input":format!("tcp://{}/{token}",std::env::var("MINGHUB_CONTROL")?)});
    site.run("connect", &setup).await?;
    let check = async |rev: i64, count: usize| -> Result<()> {
        timeout(Duration::from_secs(40), async {
            loop {
                if let Ok(sample) = post(&format!("inspect/{device}"), json!({})).await
                    && sample["revision"] == rev
                    && sample["addresses"]
                        .as_array()
                        .is_some_and(|a| a.len() == count)
                {
                    if count == 3 {
                        assert_eq!(sample["addresses"][0], format!("tcp://{tcp}"));
                    }
                    break;
                }
                sleep(Duration::from_millis(500)).await;
            }
        })
        .await?;
        Ok(())
    };
    check(revision + 1, 3).await?;
    for (index, (op, count)) in [("pause", 1), ("resume", 3), ("revoke", 1)]
        .into_iter()
        .enumerate()
    {
        let rev = revision + 1 + index as i64;
        post(
            "sites",
            json!({"network":network,"revision":rev,"node":relay["node"],"op":op}),
        )
        .await?;
        check(rev + 1, count).await?;
    }
    site.run("disconnect", &setup).await?;
    session.run("disconnect", &args).await?;
    if let Ok(expected) = std::env::var("MING_EXPECT_PROTOCOL") {
        session.run("resume", &args).await?;
        timeout(Duration::from_secs(20), async {
            loop {
                let status = session.run("status", &args).await.unwrap();
                if status["state"] == "running" && status["protocol"] == expected {
                    assert_eq!(status["reporting"], json!({"details":false,"load":false}));
                    break;
                }
                sleep(Duration::from_millis(250)).await;
            }
        })
        .await?;
        session.run("disconnect", &args).await?;
    }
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

    assert_eq!(config["sharing"]["file_mib"], 8);
    let limit = json!({"action":"file_limit","mib":1,"revision":0});
    post("change", limit.clone()).await?;
    assert!(post("change", limit).await.is_err());
    let patch = json!({"node":args["node"],"network":config["sharing"]["network"],"revision":config["sharing"]["revision"],"fields":{"proxy_cidrs":["192.168.77.0/24"]}});
    session.run("sharing", &patch).await?;
    assert!(session.run("sharing", &patch).await.is_err());
    let configured = session.run("config", &args).await?;
    assert_eq!(configured["sharing"]["file_mib"], 1);
    assert_eq!(configured["sharing"]["proxy_cidrs"][0], "192.168.77.0/24");

    let mut receiver = engine::State::default();
    let mut other = json!({"machine":uuid::Uuid::new_v4().to_string(),"name":"receiver","hub":hub,"id":args["id"]});
    let grant = receiver.run("login", &other).await?;
    post(
        "v1/auth/device/confirm",
        json!({"code":grant["code"],"approve":true}),
    )
    .await?;
    receiver.run("poll", &other).await?;
    receiver.run("register", &other).await?;
    timeout(Duration::from_secs(20), async {
        while receiver.run("join", &other).await.is_err() {
            sleep(Duration::from_millis(350)).await
        }
    })
    .await?;
    other["node"] = receiver.run("detail", &other).await?["local"].clone();
    use base64::{Engine, engine::general_purpose::STANDARD};
    use sha2::{Digest, Sha256};
    let content = vec![17; 262144];
    let digest = format!("{:x}", Sha256::digest(&content));
    let mut offer = json!({"node":args["node"],"peer":other["node"],"op":"offer","name":"demo.txt","size":1048577,"digest":digest});
    assert!(session.run("files", &offer).await.is_err());
    offer["size"] = json!(content.len());
    let item = session.run("files", &offer).await?;
    let upload =
        json!({"node":args["node"],"id":item["id"],"op":"put","chunk":STANDARD.encode(&content)});
    assert!(session.run("files", &upload).await.is_err());
    let mut recv = json!({"node":other["node"],"id":item["id"],"op":"accept"});
    assert!(session.run("files", &recv).await.is_err());
    receiver.run("files", &recv).await?;
    session.run("files", &upload).await?;
    recv["op"] = json!("take");
    assert_eq!(
        receiver.run("files", &recv).await?["chunk"],
        upload["chunk"]
    );
    assert!(receiver.run("files", &recv).await.is_err());

    post(
        "change",
        json!({"action":"file_limit","mib":2,"revision":1}),
    )
    .await?;
    let content = vec![17; 1024 * 1024];
    let tail = [29];
    let digest = format!(
        "{:x}",
        Sha256::new()
            .chain_update(&content)
            .chain_update(tail)
            .finalize()
    );
    offer["id"] = json!(uuid::Uuid::new_v4().to_string());
    offer["size"] = json!(content.len() + tail.len());
    offer["digest"] = json!(digest);
    offer["resumable"] = json!(true);
    let item = session.run("files", &offer).await?;
    assert_eq!(item["id"], offer["id"]);
    assert_eq!(session.run("files", &offer).await?, item);
    let mut recv = json!({"node":other["node"],"id":item["id"],"op":"accept","resumable":true});
    receiver.run("files", &recv).await?;
    let mut upload = json!({"node":args["node"],"id":item["id"],"op":"put","offset":0,
        "chunk":STANDARD.encode(&content),"chunk_digest":format!("{:x}", Sha256::digest(&content))});
    let first = session.run("files", &upload).await?;
    assert_eq!(first["offset"], content.len());
    assert_eq!(session.run("files", &upload).await?, first);
    let listed = session
        .run("files", &json!({"node":args["node"], "op":"list"}))
        .await?;
    assert_eq!(listed[0]["offset"], content.len());
    upload["offset"] = json!(content.len());
    upload["chunk"] = json!(STANDARD.encode(tail));
    assert!(session.run("files", &upload).await.is_err());
    upload["chunk_digest"] = json!(format!("{:x}", Sha256::digest(tail)));
    assert_eq!(
        session.run("files", &upload).await?["offset"],
        content.len() + tail.len()
    );
    recv["op"] = json!("take");
    let first = receiver.run("files", &recv).await?;
    recv["offset"] = json!(content.len());
    let last = receiver.run("files", &recv).await?;
    assert_eq!(receiver.run("files", &recv).await?, last);
    let downloaded = Sha256::new()
        .chain_update(STANDARD.decode(first["chunk"].as_str().unwrap())?)
        .chain_update(STANDARD.decode(last["chunk"].as_str().unwrap())?)
        .finalize();
    assert_eq!(format!("{downloaded:x}"), digest);
    let reserved = overview().await?["files"]["usage"]["reserved"].clone();
    assert_eq!(reserved, content.len() + tail.len());
    let ack = json!({"node":other["node"],"id":item["id"],"op":"complete","digest":digest});
    receiver.run("files", &ack).await?;
    receiver.run("files", &ack).await?;
    assert_eq!(overview().await?["files"]["usage"]["reserved"], 0);

    post(
        "change",
        json!({"action":"file_limit","mib":8192,"revision":2}),
    )
    .await?;
    let sharing = session.run("config", &args).await?["sharing"].clone();
    assert_eq!(sharing["file_mib"], 64);
    assert_eq!(sharing["file_resume_mib"], 8192);
    if std::env::var_os("MING_TEST_LARGE_TRANSFER").is_some() {
        let root = tempfile::tempdir()?;
        let path = root.path().join("8-gib.bin");
        let size = 8 * 1024 * 1024 * 1024u64;
        std::fs::File::create_new(&path)?.set_len(size)?;
        let staged = crate::files::stage(&path, crate::files::Source::Local, size)?;
        let mut offer = json!({"node":args["node"],"peer":other["node"],"op":"offer",
            "name":staged["name"],"size":size,"digest":staged["digest"],"resumable":true});
        let mut reserved = Vec::new();
        for _ in 0..16 {
            reserved.push(session.run("files", &offer).await?["id"].clone());
        }
        assert_eq!(overview().await?["files"]["usage"]["reserved"], size * 16);
        assert_eq!(
            session.run("files", &offer).await.unwrap_err().to_string(),
            "fileCapacity"
        );
        for id in reserved {
            session
                .run("files", &json!({"node":args["node"],"op":"cancel","id":id}))
                .await?;
        }
        assert_eq!(overview().await?["files"]["usage"]["reserved"], 0);
        offer["id"] = json!(uuid::Uuid::new_v4().to_string());
        session.run("files", &offer).await?;
        let mut recv =
            json!({"node":other["node"],"id":offer["id"],"op":"accept","resumable":true});
        receiver.run("files", &recv).await?;
        let mut upload = json!({"node":args["node"],"id":offer["id"],"op":"put","digest":staged["digest"],"resumable":true});
        let mut offset = 0;
        while offset < size {
            upload["offset"] = json!(offset);
            let put = session.run("files", &upload).await?;
            let next = put["offset"].as_u64().unwrap();
            assert!(next > offset);
            if next == size / 2 {
                assert_eq!(session.run("files", &upload).await?, put);
                eprintln!("8 GiB upload: replay verified at {next} bytes");
            }
            offset = next;
        }
        let mut hash = Sha256::new();
        recv["op"] = json!("take");
        offset = 0;
        while offset < size {
            recv["offset"] = json!(offset);
            let mut response = receiver.run("files", &recv).await?;
            if offset == size / 2 {
                response = receiver.run("files", &recv).await?;
                eprintln!("8 GiB download: response retried at {offset} bytes");
            }
            let bytes = STANDARD.decode(response["chunk"].as_str().unwrap())?;
            assert!(!bytes.is_empty());
            hash.update(&bytes);
            offset += bytes.len() as u64;
        }
        assert_eq!(offset, size);
        assert_eq!(format!("{:x}", hash.finalize()), staged["digest"]);
        recv["op"] = json!("complete");
        recv["digest"] = staged["digest"].clone();
        receiver.run("files", &recv).await?;
        assert_eq!(overview().await?["files"]["usage"]["reserved"], 0);
        crate::files::clear_draft()?;
    }
    post(
        "change",
        json!({"action":"file_limit","mib":0,"revision":3}),
    )
    .await?;
    assert!(session.run("files", &offer).await.is_err());
    receiver.run("remove", &other).await?;
    receiver.run("logout", &other).await?;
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

#[tokio::test]
async fn local_deadline_stops_even_without_hub() -> Result<()> {
    let end = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs()
        + 2;
    let mut session = engine::State::default();
    let args = json!({"machine":uuid::Uuid::new_v4().to_string(),"name":"temporary","input":format!("tcp://127.0.0.1:29909/tmp_{end}_{}",uuid::Uuid::new_v4().simple())});
    session.run("connect", &args).await?;
    sleep(Duration::from_secs(3)).await;
    let status = session.run("status", &args).await?;
    assert_eq!(status["state"], "offline");
    assert_eq!(status["errorHint"], "expired");
    assert_eq!(
        session.run("connect", &args).await.unwrap_err().to_string(),
        "expired"
    );
    Ok(())
}
