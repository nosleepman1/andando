# Contributing to Andando

Thank you for your interest in contributing to **Andando**! Our goal is to maintain a clean, secure, ultra-lightweight Rust AI Agent OS that developers can audit, extend, and self-host with confidence.

---

## Core Engineering Standards

1. **Clean Architecture**:
   - Domain rules and port traits belong in `crates/andando-core` with zero infrastructure dependencies.
   - Concrete adapters (`andando-db`, `andando-llm`, `andando-coder`, `andando-devops`, `andando-notifier`, `andando-api`) depend inward on `andando-core`.
2. **Rust Safety & Immutability**:
   - `unsafe_code = "forbid"` and `clippy::unwrap_used = "deny"` are enforced workspace-wide.
   - Prefer immutable state transitions (returning a new validated struct) over in-place mutation.
   - Keep functions focused (< 50 lines) and files modular (< 800 lines).
3. **Documentation (`rustdoc`)**:
   - Every public crate, module, trait, struct, enum, and public method must include clear `///` or `//!` `rustdoc` comments explaining responsibility, invariants, `# Errors`, and `# Examples` where helpful.
   - `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` and `cargo test --doc --workspace` must pass with zero warnings.
4. **Test-Driven Development (TDD)**:
   - Write unit, integration, and doc-tests before or alongside implementation (`>= 80%` coverage on domain and service rules).

---

## Pre-PR Verification Checklist

Before opening a Pull Request, run the full local quality gate:

```bash
# 1. Format & strict Clippy lints
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings

# 2. Build & validate Rustdoc + runnable doctests
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
cargo test --workspace

# 3. Frontend shared UI, PWA & Desktop checks
pnpm ui:typecheck
pnpm ui:test
pnpm web:build
pnpm desktop:build
```

---

## Commit Convention

Follow [Conventional Commits](https://www.conventionalcommits.org/):
- `feat(scope): ...` — New capability (`core`, `coder`, `devops`, `llm`, `api`, `ui`, etc.)
- `fix(scope): ...` — Bug fix with regression test
- `docs(scope): ...` — `rustdoc`, architecture blueprints, or guides
- `test(scope): ...` — Unit, integration, or E2E test suites
- `ci: ...` / `chore: ...` — Tooling and workflows

---

## Adding New ECC Skills or Agent Personas

You can contribute new framework or workflow skills without touching Rust code:
1. Create `skills/<skill-slug>/SKILL.md` with YAML frontmatter (`name`, `description`, `tags`, `default_tier`).
2. Optionally link the skill slug in `agents/<agent-slug>.md`.
3. Run `cargo test -p andando-skills` to validate frontmatter parsing.
