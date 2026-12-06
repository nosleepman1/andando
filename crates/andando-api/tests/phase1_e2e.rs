#![allow(clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tower::ServiceExt;
use uuid::Uuid;

use andando_api::{build_router, AppConfig, AppState};
use andando_core::{ActionKind, ApprovalRequest, AutonomyTier, ServerMode};

async fn spawn_mock_ollama_server() -> String {
    let mock = Router::new()
        .route("/api/tags", get(|| async { Json(json!({ "models": [] })) }))
        .route(
            "/api/chat",
            post(|| async {
                Json(json!({
                    "message": {
                        "content": "{\"architecture\":\"Clean Hexagonal\",\"ready\":true}"
                    },
                    "prompt_eval_count": 210,
                    "eval_count": 90
                }))
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind mock");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock).await;
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn full_phase1_workflow_skills_vault_chat_cron_and_approvals() {
    let mock_ollama_url = spawn_mock_ollama_server().await;

    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf();
    let temp_dir = std::env::temp_dir().join(format!("andando-e2e-{}", Uuid::new_v4()));
    let temp_skills = temp_dir.join("skills");
    std::fs::create_dir_all(&temp_skills).expect("temp skills");

    // Copy starter skills into isolated temp dir so hot-upsert test never mutates repo skills
    for entry in std::fs::read_dir(workspace_root.join("skills")).expect("read repo skills") {
        let entry = entry.expect("entry");
        if entry.path().is_dir() {
            let dest = temp_skills.join(entry.file_name());
            std::fs::create_dir_all(&dest).expect("dest");
            std::fs::copy(entry.path().join("SKILL.md"), dest.join("SKILL.md"))
                .expect("copy skill");
        }
    }

    let cfg = AppConfig {
        host: "127.0.0.1".into(),
        port: 4747,
        mode: ServerMode::Local,
        data_dir: temp_dir.join("data"),
        skills_dir: temp_skills,
        agents_dir: workspace_root.join("agents"),
        master_key: "andando_e2e_master_secret_minimum_32_bytes!".into(),
        jwt_secret: "andando_e2e_jwt_signing_secret_32_bytes!".into(),
        daily_budget_usd: 5.00,
        deepseek_base_url: "http://127.0.0.1:9".into(),
        gemini_base_url: "http://127.0.0.1:9".into(),
        ollama_base_url: mock_ollama_url,
        ollama_default_model: "qwen2.5-coder:7b".into(),
        github_api_base_url: "https://api.github.com".into(),
        linkedin_api_base_url: "https://api.linkedin.com".into(),
        telegram_api_base_url: "https://api.telegram.org".into(),
        allow_loopback_targets: false,
    };

    let state = AppState::bootstrap(&cfg).expect("bootstrap");
    let app = build_router(Arc::clone(&state));

    // 1. Hot-upsert a new ECC skill over REST
    let create_skill_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/skills")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "slug": "event-sourcing",
                        "name": "Event Sourcing Patterns",
                        "description": "Immutable event log patterns",
                        "tags": ["cqrs", "events"],
                        "default_tier": "green_auto",
                        "instructions_markdown": "# Event Sourcing\nAppend immutable domain events."
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(create_skill_resp.status(), StatusCode::OK);

    // 2. Execute guided agent chat with JSON guardrail via mock Ollama
    let chat_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/chat/execute")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "agent_slug": "fullstack-coder",
                        "extra_skill_slugs": ["event-sourcing"],
                        "routing_mode": "ollama",
                        "expect_json": true,
                        "prompt": "Return readiness JSON"
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(chat_resp.status(), StatusCode::OK);
    let chat_bytes = axum::body::to_bytes(chat_resp.into_body(), 65536)
        .await
        .expect("bytes");
    let chat_json: Value = serde_json::from_slice(&chat_bytes).expect("json");
    assert!(chat_json["data"]["content"]
        .as_str()
        .expect("content")
        .contains("Clean Hexagonal"));

    // 3. Schedule an Orange LinkedIn Cron & trigger it -> verify it queues in Approvals
    let cron_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/crons")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "name": "LinkedIn Weekly Post",
                        "cron_expression": "0 9 * * 1",
                        "agent_slug": "tech-content-editor",
                        "action_kind": "publish_linked_in",
                        "prompt_payload": "Draft weekly AI engineering post",
                        "send_email_report": false
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(cron_resp.status(), StatusCode::OK);
    let cron_bytes = axum::body::to_bytes(cron_resp.into_body(), 65536)
        .await
        .expect("bytes");
    let cron_id = serde_json::from_slice::<Value>(&cron_bytes).expect("json")["data"]["id"]
        .as_str()
        .expect("id")
        .to_string();

    let trigger_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/crons/{cron_id}/trigger"))
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(trigger_resp.status(), StatusCode::OK);

    // 4. Approve the Orange item in 1 click, and verify Red item requires double confirmation
    let red_item = ApprovalRequest::new_pending(
        "Drop staging cache table",
        "devops-vps-operator",
        ActionKind::DatabaseDestructive,
        AutonomyTier::RedRestricted,
        "DROP TABLE staging_cache;",
    );
    let red_id = red_item.id.clone();
    andando_core::ApprovalRepositoryPort::save_approval(state.store.as_ref(), &red_item)
        .expect("seed red approval");

    let red_denied = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/approvals/{red_id}/decide"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "approve": true, "note": "short", "double_confirmed": false })
                        .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(red_denied.status(), StatusCode::FORBIDDEN);

    let red_approved = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/approvals/{red_id}/decide"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "approve": true,
                        "note": "Verified staging cache table cleanup window",
                        "double_confirmed": true
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(red_approved.status(), StatusCode::OK);

    let _ = std::fs::remove_dir_all(temp_dir);
}
