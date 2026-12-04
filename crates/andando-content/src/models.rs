//! Domain models and filesystem-safe slug utilities for the Editorial & LinkedIn studio.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Dual editorial deliverable (long-form Markdown blog post + LinkedIn post) produced from news.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorialBundle {
    /// Concise synthesis of the source news or technical theme.
    pub topic_summary: String,
    /// Generated blog article title.
    pub article_title: String,
    /// Filesystem-safe URL slug derived from `article_title`.
    pub article_slug: String,
    /// Full practitioner Markdown article body.
    pub article_markdown: String,
    /// Canonical filesystem path if the Markdown article was saved on disk.
    pub saved_article_path: Option<String>,
    /// Punchy 120-220 word LinkedIn post draft.
    pub linkedin_post: String,
    /// Identifier of the `OrangeApproval` item created for 1-click LinkedIn publishing.
    pub queued_linkedin_approval_id: String,
    /// Creation timestamp.
    pub generated_at: DateTime<Utc>,
}

/// Receipt returned after publishing an approved post through LinkedIn's `/v2/ugcPosts` API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishLinkedInOutcome {
    /// LinkedIn UGC post URN (`urn:li:share:...` or `urn:li:ugcPost:...`).
    pub post_urn: String,
    /// UTC timestamp when the post went live.
    pub published_at: DateTime<Utc>,
}

/// Converts an arbitrary title into a clean, path-safe lowercase ASCII slug.
///
/// # Example
///
/// ```rust
/// use andando_content::slugify_title;
///
/// assert_eq!(
///     slugify_title("Why Rust + DeepSeek Wins in 2026!"),
///     "why-rust-deepseek-wins-in-2026"
/// );
/// ```
#[must_use]
pub fn slugify_title(title: &str) -> String {
    let mut slug = String::with_capacity(title.len());
    let mut prev_dash = false;

    for ch in title.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }

    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "andando-article".to_string()
    } else {
        trimmed
            .chars()
            .take(64)
            .collect::<String>()
            .trim_end_matches('-')
            .to_string()
    }
}
