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

export interface ChatExecuteRequest {
  readonly agent_slug: string;
  readonly extra_skill_slugs: readonly string[];
  readonly prompt: string;
  readonly routing_mode: "auto" | "deepseek_r1" | "deepseek_v3" | "gemini" | "ollama";
  readonly expect_json: boolean;
}

export interface ChatExecuteResponse {
  readonly provider: ModelProviderId;
  readonly model: string;
  readonly content: string;
  readonly reasoning_content: string | null;
  readonly prompt_tokens: number;
  readonly completion_tokens: number;
  readonly estimated_cost_usd: number;
  readonly latency_ms: number;
  readonly applied_skills: readonly string[];
}
