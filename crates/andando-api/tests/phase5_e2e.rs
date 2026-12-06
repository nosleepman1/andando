#![allow(clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tower::ServiceExt;
use uuid::Uuid;

use andando_api::{build_router, AppConfig, AppState};
use andando_core::{MemoryCategory, SecretVaultPort, ServerMode};

#[tokio::test]
async fn remote_vps_admin_bootstrap_and_ws_query_token_auth_work() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("root")
        .to_path_buf();
    let temp_dir = std::env::temp_dir().join(format!("andando-p5-auth-{}", Uuid::new_v4()));

    let jwt_secret = "andando_phase5_remote_vps_admin_jwt_secret_32b!";
    let cfg = AppConfig {
        host: "127.0.0.1".into(),
        port: 0,
        mode: ServerMode::RemoteVps,
        data_dir: temp_dir.join("data"),
        skills_dir: root.join("skills"),
        agents_dir: root.join("agents"),
        master_key: "andando_phase5_auth_master_secret_32b!".into(),
        jwt_secret: jwt_secret.into(),
        daily_budget_usd: 5.0,
        deepseek_base_url: "http://127.0.0.1:9".into(),
        gemini_base_url: "http://127.0.0.1:9".into(),
        ollama_base_url: "http://127.0.0.1:9".into(),
        ollama_default_model: "qwen2.5-coder:7b".into(),
        github_api_base_url: "https://api.github.com".into(),
        linkedin_api_base_url: "https://api.linkedin.com".into(),
        telegram_api_base_url: "https://api.telegram.org".into(),
        allow_loopback_targets: false,
    };

    let state = AppState::bootstrap(&cfg).expect("bootstrap remote_vps");
    let app = build_router(Arc::clone(&state));

    // 1. Pair init fails without JWT or X-Andando-Admin-Key in RemoteVps mode
    let unauth_init = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/pair/init")
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(unauth_init.status(), StatusCode::UNAUTHORIZED);

    // 2. Pair init succeeds with X-Andando-Admin-Key (VPS CLI bootstrap)
    let admin_init = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/pair/init")
                .header("X-Andando-Admin-Key", jwt_secret)
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(admin_init.status(), StatusCode::OK);
    let init_bytes = axum::body::to_bytes(admin_init.into_body(), 65536)
        .await
        .expect("bytes");
    let init_json: Value = serde_json::from_slice(&init_bytes).expect("json");
    let pairing_code = init_json["data"]["pairing_code"]
        .as_str()
        .expect("pairing_code")
        .to_string();

    // 3. Exchange pairing code for device JWT
    let ex_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/pair/exchange")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "pairing_code": pairing_code,
                        "device_name": "Pixel 9 PWA",
                        "platform": "android-pwa"
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(ex_resp.status(), StatusCode::OK);
    let ex_bytes = axum::body::to_bytes(ex_resp.into_body(), 65536)
        .await
        .expect("bytes");
    let ex_json: Value = serde_json::from_slice(&ex_bytes).expect("json");
    let token = ex_json["data"]["token"]
        .as_str()
        .expect("token")
        .to_string();

    // 4. WebSocket without token fails with 401; WebSocket with ?token=<jwt> upgrades to 101!
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind test ws server");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let mut unauth_stream = TcpStream::connect(addr).await.expect("connect");
    let unauth_req = format!(
        "GET /api/v1/ws HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    unauth_stream
        .write_all(unauth_req.as_bytes())
        .await
        .expect("write unauth");
    let mut buf = [0_u8; 512];
    let n = unauth_stream.read(&mut buf).await.expect("read unauth");
    let head = String::from_utf8_lossy(&buf[..n]);
    assert!(
        head.starts_with("HTTP/1.1 401"),
        "expected 401, got: {head}"
    );

    let mut auth_stream = TcpStream::connect(addr).await.expect("connect auth");
    let auth_req = format!(
        "GET /api/v1/ws?token={token} HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    auth_stream
        .write_all(auth_req.as_bytes())
        .await
        .expect("write auth");
    let mut auth_buf = [0_u8; 512];
    let n2 = auth_stream.read(&mut auth_buf).await.expect("read auth");
    let head2 = String::from_utf8_lossy(&auth_buf[..n2]);
    assert!(
        head2.starts_with("HTTP/1.1 101"),
        "expected 101 Switching Protocols, got: {head2}"
    );

    let _ = std::fs::remove_dir_all(temp_dir);
}

#[tokio::test]
async fn phase5_starter_crons_rag_history_and_push_alerts_succeed() {
    let mock_world = Router::new()
        .route(
            "/api/chat",
            post(|| async {
                Json(json!({
                    "message": { "content": "Daily Digest: All 4 containers healthy & 2 Rust roles matched." },
                    "prompt_eval_count": 90,
                    "eval_count": 40
                }))
            }),
        )
        .route(
            "/bot777:tg_secret/sendMessage",
            post(|| async { Json(json!({ "ok": true })) }),
        )
        .route(
            "/webhook",
            post(|| async { Json(json!({ "received": true })) }),
        );

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock world");
    let mock_url = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock_world).await;
    });

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("root")
        .to_path_buf();
    let temp_dir = std::env::temp_dir().join(format!("andando-p5-e2e-{}", Uuid::new_v4()));

    let cfg = AppConfig {
        host: "127.0.0.1".into(),
        port: 4747,
        mode: ServerMode::Local,
        data_dir: temp_dir.join("data"),
        skills_dir: root.join("skills"),
        agents_dir: root.join("agents"),
        master_key: "andando_phase5_e2e_master_secret_32b!".into(),
        jwt_secret: "andando_phase5_e2e_jwt_secret_32_bytes!".into(),
        daily_budget_usd: 5.0,
        deepseek_base_url: "http://127.0.0.1:9".into(),
        gemini_base_url: "http://127.0.0.1:9".into(),
        ollama_base_url: mock_url.clone(),
        ollama_default_model: "qwen2.5-coder:7b".into(),
        github_api_base_url: "https://api.github.com".into(),
        linkedin_api_base_url: "https://api.linkedin.com".into(),
        telegram_api_base_url: mock_url.clone(),
        allow_loopback_targets: true,
    };

    let state = AppState::bootstrap(&cfg).expect("bootstrap phase5");
    state
        .store
        .put_secret("TELEGRAM_BOT_TOKEN", "777:tg_secret")
        .expect("tg token");
    state
        .store
        .put_secret("TELEGRAM_CHAT_ID", "555123")
        .expect("tg chat");
    state
        .store
        .put_secret("ALERT_WEBHOOK_URL", &format!("{mock_url}/webhook"))
        .expect("webhook url");

    state
        .memory
        .remember(
            MemoryCategory::ProfileCv,
            "Backend Stack Preferences",
            "Focus on Rust, NestJS, Laravel Clean Architecture, and AWS ECS.",
            vec!["rust".into(), "nestjs".into()],
        )
        .await
        .expect("seed rag memory");

    let app = build_router(Arc::clone(&state));

    // 1. Install 4 starter crons idempotently (4 created first time, 0 second time)
    let init1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/crons/presets")
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(init1.status(), StatusCode::OK);
    let init1_bytes = axum::body::to_bytes(init1.into_body(), 65536)
        .await
        .expect("bytes");
    let init1_json: Value = serde_json::from_slice(&init1_bytes).expect("json");
    let created = init1_json["data"].as_array().expect("array");
    assert_eq!(created.len(), 4);
    let first_job_id = created[0]["id"].as_str().expect("job id").to_string();

    let init2 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/crons/presets")
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    let init2_bytes = axum::body::to_bytes(init2.into_body(), 65536)
        .await
        .expect("bytes");
    let init2_json: Value = serde_json::from_slice(&init2_bytes).expect("json");
    assert_eq!(init2_json["data"].as_array().expect("array").len(), 0);

    // 2. Trigger cron -> records persistent CronRunRecord & fires push alerts
    let trig_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/crons/{first_job_id}/trigger"))
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(trig_resp.status(), StatusCode::OK);

    let runs_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/crons/runs?limit=10")
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(runs_resp.status(), StatusCode::OK);
    let runs_bytes = axum::body::to_bytes(runs_resp.into_body(), 65536)
        .await
        .expect("bytes");
    let runs_json: Value = serde_json::from_slice(&runs_bytes).expect("json");
    let runs = runs_json["data"].as_array().expect("runs array");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["job_id"].as_str(), Some(first_job_id.as_str()));

    // 3. Test multi-channel notifications endpoint -> telegram & webhook delivered = true
    let notify_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/notifications/test")
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(notify_resp.status(), StatusCode::OK);
    let notify_bytes = axum::body::to_bytes(notify_resp.into_body(), 65536)
        .await
        .expect("bytes");
    let notify_json: Value = serde_json::from_slice(&notify_bytes).expect("json");
    let outcomes = notify_json["data"].as_array().expect("outcomes array");
    let tg_ok = outcomes
        .iter()
        .any(|o| o["channel"] == "telegram" && o["delivered"] == true);
    let wh_ok = outcomes
        .iter()
        .any(|o| o["channel"] == "webhook" && o["delivered"] == true);
    assert!(tg_ok, "expected telegram alert delivery, got {outcomes:?}");
    assert!(wh_ok, "expected webhook alert delivery, got {outcomes:?}");

    let _ = std::fs::remove_dir_all(temp_dir);
}
