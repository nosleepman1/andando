//! # `andando-content` — News-to-Article Markdown Studio & Guarded LinkedIn Publisher
//!
//! Automates Phase 3's thought-leadership and content pipeline:
//!
//! 1. **News Ingestion & Synthesis ([`NewsToEditorialStudio`])**: Reads live tech/AI RSS feeds or
//!    custom angles, synthesizes a deep practitioner Markdown blog article (persisted directly to
//!    disk), and drafts an authentic LinkedIn post parked in `OrangeApproval`.
//! 2. **Guarded LinkedIn Publishing ([`LinkedInPublisher`])**: Enforces human 1-click consent
//!    before posting to LinkedIn's official `/v2/ugcPosts` endpoint using credentials stored in
//!    the encrypted `AES-256-GCM` vault.
//!
//! ## Example
//!
//! ```rust
//! use andando_content::slugify_title;
//!
//! assert_eq!(slugify_title("Clean Architecture in Rust & NestJS"), "clean-architecture-in-rust-nestjs");
//! ```

pub mod linkedin;
pub mod models;
pub mod studio;

pub use linkedin::LinkedInPublisher;
pub use models::{slugify_title, EditorialBundle, PublishLinkedInOutcome};
pub use studio::NewsToEditorialStudio;

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use async_trait::async_trait;
    use axum::routing::{get, post};
    use axum::{Json, Router};
    use serde_json::json;
    use tokio::net::TcpListener;
    use uuid::Uuid;

    use andando_core::{
        ApprovalRepositoryPort, CompletionRequest, CompletionResponse, CoreResult,
        EmailNotifierPort, LlmProviderPort, ModelProviderId, ProviderHealth, SecretVaultPort,
    };
    use andando_db::SqliteStore;
    use andando_llm::MultiModelRouter;
    use andando_skills::FileSystemSkillRegistry;

    use super::*;

    struct EditorialMockLlm;

    #[async_trait]
    impl LlmProviderPort for EditorialMockLlm {
        fn provider_id(&self) -> ModelProviderId {
            ModelProviderId::DeepSeek
        }

        async fn complete(&self, _req: &CompletionRequest) -> CoreResult<CompletionResponse> {
            let content = json!({
                "topic_summary": "Rust 1.100 async improvements for AI agents",
                "article_title": "Building Zero-Bloat AI Agents in Rust",
                "article_markdown": "# Building Zero-Bloat AI Agents in Rust\n\nClean Architecture matters.",
                "linkedin_post": "Why run a 2 GB runtime when a 20 MB Rust binary runs 24/7 on a VPS?"
            })
            .to_string();

            Ok(CompletionResponse {
                provider: ModelProviderId::DeepSeek,
                model: "deepseek-chat".into(),
                content,
                reasoning_content: None,
                prompt_tokens: 180,
                completion_tokens: 220,
                estimated_cost_usd: 0.0003,
                latency_ms: 18,
            })
        }

        async fn health_check(&self) -> ProviderHealth {
            ProviderHealth {
                provider: ModelProviderId::DeepSeek,
                configured: true,
                reachable: true,
                detail: "mock".into(),
            }
        }
    }

    struct NoopMailer;

    #[async_trait]
    impl EmailNotifierPort for NoopMailer {
        async fn send_html_report(&self, _subject: &str, _html_body: &str) -> CoreResult<()> {
            Ok(())
        }
    }

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("root")
            .to_path_buf()
    }

    #[tokio::test]
    async fn studio_writes_markdown_article_to_disk_and_linkedin_publisher_enforces_approval() {
        let mock_srv = Router::new()
            .route(
                "/news.xml",
                get(|| async {
                    r#"<rss version="2.0"><channel><item>
                        <title>Rust Async Agents</title>
                        <link>https://blog.example.org/rust-agents</link>
                        <description>Low-memory autonomous daemons.</description>
                    </item></channel></rss>"#
                }),
            )
            .route(
                "/v2/ugcPosts",
                post(|| async { Json(json!({ "id": "urn:li:share:778899" })) }),
            );

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, mock_srv).await;
        });

        let store = Arc::new(
            SqliteStore::open_in_memory("content_test_master_secret_32_bytes!").expect("db"),
        );
        store
            .put_secret("LINKEDIN_ACCESS_TOKEN", "li_token_secret_123")
            .expect("token");
        store
            .put_secret("LINKEDIN_AUTHOR_URN", "urn:li:person:abc123")
            .expect("urn");

        let root = repo_root();
        let skills = Arc::new(
            FileSystemSkillRegistry::new(root.join("skills"), root.join("agents")).expect("skills"),
        );
        let router = Arc::new(MultiModelRouter::new(
            vec![Arc::new(EditorialMockLlm)],
            store.clone(),
            5.0,
        ));

        let studio = NewsToEditorialStudio::with_loopback_policy(
            skills,
            router,
            store.clone(),
            Arc::new(NoopMailer),
            true,
        )
        .expect("studio");

        let temp_articles =
            std::env::temp_dir().join(format!("andando-articles-{}", Uuid::new_v4()));
        let bundle = studio
            .generate_bundle(
                &[format!("http://{addr}/news.xml")],
                "",
                Some(&temp_articles),
                true,
            )
            .await
            .expect("generate bundle");

        let saved_path = bundle.saved_article_path.expect("saved path");
        assert!(PathBuf::from(&saved_path).is_file());

        let publisher =
            LinkedInPublisher::new(store.clone(), store.clone(), format!("http://{addr}"))
                .expect("publisher");

        // Blocked before approval!
        assert!(publisher
            .publish_approved_post(&bundle.queued_linkedin_approval_id)
            .await
            .is_err());

        // Approve -> publishes cleanly!
        let pending = store
            .get_approval(&bundle.queued_linkedin_approval_id)
            .expect("get")
            .expect("exists");
        let approved = pending
            .approve(Some("Ready to post".into()), false)
            .expect("approve");
        store.save_approval(&approved).expect("save");

        let published = publisher
            .publish_approved_post(&bundle.queued_linkedin_approval_id)
            .await
            .expect("publish");
        assert_eq!(published.post_urn, "urn:li:share:778899");

        let _ = std::fs::remove_dir_all(temp_articles);
    }
}
