//! # `andando-coder` — Multi-Stage Polyglot Clean Architecture Engine
//!
//! Implements Phase 2's autonomous software engineering subsystem across **Laravel**, **NestJS**,
//! **AdonisJS v6**, **Spring Boot**, and **Rust Axum**:
//!
//! 1. **Stage 1 (`Architect`)**: Produces a typed [`ArchitectureBlueprint`] separating Domain,
//!    Application, Infrastructure, and Tests.
//! 2. **Stage 2 (`Fullstack Coder`)**: Generates complete, path-validated [`GeneratedArtifact`]
//!    files guided by the target framework's ECC `SKILL.md`.
//! 3. **Stage 3 (`Security & Code Reviewer`)**: Audits the generated artifacts and produces a
//!    [`CodeReviewVerdict`]. If critical findings exist, [`EngineeringPipeline`] automatically
//!    triggers a self-healing remediation pass.
//! 4. **Build Verification ([`WorkspaceVerifier`])**: Materializes validated files into a target
//!    directory and executes the stack's native test/check toolchain without shell interpolation.
//!
//! ## Example
//!
//! ```rust
//! use andando_coder::{ArchitectureLayer, FrameworkStack, GeneratedArtifact};
//!
//! let stack = FrameworkStack::SpringBoot;
//! assert_eq!(stack.skill_slug(), "springboot-enterprise");
//!
//! let artifact = GeneratedArtifact::new(
//!     "src/main/java/com/acme/domain/Invoice.java",
//!     ArchitectureLayer::Domain,
//!     "java",
//!     "package com.acme.domain;\npublic record Invoice(String id, long cents) {}",
//! )
//! .unwrap();
//! assert_eq!(artifact.layer, ArchitectureLayer::Domain);
//! ```

pub mod models;
pub mod pipeline;
pub mod stack;
pub mod verifier;

pub use models::{
    ArchitectureBlueprint, ArchitectureLayer, CodeReviewVerdict, EngineeringRunReport,
    GeneratedArtifact, PlannedFileSpec, VerificationReport,
};
pub use pipeline::EngineeringPipeline;
pub use stack::FrameworkStack;
pub use verifier::{extract_markdown_file_artifacts, WorkspaceVerifier};

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    use async_trait::async_trait;
    use serde_json::json;
    use uuid::Uuid;

    use andando_core::{
        CompletionRequest, CompletionResponse, CoreError, CoreResult, LlmProviderPort,
        ModelProviderId, ProviderHealth,
    };
    use andando_db::SqliteStore;
    use andando_llm::MultiModelRouter;
    use andando_skills::FileSystemSkillRegistry;

    use super::*;

    struct SequenceMockLlm {
        outputs: Vec<String>,
        cursor: AtomicUsize,
    }

    #[async_trait]
    impl LlmProviderPort for SequenceMockLlm {
        fn provider_id(&self) -> ModelProviderId {
            ModelProviderId::DeepSeek
        }

        async fn complete(&self, _req: &CompletionRequest) -> CoreResult<CompletionResponse> {
            let idx = self.cursor.fetch_add(1, Ordering::SeqCst);
            let content =
                self.outputs
                    .get(idx)
                    .cloned()
                    .ok_or_else(|| CoreError::ProviderFailure {
                        provider: "mock".into(),
                        reason: format!("no mock response at index {idx}"),
                    })?;

            Ok(CompletionResponse {
                provider: ModelProviderId::DeepSeek,
                model: "deepseek-chat".into(),
                content,
                reasoning_content: None,
                prompt_tokens: 150,
                completion_tokens: 200,
                estimated_cost_usd: 0.0004,
                latency_ms: 10,
            })
        }

        async fn health_check(&self) -> ProviderHealth {
            ProviderHealth {
                provider: ModelProviderId::DeepSeek,
                configured: true,
                reachable: true,
                detail: "mock".into(),
            }
        }
    }

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("workspace root")
            .to_path_buf()
    }

    #[test]
    fn rejects_path_traversal_and_absolute_paths_in_generated_artifacts() {
        assert!(
            GeneratedArtifact::new("../../etc/passwd", ArchitectureLayer::Domain, "text", "x")
                .is_err()
        );
        assert!(
            GeneratedArtifact::new("/etc/shadow", ArchitectureLayer::Domain, "text", "x").is_err()
        );
        assert!(GeneratedArtifact::new(
            "C:\\Windows\\win.ini",
            ArchitectureLayer::Domain,
            "text",
            "x"
        )
        .is_err());
    }

    #[tokio::test]
    async fn pipeline_executes_architect_coder_reviewer_and_self_heals_on_critical_finding() {
        let store = Arc::new(
            SqliteStore::open_in_memory("coder_pipeline_master_key_32_bytes!!").expect("db"),
        );
        let root = repo_root();
        let skills = Arc::new(
            FileSystemSkillRegistry::new(root.join("skills"), root.join("agents")).expect("skills"),
        );

        let mock_llm = Arc::new(SequenceMockLlm {
            cursor: AtomicUsize::new(0),
            outputs: vec![
                // 1. Architect Blueprint
                json!({
                    "summary": "Hexagonal NestJS Subscriptions module",
                    "bounded_context": "billing",
                    "planned_files": [
                        {
                            "relative_path": "src/modules/billing/domain/subscription.ts",
                            "layer": "domain",
                            "responsibility": "Immutable subscription entity"
                        }
                    ],
                    "security_invariants": ["No hardcoded Stripe keys"],
                    "test_strategy": ["Unit test domain state transitions"]
                })
                .to_string(),
                // 2. Initial Coder pass (contains a flaw reviewer will catch)
                json!({
                    "artifacts": [
                        {
                            "relative_path": "src/modules/billing/domain/subscription.ts",
                            "layer": "domain",
                            "language": "typescript",
                            "content": "export class Subscription { apiKey = 'sk_test_bad'; }"
                        }
                    ]
                })
                .to_string(),
                // 3. Security Reviewer catches hardcoded secret -> triggers self-healing!
                json!({
                    "passed": false,
                    "score": 45,
                    "critical_findings": ["Hardcoded secret key detected in Subscription domain entity"],
                    "suggestions": ["Inject secret via config port"]
                })
                .to_string(),
                // 4. Self-Healing Coder remediation pass
                json!({
                    "artifacts": [
                        {
                            "relative_path": "src/modules/billing/domain/subscription.ts",
                            "layer": "domain",
                            "language": "typescript",
                            "content": "export interface Subscription { readonly id: string; readonly active: boolean; }"
                        },
                        {
                            "relative_path": "src/modules/billing/domain/subscription.spec.ts",
                            "layer": "tests",
                            "language": "typescript",
                            "content": "describe('Subscription', () => { it('is immutable', () => expect(true).toBe(true)); });"
                        }
                    ]
                })
                .to_string(),
                // 5. Re-review passes cleanly!
                json!({
                    "passed": true,
                    "score": 96,
                    "critical_findings": [],
                    "suggestions": []
                })
                .to_string(),
            ],
        });

        let router = Arc::new(MultiModelRouter::new(vec![mock_llm], store, 5.0));
        let pipeline = EngineeringPipeline::new(skills, router);

        let report = pipeline
            .run(
                FrameworkStack::NestJs,
                "Build a clean subscription billing domain module",
            )
            .await
            .expect("pipeline run");

        assert!(report.self_healed);
        assert!(report.review.passed);
        assert_eq!(report.review.score, 96);
        assert_eq!(report.artifacts.len(), 2);
        assert_eq!(report.total_tokens, 5 * 350);
    }

    #[tokio::test]
    async fn workspace_verifier_materializes_mini_rust_crate_and_runs_cargo_check() {
        let temp_ws = std::env::temp_dir().join(format!("andando-verify-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&temp_ws).expect("temp dir");

        let verifier = WorkspaceVerifier::new(Duration::from_secs(60));
        let artifacts = vec![
            GeneratedArtifact::new(
                "Cargo.toml",
                ArchitectureLayer::Infrastructure,
                "toml",
                "[package]\nname = \"mini-sample\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
            )
            .expect("cargo toml"),
            GeneratedArtifact::new(
                "src/lib.rs",
                ArchitectureLayer::Domain,
                "rust",
                "#[must_use]\npub const fn double(x: i32) -> i32 { x * 2 }\n",
            )
            .expect("lib.rs"),
        ];

        let written = verifier
            .materialize_artifacts(&temp_ws, &artifacts)
            .expect("materialize");
        assert_eq!(written.len(), 2);

        let check_report = verifier
            .verify_stack(&temp_ws, FrameworkStack::RustAxum)
            .await
            .expect("verify rust stack");
        assert!(check_report.passed, "stderr: {}", check_report.stderr_tail);

        let _ = std::fs::remove_dir_all(temp_ws);
    }
}
