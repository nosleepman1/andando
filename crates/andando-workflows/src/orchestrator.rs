//! Multi-agent concurrent DAG workflow orchestrator and curated automation templates.

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use tokio::task::JoinSet;
use uuid::Uuid;

use andando_core::{
    ActionKind, AgentToolExecutorPort, ApprovalRepositoryPort, ApprovalRequest, AutonomyTier,
    CoreError, CoreResult, RagContextProviderPort, RoutingPreference, SafetyPolicy,
    WorkflowRunRecord, WorkflowRunRepositoryPort, WorkflowSpec, WorkflowStatus, WorkflowStepResult,
    WorkflowStepSpec,
};
use andando_llm::MultiModelRouter;
use andando_skills::FileSystemSkillRegistry;

use crate::dag::{render_step_prompt, topological_layers, validate_workflow_spec};
use crate::react::ReactAgentRunner;

/// Real-time progress payload emitted when a workflow step transitions lifecycle state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowProgressEvent {
    /// Unique workflow run identifier.
    pub run_id: String,
    /// Template or specification identifier.
    pub workflow_id: String,
    /// DAG step identifier currently reporting progress.
    pub step_id: String,
    /// Agent profile slug executing or awaiting approval for the step.
    pub agent_slug: String,
    /// Canonical status string (`running`, `paused_approval`, `completed`, `failed`).
    pub status: String,
    /// Human-readable summary or error message.
    pub message: String,
}

/// Callback invoked synchronously by [`WorkflowOrchestrator`] on step transitions.
pub type WorkflowProgressCallback = Arc<dyn Fn(WorkflowProgressEvent) + Send + Sync>;

/// Returns Andando's curated multi-agent workflow templates.
#[must_use]
pub fn curated_workflow_templates() -> Vec<WorkflowSpec> {
    vec![
        WorkflowSpec {
            id: "clean-arch-feature-factory".into(),
            name: "Clean-Arch Feature Factory".into(),
            description: "Architects ports/adapters, implements Clean Code & security review in parallel, then prepares release summary."
                .into(),
            steps: vec![
                WorkflowStepSpec {
                    step_id: "design".into(),
                    title: "Architecture & Ports Blueprint".into(),
                    agent_slug: "architect".into(),
                    prompt_template: "Design a Clean Architecture plan for: {{input}}. Inspect relevant workspace files if helpful and specify domain models, ports, and tests.".into(),
                    depends_on: Vec::new(),
                    action_kind: ActionKind::GenerateCodeDraft,
                    max_react_steps: 4,
                },
                WorkflowStepSpec {
                    step_id: "implement".into(),
                    title: "Clean Code Implementation Draft".into(),
                    agent_slug: "fullstack-coder".into(),
                    prompt_template: "Based on the architecture blueprint below, draft the clean, immutable implementation and unit tests for '{{input}}'.\n\nBLUEPRINT:\n{{prev.design}}".into(),
                    depends_on: vec!["design".into()],
                    action_kind: ActionKind::GenerateCodeDraft,
                    max_react_steps: 5,
                },
                WorkflowStepSpec {
                    step_id: "security_review".into(),
                    title: "OWASP Security Audit".into(),
                    agent_slug: "security-code-reviewer".into(),
                    prompt_template: "Audit this planned design for input validation, auth boundaries, secrets hygiene, and injection vectors for '{{input}}'.\n\nBLUEPRINT:\n{{prev.design}}".into(),
                    depends_on: vec!["design".into()],
                    action_kind: ActionKind::AuditWebsite,
                    max_react_steps: 4,
                },
                WorkflowStepSpec {
                    step_id: "release_summary".into(),
                    title: "Engineering Release Summary".into(),
                    agent_slug: "tech-content-editor".into(),
                    prompt_template: "Synthesize a concise engineering changelog & rollout note.\n\nIMPLEMENTATION:\n{{prev.implement}}\n\nSECURITY AUDIT:\n{{prev.security_review}}".into(),
                    depends_on: vec!["implement".into(), "security_review".into()],
                    action_kind: ActionKind::DraftContent,
                    max_react_steps: 3,
                },
            ],
        },
        WorkflowSpec {
            id: "growth-outreach-autopilot".into(),
            name: "Growth Outreach Autopilot".into(),
            description: "Researches target opportunity, drafts tailored outreach pitch, and queues outbound email behind Orange safety approval."
                .into(),
            steps: vec![
                WorkflowStepSpec {
                    step_id: "audit_target".into(),
                    title: "Target Opportunity Audit".into(),
                    agent_slug: "growth-prospector".into(),
                    prompt_template: "Audit the target prospect or job fit using memory/skills and summarize top 3 concrete value levers for: {{input}}".into(),
                    depends_on: Vec::new(),
                    action_kind: ActionKind::AuditWebsite,
                    max_react_steps: 4,
                },
                WorkflowStepSpec {
                    step_id: "draft_pitch".into(),
                    title: "Tailored Outreach Pitch".into(),
                    agent_slug: "tech-content-editor".into(),
                    prompt_template: "Write a crisp outreach email & LinkedIn DM for '{{input}}' grounded in:\n{{prev.audit_target}}".into(),
                    depends_on: vec!["audit_target".into()],
                    action_kind: ActionKind::DraftContent,
                    max_react_steps: 3,
                },
                WorkflowStepSpec {
                    step_id: "send_outreach".into(),
                    title: "Send Outbound Prospect Email".into(),
                    agent_slug: "growth-prospector".into(),
                    prompt_template: "Dispatch approved outreach message for '{{input}}':\n{{prev.draft_pitch}}".into(),
                    depends_on: vec!["draft_pitch".into()],
                    action_kind: ActionKind::SendProspectEmail,
                    max_react_steps: 2,
                },
            ],
        },
        WorkflowSpec {
            id: "incident-triage-and-postmortem".into(),
            name: "Incident Triage & Postmortem".into(),
            description: "Runs read-only VPS diagnostics, analyzes root cause, drafts incident postmortem, and gates any service restart."
                .into(),
            steps: vec![
                WorkflowStepSpec {
                    step_id: "inspect_vps".into(),
                    title: "Read-Only Infrastructure Diagnostics".into(),
                    agent_slug: "devops-vps-operator".into(),
                    prompt_template: "Inspect memory and read-only diagnostics relevant to incident: {{input}}".into(),
                    depends_on: Vec::new(),
                    action_kind: ActionKind::SshReadDiagnostic,
                    max_react_steps: 4,
                },
                WorkflowStepSpec {
                    step_id: "root_cause".into(),
                    title: "Root Cause Analysis".into(),
                    agent_slug: "architect".into(),
                    prompt_template: "Determine probable root cause and safe remediation options for '{{input}}' given:\n{{prev.inspect_vps}}".into(),
                    depends_on: vec!["inspect_vps".into()],
                    action_kind: ActionKind::GenerateCodeDraft,
                    max_react_steps: 3,
                },
                WorkflowStepSpec {
                    step_id: "postmortem".into(),
                    title: "Blameless Postmortem Draft".into(),
                    agent_slug: "tech-content-editor".into(),
                    prompt_template: "Draft an internal incident postmortem for '{{input}}':\n{{prev.root_cause}}".into(),
                    depends_on: vec!["root_cause".into()],
                    action_kind: ActionKind::DraftContent,
                    max_react_steps: 3,
                },
                WorkflowStepSpec {
                    step_id: "restart_service".into(),
                    title: "Restart Affected Service".into(),
                    agent_slug: "devops-vps-operator".into(),
                    prompt_template: "Execute approved service restart for '{{input}}' based on postmortem:\n{{prev.postmortem}}".into(),
                    depends_on: vec!["postmortem".into()],
                    action_kind: ActionKind::SshRestartService,
                    max_react_steps: 2,
                },
            ],
        },
    ]
}

/// Concurrent wave-based DAG orchestrator integrating ReAct tool calling, RAG, SQLite persistence, and 3-tier safety.
pub struct WorkflowOrchestrator {
    router: Arc<MultiModelRouter>,
    tools: Arc<dyn AgentToolExecutorPort>,
    skills: Arc<FileSystemSkillRegistry>,
    run_repo: Arc<dyn WorkflowRunRepositoryPort>,
    approval_repo: Arc<dyn ApprovalRepositoryPort>,
    rag_provider: Option<Arc<dyn RagContextProviderPort>>,
    safety_policy: SafetyPolicy,
    progress_cb: Option<WorkflowProgressCallback>,
}

struct StepOutcome {
    step_id: String,
    agent_slug: String,
    result: CoreResult<crate::react::ReactExecutionResult>,
}

impl WorkflowOrchestrator {
    /// Creates a [`WorkflowOrchestrator`] with core routing, tool execution, skills, run storage, and approval queue dependencies.
    #[must_use]
    pub fn new(
        router: Arc<MultiModelRouter>,
        tools: Arc<dyn AgentToolExecutorPort>,
        skills: Arc<FileSystemSkillRegistry>,
        run_repo: Arc<dyn WorkflowRunRepositoryPort>,
        approval_repo: Arc<dyn ApprovalRepositoryPort>,
    ) -> Self {
        Self {
            router,
            tools,
            skills,
            run_repo,
            approval_repo,
            rag_provider: None,
            safety_policy: SafetyPolicy::new(),
            progress_cb: None,
        }
    }

    /// Attaches an optional semantic RAG provider for automatic cross-step memory enrichment.
    #[must_use]
    pub fn with_rag_provider(mut self, rag: Arc<dyn RagContextProviderPort>) -> Self {
        self.rag_provider = Some(rag);
        self
    }

    /// Overrides the default 3-tier [`SafetyPolicy`] used to gate step execution.
    #[must_use]
    pub fn with_safety_policy(mut self, policy: SafetyPolicy) -> Self {
        self.safety_policy = policy;
        self
    }

    /// Registers a real-time callback invoked whenever any workflow step updates state.
    #[must_use]
    pub fn with_progress_callback(mut self, cb: WorkflowProgressCallback) -> Self {
        self.progress_cb = Some(cb);
        self
    }

    /// Validates `spec`, schedules parallel Kahn topological waves, runs bounded ReAct loops, and persists the [`WorkflowRunRecord`].
    pub async fn execute_workflow(
        &self,
        spec: &WorkflowSpec,
        user_input: &str,
        routing: RoutingPreference,
    ) -> CoreResult<WorkflowRunRecord> {
        let clean_input = user_input.trim();
        if clean_input.is_empty() {
            return Err(CoreError::Validation(
                "workflow user_input must not be empty".into(),
            ));
        }
        validate_workflow_spec(spec)?;
        let layers = topological_layers(&spec.steps)?;

        let run_id = Uuid::new_v4().to_string();
        let started_at = Utc::now();
        let initial_record = WorkflowRunRecord {
            run_id: run_id.clone(),
            workflow_id: spec.id.clone(),
            workflow_name: spec.name.clone(),
            status: WorkflowStatus::Running,
            user_input: clean_input.to_string(),
            step_results: Vec::new(),
            total_cost_usd: 0.0,
            started_at,
            finished_at: None,
        };
        self.run_repo.save_workflow_run(&initial_record)?;

        let mut completed_outputs: BTreeMap<String, String> = BTreeMap::new();
        let mut step_results: Vec<WorkflowStepResult> = Vec::new();
        let mut total_cost_usd = 0.0f64;

        for wave in layers {
            let mut join_set: JoinSet<StepOutcome> = JoinSet::new();
            let mut wave_paused = false;

            for step in wave {
                let tier = self.safety_policy.evaluate(step.action_kind);
                if tier != AutonomyTier::GreenAuto {
                    let rendered =
                        render_step_prompt(&step.prompt_template, clean_input, &completed_outputs);
                    let approval = ApprovalRequest::new_pending(
                        format!("Workflow '{}' -> {}", spec.name, step.title),
                        step.agent_slug.clone(),
                        step.action_kind,
                        tier,
                        rendered,
                    );
                    self.approval_repo.save_approval(&approval)?;
                    let pause_msg = format!(
                        "Queued {} approval request '{}' before running step '{}'",
                        match tier {
                            AutonomyTier::OrangeApproval => "orange_approval",
                            AutonomyTier::RedRestricted => "red_restricted",
                            AutonomyTier::GreenAuto => "green_auto",
                        },
                        approval.id,
                        step.step_id
                    );
                    self.emit(
                        &run_id,
                        &spec.id,
                        &step.step_id,
                        &step.agent_slug,
                        WorkflowStatus::PausedApproval,
                        &pause_msg,
                    );
                    step_results.push(WorkflowStepResult {
                        step_id: step.step_id.clone(),
                        agent_slug: step.agent_slug.clone(),
                        status: WorkflowStatus::PausedApproval,
                        output: pause_msg,
                        provider: "safety_gate".into(),
                        model: "human_approval".into(),
                        cost_usd: 0.0,
                        tool_traces: Vec::new(),
                        approval_id: Some(approval.id),
                    });
                    wave_paused = true;
                    continue;
                }

                let step_id = step.step_id.clone();
                let agent_slug = step.agent_slug.clone();
                let rendered_prompt =
                    render_step_prompt(&step.prompt_template, clean_input, &completed_outputs);
                let max_react_steps = step.max_react_steps;

                let router = self.router.clone();
                let tools = self.tools.clone();
                let skills = self.skills.clone();
                let rag = self.rag_provider.clone();
                let step_routing = routing.clone();

                self.emit(
                    &run_id,
                    &spec.id,
                    &step_id,
                    &agent_slug,
                    WorkflowStatus::Running,
                    &format!("Starting step '{}' ({})", step.title, step.agent_slug),
                );

                join_set.spawn(async move {
                    let result = async {
                        let (agent_profile, _applied, mut system_prompt) =
                            skills.compose_agent_prompt(&agent_slug, &[])?;
                        if let Some(rag_port) = rag {
                            if let Ok(Some(rag_block)) =
                                rag_port.retrieve_context(&rendered_prompt, 4).await
                            {
                                system_prompt.push_str(&rag_block);
                            }
                        }

                        ReactAgentRunner::new(router, tools)
                            .run(
                                &system_prompt,
                                &rendered_prompt,
                                agent_profile.default_intent,
                                step_routing,
                                max_react_steps,
                            )
                            .await
                    }
                    .await;

                    StepOutcome {
                        step_id,
                        agent_slug,
                        result,
                    }
                });
            }

            let mut wave_failed = false;
            while let Some(joined) = join_set.join_next().await {
                match joined {
                    Ok(outcome) => match outcome.result {
                        Ok(exec) => {
                            total_cost_usd += exec.total_cost_usd;
                            completed_outputs.insert(outcome.step_id.clone(), exec.answer.clone());
                            self.emit(
                                &run_id,
                                &spec.id,
                                &outcome.step_id,
                                &outcome.agent_slug,
                                WorkflowStatus::Completed,
                                &exec.answer,
                            );
                            step_results.push(WorkflowStepResult {
                                step_id: outcome.step_id,
                                agent_slug: outcome.agent_slug,
                                status: WorkflowStatus::Completed,
                                output: exec.answer,
                                provider: exec.provider,
                                model: exec.model,
                                cost_usd: exec.total_cost_usd,
                                tool_traces: exec.tool_traces,
                                approval_id: None,
                            });
                        }
                        Err(err) => {
                            let reason = err.to_string();
                            self.emit(
                                &run_id,
                                &spec.id,
                                &outcome.step_id,
                                &outcome.agent_slug,
                                WorkflowStatus::Failed,
                                &reason,
                            );
                            step_results.push(WorkflowStepResult {
                                step_id: outcome.step_id,
                                agent_slug: outcome.agent_slug,
                                status: WorkflowStatus::Failed,
                                output: reason,
                                provider: "error".into(),
                                model: "none".into(),
                                cost_usd: 0.0,
                                tool_traces: Vec::new(),
                                approval_id: None,
                            });
                            wave_failed = true;
                        }
                    },
                    Err(join_err) => {
                        step_results.push(WorkflowStepResult {
                            step_id: "join_error".into(),
                            agent_slug: "orchestrator".into(),
                            status: WorkflowStatus::Failed,
                            output: format!("workflow task panic or cancellation: {join_err}"),
                            provider: "orchestrator".into(),
                            model: "none".into(),
                            cost_usd: 0.0,
                            tool_traces: Vec::new(),
                            approval_id: None,
                        });
                        wave_failed = true;
                    }
                }
            }

            let checkpoint_status = if wave_failed {
                WorkflowStatus::Failed
            } else if wave_paused {
                WorkflowStatus::PausedApproval
            } else {
                WorkflowStatus::Running
            };

            let checkpoint = initial_record.with_progress(
                checkpoint_status,
                step_results.clone(),
                total_cost_usd,
                if wave_failed || wave_paused {
                    Some(Utc::now())
                } else {
                    None
                },
            );
            self.run_repo.save_workflow_run(&checkpoint)?;

            if wave_failed || wave_paused {
                return Ok(checkpoint);
            }
        }

        let completed = initial_record.with_progress(
            WorkflowStatus::Completed,
            step_results,
            total_cost_usd,
            Some(Utc::now()),
        );
        self.run_repo.save_workflow_run(&completed)?;
        Ok(completed)
    }

    fn emit(
        &self,
        run_id: &str,
        workflow_id: &str,
        step_id: &str,
        agent_slug: &str,
        status: WorkflowStatus,
        message: &str,
    ) {
        if let Some(cb) = &self.progress_cb {
            cb(WorkflowProgressEvent {
                run_id: run_id.to_string(),
                workflow_id: workflow_id.to_string(),
                step_id: step_id.to_string(),
                agent_slug: agent_slug.to_string(),
                status: status.as_str().to_string(),
                message: message.chars().take(240).collect(),
            });
        }
    }
}
