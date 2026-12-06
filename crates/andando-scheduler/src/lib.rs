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

pub use engine::{
    builtin_starter_missions, parse_flexible_cron, CronDispatchOutcome, SchedulerEngine,
};

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;

    use andando_core::{
        ActionKind, AlertChannelPort, ApprovalRepositoryPort, AutonomyTier, CompletionRequest,
        CompletionResponse, CoreResult, CronActionExecutorPort, CronJobSpec, CronRunRepositoryPort,
        EmailNotifierPort, LlmProviderPort, ModelProviderId, ProviderHealth,
        RagContextProviderPort, SafetyPolicy,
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

    struct CapturingRagLlm {
        seen_system: Arc<Mutex<String>>,
    }

    #[async_trait]
    impl LlmProviderPort for CapturingRagLlm {
        fn provider_id(&self) -> ModelProviderId {
            ModelProviderId::DeepSeek
        }

        async fn complete(&self, req: &CompletionRequest) -> CoreResult<CompletionResponse> {
            if let Ok(mut guard) = self.seen_system.lock() {
                *guard = req.system_prompt.clone();
            }
            Ok(CompletionResponse {
                provider: ModelProviderId::DeepSeek,
                model: "deepseek-chat".into(),
                content: "Audit summary using RAG context.".into(),
                reasoning_content: None,
                prompt_tokens: 90,
                completion_tokens: 45,
                estimated_cost_usd: 0.0001,
                latency_ms: 10,
            })
        }

        async fn health_check(&self) -> ProviderHealth {
            ProviderHealth {
                provider: ModelProviderId::DeepSeek,
                configured: true,
                reachable: true,
                detail: "capturing".into(),
            }
        }
    }

    struct StubRag;

    #[async_trait]
    impl RagContextProviderPort for StubRag {
        async fn retrieve_context(
            &self,
            _query: &str,
            _limit: usize,
        ) -> CoreResult<Option<String>> {
            Ok(Some(
                "\n\n[LONG-TERM SECOND BRAIN MEMORY]\n- **My Stack**: Rust + NestJS + AWS".into(),
            ))
        }
    }

    struct CountingAlertChannel {
        count: AtomicUsize,
    }

    #[async_trait]
    impl AlertChannelPort for CountingAlertChannel {
        fn channel_name(&self) -> &'static str {
            "mock_push"
        }

        async fn send_alert(&self, _title: &str, _body: &str) -> CoreResult<()> {
            self.count.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    #[test]
    fn parses_both_5_field_and_6_field_cron_expressions() {
        assert!(parse_flexible_cron("30 8 * * 1-5").is_ok());
        assert!(parse_flexible_cron("0 30 8 * * 1-5").is_ok());
        assert!(parse_flexible_cron("invalid cron").is_err());

        let starters = builtin_starter_missions();
        assert_eq!(starters.len(), 4);
        for spec in starters {
            assert!(parse_flexible_cron(&spec.cron_expression).is_ok());
        }
    }

    #[tokio::test]
    async fn scheduler_injects_rag_context_persists_run_history_and_sends_push_alert() {
        let store = Arc::new(
            SqliteStore::open_in_memory("scheduler_rag_hist_master_secret_32b!").expect("db"),
        );
        let root = workspace_root();
        let skills = Arc::new(
            FileSystemSkillRegistry::new(root.join("skills"), root.join("agents")).expect("skills"),
        );
        let seen_system = Arc::new(Mutex::new(String::new()));
        let router = Arc::new(MultiModelRouter::new(
            vec![Arc::new(CapturingRagLlm {
                seen_system: Arc::clone(&seen_system),
            })],
            store.clone(),
            5.0,
        ));
        let mailer = Arc::new(CountingMailer {
            sent: AtomicUsize::new(0),
        });
        let alerts = Arc::new(CountingAlertChannel {
            count: AtomicUsize::new(0),
        });

        let scheduler = SchedulerEngine::new(
            store.clone(),
            store.clone(),
            skills,
            router,
            mailer,
            SafetyPolicy::new(),
        )
        .with_run_repo(store.clone())
        .with_rag_provider(Arc::new(StubRag))
        .with_alert_channel(alerts.clone());

        let job = CronJobSpec::new(
            "RAG Cron Audit",
            "0 0 9 * * *",
            "growth-prospector",
            ActionKind::ReadFeed,
            "Match AWS Rust roles",
            false,
        )
        .expect("spec");
        scheduler.register_job(job.clone()).expect("register");

        let outcome = scheduler.dispatch_job(&job.id).await.expect("dispatch");
        assert!(matches!(outcome, CronDispatchOutcome::ExecutedAuto { .. }));
        assert_eq!(alerts.count.load(Ordering::SeqCst), 1);

        let captured = seen_system.lock().expect("lock").clone();
        assert!(captured.contains("[LONG-TERM SECOND BRAIN MEMORY]"));
        assert!(captured.contains("Rust + NestJS + AWS"));

        let runs = store.list_cron_runs(10).expect("list runs");
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].job_id, job.id);
        assert_eq!(runs[0].status, "executed_auto");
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

    struct StubPipelineExecutor;

    #[async_trait]
    impl CronActionExecutorPort for StubPipelineExecutor {
        async fn try_execute_pipeline(&self, job: &CronJobSpec) -> CoreResult<Option<String>> {
            Ok(Some(format!("Pipeline handled: {}", job.name)))
        }
    }

    #[tokio::test]
    async fn scheduler_prefers_domain_pipeline_executor_when_matched() {
        let store = Arc::new(
            SqliteStore::open_in_memory("scheduler_pipeline_master_secret_32b!").expect("db"),
        );
        let root = workspace_root();
        let skills = Arc::new(
            FileSystemSkillRegistry::new(root.join("skills"), root.join("agents")).expect("skills"),
        );
        let router = Arc::new(MultiModelRouter::new(Vec::new(), store.clone(), 5.0));
        let mailer = Arc::new(CountingMailer {
            sent: AtomicUsize::new(0),
        });
        let scheduler = SchedulerEngine::new(
            store.clone(),
            store.clone(),
            skills,
            router,
            mailer,
            SafetyPolicy::new(),
        )
        .with_run_repo(store.clone())
        .with_action_executor(Arc::new(StubPipelineExecutor));

        let job = CronJobSpec::new(
            "Real Pipeline Website Scan",
            "0 0 8 * * *",
            "growth-prospector",
            ActionKind::AuditWebsite,
            "Audit https://acme.example.com",
            false,
        )
        .expect("spec");
        scheduler.register_job(job.clone()).expect("register");

        let outcome = scheduler.dispatch_job(&job.id).await.expect("dispatch");
        match outcome {
            CronDispatchOutcome::ExecutedAuto { output, .. } => {
                assert_eq!(output, "Pipeline handled: Real Pipeline Website Scan");
            }
            other => panic!("expected ExecutedAuto, got {other:?}"),
        }
        assert_eq!(store.list_cron_runs(5).expect("runs").len(), 1);
    }
}
