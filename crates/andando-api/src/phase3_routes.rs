//! Phase 3 HTTP handlers for Growth Lead Auditing, Career Feed Matching, and Editorial/LinkedIn Studio.

use std::path::PathBuf;

use axum::extract::{Path, State};
use axum::Json;
use chrono::Utc;
use serde::Deserialize;

use andando_content::{EditorialBundle, PublishLinkedInOutcome};
use andando_core::AutonomyTier;
use andando_growth::{MatchedJobOpportunity, WebsiteRedesignReport};
use andando_notifier::SystemEvent;

use crate::envelope::{ApiEnvelope, ApiResult};
use crate::state::SharedState;

/// Request payload for `POST /api/v1/growth/websites/audit`.
#[derive(Debug, Deserialize)]
pub struct AuditWebsitesDto {
    /// Target company URLs to audit in parallel.
    pub urls: Vec<String>,
    /// Whether to queue personalized outreach emails in `OrangeApproval`.
    #[serde(default)]
    pub queue_outreach_approvals: bool,
    /// Whether to email an executive HTML lead scorecard digest.
    #[serde(default)]
    pub send_email_digest: bool,
}

/// Audits target company websites for redesign opportunities and optionally queues outreach.
pub async fn audit_websites(
    State(state): State<SharedState>,
    Json(input): Json<AuditWebsitesDto>,
) -> ApiResult<Vec<WebsiteRedesignReport>> {
    let reports = state
        .growth_auditor
        .audit_targets(
            &input.urls,
            input.queue_outreach_approvals,
            input.send_email_digest,
        )
        .await?;

    for rep in &reports {
        if let Some(ref approval_id) = rep.queued_approval_id {
            state.events.publish(SystemEvent::ApprovalQueued {
                approval_id: approval_id.clone(),
                title: format!(
                    "Prospect Outreach ({}/100): {}",
                    rep.opportunity_score, rep.url
                ),
                tier: AutonomyTier::OrangeApproval,
                timestamp: Utc::now(),
            });
        }
    }

    Ok(ApiEnvelope::ok(reports))
}

/// Request payload for `POST /api/v1/growth/jobs/match`.
#[derive(Debug, Deserialize)]
pub struct MatchJobsDto {
    /// RSS 2.0 or Atom job/freelance feed URL.
    pub feed_url: String,
    /// Desired technology/stack keywords (uses default polyglot stack when empty).
    #[serde(default)]
    pub keywords: Vec<String>,
    /// Minimum relevance score (`0..=100`) to generate a pitch.
    #[serde(default = "default_min_job_score")]
    pub min_score: u8,
    /// Whether to queue tailored applications in `OrangeApproval`.
    #[serde(default)]
    pub queue_applications: bool,
}

const fn default_min_job_score() -> u8 {
    35
}

/// Scans an RSS/Atom job feed, scores stack relevance, and prepares tailored pitches.
pub async fn match_jobs(
    State(state): State<SharedState>,
    Json(input): Json<MatchJobsDto>,
) -> ApiResult<Vec<MatchedJobOpportunity>> {
    let matched = state
        .career_matcher
        .match_from_feed(
            &input.feed_url,
            &input.keywords,
            input.min_score,
            input.queue_applications,
        )
        .await?;

    for item in &matched {
        if let Some(ref approval_id) = item.queued_approval_id {
            state.events.publish(SystemEvent::ApprovalQueued {
                approval_id: approval_id.clone(),
                title: format!("Job Application: {}", item.listing.title),
                tier: AutonomyTier::OrangeApproval,
                timestamp: Utc::now(),
            });
        }
    }

    Ok(ApiEnvelope::ok(matched))
}

/// Request payload for `POST /api/v1/content/editorial/generate`.
#[derive(Debug, Deserialize)]
pub struct GenerateEditorialDto {
    /// Optional list of RSS/Atom news feeds to synthesize.
    #[serde(default)]
    pub feed_urls: Vec<String>,
    /// Optional custom engineering angle or topic.
    #[serde(default)]
    pub custom_topic: String,
    /// Optional local directory where the Markdown blog article is written on disk.
    #[serde(default)]
    pub output_dir: Option<String>,
    /// Whether to send an HTML digest email containing the article and LinkedIn draft.
    #[serde(default)]
    pub send_email_digest: bool,
}

/// Generates a practitioner Markdown blog post (saved on disk) and queues a LinkedIn post.
pub async fn generate_editorial(
    State(state): State<SharedState>,
    Json(input): Json<GenerateEditorialDto>,
) -> ApiResult<EditorialBundle> {
    let target_dir = input
        .output_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);

    let bundle = state
        .content_studio
        .generate_bundle(
            &input.feed_urls,
            &input.custom_topic,
            target_dir.as_deref(),
            input.send_email_digest,
        )
        .await?;

    state.events.publish(SystemEvent::ApprovalQueued {
        approval_id: bundle.queued_linkedin_approval_id.clone(),
        title: format!("Publish LinkedIn: {}", bundle.article_title),
        tier: AutonomyTier::OrangeApproval,
        timestamp: Utc::now(),
    });

    Ok(ApiEnvelope::ok(bundle))
}

/// Publishes an approved LinkedIn post (`POST /api/v1/content/linkedin/:approval_id/publish`).
pub async fn publish_linkedin(
    State(state): State<SharedState>,
    Path(approval_id): Path<String>,
) -> ApiResult<PublishLinkedInOutcome> {
    let outcome = state
        .linkedin_publisher
        .publish_approved_post(&approval_id)
        .await?;
    Ok(ApiEnvelope::ok(outcome))
}
