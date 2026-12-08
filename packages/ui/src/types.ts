export type ServerMode = "local" | "remote_vps";
export type ModelProviderId = "deep_seek" | "gemini" | "ollama";
export type AutonomyTier = "green_auto" | "orange_approval" | "red_restricted";
export type ApprovalStatus = "pending" | "approved" | "rejected";

export type ActionKind =
  | "read_feed"
  | "audit_website"
  | "ssh_read_diagnostic"
  | "send_self_email_report"
  | "draft_content"
  | "generate_code_draft"
  | "publish_linked_in"
  | "send_prospect_email"
  | "submit_job_application"
  | "open_git_hub_pr"
  | "ssh_restart_service"
  | "ssh_system_mutation"
  | "database_destructive"
  | "secret_rotation";

export interface ApiEnvelope<T> {
  readonly success: boolean;
  readonly data: T | null;
  readonly error: string | null;
  readonly meta: {
    readonly timestamp: string;
  };
}

export interface ProviderHealth {
  readonly provider: ModelProviderId;
  readonly configured: boolean;
  readonly reachable: boolean;
  readonly detail: string;
}

export interface UsageSummary {
  readonly today_cost_usd: number;
  readonly daily_limit_usd: number;
  readonly total_requests_today: number;
  readonly total_tokens_today: number;
}

export interface SystemHealthSnapshot {
  readonly app: string;
  readonly version: string;
  readonly mode: ServerMode;
  readonly providers: readonly ProviderHealth[];
  readonly usage: UsageSummary;
  readonly pending_approvals: number;
  readonly active_crons: number;
}

export interface SkillDefinition {
  readonly slug: string;
  readonly name: string;
  readonly description: string;
  readonly tags: readonly string[];
  readonly default_tier: AutonomyTier;
  readonly instructions_markdown: string;
}

export interface AgentProfile {
  readonly slug: string;
  readonly name: string;
  readonly role: string;
  readonly default_intent: string;
  readonly skill_slugs: readonly string[];
  readonly system_directive: string;
}

export interface CronJobSpec {
  readonly id: string;
  readonly name: string;
  readonly cron_expression: string;
  readonly agent_slug: string;
  readonly action_kind: ActionKind;
  readonly prompt_payload: string;
  readonly send_email_report: boolean;
  readonly enabled: boolean;
  readonly last_run_at: string | null;
  readonly created_at: string;
}

export interface ApprovalRequest {
  readonly id: string;
  readonly title: string;
  readonly agent_slug: string;
  readonly action_kind: ActionKind;
  readonly tier: AutonomyTier;
  readonly payload_preview: string;
  readonly status: ApprovalStatus;
  readonly decision_note: string | null;
  readonly created_at: string;
  readonly decided_at: string | null;
}

export interface MaskedSecret {
  readonly key: string;
  readonly masked_preview: string;
  readonly updated_at: string;
}

export interface PairedDevice {
  readonly id: string;
  readonly device_name: string;
  readonly platform: string;
  readonly paired_at: string;
  readonly revoked: boolean;
}

export interface PairingInitResponse {
  readonly pairing_code: string;
  readonly qr_payload: string;
  readonly expires_in_seconds: number;
}

export interface PairingExchangeResponse {
  readonly token: string;
  readonly device: PairedDevice;
}

export interface ChatTurn {
  readonly role: "user" | "assistant";
  readonly content: string;
}

export interface ChatExecuteRequest {
  readonly agent_slug: string;
  readonly extra_skill_slugs: readonly string[];
  readonly history?: readonly ChatTurn[];
  readonly prompt: string;
  readonly routing_mode: "auto" | "deepseek_r1" | "deepseek_v3" | "gemini" | "ollama";
  readonly expect_json: boolean;
  readonly workspace_dir?: string;
  readonly stream_id?: string;
  readonly session_id?: string;
}

export interface ChatExecuteResponse {
  readonly session_id: string;
  readonly provider: ModelProviderId;
  readonly model: string;
  readonly content: string;
  readonly reasoning_content: string | null;
  readonly prompt_tokens: number;
  readonly completion_tokens: number;
  readonly estimated_cost_usd: number;
  readonly latency_ms: number;
  readonly applied_skills: readonly string[];
  readonly resolved_workspace_dir?: string | null;
  readonly written_files?: readonly string[];
}

export type FrameworkStack =
  | "laravel"
  | "nest_js"
  | "adonis_js"
  | "spring_boot"
  | "rust_axum";

export type ArchitectureLayer =
  | "domain"
  | "application"
  | "infrastructure"
  | "tests";

export interface PlannedFileSpec {
  readonly relative_path: string;
  readonly layer: ArchitectureLayer;
  readonly responsibility: string;
}

export interface ArchitectureBlueprint {
  readonly summary: string;
  readonly bounded_context: string;
  readonly planned_files: readonly PlannedFileSpec[];
  readonly security_invariants: readonly string[];
  readonly test_strategy: readonly string[];
}

export interface GeneratedArtifact {
  readonly relative_path: string;
  readonly layer: ArchitectureLayer;
  readonly language: string;
  readonly content: string;
}

export interface CodeReviewVerdict {
  readonly passed: boolean;
  readonly score: number;
  readonly critical_findings: readonly string[];
  readonly suggestions: readonly string[];
}

export interface EngineeringRunReport {
  readonly stack: FrameworkStack;
  readonly blueprint: ArchitectureBlueprint;
  readonly artifacts: readonly GeneratedArtifact[];
  readonly review: CodeReviewVerdict;
  readonly self_healed: boolean;
  readonly total_cost_usd: number;
  readonly total_tokens: number;
  readonly output_dir?: string | null;
  readonly written_files?: readonly string[];
}

export interface VerificationReport {
  readonly executed_program: string;
  readonly args: readonly string[];
  readonly exit_code: number;
  readonly passed: boolean;
  readonly stdout_tail: string;
  readonly stderr_tail: string;
  readonly duration_ms: number;
}

export type VpsPlaybook =
  | "system_overview"
  | "docker_containers"
  | "nginx_status"
  | "recent_journal_errors";

export type VpsCommandOutcome =
  | {
      readonly status: "executed_auto";
      readonly command: string;
      readonly exit_code: number;
      readonly stdout: string;
      readonly stderr: string;
    }
  | {
      readonly status: "queued_for_approval";
      readonly approval_id: string;
      readonly tier: AutonomyTier;
      readonly command: string;
    };

export interface GitHubPullRequestSummary {
  readonly number: number;
  readonly title: string;
  readonly state: string;
  readonly html_url: string;
  readonly head_branch: string;
  readonly base_branch: string;
}

export interface GitHubWorkflowRunSummary {
  readonly id: number;
  readonly name: string;
  readonly status: string;
  readonly conclusion: string | null;
  readonly html_url: string;
}

export interface GitHubRepoDashboard {
  readonly full_name: string;
  readonly description: string | null;
  readonly default_branch: string;
  readonly stars: number;
  readonly open_issues: number;
  readonly open_prs: readonly GitHubPullRequestSummary[];
  readonly recent_runs: readonly GitHubWorkflowRunSummary[];
}

export interface WebsiteTechnicalSignals {
  readonly url: string;
  readonly uses_https: boolean;
  readonly http_status: number;
  readonly response_time_ms: number;
  readonly has_mobile_viewport: boolean;
  readonly title: string | null;
  readonly has_meta_description: boolean;
  readonly has_h1: boolean;
  readonly has_open_graph: boolean;
  readonly legacy_markers: readonly string[];
}

export interface WebsiteRedesignReport {
  readonly url: string;
  readonly opportunity_score: number;
  readonly findings: readonly string[];
  readonly signals: WebsiteTechnicalSignals;
  readonly outreach_draft: string;
  readonly queued_approval_id: string | null;
  readonly audited_at: string;
}

export interface JobListingItem {
  readonly title: string;
  readonly link: string;
  readonly summary: string;
  readonly published_at: string | null;
}

export interface MatchedJobOpportunity {
  readonly listing: JobListingItem;
  readonly match_score: number;
  readonly matched_keywords: readonly string[];
  readonly tailored_pitch: string;
  readonly queued_approval_id: string | null;
}

export interface EditorialBundle {
  readonly topic_summary: string;
  readonly article_title: string;
  readonly article_slug: string;
  readonly article_markdown: string;
  readonly saved_article_path: string | null;
  readonly linkedin_post: string;
  readonly queued_linkedin_approval_id: string;
  readonly generated_at: string;
}

export interface PublishLinkedInOutcome {
  readonly post_urn: string;
  readonly published_at: string;
}

export type MemoryCategory =
  | "profile_cv"
  | "brand_voice"
  | "architecture_decision"
  | "prospect_ledger"
  | "document_chunk"
  | "general_note";

export interface MemoryEntry {
  readonly id: string;
  readonly category: MemoryCategory;
  readonly title: string;
  readonly content: string;
  readonly tags: readonly string[];
  readonly created_at: string;
}

export interface MemorySearchHit {
  readonly entry: MemoryEntry;
  readonly score: number;
}

export interface CronRunRecord {
  readonly id: string;
  readonly job_id: string;
  readonly job_name: string;
  readonly agent_slug: string;
  readonly action_kind: ActionKind;
  readonly status: string;
  readonly summary_preview: string;
  readonly duration_ms: number;
  readonly ran_at: string;
}

export interface AlertFanoutResult {
  readonly channel: string;
  readonly delivered: boolean;
  readonly detail: string;
}

export interface ChatMessageRecord {
  readonly id: string;
  readonly role: "user" | "assistant";
  readonly content: string;
  readonly model: string | null;
  readonly reasoning_content: string | null;
  readonly tokens: number;
  readonly cost_usd: number;
  readonly latency_ms: number;
  readonly workspace_dir: string | null;
  readonly written_files: readonly string[];
  readonly created_at: string;
}

export interface ChatSession {
  readonly id: string;
  readonly title: string;
  readonly agent_slug: string;
  readonly messages: readonly ChatMessageRecord[];
  readonly created_at: string;
  readonly updated_at: string;
}

export interface ChatSessionSummary {
  readonly id: string;
  readonly title: string;
  readonly agent_slug: string;
  readonly message_count: number;
  readonly updated_at: string;
}

export interface McpServerConfig {
  readonly id: string;
  readonly name: string;
  readonly endpoint_url: string;
  readonly auth_secret_key: string | null;
  readonly enabled: boolean;
  readonly created_at: string;
}

export interface McpToolDescriptor {
  readonly name: string;
  readonly description: string;
  readonly inputSchema: unknown;
}

export interface McpContentBlock {
  readonly type: "text";
  readonly text: string;
}

export interface McpToolCallResult {
  readonly content: readonly McpContentBlock[];
  readonly isError: boolean;
}

export type WorkflowStatus =
  | "pending"
  | "running"
  | "paused_approval"
  | "completed"
  | "failed";

export interface WorkflowStepSpec {
  readonly step_id: string;
  readonly title: string;
  readonly agent_slug: string;
  readonly prompt_template: string;
  readonly depends_on: readonly string[];
  readonly action_kind: ActionKind;
  readonly max_react_steps: number;
}

export interface WorkflowSpec {
  readonly id: string;
  readonly name: string;
  readonly description: string;
  readonly steps: readonly WorkflowStepSpec[];
}

export interface ToolCallTrace {
  readonly step_index: number;
  readonly tool_name: string;
  readonly arguments_json: string;
  readonly observation: string;
  readonly duration_ms: number;
}

export interface WorkflowStepResult {
  readonly step_id: string;
  readonly agent_slug: string;
  readonly status: WorkflowStatus;
  readonly output: string;
  readonly provider: string;
  readonly model: string;
  readonly cost_usd: number;
  readonly tool_traces: readonly ToolCallTrace[];
  readonly approval_id: string | null;
}

export interface WorkflowRunRecord {
  readonly run_id: string;
  readonly workflow_id: string;
  readonly workflow_name: string;
  readonly status: WorkflowStatus;
  readonly user_input: string;
  readonly step_results: readonly WorkflowStepResult[];
  readonly total_cost_usd: number;
  readonly started_at: string;
  readonly finished_at: string | null;
}

export interface ReactExecutionResult {
  readonly answer: string;
  readonly provider: string;
  readonly model: string;
  readonly total_cost_usd: number;
  readonly tool_traces: readonly ToolCallTrace[];
}
