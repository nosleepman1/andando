//! Application adapter implementing [`McpToolHandlerPort`] over Andando's live subsystems.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{json, Value};

use andando_coder::{EngineeringPipeline, FrameworkStack};
use andando_core::{
    ApprovalRepositoryPort, CoreError, CoreResult, MemoryCategory, SkillRegistryPort,
    UsageRepositoryPort,
};
use andando_db::SqliteStore;
use andando_devops::{VpsPlaybook, VpsSshOperator};
use andando_llm::MultiModelRouter;
use andando_mcp::{McpToolCallResult, McpToolHandlerPort};
use andando_memory::HybridMemoryEngine;
use andando_skills::FileSystemSkillRegistry;

/// Connects [`AndandoMcpServer`](andando_mcp::AndandoMcpServer) directly to Andando's Clean Architecture engines.
pub struct AppStateMcpHandler {
    store: Arc<SqliteStore>,
    skills: Arc<FileSystemSkillRegistry>,
    memory: Arc<HybridMemoryEngine>,
    vps_operator: Arc<VpsSshOperator>,
    coder_pipeline: Arc<EngineeringPipeline>,
    router: Arc<MultiModelRouter>,
}

impl AppStateMcpHandler {
    /// Creates a new [`AppStateMcpHandler`] backed by shared state subsystems.
    #[must_use]
    pub fn new(
        store: Arc<SqliteStore>,
        skills: Arc<FileSystemSkillRegistry>,
        memory: Arc<HybridMemoryEngine>,
        vps_operator: Arc<VpsSshOperator>,
        coder_pipeline: Arc<EngineeringPipeline>,
        router: Arc<MultiModelRouter>,
    ) -> Self {
        Self {
            store,
            skills,
            memory,
            vps_operator,
            coder_pipeline,
            router,
        }
    }
}

#[async_trait]
impl McpToolHandlerPort for AppStateMcpHandler {
    async fn call_tool(&self, tool_name: &str, arguments: Value) -> CoreResult<McpToolCallResult> {
        match tool_name {
            "andando_memory_search" => {
                let query = arguments["query"].as_str().ok_or_else(|| {
                    CoreError::Validation("'query' string argument required".into())
                })?;
                let limit = usize::try_from(arguments["limit"].as_u64().unwrap_or(5)).unwrap_or(5);
                let hits = self.memory.search(query, limit.clamp(1, 25)).await?;
                let json_str =
                    serde_json::to_string_pretty(&hits).unwrap_or_else(|_| "[]".to_string());
                Ok(McpToolCallResult::text(json_str))
            }
            "andando_memory_remember" => {
                let cat_val = arguments
                    .get("category")
                    .cloned()
                    .unwrap_or_else(|| json!("general_note"));
                let category: MemoryCategory = serde_json::from_value(cat_val)
                    .map_err(|e| CoreError::Validation(format!("invalid memory category: {e}")))?;
                let title = arguments["title"].as_str().ok_or_else(|| {
                    CoreError::Validation("'title' string argument required".into())
                })?;
                let content = arguments["content"].as_str().ok_or_else(|| {
                    CoreError::Validation("'content' string argument required".into())
                })?;
                let tags: Vec<String> = arguments["tags"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(ToString::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                let saved = self.memory.remember(category, title, content, tags).await?;
                Ok(McpToolCallResult::text(
                    serde_json::to_string_pretty(&saved).unwrap_or_default(),
                ))
            }
            "andando_skills_list" => {
                let skills = self.skills.list_skills()?;
                Ok(McpToolCallResult::text(
                    serde_json::to_string_pretty(&skills).unwrap_or_else(|_| "[]".into()),
                ))
            }
            "andando_approvals_list" => {
                let approvals = self.store.list_approvals()?;
                Ok(McpToolCallResult::text(
                    serde_json::to_string_pretty(&approvals).unwrap_or_else(|_| "[]".into()),
                ))
            }
            "andando_vps_playbook" => {
                let pb_val = arguments
                    .get("playbook")
                    .cloned()
                    .unwrap_or_else(|| json!("system_overview"));
                let playbook: VpsPlaybook = serde_json::from_value(pb_val)
                    .map_err(|e| CoreError::Validation(format!("invalid VPS playbook: {e}")))?;
                let outcome = self.vps_operator.run_playbook(playbook).await?;
                Ok(McpToolCallResult::text(
                    serde_json::to_string_pretty(&outcome).unwrap_or_default(),
                ))
            }
            "andando_coder_generate" => {
                let stack_val = arguments
                    .get("stack")
                    .cloned()
                    .ok_or_else(|| CoreError::Validation("'stack' argument required".into()))?;
                let stack: FrameworkStack = serde_json::from_value(stack_val)
                    .map_err(|e| CoreError::Validation(format!("invalid framework stack: {e}")))?;
                let spec = arguments["feature_spec"].as_str().ok_or_else(|| {
                    CoreError::Validation("'feature_spec' string argument required".into())
                })?;
                let report = self.coder_pipeline.run(stack, spec).await?;
                Ok(McpToolCallResult::text(
                    serde_json::to_string_pretty(&report).unwrap_or_default(),
                ))
            }
            other => Err(CoreError::NotFound(format!("unknown MCP tool '{other}'"))),
        }
    }

    async fn read_resource(&self, uri: &str) -> CoreResult<String> {
        match uri {
            "andando://health" => {
                let providers = self.router.health_snapshot().await;
                let usage = self.store.summarize_today(self.router.daily_budget_usd())?;
                Ok(serde_json::to_string_pretty(&json!({
                    "app": "andando",
                    "version": env!("CARGO_PKG_VERSION"),
                    "providers": providers,
                    "usage": usage,
                }))
                .unwrap_or_else(|_| "{}".into()))
            }
            "andando://skills" => {
                let skills = self.skills.list_skills()?;
                Ok(serde_json::to_string_pretty(&skills).unwrap_or_else(|_| "[]".into()))
            }
            "andando://memory/recent" => {
                let memories: Vec<_> = self.memory.list()?.into_iter().take(20).collect();
                Ok(serde_json::to_string_pretty(&memories).unwrap_or_else(|_| "[]".into()))
            }
            other => Err(CoreError::NotFound(format!(
                "unknown MCP resource URI '{other}'"
            ))),
        }
    }
}
