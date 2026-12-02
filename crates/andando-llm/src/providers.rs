use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use reqwest::Client;
use serde_json::{json, Value};

use andando_core::{
    CompletionRequest, CompletionResponse, CoreError, CoreResult, LlmProviderPort, ModelProviderId,
    ProviderHealth, RoutingPreference, SecretVaultPort, TaskIntent,
};

fn build_http_client() -> CoreResult<Client> {
    Client::builder()
        .timeout(Duration::from_secs(90))
        .build()
        .map_err(|e| CoreError::ProviderFailure {
            provider: "http".into(),
            reason: e.to_string(),
        })
}

fn resolve_secret(vault: &Arc<dyn SecretVaultPort>, key: &str) -> Option<String> {
    if let Ok(Some(val)) = vault.get_secret(key) {
        if !val.trim().is_empty() {
            return Some(val);
        }
    }
    std::env::var(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub struct DeepSeekProvider {
    vault: Arc<dyn SecretVaultPort>,
    base_url: String,
    client: Client,
}

impl DeepSeekProvider {
    pub fn new(vault: Arc<dyn SecretVaultPort>, base_url: impl Into<String>) -> CoreResult<Self> {
        Ok(Self {
            vault,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            client: build_http_client()?,
        })
    }

    fn select_model(request: &CompletionRequest) -> String {
        if let RoutingPreference::Pinned {
            provider: ModelProviderId::DeepSeek,
            model,
        } = &request.routing
        {
            if !model.trim().is_empty() {
                return model.clone();
            }
        }
        match request.intent {
            TaskIntent::ArchitecturePlan => "deepseek-reasoner".to_string(),
            _ => "deepseek-chat".to_string(),
        }
    }
}

#[async_trait]
impl LlmProviderPort for DeepSeekProvider {
    fn provider_id(&self) -> ModelProviderId {
        ModelProviderId::DeepSeek
    }

    async fn complete(&self, request: &CompletionRequest) -> CoreResult<CompletionResponse> {
        let api_key = resolve_secret(&self.vault, "DEEPSEEK_API_KEY").ok_or_else(|| {
            CoreError::ProviderFailure {
                provider: "deepseek".into(),
                reason: "DEEPSEEK_API_KEY is not configured in vault or environment".into(),
            }
        })?;

        let model = Self::select_model(request);
        let is_reasoner = model.contains("reasoner");
        let started = Instant::now();

        let mut body = json!({
            "model": model,
            "messages": [
                { "role": "system", "content": request.system_prompt },
                { "role": "user", "content": request.user_prompt }
            ],
        });
        if !is_reasoner {
            body["temperature"] = json!(request.temperature);
            if request.expect_json {
                body["response_format"] = json!({ "type": "json_object" });
            }
        }

        let resp = self
            .client
            .post(format!("{}/chat/completions", self.base_url))
            .bearer_auth(api_key)
            .json(&body)
            .send()
            .await
            .map_err(|e| CoreError::ProviderFailure {
                provider: "deepseek".into(),
                reason: e.to_string(),
            })?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(CoreError::ProviderFailure {
                provider: "deepseek".into(),
                reason: format!("HTTP {status}: {text}"),
            });
        }

        let payload: Value = resp.json().await.map_err(|e| CoreError::ProviderFailure {
            provider: "deepseek".into(),
            reason: format!("invalid response JSON: {e}"),
        })?;

        let content = payload["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let reasoning_content = payload["choices"][0]["message"]["reasoning_content"]
            .as_str()
            .map(ToString::to_string);
        let prompt_tokens = payload["usage"]["prompt_tokens"].as_u64().unwrap_or(0) as u32;
        let completion_tokens = payload["usage"]["completion_tokens"].as_u64().unwrap_or(0) as u32;

        let (in_rate, out_rate) = if is_reasoner {
            (0.55 / 1_000_000.0, 2.19 / 1_000_000.0)
        } else {
            (0.27 / 1_000_000.0, 1.10 / 1_000_000.0)
        };
        let estimated_cost_usd =
            f64::from(prompt_tokens) * in_rate + f64::from(completion_tokens) * out_rate;

        Ok(CompletionResponse {
            provider: ModelProviderId::DeepSeek,
            model,
            content,
            reasoning_content,
            prompt_tokens,
            completion_tokens,
            estimated_cost_usd,
            latency_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
        })
    }

    async fn health_check(&self) -> ProviderHealth {
        let configured = resolve_secret(&self.vault, "DEEPSEEK_API_KEY").is_some();
        ProviderHealth {
            provider: ModelProviderId::DeepSeek,
            configured,
            reachable: configured,
            detail: if configured {
                "API key configured (R1 + V3 ready)".into()
            } else {
                "Missing DEEPSEEK_API_KEY".into()
            },
        }
    }
}

pub struct GeminiProvider {
    vault: Arc<dyn SecretVaultPort>,
    base_url: String,
    client: Client,
}

impl GeminiProvider {
    pub fn new(vault: Arc<dyn SecretVaultPort>, base_url: impl Into<String>) -> CoreResult<Self> {
        Ok(Self {
            vault,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            client: build_http_client()?,
        })
    }
}

#[async_trait]
impl LlmProviderPort for GeminiProvider {
    fn provider_id(&self) -> ModelProviderId {
        ModelProviderId::Gemini
    }

    async fn complete(&self, request: &CompletionRequest) -> CoreResult<CompletionResponse> {
        let api_key = resolve_secret(&self.vault, "GEMINI_API_KEY").ok_or_else(|| {
            CoreError::ProviderFailure {
                provider: "gemini".into(),
                reason: "GEMINI_API_KEY is not configured in vault or environment".into(),
            }
        })?;

        let model = match &request.routing {
            RoutingPreference::Pinned {
                provider: ModelProviderId::Gemini,
                model,
            } if !model.trim().is_empty() => model.clone(),
            _ => "gemini-2.5-flash".to_string(),
        };

        let started = Instant::now();
        let mut generation_config = json!({
            "temperature": request.temperature,
        });
        if request.expect_json {
            generation_config["responseMimeType"] = json!("application/json");
        }

        let body = json!({
            "systemInstruction": {
                "parts": [{ "text": request.system_prompt }]
            },
            "contents": [{
                "role": "user",
                "parts": [{ "text": request.user_prompt }]
            }],
            "generationConfig": generation_config,
        });

        let url = format!("{}/models/{model}:generateContent", self.base_url);
        let resp = self
            .client
            .post(url)
            .header("x-goog-api-key", api_key)
            .json(&body)
            .send()
            .await
            .map_err(|e| CoreError::ProviderFailure {
                provider: "gemini".into(),
                reason: e.to_string(),
            })?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(CoreError::ProviderFailure {
                provider: "gemini".into(),
                reason: format!("HTTP {status}: {text}"),
            });
        }

        let payload: Value = resp.json().await.map_err(|e| CoreError::ProviderFailure {
            provider: "gemini".into(),
            reason: format!("invalid response JSON: {e}"),
        })?;

        let content = payload["candidates"][0]["content"]["parts"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let prompt_tokens = payload["usageMetadata"]["promptTokenCount"]
            .as_u64()
            .unwrap_or(0) as u32;
        let completion_tokens = payload["usageMetadata"]["candidatesTokenCount"]
            .as_u64()
            .unwrap_or(0) as u32;
        let estimated_cost_usd = f64::from(prompt_tokens) * (0.15 / 1_000_000.0)
            + f64::from(completion_tokens) * (0.60 / 1_000_000.0);

        Ok(CompletionResponse {
            provider: ModelProviderId::Gemini,
            model,
            content,
            reasoning_content: None,
            prompt_tokens,
            completion_tokens,
            estimated_cost_usd,
            latency_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
        })
    }

    async fn health_check(&self) -> ProviderHealth {
        let configured = resolve_secret(&self.vault, "GEMINI_API_KEY").is_some();
        ProviderHealth {
            provider: ModelProviderId::Gemini,
            configured,
            reachable: configured,
            detail: if configured {
                "API key configured (1M+ context & fallback ready)".into()
            } else {
                "Missing GEMINI_API_KEY".into()
            },
        }
    }
}

pub struct OllamaProvider {
    vault: Arc<dyn SecretVaultPort>,
    default_base_url: String,
    default_model: String,
    client: Client,
}

impl OllamaProvider {
    pub fn new(
        vault: Arc<dyn SecretVaultPort>,
        default_base_url: impl Into<String>,
        default_model: impl Into<String>,
    ) -> CoreResult<Self> {
        Ok(Self {
            vault,
            default_base_url: default_base_url.into().trim_end_matches('/').to_string(),
            default_model: default_model.into(),
            client: build_http_client()?,
        })
    }

    fn base_url(&self) -> String {
        resolve_secret(&self.vault, "OLLAMA_BASE_URL")
            .unwrap_or_else(|| self.default_base_url.clone())
            .trim_end_matches('/')
            .to_string()
    }
}

#[async_trait]
impl LlmProviderPort for OllamaProvider {
    fn provider_id(&self) -> ModelProviderId {
        ModelProviderId::Ollama
    }

    async fn complete(&self, request: &CompletionRequest) -> CoreResult<CompletionResponse> {
        let model = match &request.routing {
            RoutingPreference::Pinned {
                provider: ModelProviderId::Ollama,
                model,
            } if !model.trim().is_empty() => model.clone(),
            _ => self.default_model.clone(),
        };

        let started = Instant::now();
        let mut body = json!({
            "model": model,
            "stream": false,
            "messages": [
                { "role": "system", "content": request.system_prompt },
                { "role": "user", "content": request.user_prompt }
            ],
            "options": { "temperature": request.temperature }
        });
        if request.expect_json {
            body["format"] = json!("json");
        }

        let resp = self
            .client
            .post(format!("{}/api/chat", self.base_url()))
            .json(&body)
            .send()
            .await
            .map_err(|e| CoreError::ProviderFailure {
                provider: "ollama".into(),
                reason: e.to_string(),
            })?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(CoreError::ProviderFailure {
                provider: "ollama".into(),
                reason: format!("HTTP {status}: {text}"),
            });
        }

        let payload: Value = resp.json().await.map_err(|e| CoreError::ProviderFailure {
            provider: "ollama".into(),
            reason: format!("invalid response JSON: {e}"),
        })?;

        let content = payload["message"]["content"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let prompt_tokens = payload["prompt_eval_count"].as_u64().unwrap_or(0) as u32;
        let completion_tokens = payload["eval_count"].as_u64().unwrap_or(0) as u32;

        Ok(CompletionResponse {
            provider: ModelProviderId::Ollama,
            model,
            content,
            reasoning_content: None,
            prompt_tokens,
            completion_tokens,
            estimated_cost_usd: 0.0,
            latency_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(0),
        })
    }

    async fn health_check(&self) -> ProviderHealth {
        let base = self.base_url();
        let ping = Client::builder()
            .timeout(Duration::from_millis(800))
            .build()
            .ok();

        let reachable = match ping {
            Some(c) => c
                .get(format!("{base}/api/tags"))
                .send()
                .await
                .map(|r| r.status().is_success())
                .unwrap_or(false),
            None => false,
        };

        ProviderHealth {
            provider: ModelProviderId::Ollama,
            configured: true,
            reachable,
            detail: if reachable {
                format!("Local Ollama online at {base}")
            } else {
                format!("Local Ollama offline ({base})")
            },
        }
    }
}
