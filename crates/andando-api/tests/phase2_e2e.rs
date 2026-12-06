#![allow(clippy::expect_used)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tower::ServiceExt;
use uuid::Uuid;

use andando_api::{build_router, AppConfig, AppState};
use andando_core::{CoreResult, SecretVaultPort, ServerMode};
use andando_devops::{SshExecOutput, SshTargetConfig, SshTransportPort};

struct E2eMockSsh;

#[async_trait]
impl SshTransportPort for E2eMockSsh {
    async fn exec_remote(
        &self,
        _target: &SshTargetConfig,
        command: &str,
    ) -> CoreResult<SshExecOutput> {
        Ok(SshExecOutput {
            exit_code: 0,
            stdout: format!("SSH OK: {command}"),
            stderr: String::new(),
        })
    }
}

async fn spawn_phase2_mock_servers() -> (String, String) {
    let stage = Arc::new(AtomicUsize::new(0));
    let stage_clone = Arc::clone(&stage);

    let mock_ollama = Router::new().route(
        "/api/chat",
        post(move || {
            let step = stage_clone.fetch_add(1, Ordering::SeqCst);
            async move {
                let content = match step {
                    0 => json!({
                        "summary": "Laravel Clean Invoice Action",
                        "bounded_context": "invoicing",
                        "planned_files": [{
                            "relative_path": "app/Domain/Invoicing/Actions/CreateInvoiceAction.php",
                            "layer": "application",
                            "responsibility": "Immutable invoice creation"
                        }],
                        "security_invariants": ["Strict FormRequest validation"],
                        "test_strategy": ["Pest feature test"]
                    })
                    .to_string(),
                    1 => json!({
                        "artifacts": [{
                            "relative_path": "app/Domain/Invoicing/Actions/CreateInvoiceAction.php",
                            "layer": "application",
                            "language": "php",
                            "content": "<?php declare(strict_types=1);\nfinal readonly class CreateInvoiceAction {}"
                        }]
                    })
                    .to_string(),
                    _ => json!({
                        "passed": true,
                        "score": 98,
                        "critical_findings": [],
                        "suggestions": []
                    })
                    .to_string(),
                };
                Json(json!({
                    "message": { "content": content },
                    "prompt_eval_count": 120,
                    "eval_count": 140
                }))
            }
        }),
    );

    let mock_github = Router::new()
        .route(
            "/repos/nosleepman1/andando",
            get(|| async {
                Json(json!({
                    "full_name": "nosleepman1/andando",
                    "description": "Andando Rust AI OS",
                    "default_branch": "main",
                    "stargazers_count": 100,
                    "open_issues_count": 2
                }))
            }),
        )
        .route(
            "/repos/nosleepman1/andando/pulls",
            get(|| async { Json(json!([])) }).post(|| async {
                Json(json!({
                    "number": 12,
                    "title": "feat: add Laravel clean invoice module",
                    "state": "open",
                    "html_url": "https://github.com/nosleepman1/andando/pull/12"
                }))
            }),
        )
        .route(
            "/repos/nosleepman1/andando/actions/runs",
            get(|| async { Json(json!({ "workflow_runs": [] })) }),
        );

    let l1 = TcpListener::bind("127.0.0.1:0").await.expect("bind ollama");
    let ollama_url = format!("http://{}", l1.local_addr().expect("addr"));
    tokio::spawn(async move {
        let _ = axum::serve(l1, mock_ollama).await;
    });

    let l2 = TcpListener::bind("127.0.0.1:0").await.expect("bind github");
    let gh_url = format!("http://{}", l2.local_addr().expect("addr"));
    tokio::spawn(async move {
        let _ = axum::serve(l2, mock_github).await;
    });

    (ollama_url, gh_url)
}

#[tokio::test]
async fn phase2_coder_pipeline_vps_ssh_and_github_pr_routes_succeed_end_to_end() {
    let (ollama_url, gh_url) = spawn_phase2_mock_servers().await;

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("root")
        .to_path_buf();
    let temp_dir = std::env::temp_dir().join(format!("andando-p2-e2e-{}", Uuid::new_v4()));

    let cfg = AppConfig {
        host: "127.0.0.1".into(),
        port: 4747,
        mode: ServerMode::Local,
        data_dir: temp_dir.join("data"),
        skills_dir: root.join("skills"),
        agents_dir: root.join("agents"),
        master_key: "andando_phase2_e2e_master_secret_32b!".into(),
        jwt_secret: "andando_phase2_e2e_jwt_secret_32_bytes!".into(),
        daily_budget_usd: 5.0,
        deepseek_base_url: "http://127.0.0.1:9".into(),
        gemini_base_url: "http://127.0.0.1:9".into(),
        ollama_base_url: ollama_url,
        ollama_default_model: "qwen2.5-coder:7b".into(),
        github_api_base_url: gh_url,
        linkedin_api_base_url: "https://api.linkedin.com".into(),
        telegram_api_base_url: "https://api.telegram.org".into(),
        allow_loopback_targets: false,
    };

    let state = AppState::bootstrap_with_ssh(&cfg, Arc::new(E2eMockSsh)).expect("bootstrap phase2");
    state
        .store
        .put_secret("VPS_SSH_HOST", "198.51.100.10")
        .expect("host");
    state
        .store
        .put_secret("VPS_SSH_PRIVATE_KEY", "ssh-key")
        .expect("key");
    state
        .store
        .put_secret("GITHUB_TOKEN", "gho_test_token")
        .expect("gh token");

    let app = build_router(Arc::clone(&state));

    // 1. Run 3-stage Laravel Clean Architecture Coder Pipeline over HTTP WITH real disk output_dir
    let out_folder = temp_dir.join("generated-laravel");
    let coder_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/coder/pipeline")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "stack": "laravel",
                        "feature_spec": "Create immutable invoice domain action",
                        "output_dir": out_folder.to_string_lossy()
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(coder_resp.status(), StatusCode::OK);
    let coder_bytes = axum::body::to_bytes(coder_resp.into_body(), 65536)
        .await
        .expect("bytes");
    let coder_json: Value = serde_json::from_slice(&coder_bytes).expect("json");
    assert_eq!(coder_json["data"]["review"]["score"], 98);
    assert_eq!(
        coder_json["data"]["written_files"][0],
        "app/Domain/Invoicing/Actions/CreateInvoiceAction.php"
    );
    assert!(out_folder
        .join("app/Domain/Invoicing/Actions/CreateInvoiceAction.php")
        .is_file());

    // 2. Run VPS SSH GreenAuto Playbook & Orange Service Restart Approval Lifecycle
    let pb_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/devops/vps/playbook")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "playbook": "docker_containers" }).to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(pb_resp.status(), StatusCode::OK);

    let restart_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/devops/vps/command")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "command": "sudo systemctl restart nginx" }).to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(restart_resp.status(), StatusCode::OK);
    let restart_bytes = axum::body::to_bytes(restart_resp.into_body(), 65536)
        .await
        .expect("bytes");
    let ssh_approval_id = serde_json::from_slice::<Value>(&restart_bytes).expect("json")["data"]
        ["approval_id"]
        .as_str()
        .expect("approval id")
        .to_string();

    let approve_ssh = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/approvals/{ssh_approval_id}/decide"))
                .header("content-type", "application/json")
                .body(Body::from(json!({ "approve": true }).to_string()))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(approve_ssh.status(), StatusCode::OK);

    let exec_ssh = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/v1/devops/vps/approvals/{ssh_approval_id}/execute"
                ))
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(exec_ssh.status(), StatusCode::OK);

    // 3. GitHub Dashboard + Propose PR -> Approve -> Execute PR Creation
    let gh_sum = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/devops/github/nosleepman1/andando/summary")
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(gh_sum.status(), StatusCode::OK);

    let pr_prop = app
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
                        "title": "feat: add Laravel clean invoice module",
                        "head_branch": "feat/invoicing",
                        "base_branch": "main",
                        "body": "Clean Architecture PR"
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(pr_prop.status(), StatusCode::OK);
    let pr_bytes = axum::body::to_bytes(pr_prop.into_body(), 65536)
        .await
        .expect("bytes");
    let pr_approval_id = serde_json::from_slice::<Value>(&pr_bytes).expect("json")["data"]["id"]
        .as_str()
        .expect("id")
        .to_string();

    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/approvals/{pr_approval_id}/decide"))
                .header("content-type", "application/json")
                .body(Body::from(json!({ "approve": true }).to_string()))
                .expect("req"),
        )
        .await
        .expect("resp");

    let pr_exec = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/devops/github/pr/{pr_approval_id}/execute"))
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(pr_exec.status(), StatusCode::OK);

    let _ = std::fs::remove_dir_all(temp_dir);
}
