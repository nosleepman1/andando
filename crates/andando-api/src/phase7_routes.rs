//! Phase 7 HTTP handlers for Inbound MCP JSON-RPC (`POST /api/v1/mcp`) and
//! External MCP Server Registry, Discovery, and Tool Execution.

use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;
use serde_json::Value;

use andando_core::{CoreError, McpServerConfig, McpServerRepositoryPort};
use andando_mcp::{
    validate_mcp_endpoint_url, JsonRpcRequest, JsonRpcResponse, McpToolCallResult,
    McpToolDescriptor,
};

use crate::envelope::{ApiEnvelope, ApiError, ApiResult};
use crate::routes::DeletedFlagDto;
use crate::state::SharedState;

/// Handles inbound Streamable HTTP MCP JSON-RPC 2.0 requests (`POST /api/v1/mcp`).
///
/// Returns a raw JSON-RPC 2.0 envelope directly so Claude Code, Cursor, and Antigravity
/// interoperate natively without an outer `{ success, data }` wrapper.
pub async fn handle_mcp_jsonrpc(
    State(state): State<SharedState>,
    Json(request): Json<JsonRpcRequest>,
) -> Json<JsonRpcResponse> {
    let response = state.mcp_server.handle_request(request).await;
    Json(response)
}

/// Lists all registered external MCP servers (`GET /api/v1/mcp/servers`).
pub async fn list_mcp_servers(State(state): State<SharedState>) -> ApiResult<Vec<McpServerConfig>> {
    Ok(ApiEnvelope::ok(state.store.list_mcp_servers()?))
}

/// Request payload for `POST /api/v1/mcp/servers`.
#[derive(Debug, Deserialize)]
pub struct CreateMcpServerDto {
    /// Human-readable server label (e.g. `"Linear MCP"`).
    pub name: String,
    /// HTTPS (or loopback HTTP in test mode) JSON-RPC MCP endpoint URL.
    pub endpoint_url: String,
    /// Optional Vault secret key holding the Bearer token (never raw secret text).
    #[serde(default)]
    pub auth_secret_key: Option<String>,
}

/// Validates (including SSRF checks) and persists a new external MCP server (`POST /api/v1/mcp/servers`).
pub async fn create_mcp_server(
    State(state): State<SharedState>,
    Json(input): Json<CreateMcpServerDto>,
) -> ApiResult<McpServerConfig> {
    let _ = validate_mcp_endpoint_url(&input.endpoint_url, state.allow_loopback_targets)?;
    let cfg = McpServerConfig::new(input.name, input.endpoint_url, input.auth_secret_key)?;
    state.store.save_mcp_server(&cfg)?;
    Ok(ApiEnvelope::ok(cfg))
}

/// Deletes a registered external MCP server (`DELETE /api/v1/mcp/servers/:id`).
pub async fn delete_mcp_server(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> ApiResult<DeletedFlagDto> {
    Ok(ApiEnvelope::ok(DeletedFlagDto {
        deleted: state.store.delete_mcp_server(&id)?,
    }))
}

/// Discovers tools declared by a registered external MCP server (`GET /api/v1/mcp/servers/:id/tools`).
pub async fn discover_mcp_server_tools(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> ApiResult<Vec<McpToolDescriptor>> {
    let server = state
        .store
        .get_mcp_server(&id)?
        .ok_or_else(|| ApiError(CoreError::NotFound(format!("MCP server '{id}' not found"))))?;
    let tools = state.mcp_client.discover_tools(&server).await?;
    Ok(ApiEnvelope::ok(tools))
}

/// Request payload for `POST /api/v1/mcp/servers/:id/call`.
#[derive(Debug, Deserialize)]
pub struct CallRemoteMcpToolDto {
    /// Target remote tool identifier declared in `tools/list`.
    pub tool_name: String,
    /// JSON object matching the tool's `inputSchema`.
    #[serde(default)]
    pub arguments: Value,
}

/// Executes a tool on a registered external MCP server (`POST /api/v1/mcp/servers/:id/call`).
pub async fn call_mcp_server_tool(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(input): Json<CallRemoteMcpToolDto>,
) -> ApiResult<McpToolCallResult> {
    let server = state
        .store
        .get_mcp_server(&id)?
        .ok_or_else(|| ApiError(CoreError::NotFound(format!("MCP server '{id}' not found"))))?;
    let result = state
        .mcp_client
        .call_remote_tool(&server, &input.tool_name, input.arguments)
        .await?;
    Ok(ApiEnvelope::ok(result))
}
