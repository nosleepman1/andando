# Andando

<div align="center">

**Lightweight Rust Personal AI Agent OS — Walk Together with Autonomous, Safe, Multi-Model Agents**

[![Release: v1.4.0](https://img.shields.io/badge/Release-v1.4.0-brightgreen.svg)](./CHANGELOG.md)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](./LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.80%2B-orange.svg)](https://www.rust-lang.org/)
[![Tauri v2](https://img.shields.io/badge/Desktop-Tauri%20v2-24C8DB.svg)](https://v2.tauri.app/)
[![Architecture](https://img.shields.io/badge/Architecture-Clean%20%26%20Modular-success.svg)](./docs/ARCHITECTURE_AND_ROADMAP.md)

*Hybrid Desktop App (Tauri v2) • Mobile PWA • 24/7 VPS Daemon (~20 MB RAM) • DeepSeek + Gemini + Ollama Router • Hybrid BM25 + Vector RAG Memory • Telegram/Webhook Push Alerts • ECC Dynamic Skills*

</div>

---

## Overview

**Andando** (*"walking together"*) is a lightweight, self-hosted personal AI operating system inspired by *OpenClaw* and *Goose*, engineered from the ground up in **Rust** following **Clean Architecture** principles.

Instead of running bloated runtimes that consume gigabytes of RAM, Andando compiles its core engine into a single fast Rust binary (`Axum` REST + WebSocket API, Cron scheduler, encrypted SQLite vault, and multi-LLM orchestrator) paired with a shared **`@andando/ui`** component library powering both a **native Tauri v2 Desktop app** and an **installable Mobile PWA**.

### Key Capabilities

- **Hybrid Local + 24/7 VPS Topology**: Run locally inside the Tauri Desktop app on your workstation (with zero-cost local **Ollama** access), and deploy the exact same daemon binary to your VPS for 24/7 cron execution and instant smartphone control.
- **Smart Multi-LLM Router & DeepSeek Guardrails**:
  - **DeepSeek (`deepseek-reasoner` R1 & `deepseek-chat` V3)**: Primary architect, coder, and writer, wrapped with deterministic JSON schema extraction, `serde` validation, and automatic self-correction retries.
  - **Google Gemini (`2.5 Pro / Flash`)**: High-context engine (1M+ tokens) for full-repository analysis, multi-source news digests, and automatic circuit-breaker fallback.
  - **Ollama (Local)**: Zero-cost local triage, embeddings, and offline execution.
  - **CostGuard**: Real-time token and USD spend tracking with configurable daily caps.
- **Bounded ReAct Agents & Multi-Agent DAG Workflows (`andando-workflows`)**: Parallel Kahn-layered workflow pipelines across ECC personas with `{{prev.<step_id>}}` handoffs, path-jailed workspace/memory/VPS/MCP tool loops, SQLite run audit trails, and 3-tier safety gating.
- **Second Brain Hybrid RAG Memory (`andando-memory`)**: Persistent `0.65 * BM25 + 0.35 * cosine` semantic memory stored in SQLite (`ProfileCv`, `BrandVoice`, `ArchitectureDecision`, `ProspectLedger`, `DocumentChunk`), local Markdown folder ingestion, and automatic context injection into Agent Studio & repository workspaces.
- **Live WebSocket Token Streaming**: Token-by-token SSE + WebSocket streaming (`AgentTokenDelta`) of both DeepSeek R1 reasoning chains and V3 code responses directly into the sticky-composer Agent Studio.
- **ECC-Compatible Dynamic Skills & Agents (`SKILL.md` / `AGENT.md`)**: Hot-reloadable Markdown + YAML skill definitions editable directly from the UI — preloaded with Clean Architecture, Clean Code & TDD, Security Review, **Laravel**, **NestJS**, **AdonisJS**, **Spring Boot**, **Rust Axum**, Tech Content/LinkedIn, Lead Website Auditing, and VPS SSH Guardrails.
- **3-Tier Autonomy & 1-Click Auto-Execution Gate**:
  - **Green (Auto)**: Scheduled crons (news digests, job/lead scanning, read-only diagnostics, HTML email reports).
  - **Orange (1-Click Approve & Execute)**: Publishing LinkedIn posts, sending client outreach or job applications, opening GitHub PRs, restarting services — queued for 1-tap approval on Desktop or Mobile with immediate auto-dispatch and execution receipts.
  - **Red (Restricted / Double Confirmation)**: Destructive VPS SSH or database operations.
- **AES-256-GCM Encrypted Vault & QR Mobile Pairing**: Hardware-grade encryption at rest for API keys, SSH keys, GitHub tokens, and SMTP credentials, plus instant QR-code device pairing with revocable JWTs.

---

## Monorepo Architecture

```text
andando/
├── Cargo.toml                        # Rust Workspace root (strict lints, zero unsafe, no unwrap)
├── pnpm-workspace.yaml               # Frontend Workspace (@andando/ui, web PWA, desktop)
├── docs/
│   ├── ARCHITECTURE_AND_ROADMAP.md   # Master multi-phase engineering blueprint
│   └── MCP_INTEGRATION_GUIDE.md      # Guide for connecting Claude Code, Cursor & remote MCP servers
├── skills/                           # Dynamic ECC-compatible SKILL.md packs
├── agents/                           # Dynamic AGENT.md persona & pipeline definitions
├── crates/
│   ├── andando-core/                 # Pure Clean Architecture domain, entities, traits & 3-tier safety
│   ├── andando-db/                   # SQLite persistence + AES-256-GCM encrypted secret vault
│   ├── andando-llm/                  # DeepSeek SSE / Gemini / Ollama router, JSON guardrails & CostGuard
│   ├── andando-mcp/                  # Model Context Protocol (MCP) JSON-RPC 2.0 server, stdio & HTTP client
│   ├── andando-memory/               # Second Brain Hybrid BM25 + Vector Semantic RAG & folder ingestor
│   ├── andando-skills/               # Live SKILL.md & AGENT.md parser, registry & quality pipeline
│   ├── andando-coder/                # 3-stage polyglot Clean Archi coder, reviewer & sandboxed verifier
│   ├── andando-devops/               # Pure-Rust russh VPS SSH operator & GitHub repo/PR/CI connector
│   ├── andando-growth/               # Parallel website redesign lead scanner & RSS career job matcher
│   ├── andando-content/              # News -> Markdown blog writer & guarded LinkedIn UGC publisher
│   ├── andando-scheduler/            # 24/7 Cron scheduler & Human-in-the-Loop approval queue
│   ├── andando-notifier/             # HTML SMTP email reporter & realtime broadcast event bus
│   ├── andando-workflows/            # Multi-agent Kahn DAG orchestrator & bounded ReAct tool loop
│   └── andando-api/                  # Axum REST + WebSocket server & QR device pairing auth
├── deploy/
│   └── Caddyfile                     # Automatic HTTPS reverse-proxy template for 24/7 VPS
├── Dockerfile                        # Hardened multi-stage Debian-slim build (~25 MB runtime)
├── docker-compose.yml                # One-command 24/7 VPS deployment with persistent encrypted volume
├── packages/
│   └── ui/                           # @andando/ui shared React 19 + TypeScript + Tailwind library
└── apps/
    ├── andando-daemon/               # Standalone 24/7 server binary for VPS or local background
    ├── andando-cli/                  # Fast terminal client
    ├── andando-web/                  # Installable Mobile PWA & Web cockpit
    └── andando-desktop/              # Native Tauri v2 Desktop shell embedding andando-api locally
```

---

## Quick Start

### Prerequisites

- **Rust** `1.80+` (`rustup`)
- **Node.js** `20+` & **pnpm** `9+`

### 1. Clone & Configure

```bash
git clone https://github.com/nosleepman1/andando.git
cd andando
cp .env.example .env
```

### 2. Run Backend Daemon & CLI

```bash
# Start the standalone hybrid API + Cron daemon (http://127.0.0.1:4747)
cargo run -p andando-daemon

# Check health or interact from the terminal
cargo run -p andando-cli -- status
```

### 3. Run Web / Mobile PWA or Tauri Desktop App

```bash
pnpm install

# Launch Web / Mobile PWA cockpit
pnpm web:dev

# Launch native Tauri v2 Desktop application
pnpm desktop:dev
```

### 4. Run Quality, Rustdoc & Test Suites

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
cargo test --workspace
pnpm ui:test
pnpm ui:typecheck
```

### 5. Deploy 24/7 on a VPS (Docker + Smartphone Pairing)

```bash
cp .env.example .env
# Generate strong 32-byte secrets for ANDANDO_MASTER_KEY and ANDANDO_JWT_SECRET
docker compose up -d --build

# Issue a 5-minute smartphone pairing code
docker exec andando-daemon andando pair
```

---

## Multi-Phase Roadmap

- [x] **Phase 1 — Hybrid Core Foundation**: Clean Architecture domain, SQLite + `AES-256-GCM` vault, DeepSeek/Gemini/Ollama router with JSON guardrails & `CostGuard`, ECC `SKILL.md` registry, Cron scheduler with Green/Orange/Red approval gates, HTML SMTP email reports, `Axum` REST/WS API with QR pairing, shared `@andando/ui`, Mobile PWA, and Tauri v2 Desktop app.
- [x] **Phase 2 — Full-Stack Clean Architecture Coder & DevOps**: Multi-stage *Architect → TDD Coder → Security Reviewer* execution engine with self-healing & sandboxed build verification (`Laravel`, `NestJS`, `AdonisJS`, `Spring Boot`, `Rust Axum`), pure-Rust `russh` VPS SSH operator, GitHub PR/CI automation, and comprehensive `rustdoc` + executable doctests.
- [x] **Phase 3 — Autonomous Growth, Career, Editorial Studio & VPS Kit**: SSRF-safe parallel prospect website redesign auditor (`/100` scoring + tailored outreach), RSS career/freelance stack matcher, cron-ready Tech News → Markdown blog article & guarded LinkedIn `/v2/ugcPosts` publisher, plus hardened multi-stage VPS Docker deployment.
- [x] **Phase 4 (`v1.0.0`) — Hybrid RAG Memory, Live WebSocket Streaming & Multi-OS Release**: Persistent Second Brain (`andando-memory`, `0.65 * BM25 + 0.35 * cosine`), local Markdown folder ingestion, automatic RAG & repository manifest context injection, token-by-token WebSocket streaming (`AgentTokenDelta`), 1-click auto-dispatch on approvals, `Memory & RAG` UI tab, `CHANGELOG.md`, and multi-OS GitHub Release pipeline.
- [x] **Phase 5 (`v1.1.0`) — Autonomous 24/7 Operations & Multi-Channel Push Alerts**: Persistent `cron_runs` execution audit trail, RAG-aware autonomous Cron scheduler, 1-click starter mission pack (`POST /api/v1/crons/presets`), Telegram Bot + SSRF-safe Webhook (`Discord`/`Slack`/`ntfy`) push alerts, WebSocket `?token=<jwt>` & `X-Andando-Admin-Key` VPS CLI hardening, and live UI event notifications.
- [x] **Phase 6 (`v1.2.0`) — Persistent Chat Sessions, Bidirectional Telegram ChatOps & Real Pipeline Crons**: SQLite `chat_sessions` continuity across PC & Mobile PWA + 1-click *Save to RAG*, `DomainPipelineCronExecutor` wiring Crons directly into Growth/Content/DevOps engines, and authenticated 2-way Telegram ChatOps (`/status`, `/approvals`, `/approve`, `/vps`, `/ask`).
- [x] **Phase 7 (`v1.3.0`) — Model Context Protocol (`andando-mcp`) & Multi-OS Desktop Installers**: JSON-RPC 2.0 MCP Server (Streamable HTTP + `andando mcp-serve` stdio) connecting Claude Code/Cursor/Antigravity to Andando, SSRF-guarded external MCP client + `MCP Hub` UI, and Windows/macOS/Linux Tauri v2 release installers.

See [docs/ARCHITECTURE_AND_ROADMAP.md](./docs/ARCHITECTURE_AND_ROADMAP.md), [CHANGELOG.md](./CHANGELOG.md), [CONTRIBUTING.md](./CONTRIBUTING.md), and [SECURITY.md](./SECURITY.md) for full specifications.

---

## License

Released under the [MIT License](./LICENSE).
