use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use andando_coder::extract_markdown_file_artifacts;
use andando_core::{
    ActionKind, AgentProfile, ApprovalRepositoryPort, ApprovalRequest, ApprovalStatus,
    ChatMessageRecord, ChatSession, ChatSessionRepositoryPort, ChatTurn, CompletionRequest,
    CoreError, CronJobSpec, CronRepositoryPort, DeviceRepositoryPort, EmailNotifierPort,
    MaskedSecret, ModelProviderId, PairedDevice, ProviderHealth, RoutingPreference,
    SecretVaultPort, ServerMode, SkillDefinition, SkillRegistryPort, UsageRepositoryPort,
    UsageSummary,
};
use andando_notifier::SystemEvent;

use crate::envelope::{ApiEnvelope, ApiError, ApiResult};
use crate::state::SharedState;

#[derive(Debug, Serialize)]
pub struct HealthSnapshotDto {
    pub app: &'static str,
    pub version: &'static str,
    pub mode: ServerMode,
    pub providers: Vec<ProviderHealth>,
    pub usage: UsageSummary,
    pub pending_approvals: usize,
    pub active_crons: usize,
}

pub async fn get_health(State(state): State<SharedState>) -> ApiResult<HealthSnapshotDto> {
    let providers = state.router.health_snapshot().await;
    let usage = state
        .store
        .summarize_today(state.router.daily_budget_usd())?;
    let pending_approvals = state
        .store
        .list_approvals()?
        .into_iter()
        .filter(|a| a.status == ApprovalStatus::Pending)
        .count();
    let active_crons = state
        .store
        .list_jobs()?
        .into_iter()
        .filter(|c| c.enabled)
        .count();

    Ok(ApiEnvelope::ok(HealthSnapshotDto {
        app: "andando",
        version: env!("CARGO_PKG_VERSION"),
        mode: state.mode,
        providers,
        usage,
        pending_approvals,
        active_crons,
    }))
}

pub async fn get_usage_summary(State(state): State<SharedState>) -> ApiResult<UsageSummary> {
    let summary = state
        .store
        .summarize_today(state.router.daily_budget_usd())?;
    Ok(ApiEnvelope::ok(summary))
}

pub async fn list_skills(State(state): State<SharedState>) -> ApiResult<Vec<SkillDefinition>> {
    Ok(ApiEnvelope::ok(state.skills.list_skills()?))
}

pub async fn upsert_skill(
    State(state): State<SharedState>,
    Json(skill): Json<SkillDefinition>,
) -> ApiResult<SkillDefinition> {
    state.skills.upsert_skill(&skill)?;
    let saved = state
        .skills
        .get_skill(&skill.slug)?
        .ok_or_else(|| CoreError::NotFound("saved skill missing".into()))?;
    Ok(ApiEnvelope::ok(saved))
}

pub async fn list_agents(State(state): State<SharedState>) -> ApiResult<Vec<AgentProfile>> {
    Ok(ApiEnvelope::ok(state.skills.list_agents()?))
}

#[derive(Debug, Deserialize)]
pub struct ChatExecuteDto {
    pub agent_slug: String,
    #[serde(default)]
    pub extra_skill_slugs: Vec<String>,
    #[serde(default)]
    pub history: Vec<ChatTurn>,
    pub prompt: String,
    #[serde(default = "default_auto_mode")]
    pub routing_mode: String,
    #[serde(default)]
    pub expect_json: bool,
    /// Optional target directory where fenced `filepath:...` blocks are written on disk.
    #[serde(default)]
    pub workspace_dir: Option<String>,
    /// Optional client correlation ID enabling real-time WebSocket token streaming (`AgentTokenDelta`).
    #[serde(default)]
    pub stream_id: Option<String>,
    /// Optional persistent conversation ID; creates a new saved SQLite session when omitted.
    #[serde(default)]
    pub session_id: Option<String>,
}

fn default_auto_mode() -> String {
    "auto".to_string()
}

#[derive(Debug, Serialize)]
pub struct ChatExecuteResponseDto {
    pub session_id: String,
    pub provider: ModelProviderId,
    pub model: String,
    pub content: String,
    pub reasoning_content: Option<String>,
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub estimated_cost_usd: f64,
    pub latency_ms: u64,
    pub applied_skills: Vec<String>,
    pub resolved_workspace_dir: Option<String>,
    pub written_files: Vec<String>,
}

pub async fn execute_chat(
    State(state): State<SharedState>,
    Json(req): Json<ChatExecuteDto>,
) -> ApiResult<ChatExecuteResponseDto> {
    if req.prompt.trim().is_empty() {
        return Err(ApiError(CoreError::Validation(
            "prompt cannot be empty".into(),
        )));
    }

    let (agent, applied_skills, mut system_prompt) = state
        .skills
        .compose_agent_prompt(&req.agent_slug, &req.extra_skill_slugs)?;

    let session = match req
        .session_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(sid) => match state.store.get_chat_session(sid)? {
            Some(existing) => existing,
            None => ChatSession::new(&req.prompt, &agent.slug),
        },
        None => ChatSession::new(&req.prompt, &agent.slug),
    };

    let effective_history: Vec<ChatTurn> = if req.history.is_empty() && !session.messages.is_empty()
    {
        let start = session.messages.len().saturating_sub(16);
        session.messages[start..]
            .iter()
            .map(|m| ChatTurn {
                role: m.role.clone(),
                content: m.content.clone(),
            })
            .collect()
    } else {
        req.history
    };

    if let Ok(Some(rag_block)) = state.memory.build_rag_context(&req.prompt, 4).await {
        system_prompt.push_str(&rag_block);
    }

    let clean_ws_dir = req
        .workspace_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    if let Some(ref dir_str) = clean_ws_dir {
        if let Some(repo_ctx) =
            crate::phase4_routes::inspect_existing_workspace_context(std::path::Path::new(dir_str))
        {
            system_prompt.push_str(&repo_ctx);
        }
    }

    if clean_ws_dir.is_some() && !req.expect_json {
        system_prompt.push_str(
            "\n\n[FILE GENERATION CONTRACT]\n\
             Whenever the user asks you to create code, configurations, Dockerfiles, Terraform, \
             or CI/CD pipelines (e.g. GitHub Actions, AWS ECS/Lambda/CDK), emit EVERY file as a \
             complete fenced code block with its relative path in the fence header using \
             `filepath:<relative/path>`, for example:\n\
             ```yaml filepath:.github/workflows/deploy-aws.yml\n\
             ...\n\
             ```\n\
             Andando will automatically materialize each `filepath:` block onto the user's disk.\n",
        );
    }

    let routing = match req.routing_mode.as_str() {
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
    };

    let history_chars: usize = effective_history.iter().map(|h| h.content.len()).sum();
    let completion = state
        .router
        .execute(&CompletionRequest {
            system_prompt,
            history: effective_history,
            user_prompt: req.prompt.clone(),
            intent: agent.default_intent,
            routing,
            expect_json: req.expect_json,
            temperature: 0.2,
            estimated_context_tokens: ((system_prompt_len(&req.prompt) + history_chars) / 3) + 1024,
            stream_id: req.stream_id,
        })
        .await?;

    let mut written_files = Vec::new();
    let mut resolved_workspace_dir = None;

    if let Some(ref dir_str) = clean_ws_dir {
        let extracted = extract_markdown_file_artifacts(&completion.content);
        if !extracted.is_empty() {
            let paths = state
                .workspace_verifier
                .materialize_artifacts(dir_str, &extracted)?;
            if let Ok(canon) = std::path::Path::new(dir_str).canonicalize() {
                resolved_workspace_dir = Some(canon.display().to_string());
            } else {
                resolved_workspace_dir = Some(dir_str.clone());
            }
            written_files = extracted
                .into_iter()
                .take(paths.len())
                .map(|a| a.relative_path)
                .collect();
        }
    }

    let user_turn_msg = ChatMessageRecord {
        id: Uuid::new_v4().to_string(),
        role: "user".into(),
        content: req.prompt,
        model: None,
        reasoning_content: None,
        tokens: 0,
        cost_usd: 0.0,
        latency_ms: 0,
        workspace_dir: None,
        written_files: Vec::new(),
        created_at: Utc::now(),
    };
    let assistant_turn_msg = ChatMessageRecord {
        id: Uuid::new_v4().to_string(),
        role: "assistant".into(),
        content: completion.content.clone(),
        model: Some(completion.model.clone()),
        reasoning_content: completion.reasoning_content.clone(),
        tokens: completion.prompt_tokens + completion.completion_tokens,
        cost_usd: completion.estimated_cost_usd,
        latency_ms: completion.latency_ms,
        workspace_dir: resolved_workspace_dir.clone(),
        written_files: written_files.clone(),
        created_at: Utc::now(),
    };
    let updated_session = session.with_appended_messages(vec![user_turn_msg, assistant_turn_msg]);
    state.store.save_chat_session(&updated_session)?;

    state.events.publish(SystemEvent::AgentCompleted {
        agent_slug: agent.slug,
        model: completion.model.clone(),
        timestamp: Utc::now(),
    });

    Ok(ApiEnvelope::ok(ChatExecuteResponseDto {
        session_id: updated_session.id,
        provider: completion.provider,
        model: completion.model,
        content: completion.content,
        reasoning_content: completion.reasoning_content,
        prompt_tokens: completion.prompt_tokens,
        completion_tokens: completion.completion_tokens,
        estimated_cost_usd: completion.estimated_cost_usd,
        latency_ms: completion.latency_ms,
        applied_skills,
        resolved_workspace_dir,
        written_files,
    }))
}

const fn system_prompt_len(s: &str) -> usize {
    s.len()
}

#[derive(Debug, Deserialize)]
pub struct CreateCronDto {
    pub name: String,
    pub cron_expression: String,
    pub agent_slug: String,
    pub action_kind: ActionKind,
    pub prompt_payload: String,
    pub send_email_report: bool,
}

pub async fn list_crons(State(state): State<SharedState>) -> ApiResult<Vec<CronJobSpec>> {
    Ok(ApiEnvelope::ok(state.store.list_jobs()?))
}

pub async fn create_cron(
    State(state): State<SharedState>,
    Json(input): Json<CreateCronDto>,
) -> ApiResult<CronJobSpec> {
    let spec = CronJobSpec::new(
        input.name,
        input.cron_expression,
        input.agent_slug,
        input.action_kind,
        input.prompt_payload,
        input.send_email_report,
    )?;
    let saved = state.scheduler.register_job(spec)?;
    Ok(ApiEnvelope::ok(saved))
}

#[derive(Debug, Deserialize)]
pub struct ToggleCronDto {
    pub enabled: bool,
}

pub async fn toggle_cron(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(input): Json<ToggleCronDto>,
) -> ApiResult<CronJobSpec> {
    let job = state
        .store
        .get_job(&id)?
        .ok_or_else(|| CoreError::NotFound(format!("cron '{id}' not found")))?;
    let updated = job.with_enabled(input.enabled);
    state.store.save_job(&updated)?;
    Ok(ApiEnvelope::ok(updated))
}

#[derive(Debug, Serialize)]
pub struct TriggerCronResponseDto {
    pub outcome: String,
}

pub async fn trigger_cron_now(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> ApiResult<TriggerCronResponseDto> {
    let job_name = state
        .store
        .get_job(&id)?
        .map(|j| j.name)
        .unwrap_or_else(|| id.clone());
    let outcome = state.scheduler.dispatch_job(&id).await?;
    let status = match &outcome {
        andando_scheduler::CronDispatchOutcome::ExecutedAuto { .. } => "executed_auto",
        andando_scheduler::CronDispatchOutcome::QueuedForApproval { .. } => "queued_for_approval",
    };
    state.events.publish(SystemEvent::CronExecuted {
        job_id: id,
        job_name,
        status: status.to_string(),
        timestamp: Utc::now(),
    });
    let summary = serde_json::to_string(&outcome).unwrap_or_else(|_| "completed".into());
    Ok(ApiEnvelope::ok(TriggerCronResponseDto { outcome: summary }))
}

pub async fn list_approvals(State(state): State<SharedState>) -> ApiResult<Vec<ApprovalRequest>> {
    Ok(ApiEnvelope::ok(state.store.list_approvals()?))
}

#[derive(Debug, Deserialize)]
pub struct ApprovalDecisionDto {
    pub approve: bool,
    pub note: Option<String>,
    #[serde(default)]
    pub double_confirmed: bool,
    /// When `true` on approval, immediately dispatches the underlying GitHub PR, LinkedIn post, or SSH command.
    #[serde(default)]
    pub auto_execute: bool,
}

pub async fn decide_approval(
    State(state): State<SharedState>,
    Path(id): Path<String>,
    Json(input): Json<ApprovalDecisionDto>,
) -> ApiResult<ApprovalRequest> {
    let current = state
        .store
        .get_approval(&id)?
        .ok_or_else(|| CoreError::NotFound(format!("approval '{id}' not found")))?;

    let mut next = if input.approve {
        current.approve(input.note, input.double_confirmed)?
    } else {
        current.reject(input.note)?
    };
    state.store.save_approval(&next)?;

    if input.approve && input.auto_execute {
        let receipt = dispatch_approved_action(&state, &id, &next).await;
        if let Some(extra) = receipt {
            let combined_note = match next.decision_note.as_deref().map(str::trim) {
                Some(existing) if !existing.is_empty() => format!("{existing} | {extra}"),
                _ => extra,
            };
            next = ApprovalRequest {
                decision_note: Some(combined_note),
                ..next
            };
            state.store.save_approval(&next)?;
        }
    }

    state.events.publish(SystemEvent::ApprovalDecided {
        approval_id: next.id.clone(),
        approved: input.approve,
        timestamp: Utc::now(),
    });

    Ok(ApiEnvelope::ok(next))
}

pub(crate) async fn dispatch_approved_action(
    state: &SharedState,
    approval_id: &str,
    request: &ApprovalRequest,
) -> Option<String> {
    match request.action_kind {
        ActionKind::OpenGitHubPr => match state
            .github
            .execute_approved_pull_request(approval_id)
            .await
        {
            Ok(pr) => Some(format!(
                "[Auto-executed] Opened GitHub PR #{}: {}",
                pr.number, pr.html_url
            )),
            Err(err) => Some(format!(
                "[Standby] Approved; auto-execution deferred ({err})"
            )),
        },
        ActionKind::PublishLinkedIn => match state
            .linkedin_publisher
            .publish_approved_post(approval_id)
            .await
        {
            Ok(out) => Some(format!(
                "[Auto-executed] Published LinkedIn post ({})",
                out.post_urn
            )),
            Err(err) => Some(format!(
                "[Standby] Approved; auto-execution deferred ({err})"
            )),
        },
        ActionKind::SshRestartService | ActionKind::SshSystemMutation => {
            match state
                .vps_operator
                .execute_approved_command(approval_id)
                .await
            {
                Ok(andando_devops::VpsCommandOutcome::ExecutedAuto { exit_code, .. }) => Some(
                    format!("[Auto-executed] Remote SSH command exited with code {exit_code}"),
                ),
                Ok(_) => Some("[Auto-executed] Remote SSH command dispatched".to_string()),
                Err(err) => Some(format!(
                    "[Standby] Approved; auto-execution deferred ({err})"
                )),
            }
        }
        ActionKind::SendProspectEmail | ActionKind::SubmitJobApplication => {
            let escaped_preview = request
                .payload_preview
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            let html = format!("<pre style=\"white-space:pre-wrap;\">{escaped_preview}</pre>");
            match state
                .mailer
                .send_html_report(&format!("[Approved Outreach] {}", request.title), &html)
                .await
            {
                Ok(()) => {
                    Some("[Auto-executed] Dispatched approved outreach draft via SMTP".to_string())
                }
                Err(err) => Some(format!(
                    "[Standby] Approved; SMTP delivery deferred ({err})"
                )),
            }
        }
        _ => None,
    }
}

#[derive(Debug, Deserialize)]
pub struct PutSecretDto {
    pub key: String,
    pub value: String,
}

pub async fn list_secrets(State(state): State<SharedState>) -> ApiResult<Vec<MaskedSecret>> {
    Ok(ApiEnvelope::ok(state.store.list_masked_secrets()?))
}

pub async fn save_secret(
    State(state): State<SharedState>,
    Json(input): Json<PutSecretDto>,
) -> ApiResult<MaskedSecret> {
    Ok(ApiEnvelope::ok(
        state.store.put_secret(&input.key, &input.value)?,
    ))
}

#[derive(Debug, Serialize)]
pub struct DeletedFlagDto {
    pub deleted: bool,
}

pub async fn delete_secret(
    State(state): State<SharedState>,
    Path(key): Path<String>,
) -> ApiResult<DeletedFlagDto> {
    Ok(ApiEnvelope::ok(DeletedFlagDto {
        deleted: state.store.delete_secret(&key)?,
    }))
}

#[derive(Debug, Serialize)]
pub struct PairingInitDto {
    pub pairing_code: String,
    pub qr_payload: String,
    pub expires_in_seconds: u64,
}

pub async fn init_pairing(State(state): State<SharedState>) -> ApiResult<PairingInitDto> {
    let (code, ttl) = state.pairing.issue_pairing_code()?;
    let qr_payload = format!(
        "andando://pair?endpoint={}&code={code}",
        state.public_base_url
    );
    Ok(ApiEnvelope::ok(PairingInitDto {
        pairing_code: code,
        qr_payload,
        expires_in_seconds: ttl,
    }))
}

#[derive(Debug, Deserialize)]
pub struct PairingExchangeDto {
    pub pairing_code: String,
    pub device_name: String,
    pub platform: String,
}

#[derive(Debug, Serialize)]
pub struct PairingExchangeResponseDto {
    pub token: String,
    pub device: PairedDevice,
}

pub async fn exchange_pairing(
    State(state): State<SharedState>,
    Json(input): Json<PairingExchangeDto>,
) -> ApiResult<PairingExchangeResponseDto> {
    let (token, device) = state.pairing.exchange_code_for_jwt(
        &input.pairing_code,
        &input.device_name,
        &input.platform,
        state.store.as_ref(),
    )?;
    Ok(ApiEnvelope::ok(PairingExchangeResponseDto {
        token,
        device,
    }))
}

pub async fn list_devices(State(state): State<SharedState>) -> ApiResult<Vec<PairedDevice>> {
    Ok(ApiEnvelope::ok(state.store.list_devices()?))
}

#[derive(Debug, Serialize)]
pub struct RevokedFlagDto {
    pub revoked: bool,
}

pub async fn revoke_device(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> ApiResult<RevokedFlagDto> {
    Ok(ApiEnvelope::ok(RevokedFlagDto {
        revoked: state.store.revoke_device(&id)?,
    }))
}

pub async fn ws_events(
    ws: WebSocketUpgrade,
    State(state): State<SharedState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| stream_events_to_ws(socket, state))
}

async fn stream_events_to_ws(mut socket: WebSocket, state: SharedState) {
    let mut rx = state.events.subscribe();
    while let Ok(event) = rx.recv().await {
        if let Ok(json) = serde_json::to_string(&event) {
            if socket.send(WsMessage::Text(json)).await.is_err() {
                break;
            }
        }
    }
}
