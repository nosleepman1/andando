import React, { useCallback, useEffect, useState } from "react";
import { AndandoApiClient, type EndpointConfig } from "./client";
import { AgentStudioView } from "./components/AgentStudioView";
import { ApprovalsView } from "./components/ApprovalsView";
import { CockpitView } from "./components/CockpitView";
import { CoderPipelineView } from "./components/CoderPipelineView";
import { ContentLinkedInView } from "./components/ContentLinkedInView";
import { CronsView } from "./components/CronsView";
import { DevOpsView } from "./components/DevOpsView";
import { GrowthLeadsView } from "./components/GrowthLeadsView";
import { McpEcosystemView } from "./components/McpEcosystemView";
import { MemoryKnowledgeView } from "./components/MemoryKnowledgeView";
import { SkillsView } from "./components/SkillsView";
import { VaultPairingView } from "./components/VaultPairingView";
import { WorkflowsView } from "./components/WorkflowsView";
import type {
  AgentProfile,
  ApprovalRequest,
  ChatSessionSummary,
  CronJobSpec,
  CronRunRecord,
  MaskedSecret,
  McpServerConfig,
  MemoryEntry,
  PairedDevice,
  SkillDefinition,
  SystemHealthSnapshot,
  WorkflowRunRecord,
  WorkflowSpec,
} from "./types";

type NavTab =
  | "cockpit"
  | "studio"
  | "workflows"
  | "coder"
  | "devops"
  | "growth"
  | "content"
  | "memory"
  | "mcp"
  | "approvals"
  | "crons"
  | "skills"
  | "vault";

export interface AndandoAppProps {
  readonly defaultLocalUrl?: string;
  readonly defaultRemoteVpsUrl?: string;
  readonly initialToken?: string;
}

export function AndandoApp({
  defaultLocalUrl = "http://127.0.0.1:4747",
  defaultRemoteVpsUrl = "https://andando.your-vps.example",
  initialToken,
}: AndandoAppProps): React.ReactElement {
  const [activeProfile, setActiveProfile] = useState<"local" | "vps">("local");
  const [remoteUrl, setRemoteUrl] = useState<string>(defaultRemoteVpsUrl);
  const [deviceToken, setDeviceToken] = useState<string | undefined>(initialToken);
  const [tab, setTab] = useState<NavTab>("cockpit");

  const endpoint: EndpointConfig =
    activeProfile === "local"
      ? { label: "Local Engine (PC)", baseUrl: defaultLocalUrl, token: deviceToken }
      : { label: "Remote 24/7 VPS", baseUrl: remoteUrl, token: deviceToken };

  const [health, setHealth] = useState<SystemHealthSnapshot | null>(null);
  const [skills, setSkills] = useState<readonly SkillDefinition[]>([]);
  const [agents, setAgents] = useState<readonly AgentProfile[]>([]);
  const [crons, setCrons] = useState<readonly CronJobSpec[]>([]);
  const [cronRuns, setCronRuns] = useState<readonly CronRunRecord[]>([]);
  const [approvals, setApprovals] = useState<readonly ApprovalRequest[]>([]);
  const [sessions, setSessions] = useState<readonly ChatSessionSummary[]>([]);
  const [memories, setMemories] = useState<readonly MemoryEntry[]>([]);
  const [mcpServers, setMcpServers] = useState<readonly McpServerConfig[]>([]);
  const [workflows, setWorkflows] = useState<readonly WorkflowSpec[]>([]);
  const [workflowRuns, setWorkflowRuns] = useState<readonly WorkflowRunRecord[]>([]);
  const [secrets, setSecrets] = useState<readonly MaskedSecret[]>([]);
  const [devices, setDevices] = useState<readonly PairedDevice[]>([]);
  const [liveNotice, setLiveNotice] = useState<string | null>(null);
  const [syncError, setSyncError] = useState<string | null>(null);

  const client = new AndandoApiClient(endpoint);

  const refreshAll = useCallback(async (): Promise<void> => {
    const api = new AndandoApiClient({
      label: activeProfile === "local" ? "Local Engine (PC)" : "Remote 24/7 VPS",
      baseUrl: activeProfile === "local" ? defaultLocalUrl : remoteUrl,
      token: deviceToken,
    });

    try {
      setSyncError(null);
      const [h, sk, ag, cr, runs, ap, sess, mem, mcp, wfs, wfRuns, sec, dev] =
        await Promise.all([
          api.getHealth(),
          api.listSkills(),
          api.listAgents(),
          api.listCrons(),
          api.listCronRuns(20),
          api.listApprovals(),
          api.listChatSessions(),
          api.listMemories(),
          api.listMcpServers(),
          api.listWorkflows(),
          api.listWorkflowRuns(20),
          api.listSecrets(),
          api.listDevices(),
        ]);
      setHealth(h);
      setSkills(sk);
      setAgents(ag);
      setCrons(cr);
      setCronRuns(runs);
      setApprovals(ap);
      setSessions(sess);
      setMemories(mem);
      setMcpServers(mcp);
      setWorkflows(wfs);
      setWorkflowRuns(wfRuns);
      setSecrets(sec);
      setDevices(dev);
    } catch (err) {
      setSyncError(
        err instanceof Error
          ? err.message
          : "Unable to reach Andando Rust engine"
      );
    }
  }, [activeProfile, defaultLocalUrl, remoteUrl, deviceToken]);

  useEffect(() => {
    void refreshAll();
  }, [refreshAll]);

  useEffect(() => {
    if (typeof WebSocket === "undefined") return;
    const baseUrl = (activeProfile === "local" ? defaultLocalUrl : remoteUrl).replace(
      /\/+$/,
      ""
    );
    const wsBase = baseUrl.replace(/^http/, "ws");
    const wsTarget = deviceToken
      ? `${wsBase}/api/v1/ws?token=${encodeURIComponent(deviceToken)}`
      : `${wsBase}/api/v1/ws`;

    let socket: WebSocket | null = null;
    try {
      socket = new WebSocket(wsTarget);
      socket.onmessage = (ev) => {
        try {
          const payload = JSON.parse(String(ev.data)) as {
            event?: string;
            title?: string;
            job_name?: string;
            status?: string;
            step_id?: string;
            agent_slug?: string;
            model?: string;
            approved?: boolean;
          };
          if (payload.event === "approval_queued") {
            setLiveNotice(`Approval required: ${payload.title ?? "Queued action"}`);
            void refreshAll();
          } else if (payload.event === "approval_decided") {
            setLiveNotice(
              `Approval ${payload.approved ? "approved" : "rejected"} by operator.`
            );
            void refreshAll();
          } else if (payload.event === "cron_executed") {
            setLiveNotice(
              `Cron "${payload.job_name ?? "mission"}" finished (${payload.status ?? "done"}).`
            );
            void refreshAll();
          } else if (payload.event === "agent_completed") {
            setLiveNotice(
              `Agent ${payload.agent_slug ?? "assistant"} completed (${payload.model ?? "model"}).`
            );
            void refreshAll();
          } else if (payload.event === "workflow_step_updated") {
            setLiveNotice(
              `Workflow step ${payload.step_id ?? "step"} [${payload.agent_slug ?? "agent"}]: ${payload.status ?? "updated"}.`
            );
            void refreshAll();
          }
        } catch {
          // ignore malformed WS frames
        }
      };
    } catch {
      // ignore offline WS connection attempts
    }

    return () => {
      if (socket) {
        socket.close();
      }
    };
  }, [activeProfile, defaultLocalUrl, remoteUrl, deviceToken, refreshAll]);

  const navItems: ReadonlyArray<{ readonly id: NavTab; readonly label: string }> = [
    { id: "cockpit", label: "Cockpit" },
    { id: "studio", label: "Agent Studio" },
    { id: "workflows", label: "Workflows" },
    { id: "coder", label: "Polyglot Coder" },
    { id: "devops", label: "DevOps (VPS & GitHub)" },
    { id: "growth", label: "Growth & Leads" },
    { id: "content", label: "Content & LinkedIn" },
    { id: "memory", label: "Memory & RAG" },
    { id: "mcp", label: "MCP Hub" },
    { id: "approvals", label: `Approvals (${approvals.filter((a) => a.status === "pending").length})` },
    { id: "crons", label: "Crons" },
    { id: "skills", label: "ECC Skills" },
    { id: "vault", label: "Vault & QR" },
  ];

  return (
    <div className="andando-shell">
      <aside className="andando-sidebar" aria-label="Main navigation">
        <div className="andando-brand">
          <div className="andando-logo">A</div>
          <div>
            <h1>Andando</h1>
            <span>Rust AI Agent OS</span>
          </div>
        </div>

        <nav className="andando-nav">
          {navItems.map((item) => (
            <button
              key={item.id}
              type="button"
              onClick={() => setTab(item.id)}
              className={`andando-nav-btn ${tab === item.id ? "andando-nav-btn-active" : ""}`}
            >
              {item.label}
            </button>
          ))}
        </nav>

        <div className="andando-target-switcher">
          <span className="andando-subtle">Hybrid Runtime Target</span>
          <div className="andando-toggle-row">
            <button
              type="button"
              onClick={() => setActiveProfile("local")}
              className={`andando-chip ${activeProfile === "local" ? "andando-chip-active" : ""}`}
            >
              Local PC
            </button>
            <button
              type="button"
              onClick={() => setActiveProfile("vps")}
              className={`andando-chip ${activeProfile === "vps" ? "andando-chip-active" : ""}`}
            >
              24/7 VPS
            </button>
          </div>
          {activeProfile === "vps" && (
            <input
              aria-label="Remote VPS API URL"
              value={remoteUrl}
              onChange={(e) => setRemoteUrl(e.target.value)}
              placeholder="https://andando.vps.domain"
            />
          )}
        </div>
      </aside>

      <main className="andando-main">
        <header className="andando-topbar">
          <div>
            <strong>{endpoint.label}</strong>
            <span className="andando-subtle"> • {endpoint.baseUrl}</span>
          </div>
          <button
            type="button"
            className="andando-btn andando-btn-sm"
            onClick={() => void refreshAll()}
          >
            Sync State
          </button>
        </header>

        {syncError && (
          <div role="status" className="andando-alert andando-alert-orange">
            Engine offline or unreachable ({syncError}). Start{" "}
            <code>cargo run -p andando-daemon</code> or verify your VPS URL.
          </div>
        )}

        {liveNotice && (
          <div role="status" className="andando-alert andando-alert-green andando-row-between">
            <span>{liveNotice}</span>
            <button
              type="button"
              className="andando-btn andando-btn-sm"
              onClick={() => setLiveNotice(null)}
            >
              Dismiss
            </button>
          </div>
        )}

        {tab === "cockpit" && (
          <CockpitView health={health} onNavigate={(next) => setTab(next)} />
        )}

        {tab === "studio" && (
          <AgentStudioView
            agents={agents}
            skills={skills}
            sessions={sessions}
            wsEndpointUrl={client.wsUrl()}
            onExecute={async (req) => {
              const res = await client.executeAgentChat(req);
              await refreshAll();
              return res;
            }}
            onLoadSession={(id) => client.getChatSession(id)}
            onDeleteSession={async (id) => {
              await client.deleteChatSession(id);
              await refreshAll();
            }}
            onArchiveSessionToMemory={async (id) => {
              await client.archiveChatSessionToMemory(id);
              await refreshAll();
            }}
          />
        )}

        {tab === "coder" && (
          <CoderPipelineView
            onRunPipeline={async (input) => {
              const res = await client.runCoderPipeline(input);
              await refreshAll();
              return res;
            }}
            onVerifyWorkspace={(input) => client.verifyWorkspaceBuild(input)}
          />
        )}

        {tab === "devops" && (
          <DevOpsView
            onRunPlaybook={async (pb) => {
              const out = await client.runVpsPlaybook(pb);
              await refreshAll();
              return out;
            }}
            onSubmitVpsCommand={async (cmd) => {
              const out = await client.submitVpsCommand(cmd);
              await refreshAll();
              return out;
            }}
            onFetchGitHub={(owner, repo) => client.getGitHubDashboard(owner, repo)}
            onProposePr={async (input) => {
              const queued = await client.proposeGitHubPr(input);
              await refreshAll();
              return queued;
            }}
          />
        )}

        {tab === "growth" && (
          <GrowthLeadsView
            onAuditWebsites={async (input) => {
              const res = await client.auditClientWebsites(input);
              await refreshAll();
              return res;
            }}
            onMatchJobs={async (input) => {
              const res = await client.matchJobFeed(input);
              await refreshAll();
              return res;
            }}
          />
        )}

        {tab === "content" && (
          <ContentLinkedInView
            onGenerateEditorial={async (input) => {
              const res = await client.generateEditorialBundle(input);
              await refreshAll();
              return res;
            }}
          />
        )}

        {tab === "memory" && (
          <MemoryKnowledgeView
            memories={memories}
            onCreateMemory={async (input) => {
              const saved = await client.createMemory(input);
              await refreshAll();
              return saved;
            }}
            onDeleteMemory={async (id) => {
              await client.deleteMemory(id);
              await refreshAll();
            }}
            onSearchMemory={(query) => client.searchMemories(query)}
            onIngestFolder={async (dirPath) => {
              const res = await client.ingestMemoryFolder(dirPath);
              await refreshAll();
              return res;
            }}
          />
        )}

        {tab === "mcp" && (
          <McpEcosystemView
            baseUrl={endpoint.baseUrl}
            servers={mcpServers}
            onCreateServer={async (input) => {
              const saved = await client.createMcpServer(input);
              await refreshAll();
              return saved;
            }}
            onDeleteServer={async (id) => {
              await client.deleteMcpServer(id);
              await refreshAll();
            }}
            onDiscoverTools={(serverId) => client.discoverMcpTools(serverId)}
            onCallTool={(serverId, toolName, args) =>
              client.callMcpTool(serverId, toolName, args)
            }
          />
        )}

        {tab === "workflows" && (
          <WorkflowsView
            workflows={workflows}
            runs={workflowRuns}
            agents={agents}
            onExecuteWorkflow={async (input) => {
              const res = await client.executeWorkflow(input);
              await refreshAll();
              return res;
            }}
            onExecuteReact={async (input) => {
              const res = await client.executeReactAgent(input);
              await refreshAll();
              return res;
            }}
          />
        )}

        {tab === "approvals" && (
          <ApprovalsView
            approvals={approvals}
            onDecide={async (id, decision) => {
              await client.decideApproval(id, decision);
              await refreshAll();
            }}
          />
        )}

        {tab === "crons" && (
          <CronsView
            crons={crons}
            cronRuns={cronRuns}
            agents={agents}
            onCreate={async (input) => {
              await client.createCron(input);
              await refreshAll();
            }}
            onInstallPresets={async () => {
              const added = await client.installStarterCrons();
              await refreshAll();
              return added.length;
            }}
            onToggle={async (id, enabled) => {
              await client.toggleCron(id, enabled);
              await refreshAll();
            }}
            onTriggerNow={async (id) => {
              await client.triggerCronNow(id);
              await refreshAll();
            }}
          />
        )}

        {tab === "skills" && (
          <SkillsView
            skills={skills}
            onSaveSkill={async (skill) => {
              await client.upsertSkill(skill);
              await refreshAll();
            }}
          />
        )}

        {tab === "vault" && (
          <VaultPairingView
            secrets={secrets}
            devices={devices}
            onSaveSecret={async (k, v) => {
              await client.saveSecret(k, v);
              await refreshAll();
            }}
            onDeleteSecret={async (k) => {
              await client.deleteSecret(k);
              await refreshAll();
            }}
            onGeneratePairingQr={() => client.initPairing()}
            onPairWithCode={async (code, deviceName) => {
              const exchanged = await client.exchangePairing({
                pairing_code: code,
                device_name: deviceName,
                platform: "pwa-mobile",
              });
              setDeviceToken(exchanged.token);
              await refreshAll();
            }}
            onRevokeDevice={async (id) => {
              await client.revokeDevice(id);
              await refreshAll();
            }}
            onTestNotifications={() => client.testNotifications()}
          />
        )}
      </main>
    </div>
  );
}
