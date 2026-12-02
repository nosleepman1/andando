---
name: AdonisJS v6 Patterns
description: Idiomatic AdonisJS v6 TypeScript architecture with VineJS schemas, IoC container bindings, clean services, and Japa tests.
tags:
  - typescript
  - adonisjs
  - nodejs
default_tier: green_auto
---

# AdonisJS v6 Patterns Skill

## Architecture Conventions
1. **VineJS Validation First**: Validate every request payload, query parameter, and route param via compiled **VineJS** validators before entering business logic.
2. **IoC Container & Services**: Use `@inject()` constructor injection with focused UseCase/Service classes; keep HTTP controllers free of direct Lucid query chains.
3. **Lucid Safety**: Use explicit transactions (`db.transaction()`), preload relations deliberately to avoid N+1 queries, and serialize responses via dedicated presenters/DTOs.
4. **Testing**: Write functional and unit tests with **Japa** (`@japa/api-client`) covering happy paths, validation errors, and auth guards.
