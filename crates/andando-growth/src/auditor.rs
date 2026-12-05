//! Concurrent prospect website redesign scanner, pitch generator, and HTML digest reporter.

use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Utc;
use futures::stream::{self, StreamExt};
use reqwest::Client;

use andando_core::{
    ActionKind, ApprovalRepositoryPort, ApprovalRequest, AutonomyTier, CompletionRequest,
    CoreError, CoreResult, EmailNotifierPort, RoutingPreference, TaskIntent,
};
use andando_llm::MultiModelRouter;
use andando_skills::FileSystemSkillRegistry;

use crate::html_inspector::{analyze_html_signals, score_redesign_opportunity};
use crate::models::{validate_public_http_url, WebsiteRedesignReport};

const CONCURRENT_AUDITS: usize = 6;
const MAX_HTML_BYTES: usize = 256 * 1024;

/// Audits target company websites in parallel, scores redesign urgency, and queues outreach.
pub struct WebsiteRedesignAuditor {
    skills: Arc<FileSystemSkillRegistry>,
    router: Arc<MultiModelRouter>,
    approvals: Arc<dyn ApprovalRepositoryPort>,
    mailer: Arc<dyn EmailNotifierPort>,
    client: Client,
    allow_loopback_targets: bool,
}

impl WebsiteRedesignAuditor {
    /// Creates a production [`WebsiteRedesignAuditor`] with strict SSRF protection enabled.
    pub fn new(
        skills: Arc<FileSystemSkillRegistry>,
        router: Arc<MultiModelRouter>,
        approvals: Arc<dyn ApprovalRepositoryPort>,
        mailer: Arc<dyn EmailNotifierPort>,
    ) -> CoreResult<Self> {
        Self::with_loopback_policy(skills, router, approvals, mailer, false)
    }

    /// Creates a [`WebsiteRedesignAuditor`] with configurable loopback policy (used in E2E tests).
    pub fn with_loopback_policy(
        skills: Arc<FileSystemSkillRegistry>,
        router: Arc<MultiModelRouter>,
        approvals: Arc<dyn ApprovalRepositoryPort>,
        mailer: Arc<dyn EmailNotifierPort>,
        allow_loopback_targets: bool,
    ) -> CoreResult<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(15))
            .user_agent("Mozilla/5.0 (compatible; AndandoSiteAuditor/0.3)")
            .build()
            .map_err(|e| CoreError::ProviderFailure {
                provider: "website-auditor".into(),
                reason: e.to_string(),
            })?;

        Ok(Self {
            skills,
            router,
            approvals,
            mailer,
            client,
            allow_loopback_targets,
        })
    }

    /// Audits `urls` concurrently, ranks leads from highest redesign need to lowest, and optionally
    /// queues `OrangeApproval` outreach drafts and sends an HTML executive report email.
    pub async fn audit_targets(
        &self,
        urls: &[String],
        queue_outreach_approvals: bool,
        send_email_digest: bool,
    ) -> CoreResult<Vec<WebsiteRedesignReport>> {
        if urls.is_empty() {
            return Err(CoreError::Validation(
                "at least one target website URL is required".into(),
            ));
        }

        let mut validated_urls = Vec::with_capacity(urls.len());
        for raw in urls {
            let parsed = validate_public_http_url(raw, self.allow_loopback_targets)?;
            validated_urls.push(parsed.to_string());
        }

        let results: Vec<CoreResult<WebsiteRedesignReport>> = stream::iter(validated_urls)
            .map(|url| self.audit_single_target(url, queue_outreach_approvals))
            .buffer_unordered(CONCURRENT_AUDITS)
            .collect()
            .await;

        let mut reports = Vec::with_capacity(results.len());
        for res in results {
            reports.push(res?);
        }

        reports.sort_by_key(|a| std::cmp::Reverse(a.opportunity_score));

        if send_email_digest && !reports.is_empty() {
            let html = render_leads_digest_html(&reports);
            let _ = self
                .mailer
                .send_html_report(
                    &format!(
                        "[Andando Growth] {} Website Redesign Leads Scored",
                        reports.len()
                    ),
                    &html,
                )
                .await;
        }

        Ok(reports)
    }

    async fn audit_single_target(
        &self,
        url: String,
        queue_outreach: bool,
    ) -> CoreResult<WebsiteRedesignReport> {
        let started = Instant::now();
        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| CoreError::ProviderFailure {
                provider: "website-auditor".into(),
                reason: format!("failed fetching '{url}': {e}"),
            })?;

        let status = resp.status().as_u16();
        let bytes = resp.bytes().await.map_err(|e| CoreError::ProviderFailure {
            provider: "website-auditor".into(),
            reason: format!("failed reading '{url}' body: {e}"),
        })?;
        let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);

        let bounded = &bytes[..bytes.len().min(MAX_HTML_BYTES)];
        let html = String::from_utf8_lossy(bounded);

        let signals = analyze_html_signals(&url, status, elapsed_ms, &html);
        let (opportunity_score, findings) = score_redesign_opportunity(&signals);

        let (_, _, system_prompt) = self
            .skills
            .compose_agent_prompt("growth-prospector", &["website-redesign-auditor".into()])?;

        let findings_bullet = if findings.is_empty() {
            "Site is technically solid; offer performance/AI conversion optimization.".to_string()
        } else {
            findings.join("; ")
        };

        let outreach_prompt = format!(
            "Target Website: {url}\nOpportunity Score: {opportunity_score}/100\n\
             Live Technical Findings: {findings_bullet}\n\n\
             Write a concise, respectful consultative outreach email (in French) highlighting 2-3 \
             specific findings from this audit and proposing a modern, fast web redesign."
        );

        let llm_resp = self
            .router
            .execute(&CompletionRequest {
                system_prompt,
                history: Vec::new(),
                user_prompt: outreach_prompt,
                intent: TaskIntent::EditorialWriting,
                routing: RoutingPreference::Auto,
                expect_json: false,
                temperature: 0.5,
                estimated_context_tokens: 1_200,
                stream_id: None,
            })
            .await?;

        let mut queued_approval_id = None;
        if queue_outreach && opportunity_score >= 30 {
            let pending = ApprovalRequest::new_pending(
                format!("Prospect Outreach ({opportunity_score}/100): {url}"),
                "growth-prospector",
                ActionKind::SendProspectEmail,
                AutonomyTier::OrangeApproval,
                llm_resp.content.clone(),
            );
            queued_approval_id = Some(pending.id.clone());
            self.approvals.save_approval(&pending)?;
        }

        Ok(WebsiteRedesignReport {
            url,
            opportunity_score,
            findings,
            signals,
            outreach_draft: llm_resp.content,
            queued_approval_id,
            audited_at: Utc::now(),
        })
    }
}

fn render_leads_digest_html(reports: &[WebsiteRedesignReport]) -> String {
    let mut rows = String::new();
    for r in reports {
        rows.push_str(&format!(
            "<tr><td style=\"padding:8px;border-bottom:1px solid #1f2937;\">{}</td>\
             <td style=\"padding:8px;border-bottom:1px solid #1f2937;font-weight:700;color:#10b981;\">{}/100</td>\
             <td style=\"padding:8px;border-bottom:1px solid #1f2937;\">{}</td></tr>",
            escape_html(&r.url),
            r.opportunity_score,
            escape_html(&r.findings.join(" • "))
        ));
    }
    format!(
        "<p>Audited <strong>{}</strong> target websites:</p>\
         <table style=\"width:100%;border-collapse:collapse;font-size:13px;\">\
         <thead><tr><th align=\"left\">URL</th><th align=\"left\">Score</th><th align=\"left\">Key Findings</th></tr></thead>\
         <tbody>{rows}</tbody></table>",
        reports.len()
    )
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
