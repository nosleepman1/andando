---
name: Clean Architecture
description: Enforce strict Domain, Application, and Infrastructure boundaries with immutable entities and dependency inversion.
tags:
  - architecture
  - clean-architecture
  - hexagonal
default_tier: green_auto
---

# Clean Architecture Skill

## Core Rules
1. **Dependency Rule**: Dependencies point strictly inward (`Infrastructure -> Application -> Domain`). Domain entities never import HTTP, SQL, ORM, or third-party SDK types.
2. **Immutability First**: Domain entities transition state by returning new validated instances rather than mutating fields in place.
3. **Ports & Adapters**: Define repository, gateway, and notification contracts as narrow interfaces/traits in the Domain/Application layer; implement concrete adapters in Infrastructure.
4. **Thin Transport Layer**: Controllers, HTTP handlers, and CLI commands only parse/validate input, invoke a single UseCase, and map output to a standard envelope.
5. **Explicit Error Mapping**: Never leak raw database or vendor exceptions across boundaries; map them to typed domain errors.
