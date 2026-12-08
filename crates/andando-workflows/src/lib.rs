//! # `andando-workflows` — Multi-Agent DAG Orchestrator & Bounded ReAct Loop
//!
//! Coordinates concurrent multi-agent execution pipelines across Andando's ECC `AGENT.md` personas
//! using Kahn's topological layering ([`topological_layers`]), bounded JSON ReAct tool-calling
//! loops ([`ReactAgentRunner`]), semantic RAG enrichment, SQLite run persistence, and 3-tier
//! safety approval gating.
//!
//! ## Example
//!
//! ```rust
//! use std::collections::BTreeMap;
//! use andando_workflows::render_step_prompt;
//!
//! let mut prev = BTreeMap::new();
//! prev.insert("design".to_string(), "Use Clean Architecture ports.".to_string());
//! let rendered = render_step_prompt(
//!     "Implement {{input}} following: {{prev.design}}",
//!     "OAuth2 login",
//!     &prev,
//! );
//! assert!(rendered.contains("Use Clean Architecture ports."));
//! ```

pub mod dag;
pub mod orchestrator;
pub mod react;

pub use dag::{render_step_prompt, topological_layers, validate_workflow_spec};
pub use orchestrator::{
    curated_workflow_templates, WorkflowOrchestrator, WorkflowProgressCallback,
    WorkflowProgressEvent,
};
pub use react::{ReactAgentRunner, ReactDecision, ReactExecutionResult};

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;

    use andando_core::{
        ActionKind, AgentToolExecutorPort, ApprovalRepositoryPort, ApprovalRequest,
        CompletionRequest, CompletionResponse, CoreError, CoreResult, LlmProviderPort,
        ModelProviderId, ProviderHealth, RoutingPreference, TaskIntent, TokenUsageRecord,
        UsageRepositoryPort, UsageSummary, WorkflowRunRecord, WorkflowRunRepositoryPort,
        WorkflowSpec, WorkflowStatus, WorkflowStepSpec,
    };
    use andando_llm::MultiModelRouter;
    use andando_skills::FileSystemSkillRegistry;

    use super::*;

    struct InMemoryUsageRepo;
    impl UsageRepositoryPort for InMemoryUsageRepo {
        fn record_usage(&self, _record: &TokenUsageRecord) -> CoreResult<()> {
            Ok(())
        }
        fn summarize_today(&self, daily_limit_usd: f64) -> CoreResult<UsageSummary> {
            Ok(UsageSummary {
                today_cost_usd: 0.0,
                daily_limit_usd,
                total_requests_today: 0,
                total_tokens_today: 0,
            })
        }
    }

    struct InMemoryRunRepo {
        runs: Mutex<Vec<WorkflowRunRecord>>,
    }
    impl InMemoryRunRepo {
        fn new() -> Self {
            Self {
                runs: Mutex::new(Vec::new()),
            }
        }
    }
    impl WorkflowRunRepositoryPort for InMemoryRunRepo {
        fn list_workflow_runs(&self, limit: usize) -> CoreResult<Vec<WorkflowRunRecord>> {
            let guard = self.runs.lock().expect("run repo lock");
            Ok(guard.iter().rev().take(limit).cloned().collect())
        }
        fn get_workflow_run(&self, run_id: &str) -> CoreResult<Option<WorkflowRunRecord>> {
            let guard = self.runs.lock().expect("run repo lock");
            Ok(guard.iter().find(|r| r.run_id == run_id).cloned())
        }
        fn save_workflow_run(&self, record: &WorkflowRunRecord) -> CoreResult<()> {
            let mut guard = self.runs.lock().expect("run repo lock");
            if let Some(existing) = guard.iter_mut().find(|r| r.run_id == record.run_id) {
                *existing = record.clone();
            } else {
                guard.push(record.clone());
            }
            Ok(())
        }
    }

    struct InMemoryApprovalRepo {
        items: Mutex<Vec<ApprovalRequest>>,
    }
    impl InMemoryApprovalRepo {
        fn new() -> Self {
            Self {
                items: Mutex::new(Vec::new()),
            }
        }
    }
    impl ApprovalRepositoryPort for InMemoryApprovalRepo {
        fn list_approvals(&self) -> CoreResult<Vec<ApprovalRequest>> {
            Ok(self.items.lock().expect("approval lock").clone())
        }
        fn get_approval(&self, id: &str) -> CoreResult<Option<ApprovalRequest>> {
            Ok(self
                .items
                .lock()
                .expect("approval lock")
                .iter()
                .find(|a| a.id == id)
                .cloned())
        }
        fn save_approval(&self, approval: &ApprovalRequest) -> CoreResult<()> {
            let mut guard = self.items.lock().expect("approval lock");
            if let Some(existing) = guard.iter_mut().find(|a| a.id == approval.id) {
                *existing = approval.clone();
            } else {
                guard.push(approval.clone());
            }
            Ok(())
        }
    }

    struct MockReactLlm {
        responses: Vec<String>,
        calls: AtomicUsize,
    }
    #[async_trait]
    impl LlmProviderPort for MockReactLlm {
        fn provider_id(&self) -> ModelProviderId {
            ModelProviderId::DeepSeek
        }
        async fn complete(&self, _req: &CompletionRequest) -> CoreResult<CompletionResponse> {
            let idx = self.calls.fetch_add(1, Ordering::SeqCst);
            let raw = self
                .responses
                .get(idx)
                .or_else(|| self.responses.last())
                .cloned()
                .ok_or_else(|| CoreError::ProviderFailure {
                    provider: "mock".into(),
                    reason: "no mock responses configured".into(),
                })?;
            Ok(CompletionResponse {
                provider: ModelProviderId::DeepSeek,
                model: "deepseek-reasoner".into(),
                content: raw,
                reasoning_content: None,
                prompt_tokens: 120,
                completion_tokens: 45,
                estimated_cost_usd: 0.002,
                latency_ms: 15,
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

    struct MockToolExecutor;
    #[async_trait]
    impl AgentToolExecutorPort for MockToolExecutor {
        async fn execute_tool(&self, tool_name: &str, arguments_json: &str) -> CoreResult<String> {
            Ok(format!("tool={tool_name};args={arguments_json}"))
        }
        fn available_tools(&self) -> Vec<&'static str> {
            vec!["memory_search", "workspace_list_files"]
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
    fn topological_layers_groups_diamond_dag_and_rejects_cycles() {
        let steps = vec![
            WorkflowStepSpec {
                step_id: "design".into(),
                title: "Design".into(),
                agent_slug: "architect".into(),
                prompt_template: "Plan {{input}}".into(),
                depends_on: vec![],
                action_kind: ActionKind::GenerateCodeDraft,
                max_react_steps: 2,
            },
            WorkflowStepSpec {
                step_id: "code".into(),
                title: "Code".into(),
                agent_slug: "fullstack-coder".into(),
                prompt_template: "Code {{prev.design}}".into(),
                depends_on: vec!["design".into()],
                action_kind: ActionKind::GenerateCodeDraft,
                max_react_steps: 2,
            },
            WorkflowStepSpec {
                step_id: "audit".into(),
                title: "Audit".into(),
                agent_slug: "security-code-reviewer".into(),
                prompt_template: "Audit {{prev.design}}".into(),
                depends_on: vec!["design".into()],
                action_kind: ActionKind::AuditWebsite,
                max_react_steps: 2,
            },
            WorkflowStepSpec {
                step_id: "merge".into(),
                title: "Merge".into(),
                agent_slug: "tech-content-editor".into(),
                prompt_template: "Summarize {{prev.code}} {{prev.audit}}".into(),
                depends_on: vec!["code".into(), "audit".into()],
                action_kind: ActionKind::DraftContent,
                max_react_steps: 2,
            },
        ];

        let layers = topological_layers(&steps).expect("valid diamond DAG");
        assert_eq!(layers.len(), 3);
        assert_eq!(layers[0].len(), 1);
        assert_eq!(layers[1].len(), 2);
        assert_eq!(layers[2].len(), 1);

        let cyclic = vec![
            WorkflowStepSpec {
                step_id: "a".into(),
                title: "A".into(),
                agent_slug: "architect".into(),
                prompt_template: "A".into(),
                depends_on: vec!["b".into()],
                action_kind: ActionKind::GenerateCodeDraft,
                max_react_steps: 2,
            },
            WorkflowStepSpec {
                step_id: "b".into(),
                title: "B".into(),
                agent_slug: "architect".into(),
                prompt_template: "B".into(),
                depends_on: vec!["a".into()],
                action_kind: ActionKind::GenerateCodeDraft,
                max_react_steps: 2,
            },
        ];
        assert!(topological_layers(&cyclic).is_err());
    }

    #[tokio::test]
    async fn react_runner_executes_tool_call_then_synthesizes_final_answer() {
        let provider = Arc::new(MockReactLlm {
            responses: vec![
                r#"{"action":"call_tool","thought":"check files","tool":"workspace_list_files","arguments":{"path":"crates"}}"#.into(),
                r#"{"action":"final_answer","thought":"done","answer":"Inspected crates cleanly."}"#.into(),
            ],
            calls: AtomicUsize::new(0),
        });
        let router = Arc::new(MultiModelRouter::new(
            vec![provider],
            Arc::new(InMemoryUsageRepo),
            5.0,
        ));
        let runner = ReactAgentRunner::new(router, Arc::new(MockToolExecutor));
        let outcome = runner
            .run(
                "You are an architect.",
                "List crates",
                TaskIntent::ArchitecturePlan,
                RoutingPreference::Auto,
                4,
            )
            .await
            .expect("react succeeds");

        assert_eq!(outcome.answer, "Inspected crates cleanly.");
        assert_eq!(outcome.tool_traces.len(), 1);
        assert_eq!(outcome.tool_traces[0].tool_name, "workspace_list_files");
    }

    #[tokio::test]
    async fn orchestrator_runs_wave_and_pauses_at_orange_safety_gate() {
        let provider = Arc::new(MockReactLlm {
            responses: vec![
                r#"{"action":"final_answer","thought":"audited","answer":"Strong target fit."}"#
                    .into(),
                r#"{"action":"final_answer","thought":"drafted","answer":"Draft outreach body."}"#
                    .into(),
            ],
            calls: AtomicUsize::new(0),
        });
        let router = Arc::new(MultiModelRouter::new(
            vec![provider],
            Arc::new(InMemoryUsageRepo),
            5.0,
        ));
        let root = workspace_root();
        let skills = Arc::new(
            FileSystemSkillRegistry::new(root.join("skills"), root.join("agents"))
                .expect("skills registry"),
        );
        let run_repo = Arc::new(InMemoryRunRepo::new());
        let approval_repo = Arc::new(InMemoryApprovalRepo::new());

        let events = Arc::new(Mutex::new(Vec::new()));
        let events_capture = events.clone();

        let orchestrator = WorkflowOrchestrator::new(
            router,
            Arc::new(MockToolExecutor),
            skills,
            run_repo.clone(),
            approval_repo.clone(),
        )
        .with_progress_callback(Arc::new(move |ev| {
            events_capture.lock().expect("events lock").push(ev);
        }));

        let templates = curated_workflow_templates();
        let outreach: &WorkflowSpec = templates
            .iter()
            .find(|w| w.id == "growth-outreach-autopilot")
            .expect("outreach template");

        let record = orchestrator
            .execute_workflow(outreach, "Acme DevTools", RoutingPreference::Auto)
            .await
            .expect("workflow paused cleanly");

        assert_eq!(record.status, WorkflowStatus::PausedApproval);
        assert_eq!(record.step_results.len(), 3);
        assert_eq!(
            record.step_results[2].status,
            WorkflowStatus::PausedApproval
        );
        assert_eq!(
            approval_repo
                .list_approvals()
                .expect("list approvals")
                .len(),
            1
        );
        assert!(!events.lock().expect("events lock").is_empty());
    }
}
