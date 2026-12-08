import React, { useState } from "react";
import type {
  AgentProfile,
  ReactExecutionResult,
  WorkflowRunRecord,
  WorkflowSpec,
} from "../types";

interface WorkflowsViewProps {
  readonly workflows: readonly WorkflowSpec[];
  readonly runs: readonly WorkflowRunRecord[];
  readonly agents: readonly AgentProfile[];
  readonly onExecuteWorkflow: (input: {
    readonly workflow_id: string;
    readonly user_input: string;
    readonly routing_mode: string;
  }) => Promise<WorkflowRunRecord>;
  readonly onExecuteReact: (input: {
    readonly agent_slug: string;
    readonly prompt: string;
    readonly max_steps: number;
    readonly routing_mode: string;
  }) => Promise<ReactExecutionResult>;
}

export function WorkflowsView({
  workflows,
  runs,
  agents,
  onExecuteWorkflow,
  onExecuteReact,
}: WorkflowsViewProps): React.ReactElement {
  const [selectedWorkflowId, setSelectedWorkflowId] = useState<string>(
    workflows[0]?.id ?? "clean-arch-feature-factory"
  );
  const [workflowInput, setWorkflowInput] = useState<string>("");
  const [routingMode, setRoutingMode] = useState<string>("auto");
  const [activeRun, setActiveRun] = useState<WorkflowRunRecord | null>(null);
  const [runningDag, setRunningDag] = useState<boolean>(false);

  const [reactAgent, setReactAgent] = useState<string>(
    agents[0]?.slug ?? "architect"
  );
  const [reactPrompt, setReactPrompt] = useState<string>("");
  const [maxSteps, setMaxSteps] = useState<number>(4);
  const [reactOutcome, setReactOutcome] = useState<ReactExecutionResult | null>(
    null
  );
  const [runningReact, setRunningReact] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);

  const activeTemplate =
    workflows.find((w) => w.id === selectedWorkflowId) ?? workflows[0];

  const handleRunWorkflow = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault();
    if (!workflowInput.trim()) return;
    setError(null);
    setRunningDag(true);
    try {
      const outcome = await onExecuteWorkflow({
        workflow_id: activeTemplate?.id ?? selectedWorkflowId,
        user_input: workflowInput.trim(),
        routing_mode: routingMode,
      });
      setActiveRun(outcome);
    } catch (err) {
      setError(
        err instanceof Error ? err.message : "Failed executing workflow DAG"
      );
    } finally {
      setRunningDag(false);
    }
  };

  const handleRunReact = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault();
    if (!reactPrompt.trim()) return;
    setError(null);
    setRunningReact(true);
    try {
      const outcome = await onExecuteReact({
        agent_slug: reactAgent,
        prompt: reactPrompt.trim(),
        max_steps: maxSteps,
        routing_mode: routingMode,
      });
      setReactOutcome(outcome);
    } catch (err) {
      setError(
        err instanceof Error ? err.message : "Failed running ReAct agent loop"
      );
    } finally {
      setRunningReact(false);
    }
  };

  return (
    <div className="andando-grid-2">
      <section className="andando-card andando-stack">
        <h3>Multi-Agent DAG Workflow Pipelines</h3>
        <p className="andando-subtle">
          Run concurrent Kahn-layered multi-agent DAG workflows with ReAct tool
          calling, RAG injection, SQLite checkpoints, and 3-tier safety gates.
        </p>

        {error && <div className="andando-error">{error}</div>}

        <form className="andando-stack" onSubmit={(e) => void handleRunWorkflow(e)}>
          <label className="andando-field">
            <span>Workflow Template</span>
            <select
              value={activeTemplate?.id ?? selectedWorkflowId}
              onChange={(e) => setSelectedWorkflowId(e.target.value)}
            >
              {workflows.length === 0 ? (
                <option value="clean-arch-feature-factory">
                  Clean-Arch Feature Factory
                </option>
              ) : (
                workflows.map((wf) => (
                  <option key={wf.id} value={wf.id}>
                    {wf.name} ({wf.steps.length} steps)
                  </option>
                ))
              )}
            </select>
          </label>

          {activeTemplate && (
            <div className="andando-code">
              <div className="andando-subtle">{activeTemplate.description}</div>
              <ul>
                {activeTemplate.steps.map((step) => (
                  <li key={step.step_id}>
                    <strong>{step.step_id}</strong> ({step.agent_slug}) — deps:{" "}
                    {step.depends_on.length > 0
                      ? step.depends_on.join(", ")
                      : "root"}
                  </li>
                ))}
              </ul>
            </div>
          )}

          <label className="andando-field">
            <span>Goal / Feature Input</span>
            <textarea
              rows={3}
              value={workflowInput}
              onChange={(e) => setWorkflowInput(e.target.value)}
              placeholder="e.g. Implement OAuth2 PKCE device login with Clean Architecture tests"
            />
          </label>

          <label className="andando-field">
            <span>Model Routing</span>
            <select
              value={routingMode}
              onChange={(e) => setRoutingMode(e.target.value)}
            >
              <option value="auto">Smart Auto-Router</option>
              <option value="deepseek_v3">DeepSeek V3 (Fast JSON)</option>
              <option value="deepseek_r1">DeepSeek R1 (Reasoning)</option>
              <option value="gemini">Google Gemini 2.5</option>
              <option value="ollama">Local Ollama (Offline)</option>
            </select>
          </label>

          <button
            type="submit"
            className="andando-btn-primary"
            disabled={runningDag}
          >
            {runningDag ? "Executing DAG Waves..." : "Launch Workflow DAG"}
          </button>
        </form>

        {activeRun && (
          <div className="andando-stack">
            <h4>
              Latest Run: {activeRun.workflow_name} ({activeRun.status}) — $
              {activeRun.total_cost_usd.toFixed(4)}
            </h4>
            {activeRun.step_results.map((sr) => (
              <div key={sr.step_id} className="andando-code">
                <div>
                  <strong>{sr.step_id}</strong> [{sr.agent_slug}] —{" "}
                  <span>{sr.status}</span> ({sr.tool_traces.length} tools)
                </div>
                <pre className="andando-pre">{sr.output}</pre>
              </div>
            ))}
          </div>
        )}
      </section>

      <section className="andando-card andando-stack">
        <h3>Standalone ReAct Tool-Calling Runner</h3>
        <p className="andando-subtle">
          Let any ECC agent inspect the sandboxed workspace, query Second Brain
          memory, run read-only VPS playbooks, or call external MCP servers.
        </p>

        <form className="andando-stack" onSubmit={(e) => void handleRunReact(e)}>
          <div className="andando-row">
            <label className="andando-field">
              <span>Agent Profile</span>
              <select
                value={reactAgent}
                onChange={(e) => setReactAgent(e.target.value)}
              >
                {agents.length === 0 ? (
                  <option value="architect">architect</option>
                ) : (
                  agents.map((a) => (
                    <option key={a.slug} value={a.slug}>
                      {a.name} ({a.slug})
                    </option>
                  ))
                )}
              </select>
            </label>

            <label className="andando-field">
              <span>Max ReAct Steps</span>
              <input
                type="number"
                min={1}
                max={8}
                value={maxSteps}
                onChange={(e) =>
                  setMaxSteps(Math.min(8, Math.max(1, Number(e.target.value) || 1)))
                }
              />
            </label>
          </div>

          <label className="andando-field">
            <span>Agent Task Prompt</span>
            <textarea
              rows={3}
              value={reactPrompt}
              onChange={(e) => setReactPrompt(e.target.value)}
              placeholder="e.g. Inspect crates/andando-core and check memory for past ADRs"
            />
          </label>

          <button
            type="submit"
            className="andando-btn-primary"
            disabled={runningReact}
          >
            {runningReact ? "Running ReAct Loop..." : "Run ReAct Agent"}
          </button>
        </form>

        {reactOutcome && (
          <div className="andando-stack">
            <h4>
              Answer ({reactOutcome.provider} / {reactOutcome.model}, $
              {reactOutcome.total_cost_usd.toFixed(4)})
            </h4>
            <pre className="andando-pre">{reactOutcome.answer}</pre>
            {reactOutcome.tool_traces.length > 0 && (
              <div className="andando-stack">
                <h5>Tool Call Traces</h5>
                {reactOutcome.tool_traces.map((t) => (
                  <div key={`${t.step_index}-${t.tool_name}`} className="andando-code">
                    <strong>
                      Step {t.step_index}: {t.tool_name} ({t.duration_ms} ms)
                    </strong>
                    <pre className="andando-pre">{t.observation}</pre>
                  </div>
                ))}
              </div>
            )}
          </div>
        )}

        <div className="andando-stack">
          <h4>Recent Workflow Execution History</h4>
          {runs.length === 0 ? (
            <p className="andando-subtle">No workflow executions recorded yet.</p>
          ) : (
            <ul className="andando-list">
              {runs.map((r) => (
                <li key={r.run_id}>
                  <strong>{r.workflow_name}</strong> [{r.status}] —{" "}
                  {r.step_results.length} steps — ${r.total_cost_usd.toFixed(4)}
                </li>
              ))}
            </ul>
          )}
        </div>
      </section>
    </div>
  );
}
