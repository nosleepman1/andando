#![allow(clippy::expect_used)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tower::ServiceExt;
use uuid::Uuid;

use andando_api::{build_router, AppConfig, AppState};
use andando_core::{
    ActionKind, ApprovalRepositoryPort, ApprovalRequest, AutonomyTier, SecretVaultPort, ServerMode,
};

#[tokio::test]
async fn phase6_persistent_chat_sessions_and_archive_to_rag_work() {
    let seen_histories: Arc<Mutex<Vec<usize>>> = Arc::new(Mutex::new(Vec::new()));
    let hist_clone = Arc::clone(&seen_histories);

    let mock_ollama = Router::new().route(
        "/api/chat",
        post(move |Json(payload): Json<Value>| {
            let sink = Arc::clone(&hist_clone);
            async move {
                let msg_count = payload["messages"].as_array().map(|a| a.len()).unwrap_or(0);
                if let Ok(mut guard) = sink.lock() {
                    guard.push(msg_count);
                }
                Json(json!({
                    "message": { "content": "NestJS AWS ECS Fargate hexagonal plan ready." },
                    "prompt_eval_count": 100,
                    "eval_count": 30
                }))
            }
        }),
    );

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let ollama_url = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock_ollama).await;
    });

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("root")
        .to_path_buf();
    let temp_dir = std::env::temp_dir().join(format!("andando-p6-chat-{}", Uuid::new_v4()));

    let cfg = AppConfig {
        host: "127.0.0.1".into(),
        port: 4747,
        mode: ServerMode::Local,
        data_dir: temp_dir.join("data"),
        skills_dir: root.join("skills"),
        agents_dir: root.join("agents"),
        master_key: "andando_phase6_chat_master_secret_32b!".into(),
        jwt_secret: "andando_phase6_chat_jwt_secret_32_bytes!".into(),
        daily_budget_usd: 5.0,
        deepseek_base_url: "http://127.0.0.1:9".into(),
        gemini_base_url: "http://127.0.0.1:9".into(),
        ollama_base_url: ollama_url,
        ollama_default_model: "qwen2.5-coder:7b".into(),
        github_api_base_url: "https://api.github.com".into(),
        linkedin_api_base_url: "https://api.linkedin.com".into(),
        telegram_api_base_url: "https://api.telegram.org".into(),
        allow_loopback_targets: true,
    };

    let state = AppState::bootstrap(&cfg).expect("bootstrap");
    let app = build_router(Arc::clone(&state));

    // Turn 1: creates a persistent SQLite session
    let t1_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/chat/execute")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "agent_slug": "fullstack-coder",
                        "prompt": "Architect a NestJS billing microservice for AWS",
                        "routing_mode": "ollama"
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(t1_resp.status(), StatusCode::OK);
    let t1_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(t1_resp.into_body(), 65536)
            .await
            .expect("bytes"),
    )
    .expect("json");
    let session_id = t1_json["data"]["session_id"]
        .as_str()
        .expect("session_id")
        .to_string();

    // Turn 2: passes `session_id` with EMPTY history; server reloads Turn 1 from SQLite automatically!
    let t2_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/chat/execute")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "agent_slug": "fullstack-coder",
                        "session_id": session_id,
                        "prompt": "Add Stripe webhook signature verification",
                        "routing_mode": "ollama"
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(t2_resp.status(), StatusCode::OK);

    let counts = seen_histories.lock().expect("lock").clone();
    assert_eq!(counts, vec![2, 4]); // Turn 1: [sys, user1], Turn 2: [sys, user1, assistant1, user2]

    // Verify GET /api/v1/chat/sessions lists the session with 4 messages
    let list_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/chat/sessions")
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    let list_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(list_resp.into_body(), 65536)
            .await
            .expect("bytes"),
    )
    .expect("json");
    assert_eq!(list_json["data"][0]["message_count"].as_u64(), Some(4));

    // Archive conversation directly into Second Brain RAG & verify searchable!
    let arch_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/v1/chat/sessions/{session_id}/archive-to-memory"
                ))
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(arch_resp.status(), StatusCode::OK);

    let mem_search = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/memory/search?q=Stripe%20webhook")
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    let mem_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(mem_search.into_body(), 65536)
            .await
            .expect("bytes"),
    )
    .expect("json");
    assert!(!mem_json["data"].as_array().expect("hits").is_empty());

    // Delete session cleanly
    let del_resp = app
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/chat/sessions/{session_id}"))
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(del_resp.status(), StatusCode::OK);

    let _ = std::fs::remove_dir_all(temp_dir);
}

#[tokio::test]
async fn phase6_domain_pipeline_cron_executes_real_website_auditor() {
    let mock_world = Router::new()
        .route(
            "/legacy-clinic",
            get(|| async {
                "<html><body><table><tr><td>Old layout</td></tr></table></body></html>"
            }),
        )
        .route(
            "/api/chat",
            post(|| async {
                Json(json!({
                    "message": { "content": "Proposition de refonte moderne envoyée." },
                    "prompt_eval_count": 70,
                    "eval_count": 25
                }))
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let mock_url = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock_world).await;
    });

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("root")
        .to_path_buf();
    let temp_dir = std::env::temp_dir().join(format!("andando-p6-cron-{}", Uuid::new_v4()));

    let cfg = AppConfig {
        host: "127.0.0.1".into(),
        port: 4747,
        mode: ServerMode::Local,
        data_dir: temp_dir.join("data"),
        skills_dir: root.join("skills"),
        agents_dir: root.join("agents"),
        master_key: "andando_phase6_cron_master_secret_32b!".into(),
        jwt_secret: "andando_phase6_cron_jwt_secret_32_bytes!".into(),
        daily_budget_usd: 5.0,
        deepseek_base_url: "http://127.0.0.1:9".into(),
        gemini_base_url: "http://127.0.0.1:9".into(),
        ollama_base_url: mock_url.clone(),
        ollama_default_model: "qwen2.5-coder:7b".into(),
        github_api_base_url: "https://api.github.com".into(),
        linkedin_api_base_url: "https://api.linkedin.com".into(),
        telegram_api_base_url: "https://api.telegram.org".into(),
        allow_loopback_targets: true,
    };

    let state = AppState::bootstrap(&cfg).expect("bootstrap");
    let app = build_router(Arc::clone(&state));

    let create_cron = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/crons")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "name": "Real Pipeline SMB Scan",
                        "cron_expression": "0 0 8 * * *",
                        "agent_slug": "growth-prospector",
                        "action_kind": "audit_website",
                        "prompt_payload": format!("Audit {mock_url}/legacy-clinic for redesign opportunities"),
                        "send_email_report": false
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(create_cron.status(), StatusCode::OK);
    let cron_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(create_cron.into_body(), 65536)
            .await
            .expect("bytes"),
    )
    .expect("json");
    let job_id = cron_json["data"]["id"]
        .as_str()
        .expect("job id")
        .to_string();

    let trig_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/crons/{job_id}/trigger"))
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(trig_resp.status(), StatusCode::OK);
    let trig_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(trig_resp.into_body(), 65536)
            .await
            .expect("bytes"),
    )
    .expect("json");
    let outcome_str = trig_json["data"]["outcome"].as_str().expect("outcome");
    assert!(outcome_str.contains("Website Redesign Audit Summary"));
    assert!(outcome_str.contains("/legacy-clinic"));

    // Verify WebsiteRedesignAuditor queued an OrangeApproval outreach draft automatically
    assert_eq!(state.store.list_approvals().expect("approvals").len(), 1);

    let _ = std::fs::remove_dir_all(temp_dir);
}

#[tokio::test]
async fn phase6_telegram_chatops_handles_status_approvals_auto_execute_and_red_guard() {
    let mock_world = Router::new()
        .route(
            "/repos/nosleepman1/andando/pulls",
            post(|| async {
                Json(json!({
                    "number": 88,
                    "title": "feat(v1.2): Telegram ChatOps",
                    "state": "open",
                    "html_url": "https://github.com/nosleepman1/andando/pull/88"
                }))
            }),
        )
        .route(
            "/api/chat",
            post(|| async {
                Json(json!({
                    "message": { "content": "Rust 1.100 Clean Architecture reply from Telegram /ask." },
                    "prompt_eval_count": 60,
                    "eval_count": 20
                }))
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let mock_url = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock_world).await;
    });

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("root")
        .to_path_buf();
    let temp_dir = std::env::temp_dir().join(format!("andando-p6-tg-{}", Uuid::new_v4()));

    let cfg = AppConfig {
        host: "127.0.0.1".into(),
        port: 4747,
        mode: ServerMode::Local,
        data_dir: temp_dir.join("data"),
        skills_dir: root.join("skills"),
        agents_dir: root.join("agents"),
        master_key: "andando_phase6_tg_master_secret_32b!".into(),
        jwt_secret: "andando_phase6_tg_jwt_secret_32_bytes!".into(),
        daily_budget_usd: 5.0,
        deepseek_base_url: "http://127.0.0.1:9".into(),
        gemini_base_url: "http://127.0.0.1:9".into(),
        ollama_base_url: mock_url.clone(),
        ollama_default_model: "qwen2.5-coder:7b".into(),
        github_api_base_url: mock_url.clone(),
        linkedin_api_base_url: mock_url.clone(),
        telegram_api_base_url: mock_url.clone(),
        allow_loopback_targets: true,
    };

    let state = AppState::bootstrap(&cfg).expect("bootstrap");
    state
        .store
        .put_secret("GITHUB_TOKEN", "ghp_phase6_tg_token")
        .expect("gh token");
    let app = build_router(Arc::clone(&state));

    // Queue an Orange GitHub PR and a RedRestricted SSH mutation
    let pr_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/devops/github/pr/propose")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "owner": "nosleepman1",
                        "repo": "andando",
                        "title": "feat(v1.2): Telegram ChatOps",
                        "head_branch": "feat/chatops",
                        "base_branch": "main",
                        "body": "Two-way Telegram remote control"
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    let pr_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(pr_resp.into_body(), 65536)
            .await
            .expect("bytes"),
    )
    .expect("json");
    let pr_id = pr_json["data"]["id"].as_str().expect("pr id").to_string();
    let pr_prefix: String = pr_id.chars().take(8).collect();

    let red_item = ApprovalRequest::new_pending(
        "Drop production staging DB",
        "devops-vps-operator",
        ActionKind::DatabaseDestructive,
        AutonomyTier::RedRestricted,
        "DROP DATABASE staging;",
    );
    let red_prefix: String = red_item.id.chars().take(8).collect();
    state.store.save_approval(&red_item).expect("save red item");

    // 1. /status
    let status_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/telegram/command")
                .header("content-type", "application/json")
                .body(Body::from(json!({ "command": "/status" }).to_string()))
                .expect("req"),
        )
        .await
        .expect("resp");
    let status_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(status_resp.into_body(), 65536)
            .await
            .expect("bytes"),
    )
    .expect("json");
    assert!(status_json["data"]["reply"]
        .as_str()
        .expect("reply")
        .contains("Pending Approvals: 2"));

    // 2. /approve <pr_prefix> auto-executes GitHub PR #88
    let approve_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/telegram/command")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "command": format!("/approve {pr_prefix}") }).to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    let approve_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(approve_resp.into_body(), 65536)
            .await
            .expect("bytes"),
    )
    .expect("json");
    let approve_reply = approve_json["data"]["reply"].as_str().expect("reply");
    assert!(approve_reply.contains("[Auto-executed] Opened GitHub PR #88"));

    // 3. /approve <red_prefix> MUST BE BLOCKED by safety policy!
    let red_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/telegram/command")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "command": format!("/approve {red_prefix}") }).to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    let red_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(red_resp.into_body(), 65536)
            .await
            .expect("bytes"),
    )
    .expect("json");
    assert!(red_json["data"]["reply"]
        .as_str()
        .expect("reply")
        .contains("Blocked by safety policy"));

    // 4. /ask persists a synchronized ChatSession visible to Desktop/PWA!
    let ask_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/telegram/command")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "command": "/ask Summarize Rust Clean Architecture" }).to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    let ask_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(ask_resp.into_body(), 65536)
            .await
            .expect("bytes"),
    )
    .expect("json");
    assert!(ask_json["data"]["reply"]
        .as_str()
        .expect("reply")
        .contains("Rust 1.100 Clean Architecture"));

    let _ = std::fs::remove_dir_all(temp_dir);
}
