//! Immutable domain contracts for multi-stage code generation, review, and build verification.

use serde::{Deserialize, Serialize};

use andando_core::{CoreError, CoreResult};

use crate::stack::FrameworkStack;

/// Clean Architecture layer classification assigned to every planned or generated file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchitectureLayer {
    /// Pure business entities, value objects, errors, and inbound/outbound port interfaces.
    Domain,
    /// Use cases, command/query handlers, and orchestration services.
    Application,
    /// HTTP controllers, database repositories, external SDK adapters, and DI wiring.
    Infrastructure,
    /// Unit, integration, and end-to-end automated test suites.
    Tests,
}

/// File contract produced during Stage 1 (`Architect`) before implementation begins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedFileSpec {
    /// Safe relative file path within the target repository (e.g. `src/domain/invoice.ts`).
    pub relative_path: String,
    /// Architectural layer this file belongs to.
    pub layer: ArchitectureLayer,
    /// Concise responsibility summary for the file.
    pub responsibility: String,
}

/// Architectural design blueprint emitted by the `architect` stage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchitectureBlueprint {
    /// High-level summary of the architectural solution.
    pub summary: String,
    /// Primary bounded context or feature module name.
    pub bounded_context: String,
    /// Ordered list of files to create or update (dependencies first, tests included).
    pub planned_files: Vec<PlannedFileSpec>,
    /// Non-negotiable security invariants (input validation, authz, secret handling).
    pub security_invariants: Vec<String>,
    /// Required unit and integration test scenarios.
    pub test_strategy: Vec<String>,
}

/// Single validated source or test file emitted by the `fullstack-coder` stage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeneratedArtifact {
    /// Safe relative path inside the target project root (never containing `..` or drive prefixes).
    pub relative_path: String,
    /// Clean Architecture layer of this file.
    pub layer: ArchitectureLayer,
    /// Programming language identifier (`rust`, `typescript`, `php`, `java`, etc.).
    pub language: String,
    /// Complete UTF-8 file contents without truncation placeholders.
    pub content: String,
}

impl GeneratedArtifact {
    /// Constructs a validated [`GeneratedArtifact`], rejecting path traversal or absolute paths.
    ///
    /// # Errors
    /// Returns [`CoreError::Validation`] if `relative_path` is empty, absolute, contains `..`,
    /// or if `content` is blank.
    ///
    /// # Example
    ///
    /// ```rust
    /// use andando_coder::{ArchitectureLayer, GeneratedArtifact};
    ///
    /// assert!(GeneratedArtifact::new("../.env", ArchitectureLayer::Infrastructure, "env", "X=1").is_err());
    /// let ok = GeneratedArtifact::new(
    ///     "src/domain/order.rs",
    ///     ArchitectureLayer::Domain,
    ///     "rust",
    ///     "pub struct Order { pub id: String }",
    /// );
    /// assert!(ok.is_ok());
    /// ```
    pub fn new(
        relative_path: impl Into<String>,
        layer: ArchitectureLayer,
        language: impl Into<String>,
        content: impl Into<String>,
    ) -> CoreResult<Self> {
        let raw_path = relative_path.into();
        let normalized = raw_path
            .trim()
            .replace('\\', "/")
            .trim_start_matches("./")
            .to_string();
        if normalized.is_empty()
            || normalized.starts_with('/')
            || normalized.contains(':')
            || normalized
                .split('/')
                .any(|seg| seg == ".." || seg.is_empty())
        {
            return Err(CoreError::Validation(format!(
                "unsafe or invalid artifact relative_path: '{normalized}'"
            )));
        }

        let content_str = content.into();
        if content_str.trim().is_empty() {
            return Err(CoreError::Validation(format!(
                "artifact '{normalized}' content cannot be empty"
            )));
        }

        Ok(Self {
            relative_path: normalized,
            layer,
            language: language.into().trim().to_lowercase(),
            content: content_str,
        })
    }
}

/// Structured quality and OWASP audit verdict emitted by the `security-code-reviewer` stage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeReviewVerdict {
    /// `true` only when zero critical security or architecture violations remain.
    pub passed: bool,
    /// Quality score from `0` to `100`.
    pub score: u8,
    /// Blocking security, immutability, or Clean Architecture violations.
    pub critical_findings: Vec<String>,
    /// Non-blocking polish and maintainability suggestions.
    pub suggestions: Vec<String>,
}

/// Result of running a sandboxed build/test command via [`crate::WorkspaceVerifier`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationReport {
    /// Executable invoked (e.g. `cargo`, `pnpm`, `php`, `node`, `mvn`).
    pub executed_program: String,
    /// Exact argument list passed to the OS process without shell interpolation.
    pub args: Vec<String>,
    /// Process exit status code (`0` indicates success).
    pub exit_code: i32,
    /// `true` when `exit_code == 0`.
    pub passed: bool,
    /// Bounded trailing stdout snippet (up to 4,000 characters).
    pub stdout_tail: String,
    /// Bounded trailing stderr snippet (up to 4,000 characters).
    pub stderr_tail: String,
    /// Total wall-clock execution duration in milliseconds.
    pub duration_ms: u64,
}

/// Complete report returned by a full 3-stage [`crate::EngineeringPipeline`] execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineeringRunReport {
    /// Target framework stack used for generation and review.
    pub stack: FrameworkStack,
    /// Stage 1 Clean Architecture plan.
    pub blueprint: ArchitectureBlueprint,
    /// Stage 2 (and optional remediation pass) validated files.
    pub artifacts: Vec<GeneratedArtifact>,
    /// Final Stage 3 security & code quality verdict.
    pub review: CodeReviewVerdict,
    /// `true` if Stage 3 caught issues and triggered an automatic remediation pass.
    pub self_healed: bool,
    /// Cumulative estimated USD spend across all pipeline stages.
    pub total_cost_usd: f64,
    /// Cumulative prompt + completion tokens across all pipeline stages.
    pub total_tokens: u32,
    /// Canonical target directory where files were written on disk, if enabled.
    #[serde(default)]
    pub output_dir: Option<String>,
    /// Relative paths of files materialized on disk during this run.
    #[serde(default)]
    pub written_files: Vec<String>,
}
