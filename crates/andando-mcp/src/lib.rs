//! # `andando-mcp` — Model Context Protocol (MCP) Server, Stdio Bridge & Guarded Client
//!
//! Connects **Andando** cleanly into the modern AI IDE & agent ecosystem (Claude Code, Cursor,
//! Antigravity) while allowing Andando itself to call external remote MCP tool servers safely:
//!
//! - **Inbound MCP Server ([`AndandoMcpServer`])**: Exposes 6 core tools (Second Brain RAG
//!   search/remember, ECC skills listing, Human-in-the-Loop approvals, Read-Only VPS diagnostics,
//!   and Polyglot Clean Architecture code generation) plus 3 `andando://` resources over JSON-RPC 2.0.
//! - **Stdio Runner ([`serve_stdio_reader_writer`])**: Powers local zero-latency IDE integration.
//! - **Outbound SSRF-Safe Client ([`McpHttpClient`])**: Discovers and invokes tools on external
//!   HTTP MCP servers using Bearer tokens retrieved strictly from [`andando_core::SecretVaultPort`].
//!
//! ## Example
//!
//! ```rust
//! use andando_mcp::AndandoMcpServer;
//!
//! assert_eq!(AndandoMcpServer::builtin_tools().len(), 6);
//! assert_eq!(AndandoMcpServer::builtin_resources().len(), 3);
//! ```

pub mod client;
pub mod protocol;
pub mod server;
pub mod stdio;

pub use client::{validate_mcp_endpoint_url, McpHttpClient};
pub use protocol::{
    JsonRpcError, JsonRpcRequest, JsonRpcResponse, McpContentBlock, McpResourceDescriptor,
    McpToolCallResult, McpToolDescriptor, MCP_PROTOCOL_VERSION,
};
pub use server::{AndandoMcpServer, McpToolHandlerPort};
pub use stdio::serve_stdio_reader_writer;

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use async_trait::async_trait;
    use axum::http::HeaderMap;
    use axum::routing::post;
    use axum::{Json, Router};
    use serde_json::{json, Value};
    use tokio::io::BufReader;
    use tokio::net::TcpListener;

    use andando_core::{CoreError, CoreResult, McpServerConfig, SecretVaultPort};
    use andando_db::SqliteStore;

    use super::*;

    struct StubHandler;

    #[async_trait]
    impl McpToolHandlerPort for StubHandler {
        async fn call_tool(&self, tool_name: &str, args: Value) -> CoreResult<McpToolCallResult> {
            match tool_name {
                "andando_memory_search" => Ok(McpToolCallResult::text(format!(
                    "Hits for {}",
                    args["query"].as_str().unwrap_or_default()
                ))),
                other => Err(CoreError::NotFound(format!("unknown tool {other}"))),
            }
        }

        async fn read_resource(&self, uri: &str) -> CoreResult<String> {
            match uri {
                "andando://health" => Ok(json!({ "app": "andando", "ok": true }).to_string()),
                other => Err(CoreError::NotFound(format!("unknown resource {other}"))),
            }
        }
    }

    #[tokio::test]
    async fn mcp_server_handles_initialize_tools_resources_and_unknown_methods() {
        let srv = AndandoMcpServer::new(Arc::new(StubHandler), "1.3.0");

        let init = srv
            .handle_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!(1)),
                method: "initialize".into(),
                params: json!({}),
            })
            .await;
        assert_eq!(
            init.result.expect("init")["protocolVersion"].as_str(),
            Some(MCP_PROTOCOL_VERSION)
        );

        let list = srv
            .handle_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!(2)),
                method: "tools/list".into(),
                params: json!({}),
            })
            .await;
        assert_eq!(
            list.result.expect("tools")["tools"]
                .as_array()
                .expect("arr")
                .len(),
            6
        );

        let call = srv
            .handle_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!(3)),
                method: "tools/call".into(),
                params: json!({
                    "name": "andando_memory_search",
                    "arguments": { "query": "NestJS AWS" }
                }),
            })
            .await;
        assert_eq!(
            call.result.expect("call")["content"][0]["text"].as_str(),
            Some("Hits for NestJS AWS")
        );

        let res = srv
            .handle_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!(4)),
                method: "resources/read".into(),
                params: json!({ "uri": "andando://health" }),
            })
            .await;
        assert!(res.result.expect("read")["contents"][0]["text"]
            .as_str()
            .expect("text")
            .contains("andando"));

        let missing = srv
            .handle_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(json!(5)),
                method: "does/not/exist".into(),
                params: json!({}),
            })
            .await;
        assert_eq!(missing.error.expect("err").code, -32601);
    }

    #[tokio::test]
    async fn stdio_runner_processes_jsonrpc_lines() {
        let srv = Arc::new(AndandoMcpServer::new(Arc::new(StubHandler), "1.3.0"));
        let input = concat!(
            "{\"jsonrpc\":\"2.0\",\"id\":10,\"method\":\"ping\"}\n",
            "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":11,\"method\":\"resources/list\"}\n"
        );
        let reader = BufReader::new(std::io::Cursor::new(input.as_bytes()));
        let mut out = Vec::<u8>::new();

        serve_stdio_reader_writer(srv, reader, &mut out)
            .await
            .expect("stdio serve");

        let lines: Vec<String> = String::from_utf8(out)
            .expect("utf8")
            .lines()
            .map(ToString::to_string)
            .collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("\"id\":10"));
        assert!(lines[1].contains("andando://health"));
    }

    #[tokio::test]
    async fn mcp_http_client_enforces_ssrf_and_discovers_calls_remote_tools_with_vault_auth() {
        assert!(validate_mcp_endpoint_url("http://127.0.0.1:8080/mcp", false).is_err());
        assert!(validate_mcp_endpoint_url("http://169.254.169.254/latest", false).is_err());
        assert!(validate_mcp_endpoint_url("https://mcp.example.com/rpc", false).is_ok());

        let mock_mcp = Router::new().route(
            "/mcp",
            post(
                |headers: HeaderMap, Json(req): Json<JsonRpcRequest>| async move {
                    let auth = headers
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or_default();
                    if auth != "Bearer mcp_vault_token_123" {
                        return Json(JsonRpcResponse::err(req.id, -32001, "unauthorized"));
                    }
                    match req.method.as_str() {
                        "tools/list" => Json(JsonRpcResponse::ok(
                            req.id,
                            json!({
                                "tools": [{
                                    "name": "linear_search",
                                    "description": "Search Linear issues",
                                    "inputSchema": { "type": "object" }
                                }]
                            }),
                        )),
                        "tools/call" => Json(JsonRpcResponse::ok(
                            req.id,
                            json!({
                                "content": [{ "type": "text", "text": "Matched ENG-42: Ship MCP" }],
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
            let _ = axum::serve(listener, mock_mcp).await;
        });

        let store = Arc::new(
            SqliteStore::open_in_memory("mcp_client_test_master_secret_32b!").expect("db"),
        );
        store
            .put_secret("MCP_LINEAR_TOKEN", "mcp_vault_token_123")
            .expect("put secret");

        let client = McpHttpClient::new(store, true).expect("client");
        let cfg = McpServerConfig::new(
            "Linear Remote MCP",
            format!("http://{addr}/mcp"),
            Some("MCP_LINEAR_TOKEN".into()),
        )
        .expect("cfg");

        let tools = client.discover_tools(&cfg).await.expect("discover");
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "linear_search");

        let res = client
            .call_remote_tool(&cfg, "linear_search", json!({ "q": "MCP" }))
            .await
            .expect("call");
        assert!(!res.is_error);
        match &res.content[0] {
            McpContentBlock::Text { text } => assert!(text.contains("ENG-42")),
        }
    }
}
