# Andando MCP Ecosystem Integration Guide (`crates/andando-mcp`)

**Andando `v1.3.0`** implements the **Model Context Protocol (MCP `2025-03-26`)** cleanly in pure Rust on both sides:

1. **Inbound MCP Server** (`AndandoMcpServer`): Exposes Andando's Second Brain RAG, dynamic ECC Skills, 3-Tier Approvals, Read-Only VPS Diagnostics, and Clean Architecture Polyglot Coder to **Claude Code**, **Cursor**, and **Antigravity**.
2. **Outbound SSRF-Safe MCP Client** (`McpHttpClient`): Allows Andando to register, discover tools on, and invoke external HTTP MCP servers with Bearer tokens locked inside the `AES-256-GCM` Secret Vault.

---

## 1. Connect Your AI IDE to Andando (Inbound MCP)

### Option A — Local Stdio Bridge (Recommended on Desktop)

Run `andando-daemon` (or launch the Desktop app), then configure your IDE (`~/.claude.json`, `.cursor/mcp.json`, or Antigravity MCP config):

```json
{
  "mcpServers": {
    "andando": {
      "command": "andando",
      "args": ["mcp-serve", "--endpoint", "http://127.0.0.1:4747"]
    }
  }
}
```

### Option B — Remote 24/7 VPS over Streamable HTTP

Point your client at your HTTPS Caddy/Tailscale endpoint with a paired device JWT:

```json
{
  "mcpServers": {
    "andando-vps": {
      "type": "http",
      "url": "https://andando.your-vps.example/api/v1/mcp",
      "headers": {
        "Authorization": "Bearer <YOUR_PAIRED_DEVICE_JWT>"
      }
    }
  }
}
```

### Exposed Built-In Tools & Resources

- `andando_memory_search` — Hybrid BM25 + Vector search across Second Brain memories.
- `andando_memory_remember` — Store ADRs, CV notes, brand voice rules, or prospect notes.
- `andando_skills_list` — Inspect all live dynamic `SKILL.md` packs.
- `andando_approvals_list` — View pending `OrangeApproval` / `RedRestricted` actions.
- `andando_vps_playbook` — Run read-only `GreenAuto` Linux/Docker/Nginx diagnostics.
- `andando_coder_generate` — Invoke the 3-stage Clean Architecture polyglot code pipeline.
- Resources (`resources/list`, `resources/read`): `andando://health`, `andando://skills`, `andando://memory/recent`.

---

## 2. Connect External Remote MCP Servers into Andando (Outbound MCP)

1. Store the remote server's Bearer token inside **Vault & QR** (e.g. key name `MCP_LINEAR_TOKEN`).
2. Open **MCP Hub** in Desktop or Mobile PWA and register the external HTTPS endpoint referencing `auth_secret_key: "MCP_LINEAR_TOKEN"`.
3. Click **Discover Tools** (`GET /api/v1/mcp/servers/:id/tools`) and invoke any tool (`POST /api/v1/mcp/servers/:id/call`).

In production mode (`allow_loopback_targets = false`), `validate_mcp_endpoint_url` strictly requires `https://` and blocks loopback, private RFC1918 networks, and cloud metadata IPs (`169.254.x.x`).
