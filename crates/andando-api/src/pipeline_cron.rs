//! Real domain-pipeline executor for scheduled 24/7 Crons ([`CronActionExecutorPort`]).
//!
//! Dispatches [`CronJobSpec`] runs directly through Andando's Rust engines
//! (`WebsiteRedesignAuditor`, `CareerOpportunityMatcher`, `NewsToEditorialStudio`, `VpsSshOperator`)
//! whenever target URLs or SSH host credentials are present, falling back seamlessly to
//! RAG-enriched LLM execution otherwise.

use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;

use andando_content::NewsToEditorialStudio;
use andando_core::{ActionKind, CoreResult, CronActionExecutorPort, CronJobSpec, SecretVaultPort};
use andando_devops::{VpsCommandOutcome, VpsPlaybook, VpsSshOperator};
use andando_growth::{CareerOpportunityMatcher, WebsiteRedesignAuditor};

/// Extracts clean HTTP/HTTPS URLs from free-form Cron prompt text.
#[must_use]
pub fn extract_http_urls(text: &str) -> Vec<String> {
    text.split_whitespace()
        .filter_map(|token| {
            let trimmed = token.trim_matches(|c: char| {
                matches!(c, ',' | '.' | ';' | ')' | '(' | '"' | '\'' | '<' | '>')
            });
            if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                Some(trimmed.to_string())
            } else {
                None
            }
        })
        .collect()
}

/// Bridges [`SchedulerEngine`](andando_scheduler::SchedulerEngine) to concrete Growth, Content, and DevOps engines.
pub struct DomainPipelineCronExecutor {
    growth_auditor: Arc<WebsiteRedesignAuditor>,
    career_matcher: Arc<CareerOpportunityMatcher>,
    content_studio: Arc<NewsToEditorialStudio>,
    vps_operator: Arc<VpsSshOperator>,
    vault: Arc<dyn SecretVaultPort>,
}

impl DomainPipelineCronExecutor {
    /// Constructs a new [`DomainPipelineCronExecutor`] wrapping shared subsystem arcs.
    #[must_use]
    pub fn new(
        growth_auditor: Arc<WebsiteRedesignAuditor>,
        career_matcher: Arc<CareerOpportunityMatcher>,
        content_studio: Arc<NewsToEditorialStudio>,
        vps_operator: Arc<VpsSshOperator>,
        vault: Arc<dyn SecretVaultPort>,
    ) -> Self {
        Self {
            growth_auditor,
            career_matcher,
            content_studio,
            vps_operator,
            vault,
        }
    }

    fn has_vps_host(&self) -> bool {
        if let Ok(Some(host)) = self.vault.get_secret("VPS_SSH_HOST") {
            if !host.trim().is_empty() {
                return true;
            }
        }
        std::env::var("VPS_SSH_HOST")
            .ok()
            .is_some_and(|v| !v.trim().is_empty())
    }
}

#[async_trait]
impl CronActionExecutorPort for DomainPipelineCronExecutor {
    async fn try_execute_pipeline(&self, job: &CronJobSpec) -> CoreResult<Option<String>> {
        match job.action_kind {
            ActionKind::SshReadDiagnostic => {
                if !self.has_vps_host() {
                    return Ok(None);
                }
                let lower = job.prompt_payload.to_lowercase();
                let playbook = if lower.contains("docker") {
                    VpsPlaybook::DockerContainers
                } else if lower.contains("nginx") {
                    VpsPlaybook::NginxStatus
                } else if lower.contains("journal") || lower.contains("log") {
                    VpsPlaybook::RecentJournalErrors
                } else {
                    VpsPlaybook::SystemOverview
                };
                let outcome = self.vps_operator.run_playbook(playbook).await?;
                match outcome {
                    VpsCommandOutcome::ExecutedAuto {
                        command,
                        exit_code,
                        stdout,
                        ..
                    } => Ok(Some(format!(
                        "VPS Playbook `{command}` (exit {exit_code}):\n{stdout}"
                    ))),
                    VpsCommandOutcome::QueuedForApproval { approval_id, .. } => Ok(Some(format!(
                        "VPS diagnostic queued for approval ({approval_id})"
                    ))),
                }
            }
            ActionKind::AuditWebsite => {
                let urls = extract_http_urls(&job.prompt_payload);
                if urls.is_empty() {
                    return Ok(None);
                }
                let reports = self
                    .growth_auditor
                    .audit_targets(&urls, true, job.send_email_report)
                    .await?;
                let lines: Vec<String> = reports
                    .into_iter()
                    .map(|r| {
                        format!(
                            "- {} -> Score {}/100 (HTTPS: {}, Mobile: {}, TTFB {}ms){}",
                            r.url,
                            r.opportunity_score,
                            r.signals.uses_https,
                            r.signals.has_mobile_viewport,
                            r.signals.response_time_ms,
                            r.queued_approval_id
                                .map(|id| format!(" [Approval {id}]"))
                                .unwrap_or_default()
                        )
                    })
                    .collect();
                Ok(Some(format!(
                    "Website Redesign Audit Summary:\n{}",
                    lines.join("\n")
                )))
            }
            ActionKind::ReadFeed => {
                let urls = extract_http_urls(&job.prompt_payload);
                let Some(feed_url) = urls.first() else {
                    return Ok(None);
                };
                let matches = self
                    .career_matcher
                    .match_from_feed(feed_url, &[], 35, true)
                    .await?;
                let lines: Vec<String> = matches
                    .into_iter()
                    .map(|m| {
                        format!(
                            "- [{}%] {} ({}){}",
                            m.match_score,
                            m.listing.title,
                            m.listing.link,
                            m.queued_approval_id
                                .map(|id| format!(" [Approval {id}]"))
                                .unwrap_or_default()
                        )
                    })
                    .collect();
                Ok(Some(format!(
                    "Career Feed Matches ({feed_url}):\n{}",
                    if lines.is_empty() {
                        "No opportunities exceeded the score threshold.".to_string()
                    } else {
                        lines.join("\n")
                    }
                )))
            }
            ActionKind::DraftContent => {
                let urls = extract_http_urls(&job.prompt_payload);
                if urls.is_empty() {
                    return Ok(None);
                }
                let bundle = self
                    .content_studio
                    .generate_bundle(
                        &urls,
                        &job.prompt_payload,
                        Some(Path::new("./generated-content/articles")),
                        job.send_email_report,
                    )
                    .await?;
                Ok(Some(format!(
                    "Editorial Bundle `{}` generated (saved at {:?}); LinkedIn approval queued: {}",
                    bundle.article_title,
                    bundle.saved_article_path,
                    bundle.queued_linkedin_approval_id
                )))
            }
            _ => Ok(None),
        }
    }
}
