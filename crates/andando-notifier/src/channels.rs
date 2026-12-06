//! Multi-channel push notification adapters (Telegram Bot API, SSRF-guarded Webhooks, and fan-out).
//!
//! Each adapter reads credentials dynamically from [`andando_core::SecretVaultPort`] (with
//! environment fallback) and implements [`andando_core::AlertChannelPort`] so scheduled Crons and
//! Human-in-the-Loop approvals notify your smartphone without blocking on unconfigured channels.
//!
//! ## Example
//!
//! ```rust
//! use andando_notifier::validate_webhook_url;
//!
//! assert!(validate_webhook_url("https://hooks.slack.com/services/T00/B00/XXX", false).is_ok());
//! assert!(validate_webhook_url("http://169.254.169.254/latest/meta-data", false).is_err());
//! ```

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::json;

use andando_core::{AlertChannelPort, CoreError, CoreResult, SecretVaultPort};

fn read_secret(vault: &Arc<dyn SecretVaultPort>, key: &str) -> Option<String> {
    if let Ok(Some(v)) = vault.get_secret(key) {
        let trimmed = v.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    std::env::var(key)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn is_restricted_host(host: &str) -> bool {
    let lower = host.trim_matches(['[', ']']).to_lowercase();
    if lower == "localhost" || lower.ends_with(".localhost") || lower.ends_with(".local") {
        return true;
    }
    if let Ok(ip) = lower.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => {
                v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_broadcast()
            }
            IpAddr::V6(v6) => v6.is_loopback() || v6.is_unspecified(),
        };
    }
    false
}

/// Validates an outbound push webhook URL against scheme and SSRF restrictions.
///
/// Requires `https://` in production mode (`allow_loopback = false`) and blocks loopback,
/// RFC1918 private networks, and cloud metadata IPs (`169.254.x.x`).
pub fn validate_webhook_url(raw: &str, allow_loopback: bool) -> CoreResult<Url> {
    let parsed = Url::parse(raw.trim())
        .map_err(|e| CoreError::Validation(format!("invalid webhook URL '{raw}': {e}")))?;
    let host = parsed
        .host_str()
        .ok_or_else(|| CoreError::Validation("webhook URL must include a hostname".into()))?;

    let is_loopback_target = matches!(
        host.trim_matches(['[', ']']).to_lowercase().as_str(),
        "localhost" | "127.0.0.1" | "::1"
    );

    if allow_loopback && is_loopback_target && matches!(parsed.scheme(), "http" | "https") {
        return Ok(parsed);
    }

    if parsed.scheme() != "https" {
        return Err(CoreError::Forbidden(
            "webhook URL must use HTTPS in production mode".into(),
        ));
    }

    if !allow_loopback && is_restricted_host(host) {
        return Err(CoreError::Forbidden(format!(
            "webhook target '{host}' blocked by SSRF policy"
        )));
    }

    Ok(parsed)
}

/// Push alert adapter delivering Markdown notifications to a Telegram Bot chat.
pub struct TelegramNotifier {
    vault: Arc<dyn SecretVaultPort>,
    api_base_url: String,
    client: Client,
}

impl TelegramNotifier {
    /// Creates a new [`TelegramNotifier`] backed by the encrypted vault and Telegram Bot API URL.
    pub fn new(
        vault: Arc<dyn SecretVaultPort>,
        api_base_url: impl Into<String>,
    ) -> CoreResult<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| CoreError::NotificationFailure(format!("telegram http init: {e}")))?;

        Ok(Self {
            vault,
            api_base_url: api_base_url.into().trim_end_matches('/').to_string(),
            client,
        })
    }
}

#[async_trait]
impl AlertChannelPort for TelegramNotifier {
    fn channel_name(&self) -> &'static str {
        "telegram"
    }

    async fn send_alert(&self, title: &str, body: &str) -> CoreResult<()> {
        let token = read_secret(&self.vault, "TELEGRAM_BOT_TOKEN").ok_or_else(|| {
            CoreError::NotificationFailure("TELEGRAM_BOT_TOKEN is not configured".into())
        })?;
        let chat_id = read_secret(&self.vault, "TELEGRAM_CHAT_ID").ok_or_else(|| {
            CoreError::NotificationFailure("TELEGRAM_CHAT_ID is not configured".into())
        })?;

        let endpoint = format!("{}/bot{}/sendMessage", self.api_base_url, token);
        let text = format!("*{title}*\n\n{body}");

        let resp = self
            .client
            .post(endpoint)
            .json(&json!({
                "chat_id": chat_id,
                "text": text,
                "parse_mode": "Markdown"
            }))
            .send()
            .await
            .map_err(|e| CoreError::NotificationFailure(format!("telegram request failed: {e}")))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let detail = resp.text().await.unwrap_or_default();
            return Err(CoreError::NotificationFailure(format!(
                "telegram returned HTTP {status}: {detail}"
            )));
        }

        Ok(())
    }
}

/// Push alert adapter delivering JSON payloads to Discord, Slack, ntfy, or custom webhooks.
pub struct WebhookNotifier {
    vault: Arc<dyn SecretVaultPort>,
    allow_loopback: bool,
    client: Client,
}

impl WebhookNotifier {
    /// Creates a new [`WebhookNotifier`] enforcing SSRF validation according to `allow_loopback`.
    pub fn new(vault: Arc<dyn SecretVaultPort>, allow_loopback: bool) -> CoreResult<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| CoreError::NotificationFailure(format!("webhook http init: {e}")))?;

        Ok(Self {
            vault,
            allow_loopback,
            client,
        })
    }
}

#[async_trait]
impl AlertChannelPort for WebhookNotifier {
    fn channel_name(&self) -> &'static str {
        "webhook"
    }

    async fn send_alert(&self, title: &str, body: &str) -> CoreResult<()> {
        let raw_url = read_secret(&self.vault, "ALERT_WEBHOOK_URL").ok_or_else(|| {
            CoreError::NotificationFailure("ALERT_WEBHOOK_URL is not configured".into())
        })?;
        let validated = validate_webhook_url(&raw_url, self.allow_loopback)?;
        let formatted = format!("**{title}**\n{body}");

        let resp = self
            .client
            .post(validated)
            .json(&json!({
                "text": formatted,
                "content": formatted,
                "title": title,
                "body": body
            }))
            .send()
            .await
            .map_err(|e| CoreError::NotificationFailure(format!("webhook request failed: {e}")))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let detail = resp.text().await.unwrap_or_default();
            return Err(CoreError::NotificationFailure(format!(
                "webhook returned HTTP {status}: {detail}"
            )));
        }

        Ok(())
    }
}

/// Per-channel delivery status returned by [`MultiChannelNotifier::broadcast`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertFanoutResult {
    /// Channel identifier (`"telegram"`, `"webhook"`, `"smtp"`).
    pub channel: String,
    /// Whether delivery succeeded for this channel.
    pub delivered: bool,
    /// Human-readable delivery confirmation or configuration/failure detail.
    pub detail: String,
}

/// Composite fan-out notifier broadcasting alerts across all configured channels in parallel-safe sequence.
pub struct MultiChannelNotifier {
    channels: Vec<Arc<dyn AlertChannelPort>>,
}

impl MultiChannelNotifier {
    /// Builds a [`MultiChannelNotifier`] wrapping an ordered list of outbound alert adapters.
    #[must_use]
    pub fn new(channels: Vec<Arc<dyn AlertChannelPort>>) -> Self {
        Self { channels }
    }

    /// Broadcasts `title` and `body` across every registered channel, collecting individual outcomes.
    pub async fn broadcast(&self, title: &str, body: &str) -> Vec<AlertFanoutResult> {
        let mut results = Vec::with_capacity(self.channels.len());
        for channel in &self.channels {
            let name = channel.channel_name().to_string();
            match channel.send_alert(title, body).await {
                Ok(()) => results.push(AlertFanoutResult {
                    channel: name,
                    delivered: true,
                    detail: "Delivered".to_string(),
                }),
                Err(err) => results.push(AlertFanoutResult {
                    channel: name,
                    delivered: false,
                    detail: err.to_string(),
                }),
            }
        }
        results
    }
}

#[async_trait]
impl AlertChannelPort for MultiChannelNotifier {
    fn channel_name(&self) -> &'static str {
        "multi_channel"
    }

    async fn send_alert(&self, title: &str, body: &str) -> CoreResult<()> {
        let results = self.broadcast(title, body).await;
        if results.iter().any(|r| r.delivered) {
            Ok(())
        } else {
            let summary = results
                .into_iter()
                .map(|r| format!("{}: {}", r.channel, r.detail))
                .collect::<Vec<_>>()
                .join("; ");
            Err(CoreError::NotificationFailure(if summary.is_empty() {
                "no notification channels configured".into()
            } else {
                summary
            }))
        }
    }
}
