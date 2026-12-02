import React from "react";
import type { SystemHealthSnapshot } from "../types";

interface CockpitViewProps {
  readonly health: SystemHealthSnapshot | null;
  readonly onNavigate: (tab: "studio" | "approvals" | "crons" | "skills" | "vault") => void;
}

const PROVIDER_LABELS: Record<string, string> = {
  deep_seek: "DeepSeek (R1 + V3)",
  gemini: "Google Gemini 2.5",
  ollama: "Ollama Local",
};

export function CockpitView({ health, onNavigate }: CockpitViewProps): React.ReactElement {
  const spent = health?.usage.today_cost_usd ?? 0;
  const limit = health?.usage.daily_limit_usd ?? 2.5;
  const budgetPct = limit > 0 ? Math.min(100, Math.round((spent / limit) * 100)) : 0;

  return (
    <div className="andando-stack">
      <section className="andando-hero">
        <div>
          <span className="andando-kicker">Personal Autonomous AI OS</span>
          <h2>Andando Command Cockpit</h2>
          <p>
            Clean Architecture polyglot coding, scheduled news &amp; LinkedIn studio, client website
            redesign prospecting, and guarded VPS DevOps — unified across Desktop and Mobile.
          </p>
        </div>
        <div className="andando-hero-actions">
          <button
            type="button"
            className="andando-btn andando-btn-primary"
            onClick={() => onNavigate("studio")}
          >
            Launch Agent Studio
          </button>
          <button
            type="button"
            className="andando-btn"
            onClick={() => onNavigate("approvals")}
          >
            Approvals ({health?.pending_approvals ?? 0})
          </button>
        </div>
      </section>

      <div className="andando-grid-3">
        <article className="andando-card">
          <h3>Daily CostGuard</h3>
          <div className="andando-metric">
            ${spent.toFixed(4)} <span className="andando-muted">/ ${limit.toFixed(2)}</span>
          </div>
          <div className="andando-progress" role="progressbar" aria-valuenow={budgetPct} aria-valuemin={0} aria-valuemax={100}>
            <div className="andando-progress-bar" style={{ width: `${budgetPct}%` }} />
          </div>
          <p className="andando-subtle">
            {health?.usage.total_requests_today ?? 0} requests •{" "}
            {(health?.usage.total_tokens_today ?? 0).toLocaleString()} tokens today
          </p>
        </article>

        <article className="andando-card">
          <h3>24/7 Cron Scheduler</h3>
          <div className="andando-metric">{health?.active_crons ?? 0}</div>
          <p className="andando-subtle">
            Active autonomous schedules (News, LinkedIn, Leads, VPS diagnostics)
          </p>
          <button type="button" className="andando-link-btn" onClick={() => onNavigate("crons")}>
            Manage schedules →
          </button>
        </article>

        <article className="andando-card">
          <h3>Human-in-the-Loop Gate</h3>
          <div className="andando-metric">{health?.pending_approvals ?? 0}</div>
          <p className="andando-subtle">
            Orange / Red actions awaiting your 1-click confirmation
          </p>
          <button type="button" className="andando-link-btn" onClick={() => onNavigate("approvals")}>
            Review queue →
          </button>
        </article>
      </div>

      <section className="andando-card">
        <div className="andando-card-header">
          <h3>Multi-LLM Router Health</h3>
          <button type="button" className="andando-btn andando-btn-sm" onClick={() => onNavigate("vault")}>
            Configure Keys in Vault
          </button>
        </div>
        <div className="andando-provider-list">
          {(health?.providers ?? []).map((p) => (
            <div key={p.provider} className="andando-provider-item">
              <div>
                <strong>{PROVIDER_LABELS[p.provider] ?? p.provider}</strong>
                <div className="andando-subtle">{p.detail}</div>
              </div>
              <span
                className={`andando-badge ${
                  p.reachable ? "andando-badge-green" : "andando-badge-orange"
                }`}
              >
                {p.reachable ? "Ready" : "Standby"}
              </span>
            </div>
          ))}
        </div>
      </section>
    </div>
  );
}
