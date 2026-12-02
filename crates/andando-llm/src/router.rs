use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::Utc;
use uuid::Uuid;

use andando_core::{
    CompletionRequest, CompletionResponse, CoreError, CoreResult, LlmProviderPort, ModelProviderId,
    ProviderHealth, RoutingPreference, TaskIntent, TokenUsageRecord, UsageRepositoryPort,
};

use crate::guardrail::{build_guided_system_prompt, build_json_repair_prompt, extract_clean_json};

const LARGE_CONTEXT_TOKEN_THRESHOLD: usize = 48_000;
const MAX_JSON_REPAIR_ATTEMPTS: u8 = 3;

pub struct MultiModelRouter {
    providers: BTreeMap<ModelProviderId, Arc<dyn LlmProviderPort>>,
    usage_repo: Arc<dyn UsageRepositoryPort>,
    daily_budget_usd: f64,
}

impl MultiModelRouter {
    #[must_use]
    pub fn new(
        providers: Vec<Arc<dyn LlmProviderPort>>,
        usage_repo: Arc<dyn UsageRepositoryPort>,
        daily_budget_usd: f64,
    ) -> Self {
        let mut map = BTreeMap::new();
        for provider in providers {
            map.insert(provider.provider_id(), provider);
        }
        Self {
            providers: map,
            usage_repo,
            daily_budget_usd,
        }
    }

    #[must_use]
    pub fn daily_budget_usd(&self) -> f64 {
        self.daily_budget_usd
    }

    /// Computes ordered candidate chain according to intent, context size, and pinning.
    #[must_use]
    pub fn candidate_chain(&self, request: &CompletionRequest) -> Vec<ModelProviderId> {
        if let RoutingPreference::Pinned { provider, .. } = request.routing {
            return vec![provider];
        }

        if request.estimated_context_tokens > LARGE_CONTEXT_TOKEN_THRESHOLD {
            return vec![
                ModelProviderId::Gemini,
                ModelProviderId::DeepSeek,
                ModelProviderId::Ollama,
            ];
        }

        match request.intent {
            TaskIntent::LocalFastTriage => vec![
                ModelProviderId::Ollama,
                ModelProviderId::Gemini,
                ModelProviderId::DeepSeek,
            ],
            TaskIntent::LargeContextAnalysis => vec![
                ModelProviderId::Gemini,
                ModelProviderId::DeepSeek,
                ModelProviderId::Ollama,
            ],
            TaskIntent::ArchitecturePlan
            | TaskIntent::CodeImplementation
            | TaskIntent::EditorialWriting => vec![
                ModelProviderId::DeepSeek,
                ModelProviderId::Gemini,
                ModelProviderId::Ollama,
            ],
        }
    }

    pub async fn execute(&self, request: &CompletionRequest) -> CoreResult<CompletionResponse> {
        let summary = self.usage_repo.summarize_today(self.daily_budget_usd)?;
        let budget_exhausted = summary.today_cost_usd >= self.daily_budget_usd;

        let candidates = self.candidate_chain(request);
        let guided_system = build_guided_system_prompt(&request.system_prompt, request.expect_json);
        let mut last_error: Option<CoreError> = None;

        for provider_id in candidates {
            if budget_exhausted && provider_id != ModelProviderId::Ollama {
                last_error = Some(CoreError::BudgetExceeded {
                    spent_usd: format!("{:.4}", summary.today_cost_usd),
                    limit_usd: format!("{:.4}", self.daily_budget_usd),
                });
                continue;
            }

            let Some(provider) = self.providers.get(&provider_id) else {
                continue;
            };

            match self
                .execute_with_guardrail(provider.as_ref(), request, &guided_system)
                .await
            {
                Ok(resp) => return Ok(resp),
                Err(err @ CoreError::SchemaGuardrailFailure { .. }) => return Err(err),
                Err(err) => {
                    last_error = Some(err);
                }
            }
        }

        Err(last_error.unwrap_or_else(|| CoreError::ProviderFailure {
            provider: "router".into(),
            reason: "no configured LLM provider succeeded".into(),
        }))
    }

    async fn execute_with_guardrail(
        &self,
        provider: &dyn LlmProviderPort,
        original: &CompletionRequest,
        guided_system: &str,
    ) -> CoreResult<CompletionResponse> {
        let max_attempts = if original.expect_json {
            MAX_JSON_REPAIR_ATTEMPTS
        } else {
            1
        };

        let mut current_user_prompt = original.user_prompt.clone();
        let mut last_parse_reason = String::new();

        for attempt in 1..=max_attempts {
            let attempt_req = CompletionRequest {
                system_prompt: guided_system.to_string(),
                user_prompt: current_user_prompt.clone(),
                ..original.clone()
            };

            let mut response = provider.complete(&attempt_req).await?;
            self.record_completion_usage(&response)?;

            if !original.expect_json {
                return Ok(response);
            }

            match extract_clean_json(&response.content) {
                Ok(clean_val) => {
                    response.content =
                        serde_json::to_string_pretty(&clean_val).unwrap_or(response.content);
                    return Ok(response);
                }
                Err(err) => {
                    last_parse_reason = err.to_string();
                    if attempt < max_attempts {
                        current_user_prompt = build_json_repair_prompt(
                            &original.user_prompt,
                            &response.content,
                            &last_parse_reason,
                        );
                    }
                }
            }
        }

        Err(CoreError::SchemaGuardrailFailure {
            attempts: max_attempts,
            reason: last_parse_reason,
        })
    }

    fn record_completion_usage(&self, response: &CompletionResponse) -> CoreResult<()> {
        self.usage_repo.record_usage(&TokenUsageRecord {
            id: Uuid::new_v4().to_string(),
            provider: response.provider,
            model: response.model.clone(),
            prompt_tokens: response.prompt_tokens,
            completion_tokens: response.completion_tokens,
            cost_usd: response.estimated_cost_usd,
            recorded_at: Utc::now(),
        })
    }

    pub async fn health_snapshot(&self) -> Vec<ProviderHealth> {
        let mut out = Vec::with_capacity(self.providers.len());
        for provider in self.providers.values() {
            out.push(provider.health_check().await);
        }
        out
    }
}
