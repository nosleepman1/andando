---
name: VPS SSH & DevOps Guard
description: Safe Linux VPS diagnostics, Docker/Nginx/Systemd health checks, and strict approval gates for remote SSH operations.
tags:
  - devops
  - ssh
  - vps
  - github
default_tier: orange_approval
---

# VPS SSH & DevOps Guard Skill

## Operational Guardrails
1. **Read-Only Diagnostics First (`green_auto`)**: Always inspect `uptime`, `df -h`, `free -m`, `docker ps`, `systemctl status`, and bounded log tails (`--tail 100`) before proposing any remediation.
2. **Controlled Service Actions (`orange_approval`)**: Rolling restarts (`docker compose up -d`, `systemctl reload nginx`), GitHub PR creation, and deployment scripts require 1-click user approval on Desktop or Mobile.
3. **Destructive Command Block (`red_restricted`)**: Never schedule destructive filesystem, firewall, or database commands (`rm -rf`, `drop database`, `ufw disable`); require explicit double confirmation with written justification.
