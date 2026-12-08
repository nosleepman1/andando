# Changelog

All notable changes to **Andando** are documented in this file, adhering to [Semantic Versioning](https://semver.org/).

---

## [1.4.0] - 2026-12-08

### Added
- **Multi-Agent DAG Workflow Engine (`crates/andando-workflows`)**: Implemented Kahn topological wave layering (`topological_layers`) with cycle/unknown-dependency rejection, concurrent wave execution via `tokio::task::JoinSet`, `{{input}}` & `{{prev.<step_id>}}` template rendering, automatic RAG memory enrichment, and 3 curated pipelines (`clean-arch-feature-factory`, `growth-outreach-autopilot`, `incident-triage-and-postmortem`).
- **Bounded ReAct Tool-Calling Loop (`ReactAgentRunner`)**: Multi-step `call_tool` -> sandboxed observation -> `final_answer` JSON execution (up to 8 steps) across DeepSeek/Gemini/Ollama, backed by `AppStateAgentToolExecutor` exposing `memory_search`, `memory_remember`, path-jailed `workspace_list_files` / `workspace_read_file` (blocking traversal and `.env`/`.pem`/`.key`/`id_rsa`/`.sqlite3`), `vps_playbook`, and `mcp_call`.
- **SQLite Run Persistence, Live WS Events, API, CLI & UI**: Added `workflow_runs` SQLite table, `SystemEvent::WorkflowStepUpdated` WebSocket events, `/api/v1/workflows*` + `/api/v1/agents/react` REST endpoints, `andando workflows` / `andando workflow-run` / `andando react` CLI subcommands, and `WorkflowsView.tsx` in `@andando/ui`.

---

## [1.3.0] - 2026-12-07

### Added
- **Pure-Rust Model Context Protocol (`crates/andando-mcp`)**: Implemented MCP JSON-RPC 2.0 (`2025-03-26`) Server exposing 6 built-in tools (`andando_memory_search`, `andando_memory_remember`, `andando_skills_list`, `andando_approvals_list`, `andando_vps_playbook`, `andando_coder_generate`) and 3 `andando://` resources over Streamable HTTP (`POST /api/v1/mcp`) and Stdio (`andando mcp-serve`).
- **SSRF-Guarded Remote MCP Client & SQLite Registry**: Added `McpHttpClient`, `mcp_servers` SQLite persistence, and `/api/v1/mcp/servers*` routes so Andando discovers and calls remote MCP tools using `AES-256-GCM` Vault Bearer keys.
- **UI `MCP Hub` & Multi-OS Tauri Desktop Installers**: Added `McpEcosystemView.tsx` in `@andando/ui`, `docs/MCP_INTEGRATION_GUIDE.md`, and native Windows/macOS/Linux Tauri v2 desktop installer builds in `.github/workflows/release.yml`.

---

## [1.2.0] - 2026-12-06

### Added
- **Persistent SQLite Chat Sessions (`ChatSession` + PC ↔ Mobile Sync)**: All Agent Studio conversations are saved automatically in SQLite (`chat_sessions`), listed via `GET /api/v1/chat/sessions`, resumable across Desktop & Smartphone PWA without sending full history from the client, and archivable in 1 click directly into Second Brain RAG memory (`POST /api/v1/chat/sessions/:id/archive-to-memory`).
- **Real Domain Pipeline Cron Executor (`CronActionExecutorPort`)**: Scheduled 24/7 Crons execute Andando's native Rust engines (`WebsiteRedesignAuditor`, `CareerOpportunityMatcher`, `NewsToEditorialStudio`, `VpsSshOperator`) automatically when target URLs or SSH credentials are configured.
- **Bidirectional Telegram ChatOps Bot**: Added `andando_api::telegram_bot` with background long-polling in `andando-daemon` strictly locked to `TELEGRAM_CHAT_ID`, supporting `/status`, `/approvals`, `/approve <id>`, `/reject <id>`, `/vps`, and `/ask <prompt>` (never bypassing `RedRestricted` double confirmation), plus `/api/v1/telegram/command` and `andando telegram-cmd`.

---

## [1.1.0] - 2026-12-06

### Added
- **Persistent Cron Audit Trail (`cron_runs`) & RAG-Aware Scheduler**: Every autonomous Cron execution (success, queued approval, or failure) is persisted with execution duration and summary preview (`GET /api/v1/crons/runs`), while automatically retrieving Second Brain context via `RagContextProviderPort`.
- **1-Click Built-In Starter Crons**: Idempotent `POST /api/v1/crons/presets` endpoint, `andando crons-init` CLI command, and UI button installing the 4 core 24/7 missions (Nightly VPS Health Audit, Morning Editorial, Senior Polyglot Job Radar, Weekly SMB Redesign Scanner).
- **Multi-Channel Smartphone Push Alerts (`TelegramNotifier` + SSRF-Safe `WebhookNotifier`)**: Concurrent fan-out alerts via `MultiChannelNotifier` supporting Telegram Bots, Discord, Slack, and ntfy, with `POST /api/v1/notifications/test`, `andando notify-test`, and 1-click UI channel verification.
- **Zero-Trust `RemoteVps` Auth Hardening**: WebSocket `?token=<jwt>` authentication (`andando_api::auth`) for Mobile PWAs + constant-time `X-Andando-Admin-Key` VPS CLI bootstrap for `andando pair` + SMTP outreach auto-dispatch on 1-click approval.
- **Real-Time WebSocket Toast Banner & Cron History UI**: Live notifications across desktop & mobile whenever approvals queue/decide or Crons complete.

---

## [1.0.0] - 2026-12-05

### Added
- **`andando-memory` (Second Brain RAG)**: Hybrid BM25 lexical + L2-normalized vector cosine similarity search over persistent SQLite memories (`ProfileCv`, `BrandVoice`, `ArchitectureDecision`, `ProspectLedger`, `DocumentChunk`), with local Ollama embedding support and 128-d deterministic hash fallback.
- **Live Token-by-Token WebSocket Streaming**: Real-time SSE token & R1 reasoning delta broadcasting over `/api/v1/ws` into `AgentStudioView`.
- **Workspace Context & RAG Auto-Injection**: `execute_chat` automatically injects top-matching long-term memories and summarizes existing project manifests when targeting a local directory.
- **Instant Approval Auto-Dispatcher**: Clicking **Approve & Execute** on `Orange` or `Red` items automatically dispatches the underlying GitHub PR, LinkedIn post, or VPS SSH operation and records an execution receipt.
- **`Memory & RAG` UI Studio & Multi-OS Release Pipeline**: Added `MemoryKnowledgeView` in `@andando/ui` and `.github/workflows/release.yml` for Linux VPS & Windows binary releases.

---

## [0.3.0] - 2026-12-04

### Added
- **`andando-growth`**: SSRF-guarded parallel client website redesign scanner (`0-100` scoring + tailored outreach queueing) and RSS/Atom career & freelance stack matcher.
- **`andando-content`**: News RSS → practitioner Markdown blog writer (saved on disk) and guarded official LinkedIn `/v2/ugcPosts` publisher.
- **24/7 VPS Deployment Kit**: Hardened multi-stage `Dockerfile`, `docker-compose.yml`, and `deploy/Caddyfile`.

---

## [0.2.0] - 2026-12-03

### Added
- **`andando-coder`**: 3-stage Clean Architecture polyglot pipeline (*Architect → Fullstack TDD Coder → Security Reviewer*) with automatic self-healing and shell-free `WorkspaceVerifier` for Laravel, NestJS, AdonisJS v6, Spring Boot, and Rust Axum.
- **`andando-devops`**: Pure-Rust `russh` SSHv2 VPS operator and GitHub REST v3 CI/PR automation.
- **Open-Source Documentation Gate**: Comprehensive crate-level `rustdoc`, runnable doctests, `CONTRIBUTING.md`, and `SECURITY.md`.

---

## [0.1.0] - 2026-12-02

### Added
- Hybrid Clean Architecture core (`andando-core`), SQLite + `AES-256-GCM` secret vault (`andando-db`), DeepSeek/Gemini/Ollama router with `CostGuard` (`andando-llm`), dynamic ECC `SKILL.md` registry (`andando-skills`), 3-tier Cron scheduler (`andando-scheduler`), HTML SMTP reporter (`andando-notifier`), Axum REST/WS API with QR pairing JWT (`andando-api`), shared `@andando/ui`, Mobile PWA (`andando-web`), and Tauri v2 Desktop shell (`andando-desktop`).
