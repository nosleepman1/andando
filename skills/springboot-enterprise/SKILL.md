---
name: Spring Boot Enterprise Clean Architecture
description: Java 21+ Spring Boot 3.x patterns with immutable records, Jakarta Validation, Spring Security, anti-N+1 JPA, and JUnit 5 / Testcontainers.
tags:
  - java
  - springboot
  - enterprise
default_tier: green_auto
---

# Spring Boot Enterprise Skill

## Architecture Conventions
1. **Constructor Injection & Records**: Use `record` types for immutable Request/Response DTOs and domain events; inject dependencies exclusively via final constructor fields.
2. **Hexagonal Package Layout**: Separate `domain` (pure Java models & port interfaces), `application` (`@Service` / `@Transactional` use cases), and `infrastructure` (`@RestController`, Spring Data JPA adapters).
3. **Security & Data Integrity**: Validate inputs with `@Valid` Jakarta annotations, enforce method/route security (`@PreAuthorize`), and use `@EntityGraph` or DTO projections to eliminate Hibernate N+1 queries.
4. **Testing**: Write fast unit tests with JUnit 5 + Mockito and integration slice tests (`@WebMvcTest`, `@DataJpaTest` / Testcontainers).
