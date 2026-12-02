use async_trait::async_trait;

use crate::error::CoreResult;
use crate::models::{
    AgentProfile, ApprovalRequest, CompletionRequest, CompletionResponse, CronJobSpec,
    MaskedSecret, PairedDevice, ProviderHealth, SkillDefinition, TokenUsageRecord, UsageSummary,
};

#[async_trait]
pub trait LlmProviderPort: Send + Sync {
    fn provider_id(&self) -> crate::models::ModelProviderId;
    async fn complete(&self, request: &CompletionRequest) -> CoreResult<CompletionResponse>;
    async fn health_check(&self) -> ProviderHealth;
}

pub trait SecretVaultPort: Send + Sync {
    fn put_secret(&self, key: &str, plaintext: &str) -> CoreResult<MaskedSecret>;
    fn get_secret(&self, key: &str) -> CoreResult<Option<String>>;
    fn list_masked_secrets(&self) -> CoreResult<Vec<MaskedSecret>>;
    fn delete_secret(&self, key: &str) -> CoreResult<bool>;
}

pub trait CronRepositoryPort: Send + Sync {
    fn list_jobs(&self) -> CoreResult<Vec<CronJobSpec>>;
    fn get_job(&self, id: &str) -> CoreResult<Option<CronJobSpec>>;
    fn save_job(&self, job: &CronJobSpec) -> CoreResult<()>;
    fn delete_job(&self, id: &str) -> CoreResult<bool>;
}

pub trait ApprovalRepositoryPort: Send + Sync {
    fn list_approvals(&self) -> CoreResult<Vec<ApprovalRequest>>;
    fn get_approval(&self, id: &str) -> CoreResult<Option<ApprovalRequest>>;
    fn save_approval(&self, request: &ApprovalRequest) -> CoreResult<()>;
}

pub trait UsageRepositoryPort: Send + Sync {
    fn record_usage(&self, record: &TokenUsageRecord) -> CoreResult<()>;
    fn summarize_today(&self, daily_limit_usd: f64) -> CoreResult<UsageSummary>;
}

pub trait DeviceRepositoryPort: Send + Sync {
    fn list_devices(&self) -> CoreResult<Vec<PairedDevice>>;
    fn save_device(&self, device: &PairedDevice) -> CoreResult<()>;
    fn revoke_device(&self, id: &str) -> CoreResult<bool>;
    fn is_device_active(&self, id: &str) -> CoreResult<bool>;
}

pub trait SkillRegistryPort: Send + Sync {
    fn list_skills(&self) -> CoreResult<Vec<SkillDefinition>>;
    fn get_skill(&self, slug: &str) -> CoreResult<Option<SkillDefinition>>;
    fn upsert_skill(&self, skill: &SkillDefinition) -> CoreResult<()>;
    fn list_agents(&self) -> CoreResult<Vec<AgentProfile>>;
    fn get_agent(&self, slug: &str) -> CoreResult<Option<AgentProfile>>;
}

#[async_trait]
pub trait EmailNotifierPort: Send + Sync {
    async fn send_html_report(&self, subject: &str, html_body: &str) -> CoreResult<()>;
}
