#![allow(clippy::expect_used)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{Request, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tower::ServiceExt;
use uuid::Uuid;

use andando_api::{build_router, AppConfig, AppState};
use andando_core::{CoreError, SecretVaultPort, ServerMode};

fn phase8_config(data_dir: PathBuf, deepseek_url: String) -> AppConfig {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf();

    AppConfig {
        host: "127.0.0.1".into(),
        port: 4747,
        mode: ServerMode::Local,
        data_dir,
        skills_dir: root.join("skills"),
        agents_dir: root.join("agents"),
        master_key: "andando_phase8_e2e_master_secret_32b!".into(),
        jwt_secret: "andando_phase8_e2e_jwt_secret_32_bytes!".into(),
        daily_budget_usd: 5.0,
        deepseek_base_url: deepseek_url,
        gemini_base_url: "http://127.0.0.1:9".into(),
        ollama_base_url: "http://127.0.0.1:9".into(),
        ollama_default_model: "qwen2.5-coder:7b".into(),
        github_api_base_url: "https://api.github.com".into(),
        linkedin_api_base_url: "https://api.linkedin.com".into(),
        telegram_api_base_url: "https://api.telegram.org".into(),
        allow_loopback_targets: true,
    }
}

async fn spawn_mock_deepseek(tool_then_final: bool) -> String {
    let counter = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route(
            "/chat/completions",
            post(
                move |State(cnt): State<Arc<AtomicUsize>>, Json(_body): Json<Value>| async move {
                    let n = cnt.fetch_add(1, Ordering::SeqCst);
                    let content = if tool_then_final && n == 0 {
                        json!({
                            "action": "call_tool",
                            "thought": "Inspect workspace Cargo.toml before answering",
                            "tool": "workspace_read_file",
                            "arguments": { "path": "Cargo.toml" }
                        })
                        .to_string()
                    } else {
                        json!({
                            "action": "final_answer",
                            "thought": "Synthesized cleanly from workspace context",
                            "answer": format!("Verified Clean Architecture step output #{n}.")
                        })
                        .to_string()
                    };
                    Json(json!({
                        "choices": [{ "message": { "content": content } }],
                        "usage": { "prompt_tokens": 180, "completion_tokens": 60 }
                    }))
                },
            ),
        )
        .with_state(counter);

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock deepseek");
    let addr = listener.local_addr().expect("local addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn phase8_react_loop_runs_sandboxed_tools_and_blocks_traversal() {
    let deepseek_url = spawn_mock_deepseek(true).await;
    let temp_dir = std::env::temp_dir().join(format!("andando-p8-react-{}", Uuid::new_v4()));
    let state = AppState::bootstrap(&phase8_config(temp_dir.join("data"), deepseek_url))
        .expect("bootstrap phase8 react");
    state
        .store
        .put_secret("DEEPSEEK_API_KEY", "sk-test-phase8-deepseek-mock")
        .expect("store deepseek key");

    // Verify sandbox rejects traversal and sensitive files directly
    let traversal = state
        .agent_tools
        .execute_tool("workspace_read_file", r#"{"path":"../etc/passwd"}"#)
        .await;
    assert!(matches!(traversal, Err(CoreError::Forbidden(_))));

    let env_access = state
        .agent_tools
        .execute_tool("workspace_read_file", r#"{"path":".env"}"#)
        .await;
    assert!(matches!(env_access, Err(CoreError::Forbidden(_))));

    let app = build_router(state);
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/agents/react")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "agent_slug": "architect",
                        "prompt": "Inspect Cargo.toml and summarize workspace setup.",
                        "max_steps": 4,
                        "routing_mode": "deepseek_v3"
                    })
                    .to_string(),
                ))
                .expect("request"),
        )
        .await
        .expect("response");

    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 131_072)
        .await
        .expect("body");
    let payload: Value = serde_json::from_slice(&bytes).expect("json");
    assert_eq!(payload["success"], true);
    assert_eq!(
        payload["data"]["tool_traces"]
            .as_array()
            .expect("traces array")
            .len(),
        1
    );
    assert_eq!(
        payload["data"]["tool_traces"][0]["tool_name"],
        "workspace_read_file"
    );
    assert!(payload["data"]["tool_traces"][0]["observation"]
        .as_str()
        .expect("obs")
        .contains("andando-workflows"));
}

#[tokio::test]
async fn phase8_workflow_templates_execute_persist_and_reject_cycles() {
    let deepseek_url = spawn_mock_deepseek(false).await;
    let temp_dir = std::env::temp_dir().join(format!("andando-p8-wf-{}", Uuid::new_v4()));
    let state = AppState::bootstrap(&phase8_config(temp_dir.join("data"), deepseek_url))
        .expect("bootstrap phase8 wf");
    state
        .store
        .put_secret("DEEPSEEK_API_KEY", "sk-test-phase8-deepseek-mock")
        .expect("store deepseek key");
    let app = build_router(state);

    // 1. List curated workflow templates
    let list_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/workflows")
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(list_resp.status(), StatusCode::OK);
    let list_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(list_resp.into_body(), 131_072)
            .await
            .expect("bytes"),
    )
    .expect("json");
    assert_eq!(list_json["data"].as_array().expect("templates").len(), 3);

    // 2. Execute multi-wave diamond workflow
    let exec_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/workflows/execute")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "workflow_id": "clean-arch-feature-factory",
                        "user_input": "Add WebAuthn passkey pairing",
                        "routing_mode": "deepseek_v3"
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(exec_resp.status(), StatusCode::OK);
    let exec_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(exec_resp.into_body(), 262_144)
            .await
            .expect("bytes"),
    )
    .expect("json");
    assert_eq!(exec_json["data"]["status"], "completed");
    assert_eq!(
        exec_json["data"]["step_results"]
            .as_array()
            .expect("steps")
            .len(),
        4
    );
    let run_id = exec_json["data"]["run_id"]
        .as_str()
        .expect("run_id")
        .to_string();

    // 3. Verify run persisted in SQLite & retrievable
    let get_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/v1/workflows/runs/{run_id}"))
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(get_resp.status(), StatusCode::OK);

    // 4. Reject cyclic custom workflow DAG
    let bad_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/workflows/execute")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "user_input": "Cycle test",
                        "custom_spec": {
                            "id": "cyclic-dag",
                            "name": "Cyclic",
                            "description": "Invalid",
                            "steps": [
                                {
                                    "step_id": "s1",
                                    "title": "S1",
                                    "agent_slug": "architect",
                                    "prompt_template": "{{input}}",
                                    "depends_on": ["s2"],
                                    "action_kind": "generate_code_draft",
                                    "max_react_steps": 2
                                },
                                {
                                    "step_id": "s2",
                                    "title": "S2",
                                    "agent_slug": "architect",
                                    "prompt_template": "{{input}}",
                                    "depends_on": ["s1"],
                                    "action_kind": "generate_code_draft",
                                    "max_react_steps": 2
                                }
                            ]
                        }
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);
}
