import React, { useEffect, useRef, useState } from "react";
import type {
  AgentProfile,
  ChatExecuteRequest,
  ChatExecuteResponse,
  ChatSession,
  ChatSessionSummary,
  ChatTurn,
  SkillDefinition,
} from "../types";

interface AgentStudioViewProps {
  readonly agents: readonly AgentProfile[];
  readonly skills: readonly SkillDefinition[];
  readonly sessions: readonly ChatSessionSummary[];
  readonly wsEndpointUrl?: string;
  readonly onExecute: (req: ChatExecuteRequest) => Promise<ChatExecuteResponse>;
  readonly onLoadSession: (id: string) => Promise<ChatSession>;
  readonly onDeleteSession: (id: string) => Promise<void>;
  readonly onArchiveSessionToMemory: (id: string) => Promise<void>;
}

interface ConversationItem {
  readonly id: string;
  readonly role: "user" | "assistant";
  readonly content: string;
  readonly meta?: {
    readonly model: string;
    readonly latencyMs: number;
    readonly costUsd: number;
    readonly tokens: number;
    readonly reasoning: string | null;
    readonly workspaceDir: string | null;
    readonly writtenFiles: readonly string[];
  };
}

export function AgentStudioView({
  agents,
  skills,
  sessions,
  wsEndpointUrl,
  onExecute,
  onLoadSession,
  onDeleteSession,
  onArchiveSessionToMemory,
}: AgentStudioViewProps): React.ReactElement {
  const [selectedAgent, setSelectedAgent] = useState<string>(
    agents.find((a) => a.slug === "fullstack-coder")?.slug ??
      agents[0]?.slug ??
      "fullstack-coder"
  );
  const [selectedSkills, setSelectedSkills] = useState<readonly string[]>([
    "clean-architecture",
    "nestjs-patterns",
  ]);
  const [showSkillsDrawer, setShowSkillsDrawer] = useState<boolean>(false);
  const [routingMode, setRoutingMode] =
    useState<ChatExecuteRequest["routing_mode"]>("deepseek_v3");
  const [workspaceDir, setWorkspaceDir] = useState<string>(
    "./generated-projects/app"
  );
  const [expectJson, setExpectJson] = useState<boolean>(false);

  const [activeSessionId, setActiveSessionId] = useState<string | null>(null);
  const [archiveNotice, setArchiveNotice] = useState<string | null>(null);
  const [messages, setMessages] = useState<readonly ConversationItem[]>([]);
  const [prompt, setPrompt] = useState<string>("");
  const [loading, setLoading] = useState<boolean>(false);
  const [elapsedSec, setElapsedSec] = useState<number>(0);
  const [liveStreamText, setLiveStreamText] = useState<string>("");
  const [liveReasoningText, setLiveReasoningText] = useState<string>("");
  const [error, setError] = useState<string | null>(null);

  const activeStreamIdRef = useRef<string | null>(null);
  const bottomRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!wsEndpointUrl || typeof WebSocket === "undefined") return;
    let socket: WebSocket | null = null;
    try {
      socket = new WebSocket(wsEndpointUrl);
      socket.onmessage = (ev) => {
        try {
          const parsed = JSON.parse(String(ev.data)) as {
            event?: string;
            stream_id?: string;
            delta?: string;
            is_reasoning?: boolean;
          };
          if (
            parsed.event === "agent_token_delta" &&
            parsed.stream_id &&
            parsed.stream_id === activeStreamIdRef.current &&
            parsed.delta
          ) {
            if (parsed.is_reasoning) {
              setLiveReasoningText((prev) => prev + parsed.delta);
            } else {
              setLiveStreamText((prev) => prev + parsed.delta);
            }
          }
        } catch {
          // Ignore non-JSON frames
        }
      };
    } catch {
      // Offline or test environment without live WS server
    }
    return () => {
      socket?.close();
    };
  }, [wsEndpointUrl]);

  useEffect(() => {
    if (
      typeof bottomRef.current?.scrollIntoView === "function"
    ) {
      bottomRef.current.scrollIntoView({ behavior: "smooth" });
    }
  }, [messages, loading]);

  useEffect(() => {
    if (!loading) {
      setElapsedSec(0);
      return;
    }
    const timer = window.setInterval(() => {
      setElapsedSec((prev) => prev + 1);
    }, 1000);
    return () => window.clearInterval(timer);
  }, [loading]);

  const toggleSkill = (slug: string): void => {
    setSelectedSkills((prev) =>
      prev.includes(slug) ? prev.filter((item) => item !== slug) : [...prev, slug]
    );
  };

  const dispatchPrompt = async (): Promise<void> => {
    const trimmed = prompt.trim();
    if (!trimmed || loading) return;

    const historyPayload: ChatTurn[] = messages.map((m) => ({
      role: m.role,
      content: m.content,
    }));

    const userMsg: ConversationItem = {
      id: `u-${Date.now()}`,
      role: "user",
      content: trimmed,
    };

    const streamId = `s-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
    activeStreamIdRef.current = streamId;
    setLiveStreamText("");
    setLiveReasoningText("");
    setMessages((prev) => [...prev, userMsg]);
    setPrompt("");
    setLoading(true);
    setError(null);

    try {
      const response = await onExecute({
        agent_slug: selectedAgent,
        extra_skill_slugs: selectedSkills,
        history: historyPayload,
        prompt: trimmed,
        routing_mode: routingMode,
        expect_json: expectJson,
        workspace_dir: workspaceDir.trim() || undefined,
        stream_id: streamId,
        session_id: activeSessionId ?? undefined,
      });

      setActiveSessionId(response.session_id);
      setArchiveNotice(null);

      const assistantMsg: ConversationItem = {
        id: `a-${Date.now()}`,
        role: "assistant",
        content: response.content,
        meta: {
          model: response.model,
          latencyMs: response.latency_ms,
          costUsd: response.estimated_cost_usd,
          tokens: response.prompt_tokens + response.completion_tokens,
          reasoning: response.reasoning_content,
          workspaceDir: response.resolved_workspace_dir ?? null,
          writtenFiles: response.written_files ?? [],
        },
      };
      setMessages((prev) => [...prev, assistantMsg]);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Agent execution failed");
    } finally {
      activeStreamIdRef.current = null;
      setLiveStreamText("");
      setLiveReasoningText("");
      setLoading(false);
    }
  };

  const handleSubmit = (e: React.FormEvent): void => {
    e.preventDefault();
    void dispatchPrompt();
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>): void => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      void dispatchPrompt();
    }
  };

  const handleSelectSession = async (sessionId: string): Promise<void> => {
    setError(null);
    setArchiveNotice(null);
    if (!sessionId) {
      setActiveSessionId(null);
      setMessages([]);
      return;
    }
    try {
      const loaded = await onLoadSession(sessionId);
      setActiveSessionId(loaded.id);
      setSelectedAgent(loaded.agent_slug);
      setMessages(
        loaded.messages.map((m) => ({
          id: m.id,
          role: m.role,
          content: m.content,
          meta:
            m.role === "assistant" && m.model
              ? {
                  model: m.model,
                  latencyMs: m.latency_ms,
                  costUsd: m.cost_usd,
                  tokens: m.tokens,
                  reasoning: m.reasoning_content,
                  workspaceDir: m.workspace_dir,
                  writtenFiles: m.written_files,
                }
              : undefined,
        }))
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed loading saved session");
    }
  };

  return (
    <div className="andando-chat-layout">
      <div className="andando-card andando-chat-toolbar">
        <div className="andando-row-between">
          <label className="andando-field" style={{ flex: 1 }}>
            <span>Saved Conversations (PC ↔ Mobile Sync)</span>
            <select
              aria-label="Saved Conversations"
              value={activeSessionId ?? ""}
              onChange={(e) => void handleSelectSession(e.target.value)}
            >
              <option value="">+ New Conversation</option>
              {sessions.map((s) => (
                <option key={s.id} value={s.id}>
                  {s.title} ({s.message_count} msgs)
                </option>
              ))}
            </select>
          </label>
          {activeSessionId && (
            <div className="andando-row-gap">
              <button
                type="button"
                className="andando-btn andando-btn-sm"
                onClick={async () => {
                  await onArchiveSessionToMemory(activeSessionId);
                  setArchiveNotice("Conversation archived into Second Brain RAG memory.");
                }}
              >
                Save to RAG
              </button>
              <button
                type="button"
                className="andando-btn andando-btn-sm andando-btn-danger"
                onClick={async () => {
                  await onDeleteSession(activeSessionId);
                  setActiveSessionId(null);
                  setMessages([]);
                  setArchiveNotice(null);
                }}
              >
                Delete
              </button>
            </div>
          )}
        </div>
        {archiveNotice && <div className="andando-subtle">{archiveNotice}</div>}

        <div className="andando-grid-3">
          <label className="andando-field">
            <span>Specialized Agent</span>
            <select
              value={selectedAgent}
              onChange={(e) => setSelectedAgent(e.target.value)}
            >
              {agents.map((a) => (
                <option key={a.slug} value={a.slug}>
                  {a.name}
                </option>
              ))}
            </select>
          </label>

          <label className="andando-field">
            <span>Model Engine</span>
            <select
              value={routingMode}
              onChange={(e) =>
                setRoutingMode(e.target.value as ChatExecuteRequest["routing_mode"])
              }
            >
              <option value="deepseek_v3">DeepSeek V3 (Fast Code &amp; Pipelines)</option>
              <option value="deepseek_r1">DeepSeek R1 (Deep Architect Reasoner)</option>
              <option value="auto">Smart Auto Router</option>
              <option value="gemini">Gemini 2.5 (1M+ Context)</option>
              <option value="ollama">Ollama Local ($0 Offline)</option>
            </select>
          </label>

          <label className="andando-field">
            <span>Target Disk Folder (Auto-creates files)</span>
            <input
              value={workspaceDir}
              onChange={(e) => setWorkspaceDir(e.target.value)}
              placeholder="e.g. ./generated-projects/nestjs-aws"
            />
          </label>
        </div>

        <div className="andando-row-between">
          <div className="andando-row-gap">
            <button
              type="button"
              className="andando-btn andando-btn-sm"
              onClick={() => setShowSkillsDrawer((prev) => !prev)}
            >
              ECC Skills ({selectedSkills.length}) {showSkillsDrawer ? "▲" : "▼"}
            </button>
            <label className="andando-checkbox">
              <input
                type="checkbox"
                checked={expectJson}
                onChange={(e) => setExpectJson(e.target.checked)}
              />
              <span>Strict JSON Mode</span>
            </label>
          </div>

          {messages.length > 0 && (
            <button
              type="button"
              className="andando-btn andando-btn-sm"
              onClick={() => {
                setActiveSessionId(null);
                setArchiveNotice(null);
                setMessages([]);
                setError(null);
              }}
            >
              New Conversation
            </button>
          )}
        </div>

        {showSkillsDrawer && (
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
        )}
      </div>

      <div className="andando-chat-thread" role="log" aria-live="polite">
        {messages.length === 0 ? (
          <div className="andando-card andando-subtle">
            <strong>Ready to build on disk.</strong> Ask for a complete architecture or CI/CD
            pipeline (for example:{" "}
            <em>
              &ldquo;Crée un pipeline complet GitHub Actions + Dockerfile + Terraform ECS pour une
              app NestJS sur AWS&rdquo;
            </em>
            ). Every generated file is automatically written into{" "}
            <code>{workspaceDir || "./generated-projects/app"}</code>, and you can reply right at
            the bottom without scrolling back up.
          </div>
        ) : (
          messages.map((msg) => (
            <article
              key={msg.id}
              className={`andando-chat-bubble ${
                msg.role === "user"
                  ? "andando-chat-bubble-user"
                  : "andando-chat-bubble-assistant"
              }`}
            >
              <div className="andando-row-between">
                <strong>{msg.role === "user" ? "You" : `Andando (${msg.meta?.model})`}</strong>
                {msg.meta && (
                  <span className="andando-badge andando-badge-green">
                    {(msg.meta.latencyMs / 1000).toFixed(1)}s • ${msg.meta.costUsd.toFixed(5)} •{" "}
                    {msg.meta.tokens} tok
                  </span>
                )}
              </div>

              {msg.meta?.writtenFiles && msg.meta.writtenFiles.length > 0 && (
                <div className="andando-files-created">
                  <strong>
                    ✓ {msg.meta.writtenFiles.length} file(s) created on disk in{" "}
                    <code>{msg.meta.workspaceDir}</code>:
                  </strong>
                  <ul>
                    {msg.meta.writtenFiles.map((f) => (
                      <li key={f}>
                        <code>{f}</code>
                      </li>
                    ))}
                  </ul>
                </div>
              )}

              {msg.meta?.reasoning && (
                <details className="andando-reasoning">
                  <summary>DeepSeek R1 Architectural Reasoning Trace</summary>
                  <pre>{msg.meta.reasoning}</pre>
                </details>
              )}

              <pre className="andando-output">{msg.content}</pre>
            </article>
          ))
        )}

        {loading && (
          <article className="andando-chat-bubble andando-chat-bubble-assistant">
            <div className="andando-subtle">
              Streaming live from model... ({elapsedSec}s elapsed)
            </div>
            {liveReasoningText && (
              <details open className="andando-reasoning">
                <summary>Live Reasoning Stream</summary>
                <pre>{liveReasoningText}</pre>
              </details>
            )}
            {liveStreamText && <pre className="andando-output">{liveStreamText}</pre>}
          </article>
        )}

        {error && (
          <div role="alert" className="andando-alert andando-alert-red">
            {error}
          </div>
        )}

        <div ref={bottomRef} />
      </div>

      <form className="andando-chat-composer" onSubmit={handleSubmit}>
        <textarea
          rows={2}
          aria-label="Reply to Andando"
          placeholder="Reply or ask Andando to create/update files... (Enter to send, Shift+Enter for new line)"
          value={prompt}
          onChange={(e) => setPrompt(e.target.value)}
          onKeyDown={handleKeyDown}
        />
        <button
          type="submit"
          disabled={loading || !prompt.trim()}
          className="andando-btn andando-btn-primary"
        >
          {loading ? `Working (${elapsedSec}s)...` : "Send ↵"}
        </button>
      </form>
    </div>
  );
}
