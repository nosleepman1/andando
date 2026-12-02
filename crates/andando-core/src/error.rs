use thiserror::Error;

/// Canonical domain error type used across Clean Architecture boundaries.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CoreError {
    #[error("validation error: {0}")]
    Validation(String),

    #[error("resource not found: {0}")]
    NotFound(String),

    #[error("unauthorized: {0}")]
    Unauthorized(String),

    #[error("forbidden action: {0}")]
    Forbidden(String),

    #[error("daily LLM budget exceeded: spent ${spent_usd:.4} / limit ${limit_usd:.4}")]
    BudgetExceeded {
        spent_usd: String,
        limit_usd: String,
    },

    #[error("LLM provider '{provider}' failed: {reason}")]
    ProviderFailure { provider: String, reason: String },

    #[error("JSON schema guardrail failed after {attempts} attempts: {reason}")]
    SchemaGuardrailFailure { attempts: u8, reason: String },

    #[error("vault cryptography error: {0}")]
    VaultFailure(String),

    #[error("storage error: {0}")]
    StorageFailure(String),

    #[error("invalid state transition: {0}")]
    InvalidStateTransition(String),

    #[error("notification delivery error: {0}")]
    NotificationFailure(String),
}

pub type CoreResult<T> = Result<T, CoreError>;
