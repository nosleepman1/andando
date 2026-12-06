#![allow(clippy::expect_used)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tower::ServiceExt;
use uuid::Uuid;

use andando_api::{build_router, AppConfig, AppState};
use andando_core::{SecretVaultPort, ServerMode};
use andando_notifier::SystemEvent;

#[tokio::test]
async fn phase4_memory_rag_live_token_streaming_repo_context_and_one_click_auto_dispatch_succeed() {
    let captured_system_prompt: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    let sys_capture_clone = Arc::clone(&captured_system_prompt);

    let mock_services = Router::new()
        .route(
            "/chat/completions",
            post(move |Json(payload): Json<Value>| {
                let sys_sink = Arc::clone(&sys_capture_clone);
                async move {
                    if let Some(sys) = payload["messages"][0]["content"].as_str() {
                        if let Ok(mut guard) = sys_sink.lock() {
                            *guard = sys.to_string();
                        }
                    }
                    let sse = concat!(
                        "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"Analyzing ADR & repo...\"}}]}\n\n",
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Clean \"}}]}\n\n",
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Architecture verified.\"}}],\"usage\":{\"prompt_tokens\":140,\"completion_tokens\":24}}\n\n",
                        "data: [DONE]\n\n"
                    );
                    (
                        [("content-type", "text/event-stream")],
                        sse,
                    )
                }
            }),
        )
        .route(
            "/v2/ugcPosts",
            post(|| async { Json(json!({ "id": "urn:li:share:phase4_auto_exec_777" })) }),
        )
        .route(
            "/repos/nosleepman1/andando/pulls",
            post(|| async {
                Json(json!({
                    "number": 42,
                    "title": "feat: v1.0.0 release",
                    "state": "open",
                    "html_url": "https://github.com/nosleepman1/andando/pull/42"
                }))
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock services");
    let mock_base_url = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock_services).await;
    });

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("root")
        .to_path_buf();
    let temp_dir = std::env::temp_dir().join(format!("andando-p4-e2e-{}", Uuid::new_v4()));
    let existing_repo_dir = temp_dir.join("sample-nestjs-repo");
    std::fs::create_dir_all(existing_repo_dir.join("src")).expect("mkdir sample repo");
    std::fs::write(
        existing_repo_dir.join("package.json"),
        r#"{"name":"sample-nestjs-aws","dependencies":{"@nestjs/core":"^11.0.0"}}"#,
    )
    .expect("write package.json");

    let docs_to_ingest = temp_dir.join("notes");
    std::fs::create_dir_all(&docs_to_ingest).expect("mkdir notes");
    std::fs::write(
        docs_to_ingest.join("aws-runbook.md"),
        "# AWS ECS Runbook\n\nAlways deploy NestJS containers with Fargate blue/green health checks.",
    )
    .expect("write runbook");

    let cfg = AppConfig {
        host: "127.0.0.1".into(),
        port: 4747,
        mode: ServerMode::Local,
        data_dir: temp_dir.join("data"),
        skills_dir: root.join("skills"),
        agents_dir: root.join("agents"),
        master_key: "andando_phase4_e2e_master_secret_32b!".into(),
        jwt_secret: "andando_phase4_e2e_jwt_secret_32_bytes!".into(),
        daily_budget_usd: 5.0,
        deepseek_base_url: mock_base_url.clone(),
        gemini_base_url: "http://127.0.0.1:9".into(),
        ollama_base_url: "http://127.0.0.1:9".into(),
        ollama_default_model: "qwen2.5-coder:7b".into(),
        github_api_base_url: mock_base_url.clone(),
        linkedin_api_base_url: mock_base_url.clone(),
        telegram_api_base_url: "https://api.telegram.org".into(),
        allow_loopback_targets: true,
    };

    let state = AppState::bootstrap(&cfg).expect("bootstrap phase4");
    state
        .store
        .put_secret("DEEPSEEK_API_KEY", "sk-deepseek-phase4-test")
        .expect("deepseek secret");
    state
        .store
        .put_secret("LINKEDIN_ACCESS_TOKEN", "li_phase4_token")
        .expect("li token");
    state
        .store
        .put_secret("LINKEDIN_AUTHOR_URN", "urn:li:person:nosleepman1")
        .expect("li urn");
    state
        .store
        .put_secret("GITHUB_TOKEN", "ghp_phase4_token")
        .expect("gh token");

    let app = build_router(Arc::clone(&state));

    // 1. Create a Second Brain memory via POST /api/v1/memory
    let create_mem_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/memory")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "category": "architecture_decision",
                        "title": "NestJS Hexagonal Ports Standard",
                        "content": "Every NestJS module must isolate Prisma behind hexagonal repository ports.",
                        "tags": ["nestjs", "hexagonal", "prisma"]
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(create_mem_resp.status(), StatusCode::OK);

    // 2. Ingest local Markdown folder via POST /api/v1/memory/ingest
    let ingest_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/memory/ingest")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "directory_path": docs_to_ingest.to_string_lossy()
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(ingest_resp.status(), StatusCode::OK);
    let ingest_bytes = axum::body::to_bytes(ingest_resp.into_body(), 65536)
        .await
        .expect("bytes");
    let ingest_json: Value = serde_json::from_slice(&ingest_bytes).expect("json");
    assert!(ingest_json["data"]["chunks_indexed"].as_u64().unwrap_or(0) >= 1);

    // 3. Hybrid search via GET /api/v1/memory/search?q=nestjs+hexagonal
    let search_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/memory/search?q=nestjs%20hexagonal")
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(search_resp.status(), StatusCode::OK);
    let search_bytes = axum::body::to_bytes(search_resp.into_body(), 65536)
        .await
        .expect("bytes");
    let search_json: Value = serde_json::from_slice(&search_bytes).expect("json");
    let hits = search_json["data"].as_array().expect("hits array");
    assert!(!hits.is_empty());

    // 4. Execute chat with `stream_id` + `workspace_dir`:
    //    Verify live `AgentTokenDelta` events AND RAG + repository snapshot injection!
    let mut event_rx = state.events.subscribe();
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
                        "prompt": "Audit our NestJS hexagonal Prisma setup for AWS Fargate",
                        "routing_mode": "deepseek_r1",
                        "workspace_dir": existing_repo_dir.to_string_lossy(),
                        "stream_id": "stream-phase4-live"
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
    assert_eq!(
        chat_json["data"]["content"].as_str(),
        Some("Clean Architecture verified.")
    );

    let mut streamed_deltas = Vec::new();
    let mut streamed_reasoning = Vec::new();
    while let Ok(ev) = event_rx.try_recv() {
        if let SystemEvent::AgentTokenDelta {
            stream_id,
            delta,
            is_reasoning,
        } = ev
        {
            if stream_id == "stream-phase4-live" {
                if is_reasoning {
                    streamed_reasoning.push(delta);
                } else {
                    streamed_deltas.push(delta);
                }
            }
        }
    }
    assert_eq!(streamed_reasoning.concat(), "Analyzing ADR & repo...");
    assert_eq!(streamed_deltas.concat(), "Clean Architecture verified.");

    let sent_sys_prompt = captured_system_prompt
        .lock()
        .expect("lock sys prompt")
        .clone();
    assert!(sent_sys_prompt.contains("[LONG-TERM SECOND BRAIN MEMORY]"));
    assert!(sent_sys_prompt.contains("NestJS Hexagonal Ports Standard"));
    assert!(sent_sys_prompt.contains("[LOCAL WORKSPACE REPOSITORY SNAPSHOT]"));
    assert!(sent_sys_prompt.contains("sample-nestjs-aws"));

    // 5. Propose a GitHub PR, then 1-click Approve with `auto_execute: true` -> PR #42 opened automatically!
    let pr_prop_resp = app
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
                        "title": "feat: v1.0.0 release",
                        "head_branch": "release/v1.0.0",
                        "base_branch": "main",
                        "body": "Hybrid RAG Memory & Live WebSocket Streaming"
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(pr_prop_resp.status(), StatusCode::OK);
    let pr_prop_bytes = axum::body::to_bytes(pr_prop_resp.into_body(), 65536)
        .await
        .expect("bytes");
    let pr_prop_json: Value = serde_json::from_slice(&pr_prop_bytes).expect("json");
    let pr_approval_id = pr_prop_json["data"]["id"]
        .as_str()
        .expect("approval id")
        .to_string();

    let decide_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/approvals/{pr_approval_id}/decide"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "approve": true,
                        "note": "Ship v1.0.0",
                        "auto_execute": true
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(decide_resp.status(), StatusCode::OK);
    let decide_bytes = axum::body::to_bytes(decide_resp.into_body(), 65536)
        .await
        .expect("bytes");
    let decide_json: Value = serde_json::from_slice(&decide_bytes).expect("json");
    let final_note = decide_json["data"]["decision_note"]
        .as_str()
        .expect("decision_note");
    assert!(final_note.contains("[Auto-executed] Opened GitHub PR #42"));

    let _ = std::fs::remove_dir_all(temp_dir);
}
