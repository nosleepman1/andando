import React, { useState } from "react";
import type { ActionKind, AgentProfile, CronJobSpec, CronRunRecord } from "../types";

interface CronsViewProps {
  readonly crons: readonly CronJobSpec[];
  readonly cronRuns: readonly CronRunRecord[];
  readonly agents: readonly AgentProfile[];
  readonly onCreate: (input: {
    name: string;
    cron_expression: string;
    agent_slug: string;
    action_kind: ActionKind;
    prompt_payload: string;
    send_email_report: boolean;
  }) => Promise<void>;
  readonly onInstallPresets: () => Promise<number>;
  readonly onToggle: (id: string, enabled: boolean) => Promise<void>;
  readonly onTriggerNow: (id: string) => Promise<void>;
}

const PRESETS: ReadonlyArray<{
  readonly label: string;
  readonly name: string;
  readonly cron: string;
  readonly agent: string;
  readonly action: ActionKind;
  readonly prompt: string;
}> = [
  {
    label: "Morning Tech News → Blog & LinkedIn",
    name: "Morning AI & Engineering Editorial",
    cron: "0 0 8 * * *",
    agent: "tech-content-editor",
    action: "draft_content",
    prompt:
      "Synthesize top Rust, Laravel, NestJS, Spring Boot, and AI agent news into 1 technical article draft and 1 punchy LinkedIn post.",
  },
  {
    label: "Website Redesign Lead Scanner",
    name: "Daily SMB Website Redesign Audit",
    cron: "0 30 8 * * 1-5",
    agent: "growth-prospector",
    action: "audit_website",
    prompt:
      "Audit target company websites for slow TTFB, missing mobile viewport, weak SEO tags, and legacy templates; rank top 5 redesign leads.",
  },
  {
    label: "Job & Freelance Watch",
    name: "Senior Backend / Full-Stack Opportunity Scan",
    cron: "0 0 9,18 * * *",
    agent: "growth-prospector",
    action: "read_feed",
    prompt:
      "Filter remote senior freelance/full-time missions matching Laravel, NestJS, AdonisJS, Spring Boot, and Rust Clean Architecture.",
  },
  {
    label: "VPS Health & Docker Diagnostic",
    name: "Nightly VPS Read-Only Health Audit",
    cron: "0 0 6 * * *",
    agent: "devops-vps-operator",
    action: "ssh_read_diagnostic",
    prompt:
      "Inspect VPS disk usage, memory pressure, SSL expiry, and Docker container health; email a concise morning report.",
  },
];

export function CronsView({
  crons,
  cronRuns,
  agents,
  onCreate,
  onInstallPresets,
  onToggle,
  onTriggerNow,
}: CronsViewProps): React.ReactElement {
  const [name, setName] = useState<string>(PRESETS[0].name);
  const [cronExpr, setCronExpr] = useState<string>(PRESETS[0].cron);
  const [agentSlug, setAgentSlug] = useState<string>(PRESETS[0].agent);
  const [actionKind, setActionKind] = useState<ActionKind>(PRESETS[0].action);
  const [promptPayload, setPromptPayload] = useState<string>(PRESETS[0].prompt);
  const [sendEmail, setSendEmail] = useState<boolean>(true);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);

  const applyPreset = (idx: number): void => {
    const preset = PRESETS[idx];
    if (!preset) return;
    setName(preset.name);
    setCronExpr(preset.cron);
    setAgentSlug(preset.agent);
    setActionKind(preset.action);
    setPromptPayload(preset.prompt);
  };

  const handleSubmit = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault();
    setStatusMsg(null);
    await onCreate({
      name,
      cron_expression: cronExpr,
      agent_slug: agentSlug,
      action_kind: actionKind,
      prompt_payload: promptPayload,
      send_email_report: sendEmail,
    });
    setStatusMsg("Scheduled job saved.");
  };

  const handleInstallStarters = async (): Promise<void> => {
    setStatusMsg(null);
    const count = await onInstallPresets();
    setStatusMsg(
      count > 0
        ? `Installed ${count} autonomous 24/7 starter Cron mission(s).`
        : "All 4 built-in starter Cron missions are already installed."
    );
  };

  return (
    <div className="andando-stack">
      <div className="andando-card andando-row-between">
        <div>
          <h3>Autonomous 24/7 Starter Pack</h3>
          <p className="andando-subtle">
            One-click setup for Nightly VPS Audit, Morning Editorial, Polyglot Job Radar, and Weekly SMB Website Scanner.
          </p>
        </div>
        <button
          type="button"
          className="andando-btn andando-btn-primary"
          onClick={() => void handleInstallStarters()}
        >
          Install 4 Autonomous Starter Crons
        </button>
      </div>

      <form className="andando-card andando-stack" onSubmit={handleSubmit}>
        <div className="andando-row-between">
          <h3>Schedule Autonomous Cron Mission</h3>
          <div className="andando-chip-group">
            {PRESETS.map((p, idx) => (
              <button
                key={p.label}
                type="button"
                className="andando-chip"
                onClick={() => applyPreset(idx)}
              >
                {p.label}
              </button>
            ))}
          </div>
        </div>

        <div className="andando-grid-2">
          <label className="andando-field">
            <span>Mission Name</span>
            <input value={name} onChange={(e) => setName(e.target.value)} required />
          </label>
          <label className="andando-field">
            <span>Cron Expression (sec min hour dom mon dow)</span>
            <input
              value={cronExpr}
              onChange={(e) => setCronExpr(e.target.value)}
              required
            />
          </label>
        </div>

        <div className="andando-grid-2">
          <label className="andando-field">
            <span>Assigned Agent</span>
            <select value={agentSlug} onChange={(e) => setAgentSlug(e.target.value)}>
              {agents.map((a) => (
                <option key={a.slug} value={a.slug}>
                  {a.name}
                </option>
              ))}
            </select>
          </label>
          <label className="andando-field">
            <span>Safety Action Classification</span>
            <select
              value={actionKind}
              onChange={(e) => setActionKind(e.target.value as ActionKind)}
            >
              <option value="read_feed">Read Feed / Watch (Green Auto)</option>
              <option value="draft_content">Draft Article / LinkedIn (Green Auto)</option>
              <option value="audit_website">Audit Prospect Websites (Green Auto)</option>
              <option value="ssh_read_diagnostic">VPS SSH Read Diagnostic (Green Auto)</option>
              <option value="publish_linked_in">Publish LinkedIn (Orange Queue)</option>
              <option value="send_prospect_email">Send Prospect Outreach (Orange Queue)</option>
              <option value="submit_job_application">Submit Job Application (Orange Queue)</option>
            </select>
          </label>
        </div>

        <label className="andando-field">
          <span>Instructions</span>
          <textarea
            rows={3}
            value={promptPayload}
            onChange={(e) => setPromptPayload(e.target.value)}
            required
          />
        </label>

        <div className="andando-row-between">
          <label className="andando-checkbox">
            <input
              type="checkbox"
              checked={sendEmail}
              onChange={(e) => setSendEmail(e.target.checked)}
            />
            <span>Send HTML summary report by Email upon completion</span>
          </label>
          <button type="submit" className="andando-btn andando-btn-primary">
            Create Cron Schedule
          </button>
        </div>
        {statusMsg && <div className="andando-subtle">{statusMsg}</div>}
      </form>

      <section className="andando-stack">
        {crons.map((job) => (
          <article key={job.id} className="andando-card andando-row-between">
            <div>
              <strong>{job.name}</strong>
              <div className="andando-subtle">
                <code>{job.cron_expression}</code> • Agent: <code>{job.agent_slug}</code> •{" "}
                {job.send_email_report ? "Email Report ON" : "Silent"}
              </div>
            </div>
            <div className="andando-row-gap">
              <button
                type="button"
                className="andando-btn andando-btn-sm"
                onClick={() => void onTriggerNow(job.id)}
              >
                Run Now
              </button>
              <button
                type="button"
                className="andando-btn andando-btn-sm"
                onClick={() => void onToggle(job.id, !job.enabled)}
              >
                {job.enabled ? "Pause" : "Resume"}
              </button>
            </div>
          </article>
        ))}
      </section>

      <section className="andando-card andando-stack">
        <h3>Recent Cron Execution History</h3>
        {cronRuns.length === 0 ? (
          <div className="andando-subtle">
            No autonomous runs recorded yet. Trigger a Cron job or wait for its next schedule.
          </div>
        ) : (
          cronRuns.map((run) => (
            <article key={run.id} className="andando-card andando-stack">
              <div className="andando-row-between">
                <div>
                  <strong>{run.job_name}</strong>
                  <div className="andando-subtle">
                    Agent: <code>{run.agent_slug}</code> • {run.duration_ms}ms •{" "}
                    {new Date(run.ran_at).toLocaleString()}
                  </div>
                </div>
                <span
                  className={`andando-badge ${
                    run.status === "executed_auto"
                      ? "andando-badge-green"
                      : run.status === "queued_for_approval"
                      ? "andando-badge-orange"
                      : "andando-badge-red"
                  }`}
                >
                  {run.status}
                </span>
              </div>
              <pre className="andando-output">{run.summary_preview}</pre>
            </article>
          ))
        )}
      </section>
    </div>
  );
}
