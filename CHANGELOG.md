# Changelog

All notable changes to **Andando** are documented in this file, adhering to [Semantic Versioning](https://semver.org/).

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
