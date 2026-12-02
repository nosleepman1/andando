//! # `andando-scheduler` — 24/7 Cron Engine & Human-in-the-Loop Gate
//!
//! Evaluates standard 5-field (`30 8 * * 1-5`) and 6-field (`0 30 8 * * 1-5`) cron schedules via
//! [`parse_flexible_cron`] and dispatches missions through [`SchedulerEngine`]:
//! - **`GreenAuto`** tasks execute end-to-end and optionally send branded HTML email digests.
//! - **`OrangeApproval`** and **`RedRestricted`** tasks generate drafts and park safely in the
//!   persistent approval queue for 1-click Desktop or Smartphone confirmation.
//!
//! ## Example
//!
//! ```rust
//! use andando_scheduler::parse_flexible_cron;
//!
//! assert!(parse_flexible_cron("0 8 * * 1-5").is_ok());
//! assert!(parse_flexible_cron("0 0 8 * * 1-5").is_ok());
//! ```

pub mod engine;

pub use engine::{parse_flexible_cron, CronDispatchOutcome, SchedulerEngine};

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use async_trait::async_trait;

    use andando_core::{
        ActionKind, ApprovalRepositoryPort, AutonomyTier, CompletionRequest, CompletionResponse,
        CoreResult, CronJobSpec, EmailNotifierPort, LlmProviderPort, ModelProviderId,
        ProviderHealth, SafetyPolicy,
    };
    use andando_db::SqliteStore;
    use andando_llm::MultiModelRouter;
    use andando_skills::FileSystemSkillRegistry;

    use super::*;

    struct StubLlm;

    #[async_trait]
    impl LlmProviderPort for StubLlm {
        fn provider_id(&self) -> ModelProviderId {
            ModelProviderId::DeepSeek
        }

        async fn complete(&self, _req: &CompletionRequest) -> CoreResult<CompletionResponse> {
            Ok(CompletionResponse {
                provider: ModelProviderId::DeepSeek,
                model: "deepseek-chat".into(),
                content: "Generated draft content for scheduled mission".into(),
                reasoning_content: None,
                prompt_tokens: 80,
                completion_tokens: 120,
                estimated_cost_usd: 0.0002,
                latency_ms: 15,
            })
        }

        async fn health_check(&self) -> ProviderHealth {
            ProviderHealth {
                provider: ModelProviderId::DeepSeek,
                configured: true,
                reachable: true,
                detail: "stub".into(),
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

    fn workspace_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("workspace root")
            .to_path_buf()
    }

    #[test]
    fn parses_both_5_field_and_6_field_cron_expressions() {
        assert!(parse_flexible_cron("30 8 * * 1-5").is_ok());
        assert!(parse_flexible_cron("0 30 8 * * 1-5").is_ok());
        assert!(parse_flexible_cron("invalid cron").is_err());
    }

    #[tokio::test]
    async fn green_cron_executes_and_emails_while_orange_cron_parks_in_approval_queue() {
        let store = Arc::new(
            SqliteStore::open_in_memory("scheduler_test_master_secret_key_32b!").expect("db"),
        );
        let root = workspace_root();
        let skills = Arc::new(
            FileSystemSkillRegistry::new(root.join("skills"), root.join("agents")).expect("skills"),
        );
        let router = Arc::new(MultiModelRouter::new(
            vec![Arc::new(StubLlm)],
            store.clone(),
            5.0,
        ));
        let mailer = Arc::new(CountingMailer {
            sent: AtomicUsize::new(0),
        });

        let scheduler = SchedulerEngine::new(
            store.clone(),
            store.clone(),
            skills,
            router,
            mailer.clone(),
            SafetyPolicy::new(),
        );

        // 1. Green action -> runs immediately & emails digest
        let green_job = CronJobSpec::new(
            "Morning Redesign Audit",
            "30 8 * * *",
            "growth-prospector",
            ActionKind::AuditWebsite,
            "Scan 10 local clinic sites",
            true,
        )
        .expect("green spec");
        scheduler.register_job(green_job.clone()).expect("register");

        let green_res = scheduler
            .dispatch_job(&green_job.id)
            .await
            .expect("dispatch green");
        assert!(matches!(
            green_res,
            CronDispatchOutcome::ExecutedAuto {
                email_sent: true,
                ..
            }
        ));
        assert_eq!(mailer.sent.load(Ordering::SeqCst), 1);

        // 2. Orange action -> generates LinkedIn post draft, parks in approval queue!
        let orange_job = CronJobSpec::new(
            "Publish LinkedIn Thought Leadership",
            "0 9 * * 2,4",
            "tech-content-editor",
            ActionKind::PublishLinkedIn,
            "Write and publish LinkedIn post on Clean Architecture in Rust",
            false,
        )
        .expect("orange spec");
        scheduler
            .register_job(orange_job.clone())
            .expect("register");

        let orange_res = scheduler
            .dispatch_job(&orange_job.id)
            .await
            .expect("dispatch orange");
        assert!(matches!(
            orange_res,
            CronDispatchOutcome::QueuedForApproval {
                tier: AutonomyTier::OrangeApproval,
                ..
            }
        ));
        assert_eq!(store.list_approvals().expect("approvals").len(), 1);
    }
}
