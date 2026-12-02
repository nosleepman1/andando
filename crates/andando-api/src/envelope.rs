use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::Utc;
use serde::{Deserialize, Serialize};

use andando_core::CoreError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvelopeMeta {
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiEnvelope<T> {
    pub success: bool,
    pub data: Option<T>,
    pub error: Option<String>,
    pub meta: EnvelopeMeta,
}

impl<T: Serialize> ApiEnvelope<T> {
    #[must_use]
    pub fn ok(data: T) -> Json<Self> {
        Json(Self {
            success: true,
            data: Some(data),
            error: None,
            meta: EnvelopeMeta {
                timestamp: Utc::now().to_rfc3339(),
            },
        })
    }
}

pub struct ApiError(pub CoreError);

impl From<CoreError> for ApiError {
    fn from(value: CoreError) -> Self {
        Self(value)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match &self.0 {
            CoreError::Validation(_) => StatusCode::BAD_REQUEST,
            CoreError::Unauthorized(_) => StatusCode::UNAUTHORIZED,
            CoreError::Forbidden(_) => StatusCode::FORBIDDEN,
            CoreError::NotFound(_) => StatusCode::NOT_FOUND,
            CoreError::InvalidStateTransition(_) => StatusCode::CONFLICT,
            CoreError::BudgetExceeded { .. } => StatusCode::TOO_MANY_REQUESTS,
            CoreError::ProviderFailure { .. }
            | CoreError::SchemaGuardrailFailure { .. }
            | CoreError::VaultFailure(_)
            | CoreError::StorageFailure(_)
            | CoreError::NotificationFailure(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };

        let body = ApiEnvelope::<()> {
            success: false,
            data: None,
            error: Some(self.0.to_string()),
            meta: EnvelopeMeta {
                timestamp: Utc::now().to_rfc3339(),
            },
        };
        (status, Json(body)).into_response()
    }
}

pub type ApiResult<T> = Result<Json<ApiEnvelope<T>>, ApiError>;
