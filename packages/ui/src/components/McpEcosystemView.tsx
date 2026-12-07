import React, { useState } from "react";
import type {
  McpServerConfig,
  McpToolCallResult,
  McpToolDescriptor,
} from "../types";

interface McpEcosystemViewProps {
  readonly baseUrl: string;
  readonly servers: readonly McpServerConfig[];
  readonly onCreateServer: (input: {
    name: string;
    endpoint_url: string;
    auth_secret_key?: string;
  }) => Promise<McpServerConfig>;
  readonly onDeleteServer: (id: string) => Promise<void>;
  readonly onDiscoverTools: (serverId: string) => Promise<readonly McpToolDescriptor[]>;
  readonly onCallTool: (
    serverId: string,
    toolName: string,
    argumentsObj: unknown
  ) => Promise<McpToolCallResult>;
}

const BUILTIN_TOOLS = [
  "andando_memory_search — Hybrid BM25 + Vector search across Second Brain",
  "andando_memory_remember — Store ADR, CV, Brand Voice, or notes in SQLite RAG",
  "andando_skills_list — List dynamic ECC SKILL.md definitions",
  "andando_approvals_list — Inspect Human-in-the-Loop Orange/Red queue",
  "andando_vps_playbook — Run read-only GreenAuto Linux/Docker/Nginx checks",
  "andando_coder_generate — Run 3-stage Clean Architecture polyglot code pipeline",
];

export function McpEcosystemView({
  baseUrl,
  servers,
  onCreateServer,
  onDeleteServer,
  onDiscoverTools,
  onCallTool,
}: McpEcosystemViewProps): React.ReactElement {
  const [name, setName] = useState<string>("");
  const [endpointUrl, setEndpointUrl] = useState<string>("https://");
  const [authSecretKey, setAuthSecretKey] = useState<string>("");
  const [error, setError] = useState<string | null>(null);

  const [selectedServerId, setSelectedServerId] = useState<string | null>(null);
  const [discoveredTools, setDiscoveredTools] = useState<readonly McpToolDescriptor[]>(
    []
  );
  const [selectedTool, setSelectedTool] = useState<string>("");
  const [argsJson, setArgsJson] = useState<string>("{}");
  const [toolResult, setToolResult] = useState<McpToolCallResult | null>(null);

  const ideConfigSnippet = JSON.stringify(
    {
      mcpServers: {
        andando: {
          command: "andando",
          args: ["mcp-serve", "--endpoint", baseUrl],
        },
        andandoHttp: {
          type: "http",
          url: `${baseUrl}/api/v1/mcp`,
        },
      },
    },
    null,
    2
  );

  const handleRegister = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault();
    if (!name.trim() || !endpointUrl.trim()) return;
    setError(null);
    try {
      await onCreateServer({
        name: name.trim(),
        endpoint_url: endpointUrl.trim(),
        auth_secret_key: authSecretKey.trim() || undefined,
      });
      setName("");
      setEndpointUrl("https://");
      setAuthSecretKey("");
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed registering MCP server");
    }
  };

  const handleDiscover = async (serverId: string): Promise<void> => {
    setError(null);
    setToolResult(null);
    try {
      const tools = await onDiscoverTools(serverId);
      setSelectedServerId(serverId);
      setDiscoveredTools(tools);
      setSelectedTool(tools[0]?.name ?? "");
    } catch (err) {
      setError(err instanceof Error ? err.message : "Tool discovery failed");
    }
  };

  const handleRunTool = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault();
    if (!selectedServerId || !selectedTool) return;
    setError(null);
    try {
      const parsed = JSON.parse(argsJson || "{}");
      setToolResult(await onCallTool(selectedServerId, selectedTool, parsed));
    } catch (err) {
      setError(err instanceof Error ? err.message : "MCP tool call failed");
    }
  };

  return (
    <div className="andando-grid-2">
      <section className="andando-card andando-stack">
        <h3>Andando MCP Server (IDE Integration)</h3>
        <p className="andando-subtle">
          Connect Claude Code, Cursor, or Antigravity directly to Andando&apos;s Second
          Brain RAG, ECC Skills, Approvals, VPS diagnostics, and Polyglot Coder over
          Stdio or Streamable HTTP.
        </p>

        <pre className="andando-output">{ideConfigSnippet}</pre>

        <div className="andando-stack">
          <h4>Exposed MCP Tools &amp; Resources</h4>
          {BUILTIN_TOOLS.map((item) => (
            <div key={item} className="andando-subtle">
              • <code>{item}</code>
            </div>
          ))}
          <div className="andando-subtle">
            • Resources: <code>andando://health</code>, <code>andando://skills</code>,{" "}
            <code>andando://memory/recent</code>
          </div>
        </div>
      </section>

      <section className="andando-card andando-stack">
        <h3>External MCP Servers &amp; Tool Runner</h3>
        <p className="andando-subtle">
          Register remote HTTPS MCP endpoints with SSRF protection and Bearer tokens
          stored safely inside Andando&apos;s AES-256-GCM Secret Vault.
        </p>

        {error && (
          <div role="alert" className="andando-alert andando-alert-red">
            {error}
          </div>
        )}

        <form className="andando-stack" onSubmit={handleRegister}>
          <label className="andando-field">
            <span>Server Name</span>
            <input
              placeholder="e.g. Linear MCP or GitHub Enterprise MCP"
              value={name}
              onChange={(e) => setName(e.target.value)}
              required
            />
          </label>
          <label className="andando-field">
            <span>HTTPS Endpoint URL</span>
            <input
              placeholder="https://mcp.example.com/rpc"
              value={endpointUrl}
              onChange={(e) => setEndpointUrl(e.target.value)}
              required
            />
          </label>
          <label className="andando-field">
            <span>Optional Vault Secret Key (Bearer Token Name)</span>
            <input
              placeholder="e.g. MCP_LINEAR_TOKEN"
              value={authSecretKey}
              onChange={(e) => setAuthSecretKey(e.target.value)}
            />
          </label>
          <button type="submit" className="andando-btn andando-btn-primary">
            Register External MCP Server
          </button>
        </form>

        <div className="andando-stack">
          {servers.map((srv) => (
            <article key={srv.id} className="andando-provider-item">
              <div>
                <strong>{srv.name}</strong>
                <div className="andando-subtle">
                  <code>{srv.endpoint_url}</code>
                  {srv.auth_secret_key ? ` • Vault Key: ${srv.auth_secret_key}` : ""}
                </div>
              </div>
              <div className="andando-row-gap">
                <button
                  type="button"
                  className="andando-btn andando-btn-sm"
                  onClick={() => void handleDiscover(srv.id)}
                >
                  Discover Tools
                </button>
                <button
                  type="button"
                  className="andando-btn andando-btn-sm andando-btn-danger"
                  onClick={() => void onDeleteServer(srv.id)}
                >
                  Delete
                </button>
              </div>
            </article>
          ))}
        </div>

        {selectedServerId && discoveredTools.length > 0 && (
          <form className="andando-card andando-stack" onSubmit={handleRunTool}>
            <h4>Call Remote MCP Tool ({discoveredTools.length} discovered)</h4>
            <select
              value={selectedTool}
              onChange={(e) => setSelectedTool(e.target.value)}
            >
              {discoveredTools.map((t) => (
                <option key={t.name} value={t.name}>
                  {t.name} — {t.description}
                </option>
              ))}
            </select>
            <textarea
              rows={3}
              value={argsJson}
              onChange={(e) => setArgsJson(e.target.value)}
              placeholder='{"query": "..."}'
            />
            <button type="submit" className="andando-btn andando-btn-primary">
              Execute Remote MCP Tool
            </button>
            {toolResult && (
              <pre className="andando-output">
                {toolResult.content.map((c) => c.text).join("\n")}
              </pre>
            )}
          </form>
        )}
      </section>
    </div>
  );
}
