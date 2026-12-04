//! # `andando-growth` — Client Website Redesign Auditor & Career Opportunity Matcher
//!
//! Powers Phase 3's autonomous business development and freelance/career monitoring workflows:
//!
//! 1. **Website Redesign Lead Scanner ([`WebsiteRedesignAuditor`])**: Concurrently audits target
//!    company websites (`TTFB`, `HTTPS`, mobile viewport, SEO tags, OpenGraph, legacy markup),
//!    computes a `0..=100` redesign opportunity score, drafts consultative outreach via the LLM
//!    router, parks emails in `OrangeApproval`, and delivers executive HTML reports.
//! 2. **Career & Freelance Matcher ([`CareerOpportunityMatcher`])**: Parses RSS 2.0 / Atom feeds,
//!    scores roles against the operator's polyglot Clean Architecture stack, and prepares tailored
//!    applications in the 1-click approval queue.
//!
//! ## Example
//!
//! ```rust
//! use andando_growth::{analyze_html_signals, score_redesign_opportunity};
//!
//! let html = "<!doctype html><html><head><title>Modern</title><meta name=\"viewport\" content=\"width=device-width\"><meta name=\"description\" content=\"Clean\"><meta property=\"og:title\" content=\"Modern\"></head><body><h1>Hi</h1></body></html>";
//! let signals = analyze_html_signals("https://modern.example.com", 200, 120, html);
//! let (score, findings) = score_redesign_opportunity(&signals);
//! assert_eq!(score, 0);
//! assert!(findings.is_empty());
//! ```

pub mod auditor;
pub mod career;
pub mod html_inspector;
pub mod models;

pub use auditor::WebsiteRedesignAuditor;
pub use career::{parse_feed_entries, score_job_stack_fit, CareerOpportunityMatcher};
pub use html_inspector::{analyze_html_signals, score_redesign_opportunity};
pub use models::{
    validate_public_http_url, JobListingItem, MatchedJobOpportunity, WebsiteRedesignReport,
    WebsiteTechnicalSignals,
};

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use async_trait::async_trait;
    use axum::routing::get;
    use axum::Router;
    use tokio::net::TcpListener;

    use andando_core::{
        ApprovalRepositoryPort, CompletionRequest, CompletionResponse, CoreResult,
        EmailNotifierPort, LlmProviderPort, ModelProviderId, ProviderHealth,
    };
    use andando_db::SqliteStore;
    use andando_llm::MultiModelRouter;
    use andando_skills::FileSystemSkillRegistry;

    use super::*;

    struct GrowthMockLlm;

    #[async_trait]
    impl LlmProviderPort for GrowthMockLlm {
        fn provider_id(&self) -> ModelProviderId {
            ModelProviderId::DeepSeek
        }

        async fn complete(&self, _req: &CompletionRequest) -> CoreResult<CompletionResponse> {
            Ok(CompletionResponse {
                provider: ModelProviderId::DeepSeek,
                model: "deepseek-chat".into(),
                content: "Bonjour, suite à l'audit technique de votre site...".into(),
                reasoning_content: None,
                prompt_tokens: 120,
                completion_tokens: 140,
                estimated_cost_usd: 0.0002,
                latency_ms: 14,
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

    struct CountingMailer {
        sent: AtomicUsize,
    }

    #[async_trait]
    impl EmailNotifierPort for CountingMailer {
        async fn send_html_report(&self, _subject: &str, _html_body: &str) -> CoreResult<()> {
            self.sent.fetch_add(1, Ordering::SeqCst);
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

    #[test]
    fn ssrf_validator_blocks_private_and_loopback_ips_in_production_mode() {
        assert!(validate_public_http_url("http://127.0.0.1:4747", false).is_err());
        assert!(validate_public_http_url("http://10.0.0.5/admin", false).is_err());
        assert!(validate_public_http_url("http://192.168.1.1", false).is_err());
        assert!(validate_public_http_url("http://localhost:3000", false).is_err());
        assert!(validate_public_http_url("https://client-site.example.org", false).is_ok());
    }

    #[tokio::test]
    async fn website_auditor_and_career_matcher_score_and_queue_orange_approvals() {
        let mock_web = Router::new()
            .route(
                "/legacy-company",
                get(|| async {
                    "<html><body><table><tr><td><table><tr><td>Old Site</td></tr></table></td></tr></table></body></html>"
                }),
            )
            .route(
                "/jobs.xml",
                get(|| async {
                    r#"<rss version="2.0"><channel>
                        <item>
                            <title>Senior Backend Engineer (NestJS, Laravel, Rust)</title>
                            <link>https://jobs.example.org/senior-polyglot</link>
                            <description>Build Clean Architecture microservices on AWS.</description>
                        </item>
                    </channel></rss>"#
                }),
            );

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, mock_web).await;
        });

        let store = Arc::new(
            SqliteStore::open_in_memory("growth_test_master_secret_32_bytes!!").expect("db"),
        );
        let root = repo_root();
        let skills = Arc::new(
            FileSystemSkillRegistry::new(root.join("skills"), root.join("agents")).expect("skills"),
        );
        let router = Arc::new(MultiModelRouter::new(
            vec![Arc::new(GrowthMockLlm)],
            store.clone(),
            5.0,
        ));
        let mailer = Arc::new(CountingMailer {
            sent: AtomicUsize::new(0),
        });

        let auditor = WebsiteRedesignAuditor::with_loopback_policy(
            skills.clone(),
            router.clone(),
            store.clone(),
            mailer.clone(),
            true,
        )
        .expect("auditor");

        let reports = auditor
            .audit_targets(&[format!("http://{addr}/legacy-company")], true, true)
            .await
            .expect("audit");
        assert_eq!(reports.len(), 1);
        assert!(reports[0].opportunity_score >= 70);
        assert!(reports[0].queued_approval_id.is_some());
        assert_eq!(mailer.sent.load(Ordering::SeqCst), 1);

        let matcher =
            CareerOpportunityMatcher::with_loopback_policy(skills, router, store.clone(), true)
                .expect("matcher");

        let matched = matcher
            .match_from_feed(&format!("http://{addr}/jobs.xml"), &[], 40, true)
            .await
            .expect("match jobs");
        assert_eq!(matched.len(), 1);
        assert!(matched[0].match_score >= 70);
        assert_eq!(store.list_approvals().expect("approvals").len(), 2);
    }
}
