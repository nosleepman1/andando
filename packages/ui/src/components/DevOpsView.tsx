import React, { useState } from "react";
import type {
  ApprovalRequest,
  GitHubRepoDashboard,
  VpsCommandOutcome,
  VpsPlaybook,
} from "../types";

interface DevOpsViewProps {
  readonly onRunPlaybook: (playbook: VpsPlaybook) => Promise<VpsCommandOutcome>;
  readonly onSubmitVpsCommand: (cmd: string) => Promise<VpsCommandOutcome>;
  readonly onFetchGitHub: (
    owner: string,
    repo: string
  ) => Promise<GitHubRepoDashboard>;
  readonly onProposePr: (input: {
    owner: string;
    repo: string;
    title: string;
    head_branch: string;
    base_branch: string;
    body: string;
  }) => Promise<ApprovalRequest>;
}

const PLAYBOOKS: ReadonlyArray<{
  readonly id: VpsPlaybook;
  readonly label: string;
}> = [
  { id: "system_overview", label: "System Uptime, RAM & Disk" },
  { id: "docker_containers", label: "Docker Containers Health" },
  { id: "nginx_status", label: "Nginx Service Status" },
  { id: "recent_journal_errors", label: "Recent Systemd Error Logs" },
];

export function DevOpsView({
  onRunPlaybook,
  onSubmitVpsCommand,
  onFetchGitHub,
  onProposePr,
}: DevOpsViewProps): React.ReactElement {
  const [vpsOutcome, setVpsOutcome] = useState<VpsCommandOutcome | null>(null);
  const [customCmd, setCustomCmd] = useState<string>("");
  const [owner, setOwner] = useState<string>("nosleepman1");
  const [repo, setRepo] = useState<string>("andando");
  const [ghData, setGhData] = useState<GitHubRepoDashboard | null>(null);

  const [prTitle, setPrTitle] = useState<string>("");
  const [prHead, setPrHead] = useState<string>("feat/clean-module");
  const [prBase, setPrBase] = useState<string>("main");
  const [prBody, setPrBody] = useState<string>("");
  const [prQueuedNotice, setPrQueuedNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const runPlaybook = async (pb: VpsPlaybook): Promise<void> => {
    setError(null);
    try {
      setVpsOutcome(await onRunPlaybook(pb));
    } catch (err) {
      setError(err instanceof Error ? err.message : "VPS playbook failed");
    }
  };

  const handleCustomSsh = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault();
    if (!customCmd.trim()) return;
    setError(null);
    try {
      setVpsOutcome(await onSubmitVpsCommand(customCmd.trim()));
      setCustomCmd("");
    } catch (err) {
      setError(err instanceof Error ? err.message : "SSH command failed");
    }
  };

  const handleLoadRepo = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault();
    setError(null);
    try {
      setGhData(await onFetchGitHub(owner.trim(), repo.trim()));
    } catch (err) {
      setError(err instanceof Error ? err.message : "GitHub fetch failed");
    }
  };

  const handleQueuePr = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault();
    if (!prTitle.trim()) return;
    setError(null);
    try {
      const queued = await onProposePr({
        owner: owner.trim(),
        repo: repo.trim(),
        title: prTitle.trim(),
        head_branch: prHead.trim(),
        base_branch: prBase.trim(),
        body: prBody.trim(),
      });
      setPrQueuedNotice(
        `PR proposal queued in Orange Approvals (ID: ${queued.id.slice(0, 8)}).`
      );
      setPrTitle("");
      setPrBody("");
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to queue PR");
    }
  };

  return (
    <div className="andando-grid-2">
      <section className="andando-card andando-stack">
        <h3>Guarded VPS SSH Operator (Pure-Rust russh)</h3>
        <p className="andando-subtle">
          Read-only diagnostics run immediately (<code>GreenAuto</code>). Service
          restarts or mutations automatically park in your 1-click Approval Queue.
        </p>

        {error && (
          <div role="alert" className="andando-alert andando-alert-red">
            {error}
          </div>
        )}

        <div className="andando-chip-group">
          {PLAYBOOKS.map((pb) => (
            <button
              key={pb.id}
              type="button"
              className="andando-btn andando-btn-sm"
              onClick={() => void runPlaybook(pb.id)}
            >
              {pb.label}
            </button>
          ))}
        </div>

        <form className="andando-stack" onSubmit={handleCustomSsh}>
          <label className="andando-field">
            <span>Guarded Maintenance Command</span>
            <input
              placeholder="e.g. docker compose ps  OR  sudo systemctl restart nginx"
              value={customCmd}
              onChange={(e) => setCustomCmd(e.target.value)}
            />
          </label>
          <button type="submit" className="andando-btn andando-btn-primary">
            Classify &amp; Dispatch SSH Command
          </button>
        </form>

        {vpsOutcome && (
          <div className="andando-stack">
            {vpsOutcome.status === "executed_auto" ? (
              <>
                <span className="andando-badge andando-badge-green">
                  Executed Auto (Exit {vpsOutcome.exit_code})
                </span>
                <pre className="andando-output">
                  {vpsOutcome.stdout || vpsOutcome.stderr || "(no output)"}
                </pre>
              </>
            ) : (
              <div className="andando-alert andando-alert-orange">
                Command <code>{vpsOutcome.command}</code> classified as{" "}
                <strong>{vpsOutcome.tier}</strong> and parked in Approval Queue (ID:{" "}
                <code>{vpsOutcome.approval_id.slice(0, 8)}</code>).
              </div>
            )}
          </div>
        )}
      </section>

      <section className="andando-card andando-stack">
        <h3>GitHub Repository, CI &amp; PR Automation</h3>
        <form className="andando-grid-2" onSubmit={handleLoadRepo}>
          <input
            aria-label="GitHub Owner"
            value={owner}
            onChange={(e) => setOwner(e.target.value)}
            placeholder="Owner"
          />
          <input
            aria-label="GitHub Repository"
            value={repo}
            onChange={(e) => setRepo(e.target.value)}
            placeholder="Repository"
          />
          <button type="submit" className="andando-btn">
            Inspect Repo &amp; CI Runs
          </button>
        </form>

        {ghData && (
          <div className="andando-stack">
            <div className="andando-provider-item">
              <div>
                <strong>{ghData.full_name}</strong>
                <div className="andando-subtle">
                  Branch: <code>{ghData.default_branch}</code> • {ghData.stars} ★ •{" "}
                  {ghData.open_issues} open issues
                </div>
              </div>
              <span className="andando-badge andando-badge-green">
                {ghData.open_prs.length} Open PRs
              </span>
            </div>

            {ghData.recent_runs.slice(0, 4).map((run) => (
              <div key={run.id} className="andando-provider-item">
                <div>
                  <strong>{run.name}</strong>
                  <div className="andando-subtle">{run.status}</div>
                </div>
                <span
                  className={`andando-badge ${
                    run.conclusion === "success"
                      ? "andando-badge-green"
                      : "andando-badge-orange"
                  }`}
                >
                  {run.conclusion ?? run.status}
                </span>
              </div>
            ))}
          </div>
        )}

        <form className="andando-stack" onSubmit={handleQueuePr}>
          <h4>Propose Pull Request (Orange 1-Click Gate)</h4>
          <input
            placeholder="PR Title (e.g. feat(coder): add Spring Boot clean template)"
            value={prTitle}
            onChange={(e) => setPrTitle(e.target.value)}
          />
          <div className="andando-grid-2">
            <input
              placeholder="Head branch"
              value={prHead}
              onChange={(e) => setPrHead(e.target.value)}
            />
            <input
              placeholder="Base branch"
              value={prBase}
              onChange={(e) => setPrBase(e.target.value)}
            />
          </div>
          <textarea
            rows={2}
            placeholder="Summary & test plan..."
            value={prBody}
            onChange={(e) => setPrBody(e.target.value)}
          />
          <button type="submit" className="andando-btn andando-btn-primary">
            Queue Pull Request for Approval
          </button>
          {prQueuedNotice && (
            <div className="andando-subtle">{prQueuedNotice}</div>
          )}
        </form>
      </section>
    </div>
  );
}
