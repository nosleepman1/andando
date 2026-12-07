//! SSRF-guarded HTTP MCP client for discovering and invoking tools on external MCP servers.
//!
//! Authentication credentials are resolved dynamically via [`SecretVaultPort`] using
//! [`McpServerConfig::auth_secret_key`], ensuring secrets never leave the encrypted vault in listings.
//!
//! ## Example
//!
//! ```rust
//! use andando_mcp::validate_mcp_endpoint_url;
//!
//! assert!(validate_mcp_endpoint_url("https://mcp.example.com/sse", false).is_ok());
//! assert!(validate_mcp_endpoint_url("http://169.254.169.254/latest", false).is_err());
//! ```

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use reqwest::{Client, Url};
use serde_json::{json, Value};

use andando_core::{CoreError, CoreResult, McpServerConfig, SecretVaultPort};

use crate::protocol::{JsonRpcResponse, McpToolCallResult, McpToolDescriptor};

fn is_restricted_host(host: &str) -> bool {
    let lower = host.trim_matches(['[', ']']).to_lowercase();
    if lower == "localhost" || lower.ends_with(".localhost") || lower.ends_with(".local") {
        return true;
    }
    if let Ok(ip) = lower.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => {
                v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_broadcast()
            }
            IpAddr::V6(v6) => v6.is_loopback() || v6.is_unspecified(),
        };
    }
    false
}

/// Validates an external MCP server URL against HTTPS and SSRF network policies.
pub fn validate_mcp_endpoint_url(raw: &str, allow_loopback: bool) -> CoreResult<Url> {
    let parsed = Url::parse(raw.trim())
        .map_err(|e| CoreError::Validation(format!("invalid MCP endpoint URL '{raw}': {e}")))?;
    let host = parsed
        .host_str()
        .ok_or_else(|| CoreError::Validation("MCP endpoint URL must include a hostname".into()))?;

    let is_loopback_target = matches!(
        host.trim_matches(['[', ']']).to_lowercase().as_str(),
        "localhost" | "127.0.0.1" | "::1"
    );

    if allow_loopback && is_loopback_target && matches!(parsed.scheme(), "http" | "https") {
        return Ok(parsed);
    }

    if parsed.scheme() != "https" {
        return Err(CoreError::Forbidden(
            "MCP server URL must use HTTPS in production mode".into(),
        ));
    }

    if !allow_loopback && is_restricted_host(host) {
        return Err(CoreError::Forbidden(format!(
            "MCP target '{host}' blocked by SSRF policy"
        )));
    }

    Ok(parsed)
}

/// Outbound HTTP JSON-RPC 2.0 client communicating with registered external MCP servers.
pub struct McpHttpClient {
    vault: Arc<dyn SecretVaultPort>,
    allow_loopback: bool,
    client: Client,
}

impl McpHttpClient {
    /// Creates a new [`McpHttpClient`] backed by the encrypted vault and SSRF policy flag.
    pub fn new(vault: Arc<dyn SecretVaultPort>, allow_loopback: bool) -> CoreResult<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| CoreError::ProviderFailure {
                provider: "mcp-client".into(),
                reason: e.to_string(),
            })?;
        Ok(Self {
            vault,
            allow_loopback,
            client,
        })
    }

    fn resolve_auth_token(&self, server: &McpServerConfig) -> Option<String> {
        let key = server.auth_secret_key.as_deref()?;
        if let Ok(Some(val)) = self.vault.get_secret(key) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
        std::env::var(key)
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    }

    async fn send_rpc(
        &self,
        server: &McpServerConfig,
        method: &str,
        params: Value,
    ) -> CoreResult<JsonRpcResponse> {
        if !server.enabled {
            return Err(CoreError::Forbidden(format!(
                "MCP server '{}' is disabled",
                server.name
            )));
        }
        let endpoint = validate_mcp_endpoint_url(&server.endpoint_url, self.allow_loopback)?;

        let mut req = self.client.post(endpoint).json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": method,
            "params": params
        }));

        if let Some(bearer) = self.resolve_auth_token(server) {
            req = req.bearer_auth(bearer);
        }

        let resp = req.send().await.map_err(|e| CoreError::ProviderFailure {
            provider: format!("mcp:{}", server.name),
            reason: e.to_string(),
        })?;

        if !resp.status().is_success() {
            let status = resp.status();
            let detail = resp.text().await.unwrap_or_default();
            return Err(CoreError::ProviderFailure {
                provider: format!("mcp:{}", server.name),
                reason: format!("HTTP {status}: {detail}"),
            });
        }

        resp.json::<JsonRpcResponse>()
            .await
            .map_err(|e| CoreError::ProviderFailure {
                provider: format!("mcp:{}", server.name),
                reason: format!("invalid JSON-RPC response: {e}"),
            })
    }

    /// Queries `tools/list` on an external [`McpServerConfig`] and parses its declared tools.
    pub async fn discover_tools(
        &self,
        server: &McpServerConfig,
    ) -> CoreResult<Vec<McpToolDescriptor>> {
        let rpc = self.send_rpc(server, "tools/list", json!({})).await?;
        if let Some(err) = rpc.error {
            return Err(CoreError::ProviderFailure {
                provider: format!("mcp:{}", server.name),
                reason: format!("JSON-RPC {}: {}", err.code, err.message),
            });
        }
        let result = rpc.result.unwrap_or_else(|| json!({}));
        let tools_val = result.get("tools").cloned().unwrap_or_else(|| json!([]));
        serde_json::from_value(tools_val).map_err(|e| CoreError::ProviderFailure {
            provider: format!("mcp:{}", server.name),
            reason: format!("invalid tools/list schema: {e}"),
        })
    }

    /// Invokes a remote tool (`tools/call`) on an external [`McpServerConfig`].
    pub async fn call_remote_tool(
        &self,
        server: &McpServerConfig,
        tool_name: &str,
        arguments: Value,
    ) -> CoreResult<McpToolCallResult> {
        let rpc = self
            .send_rpc(
                server,
                "tools/call",
                json!({
                    "name": tool_name,
                    "arguments": arguments
                }),
            )
            .await?;
        if let Some(err) = rpc.error {
            return Err(CoreError::ProviderFailure {
                provider: format!("mcp:{}", server.name),
                reason: format!("JSON-RPC {}: {}", err.code, err.message),
            });
        }
        let result = rpc.result.unwrap_or_else(|| json!({}));
        serde_json::from_value(result).map_err(|e| CoreError::ProviderFailure {
            provider: format!("mcp:{}", server.name),
            reason: format!("invalid tools/call result: {e}"),
        })
    }
}
