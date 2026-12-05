use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use chrono::{Timelike, Utc};
use cron::Schedule;
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use andando_core::{
    ApprovalRepositoryPort, ApprovalRequest, AutonomyTier, CompletionRequest, CoreError,
    CoreResult, CronJobSpec, CronRepositoryPort, EmailNotifierPort, RoutingPreference,
    SafetyPolicy,
};
use andando_llm::MultiModelRouter;
use andando_skills::FileSystemSkillRegistry;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CronDispatchOutcome {
    ExecutedAuto {
        output: String,
        email_sent: bool,
    },
    QueuedForApproval {
        approval_id: String,
        tier: AutonomyTier,
    },
}

/// Supports both standard 5-field Linux cron (`30 8 * * 1-5`) and 6/7-field Rust cron (`0 30 8 * * 1-5`).
pub fn parse_flexible_cron(expression: &str) -> CoreResult<Schedule> {
    let trimmed = expression.trim();
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    let normalized = if parts.len() == 5 {
        format!("0 {trimmed}")
    } else {
        trimmed.to_string()
    };

    Schedule::from_str(&normalized)
        .map_err(|e| CoreError::Validation(format!("invalid cron schedule '{expression}': {e}")))
}

pub struct SchedulerEngine {
    cron_repo: Arc<dyn CronRepositoryPort>,
    approval_repo: Arc<dyn ApprovalRepositoryPort>,
    skills_registry: Arc<FileSystemSkillRegistry>,
    llm_router: Arc<MultiModelRouter>,
    email_notifier: Arc<dyn EmailNotifierPort>,
    safety_policy: SafetyPolicy,
}

impl SchedulerEngine {
    #[must_use]
    pub fn new(
        cron_repo: Arc<dyn CronRepositoryPort>,
        approval_repo: Arc<dyn ApprovalRepositoryPort>,
        skills_registry: Arc<FileSystemSkillRegistry>,
        llm_router: Arc<MultiModelRouter>,
        email_notifier: Arc<dyn EmailNotifierPort>,
        safety_policy: SafetyPolicy,
    ) -> Self {
        Self {
            cron_repo,
            approval_repo,
            skills_registry,
            llm_router,
            email_notifier,
            safety_policy,
        }
    }

    pub fn register_job(&self, spec: CronJobSpec) -> CoreResult<CronJobSpec> {
        let _ = parse_flexible_cron(&spec.cron_expression)?;
        self.cron_repo.save_job(&spec)?;
        Ok(spec)
    }

    pub async fn dispatch_job(&self, job_id: &str) -> CoreResult<CronDispatchOutcome> {
        let job = self
            .cron_repo
            .get_job(job_id)?
            .ok_or_else(|| CoreError::NotFound(format!("cron job '{job_id}' not found")))?;

        let (agent, _applied_skills, system_prompt) = self
            .skills_registry
            .compose_agent_prompt(&job.agent_slug, &[])?;

        let completion = self
            .llm_router
            .execute(&CompletionRequest {
                system_prompt,
                history: Vec::new(),
                user_prompt: job.prompt_payload.clone(),
                intent: agent.default_intent,
                routing: RoutingPreference::Auto,
                expect_json: false,
                temperature: 0.3,
                estimated_context_tokens: job.prompt_payload.len() / 3 + 1024,
                stream_id: None,
            })
            .await?;

        let updated_job = job.with_recorded_run(Utc::now());
        self.cron_repo.save_job(&updated_job)?;

        let tier = self.safety_policy.evaluate(job.action_kind);
        match tier {
            AutonomyTier::GreenAuto => {
                let mut email_sent = false;
                if job.send_email_report {
                    let subject = format!("[Andando Cron] {}", job.name);
                    let html = format!(
                        "<h2>{}</h2><p><strong>Agent:</strong> {} ({})</p><pre>{}</pre>",
                        html_escape_minimal(&job.name),
                        html_escape_minimal(&agent.name),
                        completion.model,
                        html_escape_minimal(&completion.content)
                    );
                    if self
                        .email_notifier
                        .send_html_report(&subject, &html)
                        .await
                        .is_ok()
                    {
                        email_sent = true;
                    }
                }
                Ok(CronDispatchOutcome::ExecutedAuto {
                    output: completion.content,
                    email_sent,
                })
            }
            AutonomyTier::OrangeApproval | AutonomyTier::RedRestricted => {
                let pending = ApprovalRequest::new_pending(
                    format!("Cron: {}", job.name),
                    job.agent_slug,
                    job.action_kind,
                    tier,
                    completion.content,
                );
                let approval_id = pending.id.clone();
                self.approval_repo.save_approval(&pending)?;
                Ok(CronDispatchOutcome::QueuedForApproval { approval_id, tier })
            }
        }
    }

    /// Spawns the lightweight 24/7 background loop checking due schedules on minute boundaries.
    pub fn spawn_background_loop(self: Arc<Self>) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(60));
            loop {
                interval.tick().await;
                let now = Utc::now();
                let jobs = match self.cron_repo.list_jobs() {
                    Ok(list) => list,
                    Err(e) => {
                        warn!("failed listing cron jobs: {e}");
                        continue;
                    }
                };

                for job in jobs.into_iter().filter(|j| j.enabled) {
                    let Ok(schedule) = parse_flexible_cron(&job.cron_expression) else {
                        continue;
                    };
                    let window_start = now - chrono::Duration::seconds(60);
                    let is_due = schedule
                        .after(&window_start)
                        .next()
                        .map(|next_tick| {
                            next_tick <= now
                                && job
                                    .last_run_at
                                    .map(|last| {
                                        last.minute() != now.minute() || last.hour() != now.hour()
                                    })
                                    .unwrap_or(true)
                        })
                        .unwrap_or(false);

                    if is_due {
                        info!(job_id = %job.id, name = %job.name, "dispatching scheduled cron job");
                        if let Err(err) = self.dispatch_job(&job.id).await {
                            warn!(job_id = %job.id, error = %err, "scheduled cron job failed");
                        }
                    }
                }
            }
        })
    }
}

fn html_escape_minimal(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
