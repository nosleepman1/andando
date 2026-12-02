---
name: Rust Axum Clean API
description: Production Rust Axum REST/WebSocket patterns with typed extractors, zero unwrap, thiserror mapping, and tower integration tests.
tags:
  - rust
  - axum
  - api
default_tier: green_auto
---

# Rust Axum Clean API Skill

## Architecture Conventions
1. **Zero Panics**: Forbid `unsafe` and `.unwrap()` in production handlers; propagate typed `CoreError` mapped cleanly via `IntoResponse` into standard `{ success, data, error, meta }` envelopes.
2. **Thin Handlers**: Extract validated JSON/Path/Headers via Axum extractors, delegate business rules to `Arc<dyn Port>` services, and return immutable DTOs.
3. **Concurrency**: Prefer bounded channels, short lock scopes, and `tokio::spawn` without blocking synchronous I/O inside async executors.
4. **Testing**: Test full router stacks in-memory using `tower::ServiceExt::oneshot` without binding ephemeral OS ports when possible.
