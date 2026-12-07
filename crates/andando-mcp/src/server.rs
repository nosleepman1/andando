//! Inbound Model Context Protocol server dispatching tools & resources via [`McpToolHandlerPort`].

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{json, Value};

use andando_core::CoreResult;

use crate::protocol::{
    JsonRpcRequest, JsonRpcResponse, McpResourceDescriptor, McpToolCallResult, McpToolDescriptor,
    JSONRPC_INTERNAL_ERROR, JSONRPC_INVALID_PARAMS, JSONRPC_METHOD_NOT_FOUND, MCP_PROTOCOL_VERSION,
};

/// Application-layer port decoupling [`AndandoMcpServer`] from concrete Andando subsystems.
#[async_trait]
pub trait McpToolHandlerPort: Send + Sync {
    /// Executes one of Andando's exposed MCP tools using raw JSON `arguments`.
    async fn call_tool(&self, tool_name: &str, arguments: Value) -> CoreResult<McpToolCallResult>;
    /// Reads one of Andando's read-only `andando://` resources.
    async fn read_resource(&self, uri: &str) -> CoreResult<String>;
}

/// Pure-Rust MCP JSON-RPC 2.0 server exposing Andando capabilities to external IDEs and agents.
pub struct AndandoMcpServer {
    handler: Arc<dyn McpToolHandlerPort>,
    server_version: String,
}

impl AndandoMcpServer {
    /// Builds an [`AndandoMcpServer`] wrapping an [`McpToolHandlerPort`] implementation.
    #[must_use]
    pub fn new(handler: Arc<dyn McpToolHandlerPort>, server_version: impl Into<String>) -> Self {
        Self {
            handler,
            server_version: server_version.into(),
        }
    }

    /// Returns the catalog of 6 built-in MCP tools exposed by Andando.
    #[must_use]
    pub fn builtin_tools() -> Vec<McpToolDescriptor> {
        vec![
            McpToolDescriptor {
                name: "andando_memory_search".into(),
                description: "Search Andando's persistent Second Brain (Hybrid BM25 + Vector RAG) for CV, ADRs, brand voice, or saved notes.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Natural-language or keyword search query." },
                        "limit": { "type": "integer", "description": "Max hits to return (default 5)." }
                    },
                    "required": ["query"]
                }),
            },
            McpToolDescriptor {
                name: "andando_memory_remember".into(),
                description: "Store an entry into Andando's persistent SQLite Second Brain RAG memory.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "category": {
                            "type": "string",
                            "enum": ["profile_cv", "brand_voice", "architecture_decision", "prospect_ledger", "document_chunk", "general_note"]
                        },
                        "title": { "type": "string" },
                        "content": { "type": "string" },
                        "tags": { "type": "array", "items": { "type": "string" } }
                    },
                    "required": ["category", "title", "content"]
                }),
            },
            McpToolDescriptor {
                name: "andando_skills_list".into(),
                description: "List all active dynamic ECC SKILL.md packs loaded by Andando.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {}
                }),
            },
            McpToolDescriptor {
                name: "andando_approvals_list".into(),
                description: "List Human-in-the-Loop approvals (pending/approved/rejected) in Andando's 3-tier safety queue.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {}
                }),
            },
            McpToolDescriptor {
                name: "andando_vps_playbook".into(),
                description: "Run a read-only GreenAuto Linux/Docker/Nginx diagnostic playbook over SSH on the configured VPS.".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "playbook": {
                            "type": "string",
                            "enum": ["system_overview", "docker_containers", "nginx_status", "recent_journal_errors"]
                        }
                    },
                    "required": ["playbook"]
                }),
            },
            McpToolDescriptor {
                name: "andando_coder_generate".into(),
                description: "Run Andando's 3-stage Clean Architecture polyglot coder pipeline (Architect -> TDD Coder -> Security Reviewer).".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "stack": {
                            "type": "string",
                            "enum": ["laravel", "nest_js", "adonis_js", "spring_boot", "rust_axum"]
                        },
                        "feature_spec": { "type": "string", "description": "Detailed domain & feature specification." }
                    },
                    "required": ["stack", "feature_spec"]
                }),
            },
        ]
    }

    /// Returns the catalog of readable `andando://` MCP resources.
    #[must_use]
    pub fn builtin_resources() -> Vec<McpResourceDescriptor> {
        vec![
            McpResourceDescriptor {
                uri: "andando://health".into(),
                name: "Andando Engine Health & Usage".into(),
                description: "Live provider status and daily CostGuard budget telemetry.".into(),
                mime_type: "application/json".into(),
            },
            McpResourceDescriptor {
                uri: "andando://skills".into(),
                name: "Dynamic ECC Skills Registry".into(),
                description: "All currently active SKILL.md metadata definitions.".into(),
                mime_type: "application/json".into(),
            },
            McpResourceDescriptor {
                uri: "andando://memory/recent".into(),
                name: "Recent Second Brain Memories".into(),
                description: "Most recently saved persistent RAG entries.".into(),
                mime_type: "application/json".into(),
            },
        ]
    }

    /// Routes a single JSON-RPC 2.0 MCP request and produces a compliant [`JsonRpcResponse`].
    pub async fn handle_request(&self, req: JsonRpcRequest) -> JsonRpcResponse {
        match req.method.as_str() {
            "initialize" => JsonRpcResponse::ok(
                req.id,
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": { "listChanged": false },
                        "resources": { "subscribe": false, "listChanged": false }
                    },
                    "serverInfo": {
                        "name": "andando-mcp",
                        "version": self.server_version
                    }
                }),
            ),
            "notifications/initialized" | "ping" => JsonRpcResponse::ok(req.id, json!({})),
            "tools/list" => JsonRpcResponse::ok(
                req.id,
                json!({
                    "tools": Self::builtin_tools()
                }),
            ),
            "tools/call" => {
                let Some(tool_name) = req.params.get("name").and_then(Value::as_str) else {
                    return JsonRpcResponse::err(
                        req.id,
                        JSONRPC_INVALID_PARAMS,
                        "tools/call requires string 'params.name'",
                    );
                };
                let args = req
                    .params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));

                match self.handler.call_tool(tool_name, args).await {
                    Ok(call_res) => {
                        let serialized = serde_json::to_value(call_res).unwrap_or_else(|e| {
                            json!({
                                "content": [{ "type": "text", "text": e.to_string() }],
                                "isError": true
                            })
                        });
                        JsonRpcResponse::ok(req.id, serialized)
                    }
                    Err(err) => {
                        let serialized =
                            serde_json::to_value(McpToolCallResult::error(err.to_string()))
                                .unwrap_or_else(|_| json!({ "isError": true }));
                        JsonRpcResponse::ok(req.id, serialized)
                    }
                }
            }
            "resources/list" => JsonRpcResponse::ok(
                req.id,
                json!({
                    "resources": Self::builtin_resources()
                }),
            ),
            "resources/read" => {
                let Some(uri) = req.params.get("uri").and_then(Value::as_str) else {
                    return JsonRpcResponse::err(
                        req.id,
                        JSONRPC_INVALID_PARAMS,
                        "resources/read requires string 'params.uri'",
                    );
                };
                match self.handler.read_resource(uri).await {
                    Ok(text) => JsonRpcResponse::ok(
                        req.id,
                        json!({
                            "contents": [{
                                "uri": uri,
                                "mimeType": "application/json",
                                "text": text
                            }]
                        }),
                    ),
                    Err(err) => {
                        JsonRpcResponse::err(req.id, JSONRPC_INTERNAL_ERROR, err.to_string())
                    }
                }
            }
            other => JsonRpcResponse::err(
                req.id,
                JSONRPC_METHOD_NOT_FOUND,
                format!("unknown MCP method '{other}'"),
            ),
        }
    }
}
