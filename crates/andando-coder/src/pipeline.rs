//! Three-stage polyglot engineering pipeline (`Architect -> Fullstack Coder -> Security Reviewer`).

use std::sync::Arc;

use serde::Deserialize;
use tracing::info;

use andando_core::{CompletionRequest, CoreError, CoreResult, RoutingPreference, TaskIntent};
use andando_llm::{extract_clean_json, MultiModelRouter};
use andando_skills::FileSystemSkillRegistry;

use crate::models::{
    ArchitectureBlueprint, CodeReviewVerdict, EngineeringRunReport, GeneratedArtifact,
};
use crate::stack::FrameworkStack;

#[derive(Debug, Deserialize)]
struct ArtifactsEnvelope {
    artifacts: Vec<RawArtifact>,
}

#[derive(Debug, Deserialize)]
struct RawArtifact {
    relative_path: String,
    layer: crate::models::ArchitectureLayer,
    language: String,
    content: String,
}

/// Orchestrates Clean Architecture planning, TDD implementation, security review, and self-healing.
pub struct EngineeringPipeline {
    skills: Arc<FileSystemSkillRegistry>,
    router: Arc<MultiModelRouter>,
}

impl EngineeringPipeline {
    /// Creates a new [`EngineeringPipeline`] backed by the shared ECC skill registry and LLM router.
    #[must_use]
    pub fn new(skills: Arc<FileSystemSkillRegistry>, router: Arc<MultiModelRouter>) -> Self {
        Self { skills, router }
    }

    /// Runs the complete `Architect -> Coder -> Security Reviewer` loop for `feature_spec`.
    ///
    /// If the security/code reviewer flags critical findings or rejects the initial draft,
    /// the pipeline automatically runs one targeted self-healing remediation pass before returning.
    ///
    /// # Errors
    /// Returns [`CoreError`] if `feature_spec` is empty, if any generated file attempts path
    /// traversal, or if the underlying LLM router fails.
    pub async fn run(
        &self,
        stack: FrameworkStack,
        feature_spec: &str,
    ) -> CoreResult<EngineeringRunReport> {
        let spec = feature_spec.trim();
        if spec.is_empty() {
            return Err(CoreError::Validation(
                "feature specification cannot be empty".into(),
            ));
        }

        let stack_skill = stack.skill_slug().to_string();
        let mut total_cost_usd = 0.0_f64;
        let mut total_tokens = 0_u32;

        // Stage 1: System Architect (DeepSeek R1 / Auto ArchitecturePlan)
        let (_, _, arch_system) = self
            .skills
            .compose_agent_prompt("architect", std::slice::from_ref(&stack_skill))?;
        let arch_prompt = format!(
            "Target Stack: {} (Layout: {})\nFeature Specification:\n{spec}\n\n\
             Return a JSON object matching ArchitectureBlueprint: \
             {{\"summary\": \"...\", \"bounded_context\": \"...\", \
             \"planned_files\": [{{\"relative_path\": \"...\", \"layer\": \"domain|application|infrastructure|tests\", \"responsibility\": \"...\"}}], \
             \"security_invariants\": [\"...\"], \"test_strategy\": [\"...\"]}}",
            stack.display_name(),
            stack.layout_guidance()
        );

        let arch_resp = self
            .router
            .execute(&CompletionRequest {
                system_prompt: arch_system,
                history: Vec::new(),
                user_prompt: arch_prompt,
                intent: TaskIntent::ArchitecturePlan,
                routing: RoutingPreference::Auto,
                expect_json: true,
                temperature: 0.2,
                estimated_context_tokens: (spec.len() / 3) + 1500,
                stream_id: None,
            })
            .await?;
        total_cost_usd += arch_resp.estimated_cost_usd;
        total_tokens += arch_resp.prompt_tokens + arch_resp.completion_tokens;

        let blueprint_val = extract_clean_json(&arch_resp.content)?;
        let blueprint: ArchitectureBlueprint =
            serde_json::from_value(blueprint_val).map_err(|e| {
                CoreError::Validation(format!("invalid ArchitectureBlueprint JSON: {e}"))
            })?;

        // Stage 2: Fullstack Clean Coder (DeepSeek V3 / Auto CodeImplementation)
        let (mut artifacts, cost2, tok2) = self
            .generate_artifacts(stack, spec, &blueprint, None)
            .await?;
        total_cost_usd += cost2;
        total_tokens += tok2;

        // Stage 3: Adversarial Security & Clean Code Reviewer
        let (mut review, cost3, tok3) =
            self.review_artifacts(stack, &blueprint, &artifacts).await?;
        total_cost_usd += cost3;
        total_tokens += tok3;

        // Automatic Self-Healing Gate if Reviewer flagged critical issues
        let mut self_healed = false;
        if !review.passed || !review.critical_findings.is_empty() {
            info!(
                stack = %stack.display_name(),
                findings = review.critical_findings.len(),
                "Security/Code reviewer requested remediation; running self-healing coder pass"
            );
            let (healed_artifacts, cost4, tok4) = self
                .generate_artifacts(stack, spec, &blueprint, Some(&review.critical_findings))
                .await?;
            total_cost_usd += cost4;
            total_tokens += tok4;

            let (re_review, cost5, tok5) = self
                .review_artifacts(stack, &blueprint, &healed_artifacts)
                .await?;
            total_cost_usd += cost5;
            total_tokens += tok5;

            artifacts = healed_artifacts;
            review = re_review;
            self_healed = true;
        }

        Ok(EngineeringRunReport {
            stack,
            blueprint,
            artifacts,
            review,
            self_healed,
            total_cost_usd,
            total_tokens,
            output_dir: None,
            written_files: Vec::new(),
        })
    }

    async fn generate_artifacts(
        &self,
        stack: FrameworkStack,
        spec: &str,
        blueprint: &ArchitectureBlueprint,
        remediation_findings: Option<&[String]>,
    ) -> CoreResult<(Vec<GeneratedArtifact>, f64, u32)> {
        let stack_skill = stack.skill_slug().to_string();
        let (_, _, coder_system) = self
            .skills
            .compose_agent_prompt("fullstack-coder", &[stack_skill])?;

        let blueprint_json = serde_json::to_string_pretty(blueprint)
            .map_err(|e| CoreError::Validation(format!("blueprint serialize error: {e}")))?;

        let remediation_block = match remediation_findings {
            Some(findings) if !findings.is_empty() => format!(
                "\nCRITICAL REMEDIATION REQUIRED — Fix every finding below:\n- {}\n",
                findings.join("\n- ")
            ),
            _ => String::new(),
        };

        let coder_prompt = format!(
            "Target Stack: {}\nFeature:\n{spec}\n\nApproved Blueprint:\n{blueprint_json}\n\
             {remediation_block}\n\
             Return a JSON object with complete, production-ready files (including unit/integration tests):\n\
             {{\"artifacts\": [{{\"relative_path\": \"...\", \"layer\": \"domain|application|infrastructure|tests\", \"language\": \"...\", \"content\": \"...\"}}]}}",
            stack.display_name()
        );

        let resp = self
            .router
            .execute(&CompletionRequest {
                system_prompt: coder_system,
                history: Vec::new(),
                user_prompt: coder_prompt,
                intent: TaskIntent::CodeImplementation,
                routing: RoutingPreference::Auto,
                expect_json: true,
                temperature: 0.1,
                estimated_context_tokens: (blueprint_json.len() / 3) + 2048,
                stream_id: None,
            })
            .await?;

        let parsed_val = extract_clean_json(&resp.content)?;
        let raw_env: ArtifactsEnvelope = serde_json::from_value(parsed_val)
            .map_err(|e| CoreError::Validation(format!("invalid artifacts JSON: {e}")))?;

        if raw_env.artifacts.is_empty() {
            return Err(CoreError::Validation(
                "coder stage returned zero artifacts".into(),
            ));
        }

        let mut validated = Vec::with_capacity(raw_env.artifacts.len());
        for raw in raw_env.artifacts {
            validated.push(GeneratedArtifact::new(
                raw.relative_path,
                raw.layer,
                raw.language,
                raw.content,
            )?);
        }

        Ok((
            validated,
            resp.estimated_cost_usd,
            resp.prompt_tokens + resp.completion_tokens,
        ))
    }

    async fn review_artifacts(
        &self,
        stack: FrameworkStack,
        blueprint: &ArchitectureBlueprint,
        artifacts: &[GeneratedArtifact],
    ) -> CoreResult<(CodeReviewVerdict, f64, u32)> {
        let stack_skill = stack.skill_slug().to_string();
        let (_, _, reviewer_system) = self
            .skills
            .compose_agent_prompt("security-code-reviewer", &[stack_skill])?;

        let artifacts_json = serde_json::to_string_pretty(artifacts)
            .map_err(|e| CoreError::Validation(format!("artifacts serialize error: {e}")))?;

        let review_prompt = format!(
            "Audit these {} artifacts against Clean Architecture, Immutability, TDD coverage, and OWASP security.\n\
             Bounded Context: {}\n\nArtifacts:\n{artifacts_json}\n\n\
             Return JSON matching CodeReviewVerdict: \
             {{\"passed\": true, \"score\": 95, \"critical_findings\": [], \"suggestions\": [\"...\"]}}",
            stack.display_name(),
            blueprint.bounded_context
        );

        let resp = self
            .router
            .execute(&CompletionRequest {
                system_prompt: reviewer_system,
                history: Vec::new(),
                user_prompt: review_prompt,
                intent: TaskIntent::CodeImplementation,
                routing: RoutingPreference::Auto,
                expect_json: true,
                temperature: 0.1,
                estimated_context_tokens: (artifacts_json.len() / 3) + 1500,
                stream_id: None,
            })
            .await?;

        let val = extract_clean_json(&resp.content)?;
        let verdict: CodeReviewVerdict = serde_json::from_value(val)
            .map_err(|e| CoreError::Validation(format!("invalid CodeReviewVerdict JSON: {e}")))?;

        Ok((
            verdict,
            resp.estimated_cost_usd,
            resp.prompt_tokens + resp.completion_tokens,
        ))
    }
}
