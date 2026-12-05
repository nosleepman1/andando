//! RSS 2.0 / Atom job feed parser and polyglot stack opportunity matcher.

use std::sync::Arc;
use std::time::Duration;

use reqwest::Client;

use andando_core::{
    ActionKind, ApprovalRepositoryPort, ApprovalRequest, AutonomyTier, CompletionRequest,
    CoreError, CoreResult, RoutingPreference, TaskIntent,
};
use andando_llm::MultiModelRouter;
use andando_skills::FileSystemSkillRegistry;

use crate::models::{validate_public_http_url, JobListingItem, MatchedJobOpportunity};

const DEFAULT_PROFILE_KEYWORDS: &[&str] = &[
    "laravel",
    "nestjs",
    "adonis",
    "spring boot",
    "springboot",
    "rust",
    "axum",
    "clean architecture",
    "typescript",
    "aws",
    "docker",
    "postgresql",
];

/// Parses RSS 2.0 (`<item>`) or Atom (`<entry>`) XML feeds into [`JobListingItem`] records.
///
/// # Example
///
/// ```rust
/// use andando_growth::parse_feed_entries;
///
/// let rss = r#"<rss><channel><item>
///   <title>Senior NestJS &amp; Rust Architect</title>
///   <link>https://jobs.example.com/42</link>
///   <description><![CDATA[Clean Architecture on AWS]]></description>
/// </item></channel></rss>"#;
/// let items = parse_feed_entries(rss);
/// assert_eq!(items.len(), 1);
/// assert_eq!(items[0].title, "Senior NestJS & Rust Architect");
/// ```
#[must_use]
pub fn parse_feed_entries(xml: &str) -> Vec<JobListingItem> {
    let item_tag = if xml.contains("<entry") && !xml.contains("<item") {
        "entry"
    } else {
        "item"
    };

    let mut out = Vec::new();
    let open_marker = format!("<{item_tag}");
    let close_marker = format!("</{item_tag}>");
    let mut remainder = xml;

    while let Some(start) = remainder.find(&open_marker) {
        let after_open = &remainder[start..];
        let Some(gt) = after_open.find('>') else {
            break;
        };
        let inner_slice = &after_open[gt + 1..];
        let Some(end) = inner_slice.find(&close_marker) else {
            break;
        };

        let block = &inner_slice[..end];
        remainder = &inner_slice[end + close_marker.len()..];

        let title = extract_xml_field(block, "title").unwrap_or_default();
        let link = extract_xml_field(block, "link")
            .or_else(|| extract_atom_link_href(block))
            .unwrap_or_default();
        let summary = extract_xml_field(block, "description")
            .or_else(|| extract_xml_field(block, "summary"))
            .or_else(|| extract_xml_field(block, "content"))
            .unwrap_or_default();
        let published_at =
            extract_xml_field(block, "pubDate").or_else(|| extract_xml_field(block, "updated"));

        if !title.is_empty() {
            out.push(JobListingItem {
                title,
                link,
                summary,
                published_at,
            });
        }
    }

    out
}

/// Scores a [`JobListingItem`] (`0..=100`) against desired technology & architecture keywords.
#[must_use]
pub fn score_job_stack_fit(
    listing: &JobListingItem,
    custom_keywords: &[String],
) -> (u8, Vec<String>) {
    let haystack = format!("{} {}", listing.title, listing.summary).to_lowercase();
    let keywords: Vec<String> = if custom_keywords.is_empty() {
        DEFAULT_PROFILE_KEYWORDS
            .iter()
            .map(|s| (*s).to_string())
            .collect()
    } else {
        custom_keywords
            .iter()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect()
    };

    let mut matched = Vec::new();
    for kw in &keywords {
        if haystack.contains(kw) && !matched.contains(kw) {
            matched.push(kw.clone());
        }
    }

    let base = u16::try_from(matched.len()).unwrap_or(0) * 24;
    let bonus = if haystack.contains("senior")
        || haystack.contains("lead")
        || haystack.contains("architect")
        || haystack.contains("freelance")
    {
        15
    } else {
        0
    };

    let score = (base + bonus).min(100) as u8;
    (score, matched)
}

/// Scans job/freelance RSS feeds, filters strong stack matches, and queues tailored applications.
pub struct CareerOpportunityMatcher {
    skills: Arc<FileSystemSkillRegistry>,
    router: Arc<MultiModelRouter>,
    approvals: Arc<dyn ApprovalRepositoryPort>,
    client: Client,
    allow_loopback_feeds: bool,
}

impl CareerOpportunityMatcher {
    /// Creates a production [`CareerOpportunityMatcher`] with SSRF protection active.
    pub fn new(
        skills: Arc<FileSystemSkillRegistry>,
        router: Arc<MultiModelRouter>,
        approvals: Arc<dyn ApprovalRepositoryPort>,
    ) -> CoreResult<Self> {
        Self::with_loopback_policy(skills, router, approvals, false)
    }

    /// Creates a [`CareerOpportunityMatcher`] with configurable loopback policy for tests.
    pub fn with_loopback_policy(
        skills: Arc<FileSystemSkillRegistry>,
        router: Arc<MultiModelRouter>,
        approvals: Arc<dyn ApprovalRepositoryPort>,
        allow_loopback_feeds: bool,
    ) -> CoreResult<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(15))
            .user_agent("AndandoCareerMatcher/0.3")
            .build()
            .map_err(|e| CoreError::ProviderFailure {
                provider: "career-matcher".into(),
                reason: e.to_string(),
            })?;

        Ok(Self {
            skills,
            router,
            approvals,
            client,
            allow_loopback_feeds,
        })
    }

    /// Fetches `feed_url`, scores roles against `keywords`, generates tailored pitches for roles
    /// scoring `>= min_score`, and optionally parks them in `OrangeApproval`.
    pub async fn match_from_feed(
        &self,
        feed_url: &str,
        keywords: &[String],
        min_score: u8,
        queue_applications: bool,
    ) -> CoreResult<Vec<MatchedJobOpportunity>> {
        let validated = validate_public_http_url(feed_url, self.allow_loopback_feeds)?;
        let xml = self
            .client
            .get(validated)
            .send()
            .await
            .map_err(|e| CoreError::ProviderFailure {
                provider: "career-matcher".into(),
                reason: format!("failed fetching feed: {e}"),
            })?
            .text()
            .await
            .map_err(|e| CoreError::ProviderFailure {
                provider: "career-matcher".into(),
                reason: format!("failed reading feed XML: {e}"),
            })?;

        let entries = parse_feed_entries(&xml);
        let mut candidates: Vec<(JobListingItem, u8, Vec<String>)> = entries
            .into_iter()
            .map(|item| {
                let (score, kws) = score_job_stack_fit(&item, keywords);
                (item, score, kws)
            })
            .filter(|(_, score, _)| *score >= min_score)
            .collect();

        candidates.sort_by_key(|a| std::cmp::Reverse(a.1));
        candidates.truncate(5);

        let (_, _, system_prompt) = self
            .skills
            .compose_agent_prompt("growth-prospector", &["career-job-matcher".into()])?;

        let mut matched_out = Vec::with_capacity(candidates.len());
        for (listing, match_score, matched_keywords) in candidates {
            let prompt = format!(
                "Role: {}\nURL: {}\nMatched Stack: {}\nSummary:\n{}\n\n\
                 Draft a concise, high-impact application message tailored to this exact role.",
                listing.title,
                listing.link,
                matched_keywords.join(", "),
                listing.summary
            );

            let llm_resp = self
                .router
                .execute(&CompletionRequest {
                    system_prompt: system_prompt.clone(),
                    history: Vec::new(),
                    user_prompt: prompt,
                    intent: TaskIntent::EditorialWriting,
                    routing: RoutingPreference::Auto,
                    expect_json: false,
                    temperature: 0.4,
                    estimated_context_tokens: 1_000,
                    stream_id: None,
                })
                .await?;

            let mut queued_approval_id = None;
            if queue_applications {
                let pending = ApprovalRequest::new_pending(
                    format!("Job Application ({match_score}%): {}", listing.title),
                    "growth-prospector",
                    ActionKind::SubmitJobApplication,
                    AutonomyTier::OrangeApproval,
                    format!("Apply URL: {}\n\n{}", listing.link, llm_resp.content),
                );
                queued_approval_id = Some(pending.id.clone());
                self.approvals.save_approval(&pending)?;
            }

            matched_out.push(MatchedJobOpportunity {
                listing,
                match_score,
                matched_keywords,
                tailored_pitch: llm_resp.content,
                queued_approval_id,
            });
        }

        Ok(matched_out)
    }
}

fn extract_xml_field(block: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let start = block.find(&open)?;
    let gt = block[start..].find('>')?;
    let body_start = start + gt + 1;
    let end = block[body_start..].find(&close)?;
    let raw = block[body_start..body_start + end].trim();
    let unwrapped = raw
        .strip_prefix("<![CDATA[")
        .and_then(|s| s.strip_suffix("]]>"))
        .unwrap_or(raw);
    let decoded = unwrapped
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if decoded.is_empty() {
        None
    } else {
        Some(decoded)
    }
}

fn extract_atom_link_href(block: &str) -> Option<String> {
    let start = block.find("<link")?;
    let gt = block[start..].find('>')?;
    let tag_slice = &block[start..start + gt];
    let href_pos = tag_slice.find("href=\"")?;
    let rest = &tag_slice[href_pos + 6..];
    let end_quote = rest.find('"')?;
    Some(rest[..end_quote].to_string())
}
