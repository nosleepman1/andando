import type {
  ActionKind,
  AgentProfile,
  AlertFanoutResult,
  ApiEnvelope,
  ApprovalRequest,
  ChatExecuteRequest,
  ChatExecuteResponse,
  ChatSession,
  ChatSessionSummary,
  CronJobSpec,
  CronRunRecord,
  EditorialBundle,
  EngineeringRunReport,
  FrameworkStack,
  GitHubRepoDashboard,
  MaskedSecret,
  MatchedJobOpportunity,
  McpServerConfig,
  McpToolCallResult,
  McpToolDescriptor,
  MemoryCategory,
  MemoryEntry,
  MemorySearchHit,
  PairedDevice,
  PairingExchangeResponse,
  PairingInitResponse,
  PublishLinkedInOutcome,
  ReactExecutionResult,
  SkillDefinition,
  SystemHealthSnapshot,
  UsageSummary,
  VerificationReport,
  VpsCommandOutcome,
  VpsPlaybook,
  WebsiteRedesignReport,
  WorkflowRunRecord,
  WorkflowSpec,
} from "./types";

export interface EndpointConfig {
  readonly label: string;
  readonly baseUrl: string;
  readonly token?: string;
}

export class AndandoApiClient {
  private readonly config: EndpointConfig;

  public constructor(config: EndpointConfig) {
    this.config = {
      ...config,
      baseUrl: config.baseUrl.replace(/\/+$/, ""),
    };
  }

  public withEndpoint(next: Partial<EndpointConfig>): AndandoApiClient {
    return new AndandoApiClient({ ...this.config, ...next });
  }

  public get endpoint(): EndpointConfig {
    return this.config;
  }

  private async request<T>(path: string, init?: RequestInit): Promise<T> {
    const headers: Record<string, string> = {
      "Content-Type": "application/json",
    };
    if (this.config.token) {
      headers.Authorization = `Bearer ${this.config.token}`;
    }

    const response = await fetch(`${this.config.baseUrl}${path}`, {
      ...init,
      headers: {
        ...headers,
        ...(init?.headers as Record<string, string> | undefined),
      },
    });

    const json = (await response.json()) as ApiEnvelope<T>;
    if (!response.ok || !json.success || json.data === null) {
      throw new Error(json.error ?? `HTTP ${response.status} request failed`);
    }
    return json.data;
  }

  public getHealth(): Promise<SystemHealthSnapshot> {
    return this.request<SystemHealthSnapshot>("/api/v1/health");
  }

  public getUsage(): Promise<UsageSummary> {
    return this.request<UsageSummary>("/api/v1/usage/summary");
  }

  public listSkills(): Promise<readonly SkillDefinition[]> {
    return this.request<readonly SkillDefinition[]>("/api/v1/skills");
  }

  public upsertSkill(skill: SkillDefinition): Promise<SkillDefinition> {
    return this.request<SkillDefinition>("/api/v1/skills", {
      method: "POST",
      body: JSON.stringify(skill),
    });
  }

  public listAgents(): Promise<readonly AgentProfile[]> {
    return this.request<readonly AgentProfile[]>("/api/v1/agents");
  }

  public executeAgentChat(payload: ChatExecuteRequest): Promise<ChatExecuteResponse> {
    return this.request<ChatExecuteResponse>("/api/v1/chat/execute", {
      method: "POST",
      body: JSON.stringify(payload),
    });
  }

  public listCrons(): Promise<readonly CronJobSpec[]> {
    return this.request<readonly CronJobSpec[]>("/api/v1/crons");
  }

  public createCron(input: {
    readonly name: string;
    readonly cron_expression: string;
    readonly agent_slug: string;
    readonly action_kind: ActionKind;
    readonly prompt_payload: string;
    readonly send_email_report: boolean;
  }): Promise<CronJobSpec> {
    return this.request<CronJobSpec>("/api/v1/crons", {
      method: "POST",
      body: JSON.stringify(input),
    });
  }

  public toggleCron(id: string, enabled: boolean): Promise<CronJobSpec> {
    return this.request<CronJobSpec>(`/api/v1/crons/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify({ enabled }),
    });
  }

  public triggerCronNow(id: string): Promise<{ readonly outcome: string }> {
    return this.request<{ readonly outcome: string }>(
      `/api/v1/crons/${encodeURIComponent(id)}/trigger`,
      { method: "POST" }
    );
  }

  public listApprovals(): Promise<readonly ApprovalRequest[]> {
    return this.request<readonly ApprovalRequest[]>("/api/v1/approvals");
  }

  public decideApproval(
    id: string,
    decision: {
      readonly approve: boolean;
      readonly note?: string;
      readonly double_confirmed?: boolean;
      readonly auto_execute?: boolean;
    }
  ): Promise<ApprovalRequest> {
    return this.request<ApprovalRequest>(
      `/api/v1/approvals/${encodeURIComponent(id)}/decide`,
      {
        method: "POST",
        body: JSON.stringify(decision),
      }
    );
  }

  public listSecrets(): Promise<readonly MaskedSecret[]> {
    return this.request<readonly MaskedSecret[]>("/api/v1/vault/secrets");
  }

  public saveSecret(key: string, value: string): Promise<MaskedSecret> {
    return this.request<MaskedSecret>("/api/v1/vault/secrets", {
      method: "POST",
      body: JSON.stringify({ key, value }),
    });
  }

  public deleteSecret(key: string): Promise<{ readonly deleted: boolean }> {
    return this.request<{ readonly deleted: boolean }>(
      `/api/v1/vault/secrets/${encodeURIComponent(key)}`,
      { method: "DELETE" }
    );
  }

  public initPairing(): Promise<PairingInitResponse> {
    return this.request<PairingInitResponse>("/api/v1/auth/pair/init", {
      method: "POST",
    });
  }

  public exchangePairing(input: {
    readonly pairing_code: string;
    readonly device_name: string;
    readonly platform: string;
  }): Promise<PairingExchangeResponse> {
    return this.request<PairingExchangeResponse>("/api/v1/auth/pair/exchange", {
      method: "POST",
      body: JSON.stringify(input),
    });
  }

  public listDevices(): Promise<readonly PairedDevice[]> {
    return this.request<readonly PairedDevice[]>("/api/v1/auth/devices");
  }

  public revokeDevice(id: string): Promise<{ readonly revoked: boolean }> {
    return this.request<{ readonly revoked: boolean }>(
      `/api/v1/auth/devices/${encodeURIComponent(id)}`,
      { method: "DELETE" }
    );
  }

  public runCoderPipeline(input: {
    readonly stack: FrameworkStack;
    readonly feature_spec: string;
    readonly output_dir?: string;
  }): Promise<EngineeringRunReport> {
    return this.request<EngineeringRunReport>("/api/v1/coder/pipeline", {
      method: "POST",
      body: JSON.stringify(input),
    });
  }

  public verifyWorkspaceBuild(input: {
    readonly workspace_dir: string;
    readonly stack: FrameworkStack;
  }): Promise<VerificationReport> {
    return this.request<VerificationReport>("/api/v1/coder/verify", {
      method: "POST",
      body: JSON.stringify(input),
    });
  }

  public runVpsPlaybook(playbook: VpsPlaybook): Promise<VpsCommandOutcome> {
    return this.request<VpsCommandOutcome>("/api/v1/devops/vps/playbook", {
      method: "POST",
      body: JSON.stringify({ playbook }),
    });
  }

  public submitVpsCommand(command: string): Promise<VpsCommandOutcome> {
    return this.request<VpsCommandOutcome>("/api/v1/devops/vps/command", {
      method: "POST",
      body: JSON.stringify({ command }),
    });
  }

  public getGitHubDashboard(
    owner: string,
    repo: string
  ): Promise<GitHubRepoDashboard> {
    return this.request<GitHubRepoDashboard>(
      `/api/v1/devops/github/${encodeURIComponent(owner)}/${encodeURIComponent(repo)}/summary`
    );
  }

  public proposeGitHubPr(input: {
    readonly owner: string;
    readonly repo: string;
    readonly title: string;
    readonly head_branch: string;
    readonly base_branch: string;
    readonly body: string;
  }): Promise<ApprovalRequest> {
    return this.request<ApprovalRequest>("/api/v1/devops/github/pr/propose", {
      method: "POST",
      body: JSON.stringify(input),
    });
  }

  public auditClientWebsites(input: {
    readonly urls: readonly string[];
    readonly queue_outreach_approvals: boolean;
    readonly send_email_digest: boolean;
  }): Promise<readonly WebsiteRedesignReport[]> {
    return this.request<readonly WebsiteRedesignReport[]>(
      "/api/v1/growth/websites/audit",
      {
        method: "POST",
        body: JSON.stringify(input),
      }
    );
  }

  public matchJobFeed(input: {
    readonly feed_url: string;
    readonly keywords: readonly string[];
    readonly min_score: number;
    readonly queue_applications: boolean;
  }): Promise<readonly MatchedJobOpportunity[]> {
    return this.request<readonly MatchedJobOpportunity[]>(
      "/api/v1/growth/jobs/match",
      {
        method: "POST",
        body: JSON.stringify(input),
      }
    );
  }

  public generateEditorialBundle(input: {
    readonly feed_urls: readonly string[];
    readonly custom_topic: string;
    readonly output_dir?: string;
    readonly send_email_digest: boolean;
  }): Promise<EditorialBundle> {
    return this.request<EditorialBundle>("/api/v1/content/editorial/generate", {
      method: "POST",
      body: JSON.stringify(input),
    });
  }

  public publishApprovedLinkedInPost(
    approvalId: string
  ): Promise<PublishLinkedInOutcome> {
    return this.request<PublishLinkedInOutcome>(
      `/api/v1/content/linkedin/${encodeURIComponent(approvalId)}/publish`,
      { method: "POST" }
    );
  }

  public listMemories(): Promise<readonly MemoryEntry[]> {
    return this.request<readonly MemoryEntry[]>("/api/v1/memory");
  }

  public createMemory(input: {
    readonly category: MemoryCategory;
    readonly title: string;
    readonly content: string;
    readonly tags: readonly string[];
  }): Promise<MemoryEntry> {
    return this.request<MemoryEntry>("/api/v1/memory", {
      method: "POST",
      body: JSON.stringify(input),
    });
  }

  public deleteMemory(id: string): Promise<{ readonly deleted: boolean }> {
    return this.request<{ readonly deleted: boolean }>(
      `/api/v1/memory/${encodeURIComponent(id)}`,
      { method: "DELETE" }
    );
  }

  public searchMemories(query: string): Promise<readonly MemorySearchHit[]> {
    return this.request<readonly MemorySearchHit[]>(
      `/api/v1/memory/search?q=${encodeURIComponent(query)}`
    );
  }

  public ingestMemoryFolder(
    dirPath: string
  ): Promise<{ readonly chunks_indexed: number }> {
    return this.request<{ readonly chunks_indexed: number }>(
      "/api/v1/memory/ingest",
      {
        method: "POST",
        body: JSON.stringify({ directory_path: dirPath }),
      }
    );
  }

  public listCronRuns(limit = 20): Promise<readonly CronRunRecord[]> {
    return this.request<readonly CronRunRecord[]>(
      `/api/v1/crons/runs?limit=${encodeURIComponent(String(limit))}`
    );
  }

  public installStarterCrons(): Promise<readonly CronJobSpec[]> {
    return this.request<readonly CronJobSpec[]>("/api/v1/crons/presets", {
      method: "POST",
    });
  }

  public testNotifications(): Promise<readonly AlertFanoutResult[]> {
    return this.request<readonly AlertFanoutResult[]>(
      "/api/v1/notifications/test",
      {
        method: "POST",
      }
    );
  }

  public listChatSessions(): Promise<readonly ChatSessionSummary[]> {
    return this.request<readonly ChatSessionSummary[]>("/api/v1/chat/sessions");
  }

  public getChatSession(id: string): Promise<ChatSession> {
    return this.request<ChatSession>(
      `/api/v1/chat/sessions/${encodeURIComponent(id)}`
    );
  }

  public deleteChatSession(id: string): Promise<{ readonly deleted: boolean }> {
    return this.request<{ readonly deleted: boolean }>(
      `/api/v1/chat/sessions/${encodeURIComponent(id)}`,
      { method: "DELETE" }
    );
  }

  public archiveChatSessionToMemory(id: string): Promise<MemoryEntry> {
    return this.request<MemoryEntry>(
      `/api/v1/chat/sessions/${encodeURIComponent(id)}/archive-to-memory`,
      { method: "POST" }
    );
  }

  public listMcpServers(): Promise<readonly McpServerConfig[]> {
    return this.request<readonly McpServerConfig[]>("/api/v1/mcp/servers");
  }

  public createMcpServer(input: {
    readonly name: string;
    readonly endpoint_url: string;
    readonly auth_secret_key?: string;
  }): Promise<McpServerConfig> {
    return this.request<McpServerConfig>("/api/v1/mcp/servers", {
      method: "POST",
      body: JSON.stringify(input),
    });
  }

  public deleteMcpServer(id: string): Promise<{ readonly deleted: boolean }> {
    return this.request<{ readonly deleted: boolean }>(
      `/api/v1/mcp/servers/${encodeURIComponent(id)}`,
      { method: "DELETE" }
    );
  }

  public discoverMcpTools(serverId: string): Promise<readonly McpToolDescriptor[]> {
    return this.request<readonly McpToolDescriptor[]>(
      `/api/v1/mcp/servers/${encodeURIComponent(serverId)}/tools`
    );
  }

  public callMcpTool(
    serverId: string,
    toolName: string,
    argumentsObj: unknown
  ): Promise<McpToolCallResult> {
    return this.request<McpToolCallResult>(
      `/api/v1/mcp/servers/${encodeURIComponent(serverId)}/call`,
      {
        method: "POST",
        body: JSON.stringify({
          tool_name: toolName,
          arguments: argumentsObj,
        }),
      }
    );
  }

  public listWorkflows(): Promise<readonly WorkflowSpec[]> {
    return this.request<readonly WorkflowSpec[]>("/api/v1/workflows");
  }

  public listWorkflowRuns(limit = 25): Promise<readonly WorkflowRunRecord[]> {
    return this.request<readonly WorkflowRunRecord[]>(
      `/api/v1/workflows/runs?limit=${limit}`
    );
  }

  public executeWorkflow(input: {
    readonly workflow_id?: string;
    readonly custom_spec?: WorkflowSpec;
    readonly user_input: string;
    readonly routing_mode?: string;
  }): Promise<WorkflowRunRecord> {
    return this.request<WorkflowRunRecord>("/api/v1/workflows/execute", {
      method: "POST",
      body: JSON.stringify(input),
    });
  }

  public executeReactAgent(input: {
    readonly agent_slug: string;
    readonly prompt: string;
    readonly max_steps?: number;
    readonly routing_mode?: string;
  }): Promise<ReactExecutionResult> {
    return this.request<ReactExecutionResult>("/api/v1/agents/react", {
      method: "POST",
      body: JSON.stringify(input),
    });
  }

  public wsUrl(): string {
    const wsBase = this.config.baseUrl.replace(/^http/, "ws");
    if (this.config.token) {
      return `${wsBase}/api/v1/ws?token=${encodeURIComponent(this.config.token)}`;
    }
    return `${wsBase}/api/v1/ws`;
  }
}
