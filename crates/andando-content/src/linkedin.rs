//! Official LinkedIn `/v2/ugcPosts` REST connector gated behind mandatory human approval.

use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use reqwest::Client;
use serde_json::{json, Value};

use andando_core::{
    ApprovalRepositoryPort, ApprovalStatus, CoreError, CoreResult, SecretVaultPort,
};

use crate::models::PublishLinkedInOutcome;

/// Publishes approved LinkedIn posts using encrypted `LINKEDIN_ACCESS_TOKEN` & `LINKEDIN_AUTHOR_URN`.
pub struct LinkedInPublisher {
    vault: Arc<dyn SecretVaultPort>,
    approvals: Arc<dyn ApprovalRepositoryPort>,
    api_base_url: String,
    client: Client,
}

impl LinkedInPublisher {
    /// Creates a new [`LinkedInPublisher`] targeting `api_base_url` (e.g. `https://api.linkedin.com`).
    pub fn new(
        vault: Arc<dyn SecretVaultPort>,
        approvals: Arc<dyn ApprovalRepositoryPort>,
        api_base_url: impl Into<String>,
    ) -> CoreResult<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| CoreError::ProviderFailure {
                provider: "linkedin".into(),
                reason: e.to_string(),
            })?;

        Ok(Self {
            vault,
            approvals,
            api_base_url: api_base_url.into().trim_end_matches('/').to_string(),
            client,
        })
    }

    /// Publishes the commentary stored in `approval_id` after verifying `ApprovalStatus::Approved`.
    ///
    /// # Errors
    /// Returns [`CoreError::Forbidden`] if the request has not been approved yet, or
    /// [`CoreError::Unauthorized`] if LinkedIn credentials are missing from the Vault.
    pub async fn publish_approved_post(
        &self,
        approval_id: &str,
    ) -> CoreResult<PublishLinkedInOutcome> {
        let req = self
            .approvals
            .get_approval(approval_id)?
            .ok_or_else(|| CoreError::NotFound(format!("approval '{approval_id}' not found")))?;

        if req.status != ApprovalStatus::Approved {
            return Err(CoreError::Forbidden(
                "LinkedIn post cannot be published until approved in the queue".into(),
            ));
        }

        let token = self.read_secret("LINKEDIN_ACCESS_TOKEN").ok_or_else(|| {
            CoreError::Unauthorized("LINKEDIN_ACCESS_TOKEN is not configured in Vault".into())
        })?;
        let author_urn = self.read_secret("LINKEDIN_AUTHOR_URN").ok_or_else(|| {
            CoreError::Validation(
                "LINKEDIN_AUTHOR_URN (e.g. urn:li:person:...) is not configured in Vault".into(),
            )
        })?;

        let body = json!({
            "author": author_urn,
            "lifecycleState": "PUBLISHED",
            "specificContent": {
                "com.linkedin.ugc.ShareContent": {
                    "shareCommentary": {
                        "text": req.payload_preview
                    },
                    "shareMediaCategory": "NONE"
                }
            },
            "visibility": {
                "com.linkedin.ugc.MemberNetworkVisibility": "PUBLIC"
            }
        });

        let resp = self
            .client
            .post(format!("{}/v2/ugcPosts", self.api_base_url))
            .bearer_auth(token)
            .header("X-Restli-Protocol-Version", "2.0.0")
            .json(&body)
            .send()
            .await
            .map_err(|e| CoreError::ProviderFailure {
                provider: "linkedin".into(),
                reason: e.to_string(),
            })?;

        if !resp.status().is_success() {
            let status = resp.status();
            let detail = resp.text().await.unwrap_or_default();
            return Err(CoreError::ProviderFailure {
                provider: "linkedin".into(),
                reason: format!("LinkedIn HTTP {status}: {detail}"),
            });
        }

        let payload: Value = resp.json().await.unwrap_or_else(|_| json!({}));
        let post_urn = payload["id"]
            .as_str()
            .unwrap_or("urn:li:share:published")
            .to_string();

        Ok(PublishLinkedInOutcome {
            post_urn,
            published_at: Utc::now(),
        })
    }

    fn read_secret(&self, key: &str) -> Option<String> {
        if let Ok(Some(v)) = self.vault.get_secret(key) {
            if !v.trim().is_empty() {
                return Some(v);
            }
        }
        std::env::var(key)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }
}
