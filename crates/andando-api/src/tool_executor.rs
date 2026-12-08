//! Sandboxed [`AgentToolExecutorPort`] adapter wiring ReAct agents to Andando subsystems.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{json, Value};

use andando_core::{
    AgentToolExecutorPort, CoreError, CoreResult, McpServerRepositoryPort, MemoryCategory,
};
use andando_db::SqliteStore;
use andando_devops::{VpsPlaybook, VpsSshOperator};
use andando_mcp::McpHttpClient;
use andando_memory::HybridMemoryEngine;

const MAX_READ_BYTES: usize = 8_192;
const MAX_LIST_ENTRIES: usize = 120;

/// Executes bounded, path-jailed ReAct tools over Memory, Workspace files, VPS diagnostics, and MCP.
pub struct AppStateAgentToolExecutor {
    store: Arc<SqliteStore>,
    memory: Arc<HybridMemoryEngine>,
    vps_operator: Arc<VpsSshOperator>,
    mcp_client: Arc<McpHttpClient>,
    workspace_root: PathBuf,
}

impl AppStateAgentToolExecutor {
    /// Creates a new [`AppStateAgentToolExecutor`] jailed to `workspace_root` for file inspections.
    #[must_use]
    pub fn new(
        store: Arc<SqliteStore>,
        memory: Arc<HybridMemoryEngine>,
        vps_operator: Arc<VpsSshOperator>,
        mcp_client: Arc<McpHttpClient>,
        workspace_root: PathBuf,
    ) -> Self {
        Self {
            store,
            memory,
            vps_operator,
            mcp_client,
            workspace_root,
        }
    }
}

#[async_trait]
impl AgentToolExecutorPort for AppStateAgentToolExecutor {
    fn available_tools(&self) -> Vec<&'static str> {
        vec![
            "memory_search",
            "memory_remember",
            "workspace_list_files",
            "workspace_read_file",
            "vps_playbook",
            "mcp_call",
        ]
    }

    async fn execute_tool(&self, tool_name: &str, arguments_json: &str) -> CoreResult<String> {
        let args: Value = if arguments_json.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str(arguments_json)
                .map_err(|e| CoreError::Validation(format!("invalid JSON tool arguments: {e}")))?
        };

        match tool_name {
            "memory_search" => {
                let query = args["query"].as_str().ok_or_else(|| {
                    CoreError::Validation(
                        "'query' string argument required for memory_search".into(),
                    )
                })?;
                let limit = usize::try_from(args["limit"].as_u64().unwrap_or(5))
                    .unwrap_or(5)
                    .clamp(1, 20);
                let hits = self.memory.search(query, limit).await?;
                Ok(serde_json::to_string_pretty(&hits).unwrap_or_else(|_| "[]".into()))
            }
            "memory_remember" => {
                let category: MemoryCategory = serde_json::from_value(
                    args.get("category")
                        .cloned()
                        .unwrap_or_else(|| json!("general_note")),
                )
                .map_err(|e| CoreError::Validation(format!("invalid memory category: {e}")))?;
                let title = args["title"].as_str().ok_or_else(|| {
                    CoreError::Validation("'title' string argument required".into())
                })?;
                let content = args["content"].as_str().ok_or_else(|| {
                    CoreError::Validation("'content' string argument required".into())
                })?;
                let tags: Vec<String> = args["tags"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(ToString::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                let entry = self.memory.remember(category, title, content, tags).await?;
                Ok(serde_json::to_string_pretty(&entry).unwrap_or_default())
            }
            "workspace_list_files" => {
                let rel = args["path"].as_str().unwrap_or(".");
                let target = sanitize_workspace_path(&self.workspace_root, rel)?;
                if !target.is_dir() {
                    return Err(CoreError::NotFound(format!(
                        "directory '{rel}' does not exist in workspace"
                    )));
                }
                let entries = list_safe_entries(&target, &self.workspace_root)?;
                Ok(serde_json::to_string_pretty(&entries).unwrap_or_else(|_| "[]".into()))
            }
            "workspace_read_file" => {
                let rel = args["path"].as_str().ok_or_else(|| {
                    CoreError::Validation(
                        "'path' string argument required for workspace_read_file".into(),
                    )
                })?;
                let target = sanitize_workspace_path(&self.workspace_root, rel)?;
                if !target.is_file() {
                    return Err(CoreError::NotFound(format!(
                        "file '{rel}' does not exist in workspace"
                    )));
                }
                let raw = std::fs::read(&target).map_err(|e| {
                    CoreError::StorageFailure(format!("failed reading workspace file '{rel}': {e}"))
                })?;
                let capped_len = raw.len().min(MAX_READ_BYTES);
                let text = String::from_utf8_lossy(&raw[..capped_len]).to_string();
                if raw.len() > MAX_READ_BYTES {
                    Ok(format!("{text}\n...[truncated at {MAX_READ_BYTES} bytes]"))
                } else {
                    Ok(text)
                }
            }
            "vps_playbook" => {
                let playbook: VpsPlaybook = serde_json::from_value(
                    args.get("playbook")
                        .cloned()
                        .unwrap_or_else(|| json!("system_overview")),
                )
                .map_err(|e| CoreError::Validation(format!("invalid VPS playbook: {e}")))?;
                let report = self.vps_operator.run_playbook(playbook).await?;
                Ok(serde_json::to_string_pretty(&report).unwrap_or_default())
            }
            "mcp_call" => {
                let server_id = args["server_id"].as_str().ok_or_else(|| {
                    CoreError::Validation(
                        "'server_id' string argument required for mcp_call".into(),
                    )
                })?;
                let remote_tool = args["tool_name"].as_str().ok_or_else(|| {
                    CoreError::Validation(
                        "'tool_name' string argument required for mcp_call".into(),
                    )
                })?;
                let call_args = args.get("arguments").cloned().unwrap_or_else(|| json!({}));
                let server = self.store.get_mcp_server(server_id)?.ok_or_else(|| {
                    CoreError::NotFound(format!("MCP server '{server_id}' not found"))
                })?;
                let result = self
                    .mcp_client
                    .call_remote_tool(&server, remote_tool, call_args)
                    .await?;
                Ok(serde_json::to_string_pretty(&result).unwrap_or_default())
            }
            other => Err(CoreError::NotFound(format!(
                "unknown ReAct agent tool '{other}'"
            ))),
        }
    }
}

fn is_sensitive_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == ".env"
        || lower.starts_with(".env.")
        || lower.ends_with(".pem")
        || lower.ends_with(".key")
        || lower.ends_with(".p12")
        || lower.ends_with(".pfx")
        || lower.ends_with(".sqlite3")
        || lower == "id_rsa"
        || lower == "id_ed25519"
        || lower.contains("secrets_vault")
}

fn sanitize_workspace_path(root: &Path, raw_rel: &str) -> CoreResult<PathBuf> {
    let trimmed = raw_rel.trim();
    if trimmed.is_empty() || trimmed == "." {
        return root.canonicalize().map_err(|e| {
            CoreError::StorageFailure(format!("failed resolving workspace root: {e}"))
        });
    }

    let candidate_rel = Path::new(trimmed);
    for comp in candidate_rel.components() {
        match comp {
            Component::CurDir | Component::Normal(_) => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(CoreError::Forbidden(format!(
                    "workspace path traversal or non-relative path rejected: '{trimmed}'"
                )));
            }
        }
        if let Some(part) = comp.as_os_str().to_str() {
            if is_sensitive_name(part) {
                return Err(CoreError::Forbidden(format!(
                    "access to sensitive file '{trimmed}' is blocked by workspace sandbox"
                )));
            }
        }
    }

    let canon_root = root.canonicalize().map_err(|e| {
        CoreError::StorageFailure(format!("failed canonicalizing workspace root: {e}"))
    })?;
    let joined = canon_root.join(candidate_rel);
    let canon_target = joined.canonicalize().map_err(|e| {
        CoreError::NotFound(format!(
            "workspace path '{trimmed}' cannot be resolved: {e}"
        ))
    })?;

    if !canon_target.starts_with(&canon_root) {
        return Err(CoreError::Forbidden(
            "resolved path escapes configured workspace jail".into(),
        ));
    }

    if let Some(file_name) = canon_target.file_name().and_then(|s| s.to_str()) {
        if is_sensitive_name(file_name) {
            return Err(CoreError::Forbidden(format!(
                "access to sensitive file '{trimmed}' is blocked by workspace sandbox"
            )));
        }
    }

    Ok(canon_target)
}

fn list_safe_entries(dir: &Path, workspace_root: &Path) -> CoreResult<Vec<String>> {
    let canon_root = workspace_root
        .canonicalize()
        .unwrap_or_else(|_| workspace_root.to_path_buf());
    let read_dir = std::fs::read_dir(dir).map_err(|e| {
        CoreError::StorageFailure(format!("failed reading workspace directory: {e}"))
    })?;

    let mut out = Vec::new();
    for entry in read_dir {
        let entry =
            entry.map_err(|e| CoreError::StorageFailure(format!("dir entry error: {e}")))?;
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if matches!(name, ".git" | "target" | "node_modules") || is_sensitive_name(name) {
            continue;
        }
        let rel = path
            .strip_prefix(&canon_root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let suffix = if path.is_dir() { "/" } else { "" };
        out.push(format!("{rel}{suffix}"));
        if out.len() >= MAX_LIST_ENTRIES {
            break;
        }
    }
    out.sort();
    Ok(out)
}
