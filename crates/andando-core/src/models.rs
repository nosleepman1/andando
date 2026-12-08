use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{CoreError, CoreResult};
use crate::safety::{ActionKind, AutonomyTier};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerMode {
    Local,
    RemoteVps,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelProviderId {
    DeepSeek,
    Gemini,
    Ollama,
}

impl ModelProviderId {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DeepSeek => "deepseek",
            Self::Gemini => "gemini",
            Self::Ollama => "ollama",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskIntent {
    ArchitecturePlan,
    CodeImplementation,
    EditorialWriting,
    LargeContextAnalysis,
    LocalFastTriage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum RoutingPreference {
    Auto,
    Pinned {
        provider: ModelProviderId,
        model: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatTurn {
    /// Message role (`"user"` or `"assistant"`).
    pub role: String,
    /// Message text content.
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletionRequest {
    pub system_prompt: String,
    #[serde(default)]
    pub history: Vec<ChatTurn>,
    pub user_prompt: String,
    pub intent: TaskIntent,
    pub routing: RoutingPreference,
    pub expect_json: bool,
    pub temperature: f32,
    pub estimated_context_tokens: usize,
    #[serde(default)]
    pub stream_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletionResponse {
    pub provider: ModelProviderId,
    pub model: String,
    pub content: String,
    pub reasoning_content: Option<String>,
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub estimated_cost_usd: f64,
    pub latency_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderHealth {
    pub provider: ModelProviderId,
    pub configured: bool,
    pub reachable: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenUsageRecord {
    pub id: String,
    pub provider: ModelProviderId,
    pub model: String,
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub cost_usd: f64,
    pub recorded_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageSummary {
    pub today_cost_usd: f64,
    pub daily_limit_usd: f64,
    pub total_requests_today: u64,
    pub total_tokens_today: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillDefinition {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub tags: Vec<String>,
    pub default_tier: AutonomyTier,
    pub instructions_markdown: String,
}

impl SkillDefinition {
    pub fn new(
        slug: impl Into<String>,
        name: impl Into<String>,
        description: impl Into<String>,
        tags: Vec<String>,
        default_tier: AutonomyTier,
        instructions_markdown: impl Into<String>,
    ) -> CoreResult<Self> {
        let slug = slug.into().trim().to_lowercase();
        let name = name.into().trim().to_string();
        let instructions_markdown = instructions_markdown.into();
        if slug.is_empty() || slug.contains("..") || slug.contains('/') || slug.contains('\\') {
            return Err(CoreError::Validation(
                "skill slug must be a safe non-empty identifier".to_string(),
            ));
        }
        if name.is_empty() {
            return Err(CoreError::Validation(
                "skill name must not be empty".to_string(),
            ));
        }
        if instructions_markdown.trim().is_empty() {
            return Err(CoreError::Validation(
                "skill instructions must not be empty".to_string(),
            ));
        }
        Ok(Self {
            slug,
            name,
            description: description.into().trim().to_string(),
            tags,
            default_tier,
            instructions_markdown,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentProfile {
    pub slug: String,
    pub name: String,
    pub role: String,
    pub default_intent: TaskIntent,
    pub skill_slugs: Vec<String>,
    pub system_directive: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CronJobSpec {
    pub id: String,
    pub name: String,
    pub cron_expression: String,
    pub agent_slug: String,
    pub action_kind: ActionKind,
    pub prompt_payload: String,
    pub send_email_report: bool,
    pub enabled: bool,
    pub last_run_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl CronJobSpec {
    pub fn new(
        name: impl Into<String>,
        cron_expression: impl Into<String>,
        agent_slug: impl Into<String>,
        action_kind: ActionKind,
        prompt_payload: impl Into<String>,
        send_email_report: bool,
    ) -> CoreResult<Self> {
        let name = name.into().trim().to_string();
        let cron_expression = cron_expression.into().trim().to_string();
        let prompt_payload = prompt_payload.into().trim().to_string();
        if name.is_empty() {
            return Err(CoreError::Validation(
                "cron job name cannot be empty".into(),
            ));
        }
        if cron_expression.split_whitespace().count() < 5 {
            return Err(CoreError::Validation(
                "cron expression must have at least 5 fields".into(),
            ));
        }
        if prompt_payload.is_empty() {
            return Err(CoreError::Validation(
                "cron prompt payload cannot be empty".into(),
            ));
        }
        Ok(Self {
            id: Uuid::new_v4().to_string(),
            name,
            cron_expression,
            agent_slug: agent_slug.into().trim().to_string(),
            action_kind,
            prompt_payload,
            send_email_report,
            enabled: true,
            last_run_at: None,
            created_at: Utc::now(),
        })
    }

    #[must_use]
    pub fn with_enabled(&self, enabled: bool) -> Self {
        Self {
            enabled,
            ..self.clone()
        }
    }

    #[must_use]
    pub fn with_recorded_run(&self, timestamp: DateTime<Utc>) -> Self {
        Self {
            last_run_at: Some(timestamp),
            ..self.clone()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalStatus {
    Pending,
    Approved,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRequest {
    pub id: String,
    pub title: String,
    pub agent_slug: String,
    pub action_kind: ActionKind,
    pub tier: AutonomyTier,
    pub payload_preview: String,
    pub status: ApprovalStatus,
    pub decision_note: Option<String>,
    pub created_at: DateTime<Utc>,
    pub decided_at: Option<DateTime<Utc>>,
}

impl ApprovalRequest {
    #[must_use]
    pub fn new_pending(
        title: impl Into<String>,
        agent_slug: impl Into<String>,
        action_kind: ActionKind,
        tier: AutonomyTier,
        payload_preview: impl Into<String>,
    ) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            title: title.into(),
            agent_slug: agent_slug.into(),
            action_kind,
            tier,
            payload_preview: payload_preview.into(),
            status: ApprovalStatus::Pending,
            decision_note: None,
            created_at: Utc::now(),
            decided_at: None,
        }
    }

    /// Immutable transition to `Approved`. Enforces explicit justification for `RedRestricted`.
    pub fn approve(
        &self,
        confirmation_note: Option<String>,
        double_confirmed: bool,
    ) -> CoreResult<Self> {
        if self.status != ApprovalStatus::Pending {
            return Err(CoreError::InvalidStateTransition(
                "only pending approval requests can be approved".into(),
            ));
        }
        if self.tier == AutonomyTier::RedRestricted {
            let note_valid = confirmation_note
                .as_deref()
                .map(|s| s.trim().len() >= 8)
                .unwrap_or(false);
            if !double_confirmed || !note_valid {
                return Err(CoreError::Forbidden(
                    "red_restricted actions require double confirmation and a justification (>= 8 chars)".into(),
                ));
            }
        }
        Ok(Self {
            status: ApprovalStatus::Approved,
            decision_note: confirmation_note,
            decided_at: Some(Utc::now()),
            ..self.clone()
        })
    }

    /// Immutable transition to `Rejected`.
    pub fn reject(&self, reason: Option<String>) -> CoreResult<Self> {
        if self.status != ApprovalStatus::Pending {
            return Err(CoreError::InvalidStateTransition(
                "only pending approval requests can be rejected".into(),
            ));
        }
        Ok(Self {
            status: ApprovalStatus::Rejected,
            decision_note: reason,
            decided_at: Some(Utc::now()),
            ..self.clone()
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaskedSecret {
    pub key: String,
    pub masked_preview: String,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedDevice {
    pub id: String,
    pub device_name: String,
    pub platform: String,
    pub paired_at: DateTime<Utc>,
    pub revoked: bool,
}

/// Semantic category for entries stored in Andando's long-term Second Brain (`andando-memory`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryCategory {
    /// Operator CV, tech stack mastery, rates, and availability.
    ProfileCv,
    /// Writing tone, preferred phrasing, and anti-cliche editorial rules.
    BrandVoice,
    /// Architecture Decision Records (ADRs) and project conventions.
    ArchitectureDecision,
    /// Previously audited client domains or applied job URLs (prevents duplicate outreach).
    ProspectLedger,
    /// Indexed Markdown or documentation chunk from local folders.
    DocumentChunk,
    /// General persistent note.
    GeneralNote,
}

/// Immutable knowledge record persisted in SQLite with a dense embedding vector.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryEntry {
    pub id: String,
    pub category: MemoryCategory,
    pub title: String,
    pub content: String,
    pub tags: Vec<String>,
    pub embedding: Vec<f32>,
    pub created_at: DateTime<Utc>,
}

/// Ranked result returned by hybrid BM25 + vector cosine similarity search.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemorySearchHit {
    pub entry: MemoryEntry,
    pub score: f32,
}

/// Immutable audit record of an autonomous or manually triggered Cron execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CronRunRecord {
    pub id: String,
    pub job_id: String,
    pub job_name: String,
    pub agent_slug: String,
    pub action_kind: ActionKind,
    pub status: String,
    pub summary_preview: String,
    pub duration_ms: u64,
    pub ran_at: DateTime<Utc>,
}

impl CronRunRecord {
    /// Creates a new [`CronRunRecord`] safely bounding `summary_preview` to 500 characters.
    #[must_use]
    pub fn new(
        job_id: impl Into<String>,
        job_name: impl Into<String>,
        agent_slug: impl Into<String>,
        action_kind: ActionKind,
        status: impl Into<String>,
        summary: &str,
        duration_ms: u64,
    ) -> Self {
        let preview: String = summary.trim().chars().take(500).collect();
        Self {
            id: Uuid::new_v4().to_string(),
            job_id: job_id.into(),
            job_name: job_name.into(),
            agent_slug: agent_slug.into(),
            action_kind,
            status: status.into(),
            summary_preview: preview,
            duration_ms,
            ran_at: Utc::now(),
        }
    }
}

/// Persistent message turn inside a [`ChatSession`] synchronized across Desktop and Mobile PWA.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatMessageRecord {
    pub id: String,
    pub role: String,
    pub content: String,
    pub model: Option<String>,
    pub reasoning_content: Option<String>,
    pub tokens: u32,
    pub cost_usd: f64,
    pub latency_ms: u64,
    pub workspace_dir: Option<String>,
    pub written_files: Vec<String>,
    pub created_at: DateTime<Utc>,
}

/// Persistent multi-turn conversation stored in SQLite for PC ↔ Mobile continuity and RAG archiving.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatSession {
    pub id: String,
    pub title: String,
    pub agent_slug: String,
    pub messages: Vec<ChatMessageRecord>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl ChatSession {
    /// Creates a new empty [`ChatSession`], trimming and bounding the title to 80 characters.
    #[must_use]
    pub fn new(title: impl Into<String>, agent_slug: impl Into<String>) -> Self {
        let raw_title = title.into();
        let trimmed = raw_title.trim();
        let bounded: String = if trimmed.is_empty() {
            "New Conversation".to_string()
        } else {
            trimmed.chars().take(80).collect()
        };
        let now = Utc::now();
        Self {
            id: Uuid::new_v4().to_string(),
            title: bounded,
            agent_slug: agent_slug.into(),
            messages: Vec::new(),
            created_at: now,
            updated_at: now,
        }
    }

    /// Returns a new immutable [`ChatSession`] with `additional` messages appended.
    #[must_use]
    pub fn with_appended_messages(&self, mut additional: Vec<ChatMessageRecord>) -> Self {
        let mut next_messages = self.messages.clone();
        next_messages.append(&mut additional);
        Self {
            messages: next_messages,
            updated_at: Utc::now(),
            ..self.clone()
        }
    }
}

/// Lightweight projection of a [`ChatSession`] used to list saved conversations in the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatSessionSummary {
    pub id: String,
    pub title: String,
    pub agent_slug: String,
    pub message_count: usize,
    pub updated_at: DateTime<Utc>,
}

/// Configuration for an external Model Context Protocol (MCP) HTTP server connected to Andando.
///
/// Any authentication token is referenced indirectly via [`Self::auth_secret_key`] inside
/// [`crate::ports::SecretVaultPort`] rather than stored in plaintext.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServerConfig {
    pub id: String,
    pub name: String,
    pub endpoint_url: String,
    pub auth_secret_key: Option<String>,
    pub enabled: bool,
    pub created_at: DateTime<Utc>,
}

impl McpServerConfig {
    /// Validates and constructs an [`McpServerConfig`] referencing an optional vault secret key.
    pub fn new(
        name: impl Into<String>,
        endpoint_url: impl Into<String>,
        auth_secret_key: Option<String>,
    ) -> CoreResult<Self> {
        let name = name.into().trim().to_string();
        let endpoint_url = endpoint_url.into().trim().to_string();
        if name.is_empty() {
            return Err(CoreError::Validation(
                "MCP server name cannot be empty".into(),
            ));
        }
        if !endpoint_url.starts_with("http://") && !endpoint_url.starts_with("https://") {
            return Err(CoreError::Validation(
                "MCP endpoint_url must begin with http:// or https://".into(),
            ));
        }
        let clean_secret_key = auth_secret_key
            .map(|k| k.trim().to_uppercase())
            .filter(|k| !k.is_empty());

        Ok(Self {
            id: Uuid::new_v4().to_string(),
            name,
            endpoint_url,
            auth_secret_key: clean_secret_key,
            enabled: true,
            created_at: Utc::now(),
        })
    }

    /// Returns a new immutable [`McpServerConfig`] with updated `enabled` state.
    #[must_use]
    pub fn with_enabled(&self, enabled: bool) -> Self {
        Self {
            enabled,
            ..self.clone()
        }
    }
}

/// Execution lifecycle status of a multi-agent workflow run or individual DAG step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowStatus {
    /// Queued and waiting for upstream dependencies.
    Pending,
    /// Actively executing across a DAG wave or ReAct loop.
    Running,
    /// Halted pending human confirmation in the 3-tier safety approval queue.
    PausedApproval,
    /// Finished successfully with outputs persisted.
    Completed,
    /// Aborted due to validation, guardrail, or downstream execution failure.
    Failed,
}

impl WorkflowStatus {
    /// Returns the canonical snake-case string representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::PausedApproval => "paused_approval",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }
}

/// Declarative definition of a single DAG step inside a [`WorkflowSpec`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowStepSpec {
    /// Unique identifier within the workflow DAG (referenced by `depends_on` and `{{prev.<step_id>}}`).
    pub step_id: String,
    /// Human-readable title displayed in the UI and progress stream.
    pub title: String,
    /// Agent profile slug responsible for executing this step.
    pub agent_slug: String,
    /// Prompt template supporting `{{input}}` and `{{prev.<step_id>}}` placeholders.
    pub prompt_template: String,
    /// Step identifiers that must complete before this step is scheduled.
    pub depends_on: Vec<String>,
    /// Safety classification governing whether the step runs autonomously or queues for approval.
    pub action_kind: ActionKind,
    /// Maximum ReAct reasoning-and-tool iterations allowed for this step (clamped `1..=8`).
    pub max_react_steps: u8,
}

/// Immutable specification of a multi-agent DAG workflow template or custom pipeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowSpec {
    /// Stable workflow template or definition identifier.
    pub id: String,
    /// Display name of the workflow.
    pub name: String,
    /// Concise summary of what the workflow produces.
    pub description: String,
    /// Ordered or dependency-linked DAG nodes.
    pub steps: Vec<WorkflowStepSpec>,
}

/// Trace record of a single ReAct tool invocation and its sandboxed observation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCallTrace {
    /// Zero- or one-based ReAct iteration index in which the tool was invoked.
    pub step_index: u8,
    /// Canonical tool identifier invoked by the agent.
    pub tool_name: String,
    /// Raw JSON string passed as tool arguments.
    pub arguments_json: String,
    /// Observation returned by the tool executor (truncated safely when large).
    pub observation: String,
    /// Wall-clock tool execution time in milliseconds.
    pub duration_ms: u64,
}

/// Persisted outcome of a single DAG step within a [`WorkflowRunRecord`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowStepResult {
    /// Step identifier matching [`WorkflowStepSpec::step_id`].
    pub step_id: String,
    /// Agent slug that executed or queued the step.
    pub agent_slug: String,
    /// Final or current status of this step.
    pub status: WorkflowStatus,
    /// Final textual answer or failure/pause reason produced by this step.
    pub output: String,
    /// Provider identifier that served the final completion (e.g. `"deepseek"`).
    pub provider: String,
    /// Concrete model name used for the step.
    pub model: String,
    /// Total metered USD cost across all ReAct turns in this step.
    pub cost_usd: f64,
    /// Recorded ReAct tool calls and observations.
    pub tool_traces: Vec<ToolCallTrace>,
    /// Pending approval request ID if the step paused for human review.
    pub approval_id: Option<String>,
}

/// Persisted execution record for a multi-agent workflow run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowRunRecord {
    /// Unique workflow run identifier (UUID string).
    pub run_id: String,
    /// Identifier of the executed [`WorkflowSpec`].
    pub workflow_id: String,
    /// Human-readable workflow name at execution time.
    pub workflow_name: String,
    /// Overall lifecycle status of the workflow run.
    pub status: WorkflowStatus,
    /// Original user prompt or goal passed into the workflow.
    pub user_input: String,
    /// Per-step execution outcomes recorded so far.
    pub step_results: Vec<WorkflowStepResult>,
    /// Cumulative USD cost across all completed steps.
    pub total_cost_usd: f64,
    /// UTC timestamp when the run began.
    pub started_at: DateTime<Utc>,
    /// UTC timestamp when the run finished, failed, or paused.
    pub finished_at: Option<DateTime<Utc>>,
}

impl WorkflowRunRecord {
    /// Returns a new immutable [`WorkflowRunRecord`] with updated status, step results, total cost, and optional finish timestamp.
    #[must_use]
    pub fn with_progress(
        &self,
        status: WorkflowStatus,
        step_results: Vec<WorkflowStepResult>,
        total_cost_usd: f64,
        finished_at: Option<DateTime<Utc>>,
    ) -> Self {
        Self {
            status,
            step_results,
            total_cost_usd,
            finished_at,
            ..self.clone()
        }
    }
}
