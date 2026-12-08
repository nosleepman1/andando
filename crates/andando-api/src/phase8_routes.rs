//! Phase 8 HTTP handlers for Multi-Agent DAG Workflows and standalone ReAct execution.

use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;

use andando_core::{
    CoreError, ModelProviderId, RoutingPreference, WorkflowRunRecord, WorkflowRunRepositoryPort,
    WorkflowSpec,
};
use andando_workflows::{curated_workflow_templates, ReactAgentRunner, ReactExecutionResult};

use crate::envelope::{ApiEnvelope, ApiError, ApiResult};
use crate::state::SharedState;

fn default_routing_mode() -> String {
    "auto".into()
}

fn default_react_steps() -> u8 {
    4
}

fn parse_routing_mode(mode: &str) -> RoutingPreference {
    match mode {
        "deepseek_r1" => RoutingPreference::Pinned {
            provider: ModelProviderId::DeepSeek,
            model: "deepseek-reasoner".into(),
        },
        "deepseek_v3" => RoutingPreference::Pinned {
            provider: ModelProviderId::DeepSeek,
            model: "deepseek-chat".into(),
        },
        "gemini" => RoutingPreference::Pinned {
            provider: ModelProviderId::Gemini,
            model: "gemini-2.5-flash".into(),
        },
        "ollama" => RoutingPreference::Pinned {
            provider: ModelProviderId::Ollama,
            model: String::new(),
        },
        _ => RoutingPreference::Auto,
    }
}

/// Lists built-in curated multi-agent DAG workflow templates (`GET /api/v1/workflows`).
pub async fn list_workflow_templates() -> ApiResult<Vec<WorkflowSpec>> {
    Ok(ApiEnvelope::ok(curated_workflow_templates()))
}

/// Optional query parameters for `GET /api/v1/workflows/runs`.
#[derive(Debug, Deserialize)]
pub struct ListWorkflowRunsQuery {
    /// Maximum number of runs to return (clamped `1..=100`).
    #[serde(default)]
    pub limit: Option<usize>,
}

/// Lists recent multi-agent workflow executions from SQLite (`GET /api/v1/workflows/runs`).
pub async fn list_workflow_runs(
    State(state): State<SharedState>,
    Query(query): Query<ListWorkflowRunsQuery>,
) -> ApiResult<Vec<WorkflowRunRecord>> {
    let limit = query.limit.unwrap_or(25).clamp(1, 100);
    Ok(ApiEnvelope::ok(state.store.list_workflow_runs(limit)?))
}

/// Loads a single persisted workflow execution by ID (`GET /api/v1/workflows/runs/:id`).
pub async fn get_workflow_run(
    State(state): State<SharedState>,
    Path(run_id): Path<String>,
) -> ApiResult<WorkflowRunRecord> {
    let run = state.store.get_workflow_run(&run_id)?.ok_or_else(|| {
        ApiError(CoreError::NotFound(format!(
            "workflow run '{run_id}' not found"
        )))
    })?;
    Ok(ApiEnvelope::ok(run))
}

/// Request payload for `POST /api/v1/workflows/execute`.
#[derive(Debug, Deserialize)]
pub struct ExecuteWorkflowDto {
    /// Curated template ID (optional if `custom_spec` is provided).
    #[serde(default)]
    pub workflow_id: Option<String>,
    /// Custom user-defined DAG specification (overrides `workflow_id` when supplied).
    #[serde(default)]
    pub custom_spec: Option<WorkflowSpec>,
    /// Goal or task prompt injected into `{{input}}` across DAG steps.
    pub user_input: String,
    /// Optional model routing preference (`auto`, `deepseek_r1`, `deepseek_v3`, `gemini`, `ollama`).
    #[serde(default = "default_routing_mode")]
    pub routing_mode: String,
}

/// Executes a curated or custom multi-agent DAG workflow (`POST /api/v1/workflows/execute`).
pub async fn execute_workflow(
    State(state): State<SharedState>,
    Json(input): Json<ExecuteWorkflowDto>,
) -> ApiResult<WorkflowRunRecord> {
    let spec = if let Some(custom) = input.custom_spec {
        custom
    } else if let Some(ref wf_id) = input.workflow_id {
        curated_workflow_templates()
            .into_iter()
            .find(|w| w.id == wf_id.trim())
            .ok_or_else(|| {
                ApiError(CoreError::NotFound(format!(
                    "workflow template '{wf_id}' not found"
                )))
            })?
    } else {
        return Err(ApiError(CoreError::Validation(
            "either 'workflow_id' or 'custom_spec' must be provided".into(),
        )));
    };

    let record = state
        .workflow_orchestrator
        .execute_workflow(
            &spec,
            &input.user_input,
            parse_routing_mode(&input.routing_mode),
        )
        .await?;
    Ok(ApiEnvelope::ok(record))
}

/// Request payload for `POST /api/v1/agents/react`.
#[derive(Debug, Deserialize)]
pub struct ExecuteReactAgentDto {
    /// Target ECC agent profile slug (`architect`, `fullstack-coder`, `devops-vps-operator`, etc.).
    pub agent_slug: String,
    /// Task prompt executed inside a bounded ReAct tool loop.
    pub prompt: String,
    /// Maximum ReAct iterations (`1..=8`, defaults to `4`).
    #[serde(default = "default_react_steps")]
    pub max_steps: u8,
    /// Optional model routing preference (`auto`, `deepseek_r1`, `deepseek_v3`, `gemini`, `ollama`).
    #[serde(default = "default_routing_mode")]
    pub routing_mode: String,
}

/// Runs a standalone single-agent ReAct tool-calling loop (`POST /api/v1/agents/react`).
pub async fn execute_react_agent(
    State(state): State<SharedState>,
    Json(input): Json<ExecuteReactAgentDto>,
) -> ApiResult<ReactExecutionResult> {
    if input.prompt.trim().is_empty() {
        return Err(ApiError(CoreError::Validation(
            "ReAct prompt must not be empty".into(),
        )));
    }

    let (profile, _applied, mut system_prompt) =
        state.skills.compose_agent_prompt(&input.agent_slug, &[])?;
    if let Ok(Some(rag_block)) = state.memory.build_rag_context(&input.prompt, 4).await {
        system_prompt.push_str(&rag_block);
    }

    let result = ReactAgentRunner::new(state.router.clone(), state.agent_tools.clone())
        .run(
            &system_prompt,
            &input.prompt,
            profile.default_intent,
            parse_routing_mode(&input.routing_mode),
            input.max_steps,
        )
        .await?;

    Ok(ApiEnvelope::ok(result))
}
