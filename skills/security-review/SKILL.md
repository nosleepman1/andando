---
name: Security Review
description: Audit code, prompts, APIs, and infrastructure changes against OWASP risks, secret leaks, and injection vectors.
tags:
  - security
  - owasp
  - audit
default_tier: green_auto
---

# Security Review Skill

## Mandatory Gates
1. **Zero Hardcoded Secrets**: Reject any hardcoded API key, JWT secret, SMTP credential, or SSH private key. Require encrypted vault or environment injection.
2. **Parameterized Queries Only**: Prevent SQL/NoSQL/Shell injection by forbidding string-interpolated queries or unescaped shell arguments.
3. **Authentication & Authorization**: Verify device/user token validity and resource-level ownership on every mutating endpoint.
4. **Safe Outbound & Error Hygiene**: Redact sensitive headers/tokens in logs and return sanitized client error envelopes.
