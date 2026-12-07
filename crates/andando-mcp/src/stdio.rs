//! Async newline-delimited JSON-RPC 2.0 stdio transport runner for local IDE integration.

use std::sync::Arc;

use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};

use crate::protocol::{JsonRpcRequest, JsonRpcResponse, JSONRPC_PARSE_ERROR};
use crate::server::AndandoMcpServer;

/// Processes newline-delimited JSON-RPC 2.0 MCP requests from `reader` and writes responses to `writer`.
///
/// Used both by `andando mcp-serve` and in deterministic in-memory unit tests.
pub async fn serve_stdio_reader_writer<R, W>(
    server: Arc<AndandoMcpServer>,
    reader: R,
    writer: &mut W,
) -> std::io::Result<()>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut lines = reader.lines();
    while let Some(line) = lines.next_line().await? {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let response = match serde_json::from_str::<JsonRpcRequest>(trimmed) {
            Ok(req) => {
                let is_notification = req.id.is_none() && req.method.starts_with("notifications/");
                let resp = server.handle_request(req).await;
                if is_notification {
                    continue;
                }
                resp
            }
            Err(err) => JsonRpcResponse::err(
                None,
                JSONRPC_PARSE_ERROR,
                format!("invalid JSON-RPC frame: {err}"),
            ),
        };

        let serialized = serde_json::to_string(&response).unwrap_or_else(|e| {
            format!(r#"{{"jsonrpc":"2.0","id":null,"error":{{"code":-32603,"message":"{e}"}}}}"#)
        });
        writer.write_all(serialized.as_bytes()).await?;
        writer.write_all(b"\n").await?;
        writer.flush().await?;
    }

    Ok(())
}
