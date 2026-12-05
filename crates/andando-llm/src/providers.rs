//! Concrete HTTP & SSE streaming adapters for DeepSeek, Google Gemini, and local Ollama.

use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use reqwest::Client;
use serde_json::{json, Value};

use andando_core::{
    CompletionRequest, CompletionResponse, CoreError, CoreResult, LlmProviderPort, ModelProviderId,
    ProviderHealth, RoutingPreference, SecretVaultPort,
};

/// Callback invoked immediately as SSE token or reasoning deltas arrive over the network.
pub type TokenDeltaCallback = Arc<dyn Fn(&str, &str, bool) + Send + Sync>;

fn build_http_client() -> CoreResult<Client> {
    Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .tcp_keepalive(Duration::from_secs(30))
        .timeout(Duration::from_secs(600))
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

/// Parses either an OpenAI/DeepSeek SSE stream (`data: {...}\n\n`) or a standard JSON body.
///
/// Streaming prevents Cloudflare/proxy idle disconnects and body-read timeouts on large
/// `deepseek-reasoner` (R1) and `deepseek-chat` (V3) code generation runs.
pub fn parse_deepseek_payload_or_sse(
    raw_body: &str,
) -> CoreResult<(String, Option<String>, u32, u32)> {
    let trimmed = raw_body.trim();
    if trimmed.is_empty() {
        return Err(CoreError::ProviderFailure {
            provider: "deepseek".into(),
            reason: "empty response body received from DeepSeek API".into(),
        });
    }

    // Standard non-streaming JSON fallback (e.g. unit tests or proxies returning full JSON)
    if trimmed.starts_with('{') {
        let payload: Value =
            serde_json::from_str(trimmed).map_err(|e| CoreError::ProviderFailure {
                provider: "deepseek".into(),
                reason: format!("invalid JSON payload: {e}"),
            })?;
        if let Some(err_msg) = payload["error"]["message"].as_str() {
            return Err(CoreError::ProviderFailure {
                provider: "deepseek".into(),
                reason: err_msg.to_string(),
            });
        }
        let content = payload["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let reasoning = payload["choices"][0]["message"]["reasoning_content"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let p_tok = payload["usage"]["prompt_tokens"].as_u64().unwrap_or(0) as u32;
        let c_tok = payload["usage"]["completion_tokens"].as_u64().unwrap_or(0) as u32;
        return Ok((content, reasoning, p_tok, c_tok));
    }

    // SSE (`data: ...`) stream reassembly
    let mut content_buf = String::new();
    let mut reasoning_buf = String::new();
    let mut prompt_tokens: u32 = 0;
    let mut completion_tokens: u32 = 0;
    let mut saw_sse_frame = false;

    for line in trimmed.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(':') {
            continue;
        }
        let Some(data_str) = line.strip_prefix("data:").map(str::trim) else {
            continue;
        };
        if data_str == "[DONE]" {
            saw_sse_frame = true;
            break;
        }

        let frame: Value = match serde_json::from_str(data_str) {
            Ok(v) => v,
            Err(_) => continue,
        };
        saw_sse_frame = true;

        if let Some(err_msg) = frame["error"]["message"].as_str() {
            return Err(CoreError::ProviderFailure {
                provider: "deepseek".into(),
                reason: err_msg.to_string(),
            });
        }

        let delta = &frame["choices"][0]["delta"];
        if let Some(c) = delta["content"].as_str() {
            content_buf.push_str(c);
        }
        if let Some(r) = delta["reasoning_content"].as_str() {
            reasoning_buf.push_str(r);
        }

        if let Some(p) = frame["usage"]["prompt_tokens"].as_u64() {
            prompt_tokens = p as u32;
        }
        if let Some(c) = frame["usage"]["completion_tokens"].as_u64() {
            completion_tokens = c as u32;
        }
    }

    if !saw_sse_frame {
        let preview: String = trimmed.chars().take(200).collect();
        return Err(CoreError::ProviderFailure {
            provider: "deepseek".into(),
            reason: format!("unexpected non-JSON/non-SSE response from DeepSeek: {preview}"),
        });
    }

    if completion_tokens == 0 {
        completion_tokens =
            u32::try_from((content_buf.len() + reasoning_buf.len()) / 4 + 1).unwrap_or(1);
    }

    let reasoning_opt = if reasoning_buf.trim().is_empty() {
        None
    } else {
        Some(reasoning_buf)
    };

    Ok((content_buf, reasoning_opt, prompt_tokens, completion_tokens))
}

/// DeepSeek V3 (`deepseek-chat`) & R1 (`deepseek-reasoner`) streaming adapter.
pub struct DeepSeekProvider {
    vault: Arc<dyn SecretVaultPort>,
    base_url: String,
    client: Client,
    delta_sink: Option<TokenDeltaCallback>,
}

impl DeepSeekProvider {
    /// Creates a new [`DeepSeekProvider`].
    pub fn new(vault: Arc<dyn SecretVaultPort>, base_url: impl Into<String>) -> CoreResult<Self> {
        Ok(Self {
            vault,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            client: build_http_client()?,
            delta_sink: None,
        })
    }

    /// Attaches a real-time token delta listener (e.g. WebSocket broadcast sink).
    #[must_use]
    pub fn with_delta_sink(mut self, sink: TokenDeltaCallback) -> Self {
        self.delta_sink = Some(sink);
        self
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
        // Use fast V3 (`deepseek-chat`) by default for JSON-structured pipeline stages so
        // native `json_object` mode is active and multi-stage builds complete 4x faster;
        // R1 (`deepseek-reasoner`) remains available whenever pinned or for non-JSON architecture plans.
        if !request.expect_json
            && matches!(request.intent, andando_core::TaskIntent::ArchitecturePlan)
        {
            "deepseek-reasoner".to_string()
        } else {
            "deepseek-chat".to_string()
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

        let mut messages = Vec::with_capacity(request.history.len() + 2);
        messages.push(json!({ "role": "system", "content": request.system_prompt }));
        for turn in &request.history {
            let role = if turn.role == "assistant" {
                "assistant"
            } else {
                "user"
            };
            if !turn.content.trim().is_empty() {
                messages.push(json!({ "role": role, "content": turn.content }));
            }
        }
        messages.push(json!({ "role": "user", "content": request.user_prompt }));

        let mut body = json!({
            "model": model,
            "messages": messages,
            "stream": true,
            "stream_options": { "include_usage": true },
            "max_tokens": 8192
        });

        if !is_reasoner {
            body["temperature"] = json!(request.temperature);
            if request.expect_json {
                body["response_format"] = json!({ "type": "json_object" });
            }
        }

        let normalized_base = if self.base_url.ends_with("/chat/completions") {
            self.base_url
                .trim_end_matches("/chat/completions")
                .to_string()
        } else {
            self.base_url.clone()
        };

        let mut resp = self
            .client
            .post(format!("{normalized_base}/chat/completions"))
            .bearer_auth(api_key)
            .json(&body)
            .send()
            .await
            .map_err(|e| CoreError::ProviderFailure {
                provider: "deepseek".into(),
                reason: format!("connection error: {e}"),
            })?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(CoreError::ProviderFailure {
                provider: "deepseek".into(),
                reason: format!("HTTP {status}: {text}"),
            });
        }

        // Read chunk-by-chunk as SSE frames arrive so long generations never hit idle socket drops,
        // and emit live token deltas immediately if a stream listener is attached.
        let mut raw_bytes = Vec::with_capacity(8192);
        let mut line_carry = String::new();

        while let Some(chunk) = resp.chunk().await.map_err(|e| CoreError::ProviderFailure {
            provider: "deepseek".into(),
            reason: format!("stream read interrupted: {e}"),
        })? {
            raw_bytes.extend_from_slice(&chunk);

            if let (Some(ref sink), Some(ref sid)) = (&self.delta_sink, &request.stream_id) {
                line_carry.push_str(&String::from_utf8_lossy(&chunk));
                while let Some(nl_pos) = line_carry.find('\n') {
                    let complete_line = line_carry[..nl_pos].trim().to_string();
                    line_carry.drain(..=nl_pos);
                    if let Some(json_str) = complete_line.strip_prefix("data:").map(str::trim) {
                        if json_str != "[DONE]" {
                            if let Ok(frame) = serde_json::from_str::<Value>(json_str) {
                                let delta = &frame["choices"][0]["delta"];
                                if let Some(r) = delta["reasoning_content"].as_str() {
                                    if !r.is_empty() {
                                        sink(sid, r, true);
                                    }
                                }
                                if let Some(c) = delta["content"].as_str() {
                                    if !c.is_empty() {
                                        sink(sid, c, false);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let raw_text = String::from_utf8_lossy(&raw_bytes);
        let (content, reasoning_content, mut prompt_tokens, completion_tokens) =
            parse_deepseek_payload_or_sse(&raw_text)?;

        if prompt_tokens == 0 {
            prompt_tokens =
                u32::try_from((request.system_prompt.len() + request.user_prompt.len()) / 4 + 1)
                    .unwrap_or(100);
        }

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
                "API key configured (SSE streaming R1 + V3 ready)".into()
            } else {
                "Missing DEEPSEEK_API_KEY".into()
            },
        }
    }
}

/// Google Gemini 2.5 adapter for 1M+ token contexts and automatic circuit-breaker fallback.
pub struct GeminiProvider {
    vault: Arc<dyn SecretVaultPort>,
    base_url: String,
    client: Client,
}

impl GeminiProvider {
    /// Creates a new [`GeminiProvider`].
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

        let mut contents = Vec::with_capacity(request.history.len() + 1);
        for turn in &request.history {
            let role = if turn.role == "assistant" {
                "model"
            } else {
                "user"
            };
            if !turn.content.trim().is_empty() {
                contents.push(json!({
                    "role": role,
                    "parts": [{ "text": turn.content }]
                }));
            }
        }
        contents.push(json!({
            "role": "user",
            "parts": [{ "text": request.user_prompt }]
        }));

        let body = json!({
            "systemInstruction": {
                "parts": [{ "text": request.system_prompt }]
            },
            "contents": contents,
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

        let raw = resp.text().await.map_err(|e| CoreError::ProviderFailure {
            provider: "gemini".into(),
            reason: format!("failed reading response body: {e}"),
        })?;
        let payload: Value =
            serde_json::from_str(&raw).map_err(|e| CoreError::ProviderFailure {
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

/// Local zero-cost Ollama adapter supporting offline execution and multi-turn history.
pub struct OllamaProvider {
    vault: Arc<dyn SecretVaultPort>,
    default_base_url: String,
    default_model: String,
    client: Client,
}

impl OllamaProvider {
    /// Creates a new [`OllamaProvider`].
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
        let mut messages = Vec::with_capacity(request.history.len() + 2);
        messages.push(json!({ "role": "system", "content": request.system_prompt }));
        for turn in &request.history {
            let role = if turn.role == "assistant" {
                "assistant"
            } else {
                "user"
            };
            if !turn.content.trim().is_empty() {
                messages.push(json!({ "role": role, "content": turn.content }));
            }
        }
        messages.push(json!({ "role": "user", "content": request.user_prompt }));

        let mut body = json!({
            "model": model,
            "stream": false,
            "messages": messages,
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

        let raw = resp.text().await.map_err(|e| CoreError::ProviderFailure {
            provider: "ollama".into(),
            reason: format!("failed reading response body: {e}"),
        })?;
        let payload: Value =
            serde_json::from_str(&raw).map_err(|e| CoreError::ProviderFailure {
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
