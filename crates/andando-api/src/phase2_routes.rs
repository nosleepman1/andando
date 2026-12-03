//! Phase 2 HTTP handlers for the Polyglot Clean Architecture Coder and Guarded DevOps subsystems.

use std::path::PathBuf;

use axum::extract::{Path, State};
use axum::Json;
use chrono::Utc;
use serde::Deserialize;

use andando_coder::{EngineeringRunReport, FrameworkStack, VerificationReport};
use andando_core::ApprovalRequest;
use andando_devops::{
    GitHubPullRequestSummary, GitHubRepoDashboard, PullRequestProposal, VpsCommandOutcome,
    VpsPlaybook,
};
use andando_notifier::SystemEvent;

use crate::envelope::{ApiEnvelope, ApiResult};
use crate::state::SharedState;

/// Request payload for `POST /api/v1/coder/pipeline`.
#[derive(Debug, Deserialize)]
pub struct RunCoderPipelineDto {
    /// Target framework stack (`laravel`, `nest_js`, `adonis_js`, `spring_boot`, `rust_axum`).
    pub stack: FrameworkStack,
    /// Domain & feature specification to architect, implement, and security-review.
    pub feature_spec: String,
    /// Optional target directory where generated artifacts are written immediately on disk.
    #[serde(default)]
    pub output_dir: Option<String>,
}

/// Runs the 3-stage `Architect -> Fullstack Coder -> Security Reviewer` pipeline and optionally writes files.
pub async fn run_coder_pipeline(
    State(state): State<SharedState>,
    Json(input): Json<RunCoderPipelineDto>,
) -> ApiResult<EngineeringRunReport> {
    let mut report = state
        .coder_pipeline
        .run(input.stack, &input.feature_spec)
        .await?;

    if let Some(dir_raw) = input
        .output_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let target_path = PathBuf::from(dir_raw);
        state
            .workspace_verifier
            .materialize_artifacts(&target_path, &report.artifacts)?;
        report.output_dir = Some(
            target_path
                .canonicalize()
                .unwrap_or(target_path)
                .display()
                .to_string(),
        );
        report.written_files = report
            .artifacts
            .iter()
            .map(|a| a.relative_path.clone())
            .collect();
    }

    state.events.publish(SystemEvent::AgentCompleted {
        agent_slug: "fullstack-coder".into(),
        model: report.stack.display_name().into(),
        timestamp: Utc::now(),
    });

    Ok(ApiEnvelope::ok(report))
}

/// Request payload for `POST /api/v1/coder/verify`.
#[derive(Debug, Deserialize)]
pub struct VerifyWorkspaceDto {
    /// Local filesystem directory containing the project to verify.
    pub workspace_dir: String,
    /// Stack toolchain to invoke (`php artisan test`, `pnpm test`, `cargo check`, etc.).
    pub stack: FrameworkStack,
}

/// Runs the sandboxed native test/check toolchain inside `workspace_dir`.
pub async fn verify_workspace(
    State(state): State<SharedState>,
    Json(input): Json<VerifyWorkspaceDto>,
) -> ApiResult<VerificationReport> {
    let report = state
        .workspace_verifier
        .verify_stack(PathBuf::from(input.workspace_dir), input.stack)
        .await?;
    Ok(ApiEnvelope::ok(report))
}

/// Request payload for `POST /api/v1/devops/vps/playbook`.
#[derive(Debug, Deserialize)]
pub struct RunVpsPlaybookDto {
    /// Curated read-only diagnostic playbook (`GreenAuto`).
    pub playbook: VpsPlaybook,
}

/// Executes a curated read-only Linux diagnostic playbook over SSH.
pub async fn run_vps_playbook(
    State(state): State<SharedState>,
    Json(input): Json<RunVpsPlaybookDto>,
) -> ApiResult<VpsCommandOutcome> {
    let out = state.vps_operator.run_playbook(input.playbook).await?;
    Ok(ApiEnvelope::ok(out))
}

/// Request payload for `POST /api/v1/devops/vps/command`.
#[derive(Debug, Deserialize)]
pub struct SubmitVpsCommandDto {
    /// Raw SSH command classified through the 3-tier safety gate.
    pub command: String,
}

/// Classifies an SSH command and either runs it (`GreenAuto`) or parks it in Approvals.
pub async fn submit_vps_command(
    State(state): State<SharedState>,
    Json(input): Json<SubmitVpsCommandDto>,
) -> ApiResult<VpsCommandOutcome> {
    let outcome = state.vps_operator.submit_command(&input.command).await?;

    if let VpsCommandOutcome::QueuedForApproval {
        ref approval_id,
        tier,
        ref command,
    } = outcome
    {
        state.events.publish(SystemEvent::ApprovalQueued {
            approval_id: approval_id.clone(),
            title: format!("VPS SSH: {command}"),
            tier,
            timestamp: Utc::now(),
        });
    }

    Ok(ApiEnvelope::ok(outcome))
}

/// Executes a previously approved SSH command (`POST /api/v1/devops/vps/approvals/:id/execute`).
pub async fn execute_approved_vps_command(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> ApiResult<VpsCommandOutcome> {
    let outcome = state.vps_operator.execute_approved_command(&id).await?;
    Ok(ApiEnvelope::ok(outcome))
}

/// Fetches live repository stats, open PRs, and GitHub Actions CI runs.
pub async fn get_github_summary(
    State(state): State<SharedState>,
    Path((owner, repo)): Path<(String, String)>,
) -> ApiResult<GitHubRepoDashboard> {
    let summary = state.github.get_repo_dashboard(&owner, &repo).await?;
    Ok(ApiEnvelope::ok(summary))
}

/// Parks a GitHub Pull Request proposal in the `OrangeApproval` queue.
pub async fn propose_github_pr(
    State(state): State<SharedState>,
    Json(proposal): Json<PullRequestProposal>,
) -> ApiResult<ApprovalRequest> {
    let pending = state.github.propose_pull_request(&proposal)?;
    state.events.publish(SystemEvent::ApprovalQueued {
        approval_id: pending.id.clone(),
        title: pending.title.clone(),
        tier: pending.tier,
        timestamp: Utc::now(),
    });
    Ok(ApiEnvelope::ok(pending))
}

/// Opens a previously approved Pull Request on GitHub (`POST /api/v1/devops/github/pr/:id/execute`).
pub async fn execute_approved_github_pr(
    State(state): State<SharedState>,
    Path(id): Path<String>,
) -> ApiResult<GitHubPullRequestSummary> {
    let created = state.github.execute_approved_pull_request(&id).await?;
    Ok(ApiEnvelope::ok(created))
}
