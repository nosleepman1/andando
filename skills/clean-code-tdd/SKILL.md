---
name: Clean Code & TDD
description: Enforce RED-GREEN-REFACTOR test-driven workflow, small pure functions, and 80%+ test coverage.
tags:
  - clean-code
  - tdd
  - testing
default_tier: green_auto
---

# Clean Code & TDD Skill

## Workflow
1. **RED**: Write a focused failing test describing the exact business rule or edge case.
2. **GREEN**: Write the minimal immutable implementation that satisfies the test.
3. **REFACTOR**: Eliminate duplication, keep functions under 50 lines, and avoid nesting deeper than 3 levels.

## Quality Checklist
- Prefer expressive domain names over comments explaining obscure variables.
- Validate inputs at system boundaries with explicit schemas; fail fast with actionable messages.
- Never swallow errors silently or leave `TODO` placeholders in shipped paths.
- Target >= 80% automated coverage across unit and integration suites.
