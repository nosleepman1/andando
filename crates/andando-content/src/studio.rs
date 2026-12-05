//! Automated Tech/AI News RSS ingestion -> Blog Markdown file & LinkedIn draft generator.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use reqwest::Client;
use serde::Deserialize;

use andando_core::{
    ActionKind, ApprovalRepositoryPort, ApprovalRequest, AutonomyTier, CompletionRequest,
    CoreError, CoreResult, EmailNotifierPort, RoutingPreference, TaskIntent,
};
use andando_growth::{parse_feed_entries, validate_public_http_url};
use andando_llm::{extract_clean_json, MultiModelRouter};
use andando_skills::FileSystemSkillRegistry;

use crate::models::{slugify_title, EditorialBundle};

#[derive(Debug, Deserialize)]
struct RawEditorialJson {
    topic_summary: String,
    article_title: String,
    article_markdown: String,
    linkedin_post: String,
}

/// Synthesizes live RSS news feeds and/or custom angles into blog Markdown files and LinkedIn drafts.
pub struct NewsToEditorialStudio {
    skills: Arc<FileSystemSkillRegistry>,
    router: Arc<MultiModelRouter>,
    approvals: Arc<dyn ApprovalRepositoryPort>,
    mailer: Arc<dyn EmailNotifierPort>,
    client: Client,
    allow_loopback_feeds: bool,
}

impl NewsToEditorialStudio {
    /// Creates a production [`NewsToEditorialStudio`] with SSRF protection active.
    pub fn new(
        skills: Arc<FileSystemSkillRegistry>,
        router: Arc<MultiModelRouter>,
        approvals: Arc<dyn ApprovalRepositoryPort>,
        mailer: Arc<dyn EmailNotifierPort>,
    ) -> CoreResult<Self> {
        Self::with_loopback_policy(skills, router, approvals, mailer, false)
    }

    /// Creates a [`NewsToEditorialStudio`] with configurable loopback policy for integration tests.
    pub fn with_loopback_policy(
        skills: Arc<FileSystemSkillRegistry>,
        router: Arc<MultiModelRouter>,
        approvals: Arc<dyn ApprovalRepositoryPort>,
        mailer: Arc<dyn EmailNotifierPort>,
        allow_loopback_feeds: bool,
    ) -> CoreResult<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(15))
            .user_agent("AndandoEditorialStudio/0.3")
            .build()
            .map_err(|e| CoreError::ProviderFailure {
                provider: "editorial-studio".into(),
                reason: e.to_string(),
            })?;

        Ok(Self {
            skills,
            router,
            approvals,
            mailer,
            client,
            allow_loopback_feeds,
        })
    }

    /// Collects news from `feed_urls`, combines with `custom_topic`, writes the Markdown article
    /// to `output_dir` (if provided), and parks the LinkedIn post in `OrangeApproval`.
    pub async fn generate_bundle(
        &self,
        feed_urls: &[String],
        custom_topic: &str,
        output_dir: Option<&Path>,
        send_email_digest: bool,
    ) -> CoreResult<EditorialBundle> {
        if feed_urls.is_empty() && custom_topic.trim().is_empty() {
            return Err(CoreError::Validation(
                "provide at least one RSS feed URL or a custom editorial topic".into(),
            ));
        }

        let mut headlines = Vec::new();
        for raw_url in feed_urls.iter().take(4) {
            let valid_url = validate_public_http_url(raw_url, self.allow_loopback_feeds)?;
            if let Ok(resp) = self.client.get(valid_url).send().await {
                if let Ok(xml) = resp.text().await {
                    for entry in parse_feed_entries(&xml).into_iter().take(4) {
                        headlines.push(format!(
                            "- {} ({}): {}",
                            entry.title, entry.link, entry.summary
                        ));
                    }
                }
            }
        }

        let (_, _, system_prompt) = self
            .skills
            .compose_agent_prompt("tech-content-editor", &["content-linkedin-writer".into()])?;

        let news_context = if headlines.is_empty() {
            "No external feed items fetched; rely on the custom engineering topic.".to_string()
        } else {
            headlines.join("\n")
        };

        let user_prompt = format!(
            "Custom Editorial Focus: {}\n\nRecent Tech/AI Headlines:\n{news_context}\n\n\
             Return a JSON object matching:\n\
             {{\"topic_summary\": \"...\", \"article_title\": \"...\", \
             \"article_markdown\": \"# Title\\n...\", \"linkedin_post\": \"...\"}}",
            if custom_topic.trim().is_empty() {
                "Select the highest-impact engineering topic from the headlines"
            } else {
                custom_topic.trim()
            }
        );

        let llm_resp = self
            .router
            .execute(&CompletionRequest {
                system_prompt,
                history: Vec::new(),
                user_prompt,
                intent: TaskIntent::EditorialWriting,
                routing: RoutingPreference::Auto,
                expect_json: true,
                temperature: 0.5,
                estimated_context_tokens: (news_context.len() / 3) + 1_500,
                stream_id: None,
            })
            .await?;

        let parsed_val = extract_clean_json(&llm_resp.content)?;
        let raw: RawEditorialJson = serde_json::from_value(parsed_val)
            .map_err(|e| CoreError::Validation(format!("invalid editorial JSON: {e}")))?;

        let slug = slugify_title(&raw.article_title);
        let now = Utc::now();
        let mut saved_article_path = None;

        if let Some(dir) = output_dir {
            std::fs::create_dir_all(dir).map_err(|e| {
                CoreError::StorageFailure(format!(
                    "failed creating articles directory '{}': {e}",
                    dir.display()
                ))
            })?;
            let filename = format!("{}-{slug}.md", now.format("%Y-%m-%d"));
            let full_path = dir.join(filename);
            std::fs::write(&full_path, &raw.article_markdown).map_err(|e| {
                CoreError::StorageFailure(format!(
                    "failed writing Markdown article '{}': {e}",
                    full_path.display()
                ))
            })?;
            saved_article_path = Some(
                full_path
                    .canonicalize()
                    .unwrap_or(full_path)
                    .display()
                    .to_string(),
            );
        }

        let pending = ApprovalRequest::new_pending(
            format!("Publish LinkedIn: {}", raw.article_title),
            "tech-content-editor",
            ActionKind::PublishLinkedIn,
            AutonomyTier::OrangeApproval,
            raw.linkedin_post.clone(),
        );
        let queued_linkedin_approval_id = pending.id.clone();
        self.approvals.save_approval(&pending)?;

        if send_email_digest {
            let html = format!(
                "<h2>{}</h2><p>{}</p><h3>LinkedIn Draft (Awaiting 1-Click Approval)</h3><pre>{}</pre>",
                escape_html(&raw.article_title),
                escape_html(&raw.topic_summary),
                escape_html(&raw.linkedin_post)
            );
            let _ = self
                .mailer
                .send_html_report(&format!("[Andando Editorial] {}", raw.article_title), &html)
                .await;
        }

        Ok(EditorialBundle {
            topic_summary: raw.topic_summary,
            article_title: raw.article_title,
            article_slug: slug,
            article_markdown: raw.article_markdown,
            saved_article_path,
            linkedin_post: raw.linkedin_post,
            queued_linkedin_approval_id,
            generated_at: now,
        })
    }
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
