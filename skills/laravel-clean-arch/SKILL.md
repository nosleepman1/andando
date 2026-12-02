---
name: Laravel Clean Architecture
description: Production Laravel 11/12 patterns with immutable DTOs, Actions/UseCases, FormRequests, Repository contracts, and Pest TDD.
tags:
  - php
  - laravel
  - backend
default_tier: green_auto
---

# Laravel Clean Architecture Skill

## Architecture Conventions
1. **Skinny Controllers**: Controllers accept a `FormRequest`, convert validated data into a `readonly class` DTO, invoke a single `Action` / `UseCase`, and return an `JsonResource` envelope.
2. **Domain Isolation**: Keep business rules inside `app/Domain/{Module}` (`Entities`, `ValueObjects`, `Actions`, `Contracts`) decoupled from Eloquent models where complex rules exist.
3. **Eloquent Best Practices**: Prevent N+1 queries (`Model::shouldBeStrict()`), wrap multi-write flows in `DB::transaction()`, and always define explicit `$fillable` or strict DTO mapping.
4. **Testing**: Write feature and unit tests with **Pest** (`RefreshDatabase`, factories, HTTP assertions) before finalizing any endpoint.
