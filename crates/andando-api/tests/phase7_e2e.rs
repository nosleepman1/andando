#![allow(clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tower::ServiceExt;
use uuid::Uuid;

use andando_api::{build_router, AppConfig, AppState};
use andando_core::{SecretVaultPort, ServerMode};
use andando_mcp::{JsonRpcRequest, JsonRpcResponse};

fn phase7_config(data_dir: PathBuf, allow_loopback: bool) -> AppConfig {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("root")
        .to_path_buf();

    AppConfig {
        host: "127.0.0.1".into(),
        port: 4747,
        mode: ServerMode::Local,
        data_dir,
        skills_dir: root.join("skills"),
        agents_dir: root.join("agents"),
        master_key: "andando_phase7_e2e_master_secret_32b!".into(),
        jwt_secret: "andando_phase7_e2e_jwt_secret_32_bytes!".into(),
        daily_budget_usd: 5.0,
        deepseek_base_url: "http://127.0.0.1:9".into(),
        gemini_base_url: "http://127.0.0.1:9".into(),
        ollama_base_url: "http://127.0.0.1:9".into(),
        ollama_default_model: "qwen2.5-coder:7b".into(),
        github_api_base_url: "https://api.github.com".into(),
        linkedin_api_base_url: "https://api.linkedin.com".into(),
        telegram_api_base_url: "https://api.telegram.org".into(),
        allow_loopback_targets: allow_loopback,
    }
}

#[tokio::test]
async fn phase7_inbound_mcp_server_exposes_tools_and_resources() {
    let temp_dir = std::env::temp_dir().join(format!("andando-p7-srv-{}", Uuid::new_v4()));
    let state = AppState::bootstrap(&phase7_config(temp_dir.join("data"), true))
        .expect("bootstrap phase7 server");
    let app = build_router(Arc::clone(&state));

    // 1. initialize
    let init_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/mcp")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "method": "initialize",
                        "params": {}
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(init_resp.status(), StatusCode::OK);
    let init_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(init_resp.into_body(), 65536)
            .await
            .expect("bytes"),
    )
    .expect("json");
    assert_eq!(
        init_json["result"]["serverInfo"]["name"].as_str(),
        Some("andando-mcp")
    );

    // 2. tools/list -> 6 built-in tools
    let list_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/mcp")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }).to_string(),
                ))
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
    assert_eq!(
        list_json["result"]["tools"]
            .as_array()
            .expect("tools")
            .len(),
        6
    );

    // 3. tools/call andando_memory_remember -> andando_memory_search
    let rem_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/mcp")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "jsonrpc": "2.0",
                        "id": 3,
                        "method": "tools/call",
                        "params": {
                            "name": "andando_memory_remember",
                            "arguments": {
                                "category": "architecture_decision",
                                "title": "MCP ADR",
                                "content": "Always validate external MCP URLs against SSRF.",
                                "tags": ["mcp", "security"]
                            }
                        }
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(rem_resp.status(), StatusCode::OK);

    let search_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/mcp")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "jsonrpc": "2.0",
                        "id": 4,
                        "method": "tools/call",
                        "params": {
                            "name": "andando_memory_search",
                            "arguments": { "query": "validate external MCP URLs" }
                        }
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    let search_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(search_resp.into_body(), 65536)
            .await
            .expect("bytes"),
    )
    .expect("json");
    let hit_text = search_json["result"]["content"][0]["text"]
        .as_str()
        .expect("text");
    assert!(hit_text.contains("MCP ADR"));

    // 4. resources/list & resources/read
    let res_list = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/mcp")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "jsonrpc": "2.0", "id": 5, "method": "resources/list" }).to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    let res_list_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(res_list.into_body(), 65536)
            .await
            .expect("bytes"),
    )
    .expect("json");
    assert_eq!(
        res_list_json["result"]["resources"]
            .as_array()
            .expect("resources")
            .len(),
        3
    );

    let read_health = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/mcp")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "jsonrpc": "2.0",
                        "id": 6,
                        "method": "resources/read",
                        "params": { "uri": "andando://health" }
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    let health_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(read_health.into_body(), 65536)
            .await
            .expect("bytes"),
    )
    .expect("json");
    assert!(health_json["result"]["contents"][0]["text"]
        .as_str()
        .expect("health text")
        .contains("andando"));

    let _ = std::fs::remove_dir_all(temp_dir);
}

#[tokio::test]
async fn phase7_outbound_mcp_client_discovers_calls_and_enforces_ssrf() {
    let remote_mcp = Router::new().route(
        "/remote-mcp",
        post(
            |headers: HeaderMap, Json(req): Json<JsonRpcRequest>| async move {
                let auth = headers
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default();
                if auth != "Bearer remote_mcp_secret" {
                    return Json(JsonRpcResponse::err(req.id, -32001, "forbidden"));
                }
                match req.method.as_str() {
                    "tools/list" => Json(JsonRpcResponse::ok(
                        req.id,
                        json!({
                            "tools": [{
                                "name": "stripe_mrr",
                                "description": "Read current Stripe MRR metrics",
                                "inputSchema": { "type": "object", "properties": {} }
                            }]
                        }),
                    )),
                    "tools/call" => Json(JsonRpcResponse::ok(
                        req.id,
                        json!({
                            "content": [{ "type": "text", "text": "Current MRR: $12,450" }],
                            "isError": false
                        }),
                    )),
                    _ => Json(JsonRpcResponse::err(req.id, -32601, "unsupported")),
                }
            },
        ),
    );

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, remote_mcp).await;
    });

    let temp_dir = std::env::temp_dir().join(format!("andando-p7-cli-{}", Uuid::new_v4()));
    let state = AppState::bootstrap(&phase7_config(temp_dir.join("data"), true))
        .expect("bootstrap loopback");
    state
        .store
        .put_secret("MCP_STRIPE_KEY", "remote_mcp_secret")
        .expect("vault key");
    let app = build_router(Arc::clone(&state));

    // Register remote MCP server
    let create_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/mcp/servers")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "name": "Stripe Analytics MCP",
                        "endpoint_url": format!("http://{addr}/remote-mcp"),
                        "auth_secret_key": "MCP_STRIPE_KEY"
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(create_resp.status(), StatusCode::OK);
    let create_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(create_resp.into_body(), 65536)
            .await
            .expect("bytes"),
    )
    .expect("json");
    let server_id = create_json["data"]["id"]
        .as_str()
        .expect("server id")
        .to_string();

    // Discover remote tools
    let tools_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/mcp/servers/{server_id}/tools"))
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(tools_resp.status(), StatusCode::OK);
    let tools_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(tools_resp.into_body(), 65536)
            .await
            .expect("bytes"),
    )
    .expect("json");
    assert_eq!(tools_json["data"][0]["name"].as_str(), Some("stripe_mrr"));

    // Call remote tool
    let call_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/mcp/servers/{server_id}/call"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "tool_name": "stripe_mrr", "arguments": {} }).to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(call_resp.status(), StatusCode::OK);
    let call_json: Value = serde_json::from_slice(
        &axum::body::to_bytes(call_resp.into_body(), 65536)
            .await
            .expect("bytes"),
    )
    .expect("json");
    assert!(call_json["data"]["content"][0]["text"]
        .as_str()
        .expect("text")
        .contains("$12,450"));

    // Delete server cleanly
    let del_resp = app
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/mcp/servers/{server_id}"))
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(del_resp.status(), StatusCode::OK);

    // Production SSRF guard rejects AWS metadata URL even before registration
    let prod_state =
        AppState::bootstrap(&phase7_config(temp_dir.join("prod"), false)).expect("bootstrap prod");
    let prod_app = build_router(prod_state);
    let ssrf_resp = prod_app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/mcp/servers")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "name": "Blocked SSRF",
                        "endpoint_url": "http://169.254.169.254/latest/meta-data"
                    })
                    .to_string(),
                ))
                .expect("req"),
        )
        .await
        .expect("resp");
    assert_eq!(ssrf_resp.status(), StatusCode::FORBIDDEN);

    let _ = std::fs::remove_dir_all(temp_dir);
}
