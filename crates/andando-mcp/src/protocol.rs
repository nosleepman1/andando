//! JSON-RPC 2.0 and Model Context Protocol (`2025-03-26`) wire schema types.
//!
//! ## Example
//!
//! ```rust
//! use andando_mcp::protocol::{JsonRpcRequest, JsonRpcResponse};
//! use serde_json::json;
//!
//! let req = JsonRpcRequest {
//!     jsonrpc: "2.0".into(),
//!     id: Some(json!(1)),
//!     method: "ping".into(),
//!     params: json!({}),
//! };
//! let resp = JsonRpcResponse::ok(req.id, json!({}));
//! assert!(resp.error.is_none());
//! ```

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Negotiated Model Context Protocol specification revision.
pub const MCP_PROTOCOL_VERSION: &str = "2025-03-26";

/// JSON-RPC 2.0 Parse Error code.
pub const JSONRPC_PARSE_ERROR: i64 = -32700;
/// JSON-RPC 2.0 Invalid Request code.
pub const JSONRPC_INVALID_REQUEST: i64 = -32600;
/// JSON-RPC 2.0 Method Not Found code.
pub const JSONRPC_METHOD_NOT_FOUND: i64 = -32601;
/// JSON-RPC 2.0 Invalid Params code.
pub const JSONRPC_INVALID_PARAMS: i64 = -32602;
/// JSON-RPC 2.0 Internal Error code.
pub const JSONRPC_INTERNAL_ERROR: i64 = -32603;

fn default_jsonrpc_version() -> String {
    "2.0".to_string()
}

/// Standard JSON-RPC 2.0 request envelope used by MCP transports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    /// JSON-RPC protocol tag (`"2.0"`).
    #[serde(default = "default_jsonrpc_version")]
    pub jsonrpc: String,
    /// Client correlation identifier (`None` for notifications).
    #[serde(default)]
    pub id: Option<Value>,
    /// MCP method name (`initialize`, `tools/list`, `tools/call`, `resources/list`, `resources/read`).
    pub method: String,
    /// Optional structured JSON arguments object.
    #[serde(default)]
    pub params: Value,
}

/// JSON-RPC 2.0 error object returned when an MCP invocation fails.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsonRpcError {
    /// Numeric JSON-RPC 2.0 error code.
    pub code: i64,
    /// Human-readable diagnostic message.
    pub message: String,
    /// Optional structured diagnostic details.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// Standard JSON-RPC 2.0 response envelope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    /// JSON-RPC protocol tag (`"2.0"`).
    pub jsonrpc: String,
    /// Client correlation identifier echoed from the request.
    pub id: Option<Value>,
    /// Successful result payload (`None` when `error` is set).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// Structured JSON-RPC error (`None` when `result` is set).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

impl JsonRpcResponse {
    /// Constructs a successful JSON-RPC 2.0 response envelope.
    #[must_use]
    pub fn ok(id: Option<Value>, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: Some(result),
            error: None,
        }
    }

    /// Constructs a JSON-RPC 2.0 error response envelope.
    #[must_use]
    pub fn err(id: Option<Value>, code: i64, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.into(),
                data: None,
            }),
        }
    }
}

/// Schema descriptor for a callable MCP tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpToolDescriptor {
    /// Unique tool identifier (for example `"andando_memory_search"`).
    pub name: String,
    /// Concise summary shown to LLM clients and IDEs.
    pub description: String,
    /// JSON Schema (`type: "object"`) describing expected arguments.
    #[serde(rename = "inputSchema")]
    pub input_schema: Value,
}

/// Metadata descriptor for a readable MCP resource URI (`andando://...`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpResourceDescriptor {
    /// Unique resource URI (for example `"andando://health"`).
    pub uri: String,
    /// Human-readable resource title.
    pub name: String,
    /// Concise description of the exposed resource payload.
    pub description: String,
    /// MIME media type returned when reading the resource.
    #[serde(rename = "mimeType")]
    pub mime_type: String,
}

/// Tagged content unit inside an [`McpToolCallResult`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum McpContentBlock {
    /// UTF-8 text or serialized JSON payload.
    Text {
        /// Content body returned to the MCP caller.
        text: String,
    },
}

/// Execution result envelope returned by `tools/call`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpToolCallResult {
    /// Ordered content blocks produced by the tool.
    pub content: Vec<McpContentBlock>,
    /// `true` if the tool returned an application-level failure message.
    #[serde(rename = "isError", default)]
    pub is_error: bool,
}

impl McpToolCallResult {
    /// Creates a successful single-text [`McpToolCallResult`].
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            content: vec![McpContentBlock::Text { text: text.into() }],
            is_error: false,
        }
    }

    /// Creates an error [`McpToolCallResult`] flagged with `isError = true`.
    #[must_use]
    pub fn error(message: impl Into<String>) -> Self {
        Self {
            content: vec![McpContentBlock::Text {
                text: message.into(),
            }],
            is_error: true,
        }
    }
}
