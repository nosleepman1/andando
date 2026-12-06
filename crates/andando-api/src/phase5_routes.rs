//! Phase 5 HTTP handlers for Cron Run Audit History, 1-Click Starter Missions,
//! and Multi-Channel Push Alert Verification.

use axum::extract::{Query, State};
use serde::Deserialize;

use andando_core::{
    CronJobSpec, CronRepositoryPort, CronRunRecord, CronRunRepositoryPort, EmailNotifierPort,
};
use andando_notifier::AlertFanoutResult;
use andando_scheduler::builtin_starter_missions;

use crate::envelope::{ApiEnvelope, ApiResult};
use crate::state::SharedState;

/// Query parameters for `GET /api/v1/crons/runs?limit=...`.
#[derive(Debug, Deserialize)]
pub struct CronRunsQueryDto {
    /// Maximum number of recent execution records to return (defaults to `25`).
    #[serde(default = "default_runs_limit")]
    pub limit: usize,
}

const fn default_runs_limit() -> usize {
    25
}

/// Lists recent autonomous Cron execution records newest-first (`GET /api/v1/crons/runs`).
pub async fn list_cron_runs(
    State(state): State<SharedState>,
    Query(query): Query<CronRunsQueryDto>,
) -> ApiResult<Vec<CronRunRecord>> {
    let runs = state.store.list_cron_runs(query.limit.clamp(1, 200))?;
    Ok(ApiEnvelope::ok(runs))
}

/// Idempotently installs Andando's 4 built-in 24/7 starter Cron missions (`POST /api/v1/crons/presets`).
pub async fn install_starter_crons(
    State(state): State<SharedState>,
) -> ApiResult<Vec<CronJobSpec>> {
    let existing = state.store.list_jobs()?;
    let existing_names: std::collections::HashSet<String> = existing
        .into_iter()
        .map(|job| job.name.trim().to_lowercase())
        .collect();

    let mut installed = Vec::new();
    for spec in builtin_starter_missions() {
        if !existing_names.contains(&spec.name.trim().to_lowercase()) {
            let saved = state.scheduler.register_job(spec)?;
            installed.push(saved);
        }
    }

    Ok(ApiEnvelope::ok(installed))
}

/// Broadcasts a test alert across Telegram, Webhook, and SMTP channels (`POST /api/v1/notifications/test`).
pub async fn test_notifications(
    State(state): State<SharedState>,
) -> ApiResult<Vec<AlertFanoutResult>> {
    let title = "Andando Push Alert Verification";
    let body = "Your 24/7 Andando engine is connected and ready to deliver real-time alerts.";

    let mut outcomes = state.alerts.broadcast(title, body).await;

    let smtp_res = state
        .mailer
        .send_html_report(title, &format!("<p>{body}</p>"))
        .await;
    match smtp_res {
        Ok(()) => outcomes.push(AlertFanoutResult {
            channel: "smtp".to_string(),
            delivered: true,
            detail: "Delivered".to_string(),
        }),
        Err(err) => outcomes.push(AlertFanoutResult {
            channel: "smtp".to_string(),
            delivered: false,
            detail: err.to_string(),
        }),
    }

    Ok(ApiEnvelope::ok(outcomes))
}
