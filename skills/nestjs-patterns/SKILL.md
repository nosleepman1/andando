---
name: NestJS Modular Architecture
description: Enterprise NestJS TypeScript patterns with hexagonal module boundaries, strict DTO validation, Guards, and e2e tests.
tags:
  - typescript
  - nestjs
  - nodejs
default_tier: green_auto
---

# NestJS Modular Architecture Skill

## Architecture Conventions
1. **Feature Modules**: Organize by bounded context (`modules/billing`, `modules/orders`) exposing narrow public providers.
2. **Dependency Inversion via Tokens**: Inject repository interfaces via Symbol/string tokens so application services remain ORM-agnostic (Prisma/TypeORM/Drizzle isolated in infrastructure adapters).
3. **Validation & Immutability**: Enforce global `ValidationPipe({ whitelist: true, forbidNonWhitelisted: true, transform: true })` or Zod schemas; return immutable response DTOs.
4. **Testing**: Pair unit specs (`*.spec.ts` with mocked ports) and Supertest e2e specs (`*.e2e-spec.ts`).
