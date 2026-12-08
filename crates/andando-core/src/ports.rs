//! Inbound and outbound Clean Architecture port traits (Dependency Inversion boundaries).
//!
//! Infrastructure adapters implement these traits so domain services, schedulers, and pipelines
//! remain completely decoupled from concrete SQLite tables, HTTP clients, or SMTP transports.

use async_trait::async_trait;

use crate::error::CoreResult;
use crate::models::{
    AgentProfile, ApprovalRequest, ChatSession, ChatSessionSummary, CompletionRequest,
    CompletionResponse, CronJobSpec, CronRunRecord, MaskedSecret, McpServerConfig, MemoryEntry,
    PairedDevice, ProviderHealth, SkillDefinition, TokenUsageRecord, UsageSummary,
    WorkflowRunRecord,
};

/// Outbound port implemented by every LLM backend (`DeepSeek`, `Gemini`, `Ollama`, or test mocks).
#[async_trait]
pub trait LlmProviderPort: Send + Sync {
    /// Returns the canonical [`crate::models::ModelProviderId`] for this adapter.
    fn provider_id(&self) -> crate::models::ModelProviderId;
    /// Executes a single completion pass against the underlying model API.
    async fn complete(&self, request: &CompletionRequest) -> CoreResult<CompletionResponse>;
    /// Performs a lightweight configuration and connectivity probe.
    async fn health_check(&self) -> ProviderHealth;
}

/// Encrypted credential storage port guaranteeing secrets never leak in plaintext listings.
pub trait SecretVaultPort: Send + Sync {
    /// Encrypts `plaintext` at rest under `key` and returns a redacted [`MaskedSecret`] preview.
    fn put_secret(&self, key: &str, plaintext: &str) -> CoreResult<MaskedSecret>;
    /// Decrypts and returns the secret associated with `key`, if present.
    fn get_secret(&self, key: &str) -> CoreResult<Option<String>>;
    /// Lists all stored secret keys with masked previews (`sk-••••••••9a1f`) safe for UI responses.
    fn list_masked_secrets(&self) -> CoreResult<Vec<MaskedSecret>>;
    /// Permanently removes a secret from the vault.
    fn delete_secret(&self, key: &str) -> CoreResult<bool>;
}

/// Persistence port for scheduled [`CronJobSpec`] missions.
pub trait CronRepositoryPort: Send + Sync {
    /// Lists all registered cron specifications ordered from newest to oldest.
    fn list_jobs(&self) -> CoreResult<Vec<CronJobSpec>>;
    /// Retrieves a single cron specification by unique ID.
    fn get_job(&self, id: &str) -> CoreResult<Option<CronJobSpec>>;
    /// Inserts or updates a validated [`CronJobSpec`].
    fn save_job(&self, job: &CronJobSpec) -> CoreResult<()>;
    /// Deletes a cron specification by ID.
    fn delete_job(&self, id: &str) -> CoreResult<bool>;
}

/// Persistence port for Human-in-the-Loop [`ApprovalRequest`] items (`Orange` & `Red` gates).
pub trait ApprovalRepositoryPort: Send + Sync {
    /// Lists all pending, approved, and rejected requests ordered by creation timestamp.
    fn list_approvals(&self) -> CoreResult<Vec<ApprovalRequest>>;
    /// Fetches a single approval request by ID.
    fn get_approval(&self, id: &str) -> CoreResult<Option<ApprovalRequest>>;
    /// Persists a newly queued or transitioned [`ApprovalRequest`].
    fn save_approval(&self, request: &ApprovalRequest) -> CoreResult<()>;
}

/// Persistence port for token and USD spend accounting enforced by `CostGuard`.
pub trait UsageRepositoryPort: Send + Sync {
    /// Appends an immutable [`TokenUsageRecord`] to the ledger.
    fn record_usage(&self, record: &TokenUsageRecord) -> CoreResult<()>;
    /// Aggregates today's total spend, request count, and token count against `daily_limit_usd`.
    fn summarize_today(&self, daily_limit_usd: f64) -> CoreResult<UsageSummary>;
}

/// Persistence port for QR-paired mobile and remote client devices.
pub trait DeviceRepositoryPort: Send + Sync {
    /// Lists all paired devices (both active and revoked).
    fn list_devices(&self) -> CoreResult<Vec<PairedDevice>>;
    /// Persists a newly paired or updated [`PairedDevice`].
    fn save_device(&self, device: &PairedDevice) -> CoreResult<()>;
    /// Immediately revokes a device ID so subsequent JWT requests fail authentication.
    fn revoke_device(&self, id: &str) -> CoreResult<bool>;
    /// Returns `true` if and only if the device exists and has not been revoked.
    fn is_device_active(&self, id: &str) -> CoreResult<bool>;
}

/// Dynamic registry port for hot-reloadable ECC `SKILL.md` packs and `AGENT.md` personas.
pub trait SkillRegistryPort: Send + Sync {
    /// Lists all valid [`SkillDefinition`] packs sorted alphabetically by slug.
    fn list_skills(&self) -> CoreResult<Vec<SkillDefinition>>;
    /// Loads a single [`SkillDefinition`] by slug.
    fn get_skill(&self, slug: &str) -> CoreResult<Option<SkillDefinition>>;
    /// Creates or overwrites a `SKILL.md` pack on disk without recompiling Rust.
    fn upsert_skill(&self, skill: &SkillDefinition) -> CoreResult<()>;
    /// Lists all [`AgentProfile`] personas sorted alphabetically by slug.
    fn list_agents(&self) -> CoreResult<Vec<AgentProfile>>;
    /// Loads a single [`AgentProfile`] by slug.
    fn get_agent(&self, slug: &str) -> CoreResult<Option<AgentProfile>>;
}

/// Outbound notification port for HTML executive digests and alerts.
#[async_trait]
pub trait EmailNotifierPort: Send + Sync {
    /// Delivers a branded HTML report email to the configured recipient.
    async fn send_html_report(&self, subject: &str, html_body: &str) -> CoreResult<()>;
}

/// Persistence port for long-term hybrid RAG [`MemoryEntry`] records.
pub trait MemoryRepositoryPort: Send + Sync {
    /// Inserts or updates a [`MemoryEntry`] in persistent storage.
    fn save_memory(&self, entry: &MemoryEntry) -> CoreResult<()>;
    /// Lists all stored memories ordered from newest to oldest.
    fn list_memories(&self) -> CoreResult<Vec<MemoryEntry>>;
    /// Deletes a memory entry by unique ID.
    fn delete_memory(&self, id: &str) -> CoreResult<bool>;
}

/// Persistence port for persistent Cron execution audit records.
pub trait CronRunRepositoryPort: Send + Sync {
    /// Appends an immutable [`CronRunRecord`] to the audit history.
    fn record_cron_run(&self, run: &CronRunRecord) -> CoreResult<()>;
    /// Lists recent Cron executions ordered newest-first up to `limit`.
    fn list_cron_runs(&self, limit: usize) -> CoreResult<Vec<CronRunRecord>>;
}

/// Outbound push notification port (Telegram Bot, Discord/Slack/ntfy Webhooks, etc.).
#[async_trait]
pub trait AlertChannelPort: Send + Sync {
    /// Canonical identifier of the delivery channel (`"telegram"`, `"webhook"`, `"multi_channel"`).
    fn channel_name(&self) -> &'static str;
    /// Delivers a concise alert notification.
    async fn send_alert(&self, title: &str, body: &str) -> CoreResult<()>;
}

/// Outbound Second Brain retrieval port injected into autonomous agents and crons.
#[async_trait]
pub trait RagContextProviderPort: Send + Sync {
    /// Retrieves formatted long-term knowledge context matching `query`.
    async fn retrieve_context(&self, query: &str, limit: usize) -> CoreResult<Option<String>>;
}

/// Persistence port for cross-device [`ChatSession`] threads.
pub trait ChatSessionRepositoryPort: Send + Sync {
    /// Lists saved conversations ordered newest-first.
    fn list_chat_sessions(&self) -> CoreResult<Vec<ChatSessionSummary>>;
    /// Loads a full [`ChatSession`] by unique ID.
    fn get_chat_session(&self, id: &str) -> CoreResult<Option<ChatSession>>;
    /// Inserts or updates a [`ChatSession`].
    fn save_chat_session(&self, session: &ChatSession) -> CoreResult<()>;
    /// Deletes a conversation by ID.
    fn delete_chat_session(&self, id: &str) -> CoreResult<bool>;
}

/// Hook allowing [`CronJobSpec`] runs to invoke concrete domain pipelines before falling back to LLM prompts.
#[async_trait]
pub trait CronActionExecutorPort: Send + Sync {
    /// Returns `Ok(Some(summary))` when a specialized domain pipeline handled the Cron job, or `Ok(None)` to use the default LLM flow.
    async fn try_execute_pipeline(&self, job: &CronJobSpec) -> CoreResult<Option<String>>;
}

/// Persistence port for external [`McpServerConfig`] endpoints.
pub trait McpServerRepositoryPort: Send + Sync {
    /// Lists all configured external MCP servers ordered newest-first.
    fn list_mcp_servers(&self) -> CoreResult<Vec<McpServerConfig>>;
    /// Loads a single [`McpServerConfig`] by unique ID.
    fn get_mcp_server(&self, id: &str) -> CoreResult<Option<McpServerConfig>>;
    /// Inserts or updates a validated [`McpServerConfig`].
    fn save_mcp_server(&self, server: &McpServerConfig) -> CoreResult<()>;
    /// Deletes an MCP server entry by unique ID.
    fn delete_mcp_server(&self, id: &str) -> CoreResult<bool>;
}

/// Persistence port for multi-agent [`WorkflowRunRecord`] executions.
pub trait WorkflowRunRepositoryPort: Send + Sync {
    /// Lists recent workflow runs ordered newest-first, capped by `limit`.
    fn list_workflow_runs(&self, limit: usize) -> CoreResult<Vec<WorkflowRunRecord>>;
    /// Loads a single [`WorkflowRunRecord`] by unique `run_id`.
    fn get_workflow_run(&self, run_id: &str) -> CoreResult<Option<WorkflowRunRecord>>;
    /// Inserts or updates a [`WorkflowRunRecord`] snapshot.
    fn save_workflow_run(&self, record: &WorkflowRunRecord) -> CoreResult<()>;
}

/// Outbound execution port for sandboxed ReAct agent tool invocations.
#[async_trait]
pub trait AgentToolExecutorPort: Send + Sync {
    /// Executes a named tool with raw JSON arguments and returns a textual observation.
    async fn execute_tool(&self, tool_name: &str, arguments_json: &str) -> CoreResult<String>;
    /// Lists the canonical tool names exposed to ReAct agents.
    fn available_tools(&self) -> Vec<&'static str>;
}
