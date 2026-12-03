# Security Policy

Security is a foundational pillar of **Andando**, especially because agents interact with LLM providers, GitHub repositories, scheduled crons, and remote VPS servers over SSH.

---

## Built-In Defense-in-Depth Architecture

1. **Authenticated Encryption at Rest (`AES-256-GCM`)**:
   - All API keys (`DEEPSEEK_API_KEY`, `GEMINI_API_KEY`), GitHub tokens (`GITHUB_TOKEN`), VPS SSH private keys (`VPS_SSH_PRIVATE_KEY`), and SMTP passwords are encrypted via `AES-256-GCM` with a unique 96-bit random nonce per write.
   - REST responses never return plaintext secrets — only masked previews (`sk-••••••••9a1f`).
2. **3-Tier Autonomy & Human-in-the-Loop Gate**:
   - **`green_auto`**: Read-only feeds, website audits, read-only SSH diagnostics, local code/article drafts, and self-addressed email reports.
   - **`orange_approval`**: Outbound publishing, PR creation, client outreach, job applications, or service restarts — parked in `approval_queue` until approved by an authenticated operator.
   - **`red_restricted`**: Destructive infrastructure or database operations — blocked from autonomous crons and gated behind explicit double confirmation with mandatory justification (`>= 8` characters).
3. **Command Execution Sandboxing**:
   - Workspace build verifiers and SSH diagnostic playbooks use strict argument arrays and canonical path checks rather than unescaped shell interpolation.
4. **Zero-Trust Remote VPS Mode**:
   - When `ANDANDO_MODE=remote_vps`, protected endpoints require a signed `HS256` device JWT issued through a short-lived (5-minute TTL) single-use QR pairing code, with instant per-device revocation.

---

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for suspected security vulnerabilities.

Instead, report security findings privately via GitHub Security Advisories on [nosleepman1/andando](https://github.com/nosleepman1/andando/security/advisories) or contact the maintainer directly at `abdallahdiouf.dev@gmail.com` with:
- Affected crate(s) and version / commit hash
- Minimal reproduction steps
- Impact assessment

We aim to acknowledge reports within 48 hours and ship a verified patch with regression tests promptly.
