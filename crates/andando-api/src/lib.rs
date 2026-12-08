//! # `andando-api` — Hybrid Axum REST & WebSocket Server
//!
//! Exposes Andando's Clean Architecture domain, Multi-LLM Router, Polyglot Coder Pipeline,
//! Pure-Rust `russh` VPS Operator, GitHub Connector, Cron Scheduler, and `AES-256-GCM` Vault
//! over a uniform JSON envelope (`{ success, data, error, meta }`) and live WebSocket feed.
//!
//! ## Security Modes
//! - **`ServerMode::Local`**: Loopback workstation mode embedded inside Tauri v2 Desktop.
//! - **`ServerMode::RemoteVps`**: Zero-trust mode enforcing signed `HS256` device JWTs issued
//!   via 5-minute single-use QR pairing codes, with instant per-device revocation.

pub mod auth;
pub mod envelope;
pub mod mcp_adapter;
pub mod phase2_routes;
pub mod phase3_routes;
pub mod phase4_routes;
pub mod phase5_routes;
pub mod phase6_routes;
pub mod phase7_routes;
pub mod phase8_routes;
pub mod pipeline_cron;
pub mod routes;
pub mod state;
pub mod telegram_bot;
pub mod tool_executor;

use axum::middleware;
use axum::routing::{delete, get, patch, post};
use axum::Router;
use tower_http::cors::{Any, CorsLayer};

pub use state::{AppConfig, AppState, SharedState};

/// Constructs the complete Axum [`Router`] with CORS and `RemoteVps` JWT middleware attached.
pub fn build_router(state: SharedState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    Router::new()
        .route("/api/v1/health", get(routes::get_health))
        .route("/api/v1/usage/summary", get(routes::get_usage_summary))
        .route(
            "/api/v1/skills",
            get(routes::list_skills).post(routes::upsert_skill),
        )
        .route("/api/v1/agents", get(routes::list_agents))
        .route("/api/v1/chat/execute", post(routes::execute_chat))
        .route(
            "/api/v1/chat/sessions",
            get(phase6_routes::list_chat_sessions),
        )
        .route(
            "/api/v1/chat/sessions/:id",
            get(phase6_routes::get_chat_session).delete(phase6_routes::delete_chat_session),
        )
        .route(
            "/api/v1/chat/sessions/:id/archive-to-memory",
            post(phase6_routes::archive_session_to_memory),
        )
        .route(
            "/api/v1/telegram/command",
            post(phase6_routes::execute_telegram_command),
        )
        .route("/api/v1/mcp", post(phase7_routes::handle_mcp_jsonrpc))
        .route(
            "/api/v1/mcp/servers",
            get(phase7_routes::list_mcp_servers).post(phase7_routes::create_mcp_server),
        )
        .route(
            "/api/v1/mcp/servers/:id",
            delete(phase7_routes::delete_mcp_server),
        )
        .route(
            "/api/v1/mcp/servers/:id/tools",
            get(phase7_routes::discover_mcp_server_tools),
        )
        .route(
            "/api/v1/mcp/servers/:id/call",
            post(phase7_routes::call_mcp_server_tool),
        )
        .route(
            "/api/v1/workflows",
            get(phase8_routes::list_workflow_templates),
        )
        .route(
            "/api/v1/workflows/runs",
            get(phase8_routes::list_workflow_runs),
        )
        .route(
            "/api/v1/workflows/runs/:id",
            get(phase8_routes::get_workflow_run),
        )
        .route(
            "/api/v1/workflows/execute",
            post(phase8_routes::execute_workflow),
        )
        .route(
            "/api/v1/agents/react",
            post(phase8_routes::execute_react_agent),
        )
        .route(
            "/api/v1/coder/pipeline",
            post(phase2_routes::run_coder_pipeline),
        )
        .route(
            "/api/v1/coder/verify",
            post(phase2_routes::verify_workspace),
        )
        .route(
            "/api/v1/devops/vps/playbook",
            post(phase2_routes::run_vps_playbook),
        )
        .route(
            "/api/v1/devops/vps/command",
            post(phase2_routes::submit_vps_command),
        )
        .route(
            "/api/v1/devops/vps/approvals/:id/execute",
            post(phase2_routes::execute_approved_vps_command),
        )
        .route(
            "/api/v1/devops/github/:owner/:repo/summary",
            get(phase2_routes::get_github_summary),
        )
        .route(
            "/api/v1/devops/github/pr/propose",
            post(phase2_routes::propose_github_pr),
        )
        .route(
            "/api/v1/devops/github/pr/:id/execute",
            post(phase2_routes::execute_approved_github_pr),
        )
        .route(
            "/api/v1/growth/websites/audit",
            post(phase3_routes::audit_websites),
        )
        .route("/api/v1/growth/jobs/match", post(phase3_routes::match_jobs))
        .route(
            "/api/v1/content/editorial/generate",
            post(phase3_routes::generate_editorial),
        )
        .route(
            "/api/v1/content/linkedin/:approval_id/publish",
            post(phase3_routes::publish_linkedin),
        )
        .route(
            "/api/v1/memory",
            get(phase4_routes::list_memories).post(phase4_routes::create_memory),
        )
        .route("/api/v1/memory/search", get(phase4_routes::search_memories))
        .route(
            "/api/v1/memory/ingest",
            post(phase4_routes::ingest_directory),
        )
        .route("/api/v1/memory/:id", delete(phase4_routes::delete_memory))
        .route(
            "/api/v1/crons",
            get(routes::list_crons).post(routes::create_cron),
        )
        .route("/api/v1/crons/runs", get(phase5_routes::list_cron_runs))
        .route(
            "/api/v1/crons/presets",
            post(phase5_routes::install_starter_crons),
        )
        .route("/api/v1/crons/:id", patch(routes::toggle_cron))
        .route("/api/v1/crons/:id/trigger", post(routes::trigger_cron_now))
        .route(
            "/api/v1/notifications/test",
            post(phase5_routes::test_notifications),
        )
        .route("/api/v1/approvals", get(routes::list_approvals))
        .route(
            "/api/v1/approvals/:id/decide",
            post(routes::decide_approval),
        )
        .route(
            "/api/v1/vault/secrets",
            get(routes::list_secrets).post(routes::save_secret),
        )
        .route("/api/v1/vault/secrets/:key", delete(routes::delete_secret))
        .route("/api/v1/auth/pair/init", post(routes::init_pairing))
        .route("/api/v1/auth/pair/exchange", post(routes::exchange_pairing))
        .route("/api/v1/auth/devices", get(routes::list_devices))
        .route("/api/v1/auth/devices/:id", delete(routes::revoke_device))
        .route("/api/v1/ws", get(routes::ws_events))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth::require_auth_on_remote_vps,
        ))
        .layer(cors)
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use serde_json::Value;
    use tower::ServiceExt;
    use uuid::Uuid;

    use andando_core::ServerMode;

    use super::*;

    fn test_state(mode: ServerMode) -> SharedState {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("root")
            .to_path_buf();
        let temp_data = std::env::temp_dir().join(format!("andando-api-{}", Uuid::new_v4()));

        let cfg = AppConfig {
            host: "127.0.0.1".into(),
            port: 4747,
            mode,
            data_dir: temp_data,
            skills_dir: root.join("skills"),
            agents_dir: root.join("agents"),
            master_key: "andando_api_test_master_secret_32_bytes!".into(),
            jwt_secret: "andando_api_test_jwt_signing_secret_32b!".into(),
            daily_budget_usd: 2.50,
            deepseek_base_url: "https://api.deepseek.com/v1".into(),
            gemini_base_url: "https://generativelanguage.googleapis.com/v1beta".into(),
            ollama_base_url: "http://127.0.0.1:11434".into(),
            ollama_default_model: "qwen2.5-coder:7b".into(),
            github_api_base_url: "https://api.github.com".into(),
            linkedin_api_base_url: "https://api.linkedin.com".into(),
            telegram_api_base_url: "https://api.telegram.org".into(),
            allow_loopback_targets: false,
        };
        AppState::bootstrap(&cfg).expect("bootstrap state")
    }

    #[tokio::test]
    async fn health_and_remote_vps_qr_pairing_jwt_lifecycle_work_end_to_end() {
        let state = test_state(ServerMode::RemoteVps);
        let app = build_router(Arc::clone(&state));

        // 1. Public health endpoint succeeds without JWT
        let health_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/health")
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(health_resp.status(), StatusCode::OK);

        // 2. Protected vault endpoint is blocked without JWT in RemoteVps mode
        let unauth_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/vault/secrets")
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(unauth_resp.status(), StatusCode::UNAUTHORIZED);

        // 3. Issue pairing code (simulating local admin bootstrap) & exchange from smartphone
        let (code, _) = state.pairing.issue_pairing_code().expect("code");
        let exchange_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/auth/pair/exchange")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({
                            "pairing_code": code,
                            "device_name": "iPhone PWA",
                            "platform": "ios"
                        })
                        .to_string(),
                    ))
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(exchange_resp.status(), StatusCode::OK);

        let body_bytes = axum::body::to_bytes(exchange_resp.into_body(), 65536)
            .await
            .expect("bytes");
        let json: Value = serde_json::from_slice(&body_bytes).expect("json");
        let token = json["data"]["token"].as_str().expect("token").to_string();
        let device_id = json["data"]["device"]["id"]
            .as_str()
            .expect("device id")
            .to_string();

        // 4. Smartphone accesses protected vault with Bearer JWT -> 200 OK
        let auth_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/vault/secrets")
                    .header("content-type", "application/json")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::from(
                        serde_json::json!({
                            "key": "DEEPSEEK_API_KEY",
                            "value": "sk-deepseek-prod-987654321"
                        })
                        .to_string(),
                    ))
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(auth_resp.status(), StatusCode::OK);

        // 5. Revoke smartphone -> same JWT is immediately rejected!
        let revoke_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/v1/auth/devices/{device_id}"))
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(revoke_resp.status(), StatusCode::OK);

        let after_revoke = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/vault/secrets")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(after_revoke.status(), StatusCode::UNAUTHORIZED);
    }
}
