import React, { useState } from "react";
import type { ApprovalRequest } from "../types";

interface ApprovalsViewProps {
  readonly approvals: readonly ApprovalRequest[];
  readonly onDecide: (
    id: string,
    decision: {
      approve: boolean;
      note?: string;
      double_confirmed?: boolean;
      auto_execute?: boolean;
    }
  ) => Promise<void>;
}

export function ApprovalsView({
  approvals,
  onDecide,
}: ApprovalsViewProps): React.ReactElement {
  const [notes, setNotes] = useState<Record<string, string>>({});
  const [doubleChecks, setDoubleChecks] = useState<Record<string, boolean>>({});
  const [error, setError] = useState<string | null>(null);

  const handleAction = async (item: ApprovalRequest, approve: boolean): Promise<void> => {
    setError(null);
    try {
      await onDecide(item.id, {
        approve,
        note: notes[item.id],
        double_confirmed: Boolean(doubleChecks[item.id]),
        auto_execute: approve,
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : "Decision failed");
    }
  };

  return (
    <div className="andando-stack">
      <div className="andando-card">
        <h3>3-Tier Autonomy Queue (Human-in-the-Loop)</h3>
        <p className="andando-subtle">
          Green actions run autonomously via Cron. Orange actions (LinkedIn, Prospect Outreach,
          Job Applications, PRs, Service Restarts) await 1-tap approval. Red actions require
          explicit double confirmation.
        </p>
      </div>

      {error && (
        <div role="alert" className="andando-alert andando-alert-red">
          {error}
        </div>
      )}

      {approvals.length === 0 ? (
        <div className="andando-card andando-subtle">
          No actions waiting in the approval queue.
        </div>
      ) : (
        approvals.map((item) => {
          const isRed = item.tier === "red_restricted";
          const isPending = item.status === "pending";
          return (
            <article key={item.id} className="andando-card andando-stack">
              <div className="andando-row-between">
                <div>
                  <strong>{item.title}</strong>
                  <div className="andando-subtle">
                    Agent: <code>{item.agent_slug}</code> • Action:{" "}
                    <code>{item.action_kind}</code>
                  </div>
                </div>
                <span
                  className={`andando-badge ${
                    isRed
                      ? "andando-badge-red"
                      : item.tier === "orange_approval"
                      ? "andando-badge-orange"
                      : "andando-badge-green"
                  }`}
                >
                  {item.tier} • {item.status}
                </span>
              </div>

              <pre className="andando-output">{item.payload_preview}</pre>

              {item.decision_note && (
                <div className="andando-subtle">
                  <strong>Receipt / Note:</strong> {item.decision_note}
                </div>
              )}

              {isPending && (
                <div className="andando-stack">
                  <input
                    type="text"
                    aria-label={`Decision note for ${item.title}`}
                    placeholder={
                      isRed
                        ? "Mandatory justification (>= 8 chars) for Red Restricted action..."
                        : "Optional note..."
                    }
                    value={notes[item.id] ?? ""}
                    onChange={(e) =>
                      setNotes((prev) => ({ ...prev, [item.id]: e.target.value }))
                    }
                  />
                  {isRed && (
                    <label className="andando-checkbox">
                      <input
                        type="checkbox"
                        checked={Boolean(doubleChecks[item.id])}
                        onChange={(e) =>
                          setDoubleChecks((prev) => ({
                            ...prev,
                            [item.id]: e.target.checked,
                          }))
                        }
                      />
                      <span>I double-confirm executing this restricted operation</span>
                    </label>
                  )}
                  <div className="andando-row-gap">
                    <button
                      type="button"
                      className="andando-btn andando-btn-primary"
                      onClick={() => void handleAction(item, true)}
                    >
                      Approve &amp; Execute
                    </button>
                    <button
                      type="button"
                      className="andando-btn andando-btn-danger"
                      onClick={() => void handleAction(item, false)}
                    >
                      Reject
                    </button>
                  </div>
                </div>
              )}
            </article>
          );
        })
      )}
    </div>
  );
}
