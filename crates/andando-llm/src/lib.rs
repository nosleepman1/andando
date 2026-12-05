//! # `andando-llm` — Smart Multi-Model Router, DeepSeek JSON Guardrails & CostGuard
//!
//! Orchestrates **DeepSeek (`deepseek-reasoner` R1 & `deepseek-chat` V3)**, **Google Gemini 2.5**,
//! and **local Ollama** behind a unified [`MultiModelRouter`] with automatic circuit-breaker
//! fallback, deterministic JSON self-correction, and daily USD spend enforcement.
//!
//! ## Highlights
//! - **DeepSeek Guidance**: Strips `<think>...</think>` reasoning blocks and Markdown fences via
//!   [`extract_clean_json`], retrying up to 3 times with compiler-grade error feedback when
//!   `expect_json` is enabled.
//! - **Context-Aware Routing**: Automatically promotes > 48k-token payloads to Gemini's 1M+ window,
//!   uses DeepSeek R1 for architectural planning, V3 for Clean Code & writing, and Ollama for
//!   zero-cost local triage.
//! - **CostGuard**: Blocks paid cloud providers once the daily USD cap is reached while keeping
//!   zero-cost local Ollama available uninterrupted.
//!
//! ## Example
//!
//! ```rust
//! use andando_llm::extract_clean_json;
//!
//! let raw = "<think>Validating NestJS DTO</think>\n```json\n{\"valid\": true}\n```";
//! let value = extract_clean_json(raw).unwrap();
//! assert_eq!(value["valid"], true);
//! ```

pub mod guardrail;
pub mod providers;
pub mod router;

pub use guardrail::{build_guided_system_prompt, build_json_repair_prompt, extract_clean_json};
pub use providers::{
    parse_deepseek_payload_or_sse, DeepSeekProvider, GeminiProvider, OllamaProvider,
};
pub use router::MultiModelRouter;

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;

    use andando_core::{
        CompletionRequest, CompletionResponse, CoreError, CoreResult, LlmProviderPort,
        ModelProviderId, ProviderHealth, RoutingPreference, TaskIntent, TokenUsageRecord,
        UsageRepositoryPort, UsageSummary,
    };

    use super::*;

    struct InMemoryUsageRepo {
        records: Mutex<Vec<TokenUsageRecord>>,
    }

    impl InMemoryUsageRepo {
        fn new() -> Self {
            Self {
                records: Mutex::new(Vec::new()),
            }
        }
    }

    impl UsageRepositoryPort for InMemoryUsageRepo {
        fn record_usage(&self, record: &TokenUsageRecord) -> CoreResult<()> {
            self.records.lock().expect("lock").push(record.clone());
            Ok(())
        }

        fn summarize_today(&self, daily_limit_usd: f64) -> CoreResult<UsageSummary> {
            let guard = self.records.lock().expect("lock");
            let today_cost_usd: f64 = guard.iter().map(|r| r.cost_usd).sum();
            let total_tokens_today: u64 = guard
                .iter()
                .map(|r| u64::from(r.prompt_tokens + r.completion_tokens))
                .sum();
            Ok(UsageSummary {
                today_cost_usd,
                daily_limit_usd,
                total_requests_today: guard.len() as u64,
                total_tokens_today,
            })
        }
    }

    struct MockProvider {
        id: ModelProviderId,
        responses: Vec<CoreResult<String>>,
        cost_per_call: f64,
        calls: AtomicUsize,
    }

    #[async_trait]
    impl LlmProviderPort for MockProvider {
        fn provider_id(&self) -> ModelProviderId {
            self.id
        }

        async fn complete(&self, _request: &CompletionRequest) -> CoreResult<CompletionResponse> {
            let idx = self.calls.fetch_add(1, Ordering::SeqCst);
            let item = self.responses.get(idx).cloned().unwrap_or_else(|| {
                Err(CoreError::ProviderFailure {
                    provider: self.id.as_str().into(),
                    reason: "exhausted mock responses".into(),
                })
            })?;

            Ok(CompletionResponse {
                provider: self.id,
                model: format!("{}-mock", self.id.as_str()),
                content: item,
                reasoning_content: None,
                prompt_tokens: 100,
                completion_tokens: 50,
                estimated_cost_usd: self.cost_per_call,
                latency_ms: 12,
            })
        }

        async fn health_check(&self) -> ProviderHealth {
            ProviderHealth {
                provider: self.id,
                configured: true,
                reachable: true,
                detail: "mock ready".into(),
            }
        }
    }

    fn base_request(intent: TaskIntent, expect_json: bool) -> CompletionRequest {
        CompletionRequest {
            system_prompt: "You are Andando.".into(),
            history: Vec::new(),
            user_prompt: "Generate output".into(),
            intent,
            routing: RoutingPreference::Auto,
            expect_json,
            temperature: 0.1,
            estimated_context_tokens: 1_500,
            stream_id: None,
        }
    }

    #[test]
    fn parses_deepseek_sse_stream_with_reasoning_and_content_deltas() {
        let sse = concat!(
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"Step 1: AWS ECS. \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"{\\\"ok\\\": \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"true}\"}}],\"usage\":{\"prompt_tokens\":42,\"completion_tokens\":18}}\n\n",
            "data: [DONE]\n\n"
        );
        let (content, reasoning, p_tok, c_tok) =
            parse_deepseek_payload_or_sse(sse).expect("parse sse");
        assert_eq!(content, "{\"ok\": true}");
        assert_eq!(reasoning.as_deref(), Some("Step 1: AWS ECS. "));
        assert_eq!(p_tok, 42);
        assert_eq!(c_tok, 18);
    }

    #[test]
    fn extract_clean_json_strips_deepseek_think_and_markdown_fences() {
        let raw = "<think>Let me design the DTO first.</think>\n```json\n{\"framework\":\"nestjs\",\"clean\":true}\n```";
        let parsed = extract_clean_json(raw).expect("valid json extracted");
        assert_eq!(parsed["framework"], "nestjs");
        assert_eq!(parsed["clean"], true);
    }

    #[tokio::test]
    async fn router_self_corrects_malformed_json_with_deepseek_guardrail() {
        let usage = Arc::new(InMemoryUsageRepo::new());
        let deepseek = Arc::new(MockProvider {
            id: ModelProviderId::DeepSeek,
            responses: vec![
                Ok("Here is your JSON: {bad_json: true".into()),
                Ok("```json\n{\"status\":\"repaired\",\"score\":98}\n```".into()),
            ],
            cost_per_call: 0.001,
            calls: AtomicUsize::new(0),
        });

        let router = MultiModelRouter::new(vec![deepseek], usage.clone(), 1.00);
        let resp = router
            .execute(&base_request(TaskIntent::CodeImplementation, true))
            .await
            .expect("repaired on 2nd attempt");

        assert_eq!(resp.provider, ModelProviderId::DeepSeek);
        assert!(resp.content.contains("\"repaired\""));
        assert_eq!(
            usage
                .summarize_today(1.0)
                .expect("summary")
                .total_requests_today,
            2
        );
    }

    #[tokio::test]
    async fn router_falls_back_to_gemini_and_enforces_cost_guard_while_keeping_ollama_open() {
        let usage = Arc::new(InMemoryUsageRepo::new());
        let failing_deepseek = Arc::new(MockProvider {
            id: ModelProviderId::DeepSeek,
            responses: vec![Err(CoreError::ProviderFailure {
                provider: "deepseek".into(),
                reason: "HTTP 503 overloaded".into(),
            })],
            cost_per_call: 0.0,
            calls: AtomicUsize::new(0),
        });
        let gemini = Arc::new(MockProvider {
            id: ModelProviderId::Gemini,
            responses: vec![Ok("Gemini fallback answer".into())],
            cost_per_call: 0.50,
            calls: AtomicUsize::new(0),
        });
        let ollama = Arc::new(MockProvider {
            id: ModelProviderId::Ollama,
            responses: vec![Ok("Local free Ollama fallback when budget capped".into())],
            cost_per_call: 0.0,
            calls: AtomicUsize::new(0),
        });

        let router = MultiModelRouter::new(
            vec![failing_deepseek, gemini, ollama],
            usage,
            0.25, // cap at $0.25
        );

        // Call 1: DeepSeek 503 -> falls back to Gemini ($0.50 spent, now above $0.25 cap)
        let first = router
            .execute(&base_request(TaskIntent::CodeImplementation, false))
            .await
            .expect("gemini fallback succeeds");
        assert_eq!(first.provider, ModelProviderId::Gemini);

        // Call 2: Paid cloud budget is now exceeded ($0.50 >= $0.25), so router skips DeepSeek & Gemini and uses free local Ollama!
        let second = router
            .execute(&base_request(TaskIntent::CodeImplementation, false))
            .await
            .expect("free ollama still allowed when cloud budget capped");
        assert_eq!(second.provider, ModelProviderId::Ollama);
    }
}
