use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{Timelike, Utc};
use cron::Schedule;
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use andando_core::{
    ActionKind, AlertChannelPort, ApprovalRepositoryPort, ApprovalRequest, AutonomyTier,
    CompletionRequest, CoreError, CoreResult, CronActionExecutorPort, CronJobSpec,
    CronRepositoryPort, CronRunRecord, CronRunRepositoryPort, EmailNotifierPort,
    RagContextProviderPort, RoutingPreference, SafetyPolicy,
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
    run_repo: Option<Arc<dyn CronRunRepositoryPort>>,
    rag_provider: Option<Arc<dyn RagContextProviderPort>>,
    alert_channel: Option<Arc<dyn AlertChannelPort>>,
    action_executor: Option<Arc<dyn CronActionExecutorPort>>,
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
            run_repo: None,
            rag_provider: None,
            alert_channel: None,
            action_executor: None,
        }
    }

    /// Attaches a persistent [`CronRunRepositoryPort`] to record every execution outcome.
    #[must_use]
    pub fn with_run_repo(mut self, repo: Arc<dyn CronRunRepositoryPort>) -> Self {
        self.run_repo = Some(repo);
        self
    }

    /// Attaches a [`RagContextProviderPort`] so scheduled runs automatically retrieve Second Brain context.
    #[must_use]
    pub fn with_rag_provider(mut self, rag: Arc<dyn RagContextProviderPort>) -> Self {
        self.rag_provider = Some(rag);
        self
    }

    /// Attaches an outbound [`AlertChannelPort`] (Telegram / Webhook fan-out) for live alerts.
    #[must_use]
    pub fn with_alert_channel(mut self, alerts: Arc<dyn AlertChannelPort>) -> Self {
        self.alert_channel = Some(alerts);
        self
    }

    /// Attaches a [`CronActionExecutorPort`] so Crons execute real domain pipelines before falling back to LLM prompts.
    #[must_use]
    pub fn with_action_executor(mut self, executor: Arc<dyn CronActionExecutorPort>) -> Self {
        self.action_executor = Some(executor);
        self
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

        let started = Instant::now();

        if let Some(ref executor) = self.action_executor {
            match executor.try_execute_pipeline(&job).await {
                Ok(Some(pipeline_output)) => {
                    let agent_label = job.agent_slug.clone();
                    return self
                        .finalize_dispatch(
                            job,
                            agent_label,
                            "domain-pipeline",
                            pipeline_output,
                            started,
                        )
                        .await;
                }
                Ok(None) => {}
                Err(err) => {
                    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
                    if let Some(ref repo) = self.run_repo {
                        let _ = repo.record_cron_run(&CronRunRecord::new(
                            &job.id,
                            &job.name,
                            &job.agent_slug,
                            job.action_kind,
                            "failed",
                            &err.to_string(),
                            elapsed_ms,
                        ));
                    }
                    return Err(err);
                }
            }
        }

        let (agent, _applied_skills, mut system_prompt) = self
            .skills_registry
            .compose_agent_prompt(&job.agent_slug, &[])?;

        if let Some(ref rag) = self.rag_provider {
            if let Ok(Some(ctx)) = rag.retrieve_context(&job.prompt_payload, 3).await {
                system_prompt.push_str(&ctx);
            }
        }

        let completion = match self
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
            .await
        {
            Ok(resp) => resp,
            Err(err) => {
                let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
                if let Some(ref repo) = self.run_repo {
                    let _ = repo.record_cron_run(&CronRunRecord::new(
                        &job.id,
                        &job.name,
                        &job.agent_slug,
                        job.action_kind,
                        "failed",
                        &err.to_string(),
                        elapsed_ms,
                    ));
                }
                return Err(err);
            }
        };

        self.finalize_dispatch(
            job,
            agent.name,
            &completion.model,
            completion.content,
            started,
        )
        .await
    }

    async fn finalize_dispatch(
        &self,
        job: CronJobSpec,
        agent_display_name: String,
        model_label: &str,
        content: String,
        started: Instant,
    ) -> CoreResult<CronDispatchOutcome> {
        let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
        let updated_job = job.with_recorded_run(Utc::now());
        self.cron_repo.save_job(&updated_job)?;

        let preview: String = content.trim().chars().take(320).collect();
        let tier = self.safety_policy.evaluate(job.action_kind);
        match tier {
            AutonomyTier::GreenAuto => {
                let mut email_sent = false;
                if job.send_email_report {
                    let subject = format!("[Andando Cron] {}", job.name);
                    let html = format!(
                        "<h2>{}</h2><p><strong>Agent:</strong> {} ({})</p><pre>{}</pre>",
                        html_escape_minimal(&job.name),
                        html_escape_minimal(&agent_display_name),
                        model_label,
                        html_escape_minimal(&content)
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
                if let Some(ref alerts) = self.alert_channel {
                    let _ = alerts
                        .send_alert(&format!("Cron Completed: {}", job.name), &preview)
                        .await;
                }
                if let Some(ref repo) = self.run_repo {
                    let _ = repo.record_cron_run(&CronRunRecord::new(
                        &job.id,
                        &job.name,
                        &job.agent_slug,
                        job.action_kind,
                        "executed_auto",
                        &content,
                        elapsed_ms,
                    ));
                }
                Ok(CronDispatchOutcome::ExecutedAuto {
                    output: content,
                    email_sent,
                })
            }
            AutonomyTier::OrangeApproval | AutonomyTier::RedRestricted => {
                let pending = ApprovalRequest::new_pending(
                    format!("Cron: {}", job.name),
                    job.agent_slug.clone(),
                    job.action_kind,
                    tier,
                    content.clone(),
                );
                let approval_id = pending.id.clone();
                self.approval_repo.save_approval(&pending)?;
                if let Some(ref alerts) = self.alert_channel {
                    let _ = alerts
                        .send_alert(
                            &format!("Approval Required ({tier:?}): {}", job.name),
                            &preview,
                        )
                        .await;
                }
                if let Some(ref repo) = self.run_repo {
                    let _ = repo.record_cron_run(&CronRunRecord::new(
                        &job.id,
                        &job.name,
                        &job.agent_slug,
                        job.action_kind,
                        "queued_for_approval",
                        &content,
                        elapsed_ms,
                    ));
                }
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

/// Returns the curated set of 4 built-in autonomous 24/7 starter Cron missions.
#[must_use]
pub fn builtin_starter_missions() -> Vec<CronJobSpec> {
    [
        CronJobSpec::new(
            "Nightly VPS Read-Only Health Audit",
            "0 0 6 * * *",
            "devops-vps-operator",
            ActionKind::SshReadDiagnostic,
            "Inspect VPS disk usage, memory pressure, SSL expiry, and Docker container health; summarize anomalies clearly.",
            true,
        ),
        CronJobSpec::new(
            "Morning AI & Engineering Editorial",
            "0 0 8 * * 1-5",
            "tech-content-editor",
            ActionKind::DraftContent,
            "Synthesize top Rust, Laravel, NestJS, Spring Boot, and AI agent news into 1 practitioner article outline and 1 punchy LinkedIn draft.",
            true,
        ),
        CronJobSpec::new(
            "Senior Polyglot Job & Freelance Radar",
            "0 0 9 * * 1-5",
            "growth-prospector",
            ActionKind::ReadFeed,
            "Match remote senior freelance and full-time opportunities across Laravel, NestJS, AdonisJS, Spring Boot, Rust, and Clean Architecture against my profile.",
            true,
        ),
        CronJobSpec::new(
            "Weekly SMB Website Redesign Scanner",
            "0 30 9 * * 1",
            "growth-prospector",
            ActionKind::AuditWebsite,
            "Identify local SMB websites with outdated UX, missing mobile viewport, or slow TTFB and prepare high-value redesign outreach drafts.",
            true,
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn html_escape_minimal(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
