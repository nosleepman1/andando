//! Supported target frameworks and their Clean Architecture & build conventions.

use serde::{Deserialize, Serialize};

/// First-class backend and full-stack frameworks supported by `andando-coder`.
///
/// Each variant maps deterministically to:
/// 1. Its canonical ECC `SKILL.md` slug in `skills/`.
/// 2. Its Clean Architecture folder layout conventions.
/// 3. A fixed, shell-free build/test verification command tuple `(program, args)`.
///
/// # Example
///
/// ```rust
/// use andando_coder::FrameworkStack;
///
/// assert_eq!(FrameworkStack::NestJs.skill_slug(), "nestjs-patterns");
/// assert_eq!(FrameworkStack::Laravel.verify_command().0, "php");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameworkStack {
    /// PHP 8.3+ Laravel 11/12 with Actions, readonly DTOs, Repositories, and Pest tests.
    Laravel,
    /// TypeScript NestJS modular hexagonal architecture with DTO validation and Jest/Supertest.
    NestJs,
    /// TypeScript AdonisJS v6 with VineJS schemas, IoC services, and Japa tests.
    AdonisJs,
    /// Java 21+ Spring Boot 3.x with immutable records, Jakarta Validation, and JUnit 5.
    SpringBoot,
    /// Rust Axum 0.7+ Clean Architecture API with `thiserror`, zero `unwrap`, and `tower` tests.
    RustAxum,
}

impl FrameworkStack {
    /// Returns the human-readable framework title displayed in reports and UI views.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Laravel => "Laravel 11/12 (Clean Actions & Pest)",
            Self::NestJs => "NestJS (Hexagonal Modules & Jest)",
            Self::AdonisJs => "AdonisJS v6 (VineJS & Japa)",
            Self::SpringBoot => "Spring Boot 3 (Java 21 Records & JUnit 5)",
            Self::RustAxum => "Rust Axum (Ports/Adapters & Cargo Test)",
        }
    }

    /// Returns the ECC `SKILL.md` slug automatically injected for this stack.
    #[must_use]
    pub const fn skill_slug(self) -> &'static str {
        match self {
            Self::Laravel => "laravel-clean-arch",
            Self::NestJs => "nestjs-patterns",
            Self::AdonisJs => "adonisjs-patterns",
            Self::SpringBoot => "springboot-enterprise",
            Self::RustAxum => "rust-axum-clean",
        }
    }

    /// Returns the fixed `(program, arguments)` command array used by [`crate::WorkspaceVerifier`].
    ///
    /// Arguments are passed directly to the OS process spawner without invoking `sh -c` or `cmd /c`,
    /// eliminating command-injection vectors.
    #[must_use]
    pub const fn verify_command(self) -> (&'static str, &'static [&'static str]) {
        match self {
            Self::Laravel => ("php", &["artisan", "test"]),
            Self::NestJs => ("pnpm", &["test"]),
            Self::AdonisJs => ("node", &["ace", "test"]),
            Self::SpringBoot => ("mvn", &["-B", "test"]),
            Self::RustAxum => ("cargo", &["check", "--all-targets"]),
        }
    }

    /// Returns concise Clean Architecture directory layout guidance injected into prompts.
    #[must_use]
    pub const fn layout_guidance(self) -> &'static str {
        match self {
            Self::Laravel => {
                "app/Domain/{Context}/{Entities,DTOs,Contracts,Actions}, app/Http/{Requests,Controllers,Resources}, tests/Feature"
            }
            Self::NestJs => {
                "src/modules/{context}/{domain,application,infrastructure,presentation}, test/*.e2e-spec.ts"
            }
            Self::AdonisJs => {
                "app/{domain,services,validators,controllers}, tests/functional/*.spec.ts"
            }
            Self::SpringBoot => {
                "src/main/java/.../{domain,application,infrastructure}, src/test/java/.../*Test.java"
            }
            Self::RustAxum => {
                "src/{domain,application,adapters,routes}.rs, tests/*_integration.rs"
            }
        }
    }
}
