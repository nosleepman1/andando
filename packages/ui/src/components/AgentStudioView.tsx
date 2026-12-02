import React, { useState } from "react";
import type {
  AgentProfile,
  ChatExecuteRequest,
  ChatExecuteResponse,
  SkillDefinition,
} from "../types";

interface AgentStudioViewProps {
  readonly agents: readonly AgentProfile[];
  readonly skills: readonly SkillDefinition[];
  readonly onExecute: (req: ChatExecuteRequest) => Promise<ChatExecuteResponse>;
}

export function AgentStudioView({
  agents,
  skills,
  onExecute,
}: AgentStudioViewProps): React.ReactElement {
  const [selectedAgent, setSelectedAgent] = useState<string>(
    agents[0]?.slug ?? "fullstack-coder"
  );
  const [selectedSkills, setSelectedSkills] = useState<readonly string[]>([
    "clean-architecture",
    "clean-code-tdd",
  ]);
  const [routingMode, setRoutingMode] =
    useState<ChatExecuteRequest["routing_mode"]>("auto");
  const [expectJson, setExpectJson] = useState<boolean>(false);
  const [prompt, setPrompt] = useState<string>("");
  const [loading, setLoading] = useState<boolean>(false);
  const [result, setResult] = useState<ChatExecuteResponse | null>(null);
  const [error, setError] = useState<string | null>(null);

  const toggleSkill = (slug: string): void => {
    setSelectedSkills((prev) =>
      prev.includes(slug) ? prev.filter((item) => item !== slug) : [...prev, slug]
    );
  };

  const handleSubmit = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault();
    if (!prompt.trim()) return;
    setLoading(true);
    setError(null);
    try {
      const response = await onExecute({
        agent_slug: selectedAgent,
        extra_skill_slugs: selectedSkills,
        prompt: prompt.trim(),
        routing_mode: routingMode,
        expect_json: expectJson,
      });
      setResult(response);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Agent execution failed");
    } finally {
      setLoading(false);
    }
  };

  return (
    <div className="andando-stack">
      <form className="andando-card andando-stack" onSubmit={handleSubmit}>
        <div className="andando-grid-2">
          <label className="andando-field">
            <span>Specialized Agent</span>
            <select
              value={selectedAgent}
              onChange={(e) => setSelectedAgent(e.target.value)}
            >
              {agents.map((a) => (
                <option key={a.slug} value={a.slug}>
                  {a.name} — {a.role}
                </option>
              ))}
            </select>
          </label>

          <label className="andando-field">
            <span>Model Router &amp; Guidance</span>
            <select
              value={routingMode}
              onChange={(e) =>
                setRoutingMode(e.target.value as ChatExecuteRequest["routing_mode"])
              }
            >
              <option value="auto">Smart Auto (DeepSeek + Gemini + Ollama)</option>
              <option value="deepseek_r1">DeepSeek R1 (Architecture Reasoner)</option>
              <option value="deepseek_v3">DeepSeek V3 (Clean Code &amp; Writing)</option>
              <option value="gemini">Gemini 2.5 (1M+ Context)</option>
              <option value="ollama">Ollama Local ($0 Offline)</option>
            </select>
          </label>
        </div>

        <div>
          <span className="andando-label">Active ECC Skills Injection</span>
          <div className="andando-chip-group">
            {skills.map((skill) => {
              const active = selectedSkills.includes(skill.slug);
              return (
                <button
                  key={skill.slug}
                  type="button"
                  onClick={() => toggleSkill(skill.slug)}
                  className={`andando-chip ${active ? "andando-chip-active" : ""}`}
                >
                  {skill.name}
                </button>
              );
            })}
          </div>
        </div>

        <label className="andando-field">
          <span>Mission Prompt (Code, Architecture, Prospecting, Content, or VPS Check)</span>
          <textarea
            rows={5}
            placeholder="Ex: Design a NestJS Clean Architecture billing module with immutable DTOs and e2e tests, or draft a LinkedIn post on Rust AI agents..."
            value={prompt}
            onChange={(e) => setPrompt(e.target.value)}
          />
        </label>

        <div className="andando-row-between">
          <label className="andando-checkbox">
            <input
              type="checkbox"
              checked={expectJson}
              onChange={(e) => setExpectJson(e.target.checked)}
            />
            <span>Enforce strict JSON Schema Guardrail (auto-repair up to 3x)</span>
          </label>

          <button
            type="submit"
            disabled={loading || !prompt.trim()}
            className="andando-btn andando-btn-primary"
          >
            {loading ? "Executing..." : "Run Guided Agent"}
          </button>
        </div>
      </form>

      {error && (
        <div role="alert" className="andando-alert andando-alert-red">
          {error}
        </div>
      )}

      {result && (
        <section className="andando-card andando-stack">
          <div className="andando-row-between">
            <strong>
              Output via {result.model} ({result.latency_ms} ms)
            </strong>
            <span className="andando-badge andando-badge-green">
              ${result.estimated_cost_usd.toFixed(5)} •{" "}
              {result.prompt_tokens + result.completion_tokens} tokens
            </span>
          </div>
          {result.reasoning_content && (
            <details className="andando-reasoning">
              <summary>DeepSeek R1 Architectural Reasoning Trace</summary>
              <pre>{result.reasoning_content}</pre>
            </details>
          )}
          <pre className="andando-output">{result.content}</pre>
        </section>
      )}
    </div>
  );
}
