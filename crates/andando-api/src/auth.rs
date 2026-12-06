use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::extract::{Request, State};
use axum::http::header::AUTHORIZATION;
use axum::middleware::Next;
use axum::response::Response;
use chrono::Utc;
use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use rand::distributions::Alphanumeric;
use rand::{thread_rng, Rng};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use andando_core::{CoreError, CoreResult, DeviceRepositoryPort, PairedDevice, ServerMode};

use crate::envelope::ApiError;
use crate::state::SharedState;

const PAIRING_TTL_SECS: u64 = 300;
const JWT_EXPIRY_DAYS: i64 = 90;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceClaims {
    pub sub: String,
    pub name: String,
    pub exp: usize,
}

pub struct PairingManager {
    jwt_secret: Vec<u8>,
    pending_codes: Mutex<HashMap<String, Instant>>,
}

impl PairingManager {
    pub fn new(jwt_secret: &str) -> CoreResult<Self> {
        if jwt_secret.trim().len() < 16 {
            return Err(CoreError::Validation(
                "JWT signing secret must be at least 16 characters".into(),
            ));
        }
        Ok(Self {
            jwt_secret: jwt_secret.trim().as_bytes().to_vec(),
            pending_codes: Mutex::new(HashMap::new()),
        })
    }

    pub fn issue_pairing_code(&self) -> CoreResult<(String, u64)> {
        let code: String = thread_rng()
            .sample_iter(&Alphanumeric)
            .take(8)
            .map(char::from)
            .collect::<String>()
            .to_uppercase();

        let mut guard = self
            .pending_codes
            .lock()
            .map_err(|_| CoreError::StorageFailure("pairing lock poisoned".into()))?;

        let now = Instant::now();
        guard.retain(|_, exp| *exp > now);
        guard.insert(code.clone(), now + Duration::from_secs(PAIRING_TTL_SECS));
        Ok((code, PAIRING_TTL_SECS))
    }

    pub fn exchange_code_for_jwt(
        &self,
        code: &str,
        device_name: &str,
        platform: &str,
        device_repo: &dyn DeviceRepositoryPort,
    ) -> CoreResult<(String, PairedDevice)> {
        let clean_code = code.trim().to_uppercase();
        let valid = {
            let mut guard = self
                .pending_codes
                .lock()
                .map_err(|_| CoreError::StorageFailure("pairing lock poisoned".into()))?;
            let now = Instant::now();
            guard.retain(|_, exp| *exp > now);
            guard.remove(&clean_code).is_some()
        };

        if !valid {
            return Err(CoreError::Unauthorized(
                "invalid or expired one-time pairing code".into(),
            ));
        }

        let device = PairedDevice {
            id: Uuid::new_v4().to_string(),
            device_name: device_name.trim().to_string(),
            platform: platform.trim().to_string(),
            paired_at: Utc::now(),
            revoked: false,
        };
        device_repo.save_device(&device)?;

        let exp = (Utc::now() + chrono::Duration::days(JWT_EXPIRY_DAYS)).timestamp();
        let claims = DeviceClaims {
            sub: device.id.clone(),
            name: device.device_name.clone(),
            exp: usize::try_from(exp).unwrap_or(usize::MAX),
        };

        let token = encode(
            &Header::new(Algorithm::HS256),
            &claims,
            &EncodingKey::from_secret(&self.jwt_secret),
        )
        .map_err(|e| CoreError::VaultFailure(format!("JWT signing error: {e}")))?;

        Ok((token, device))
    }

    pub fn verify_token(
        &self,
        token: &str,
        device_repo: &dyn DeviceRepositoryPort,
    ) -> CoreResult<DeviceClaims> {
        let data = decode::<DeviceClaims>(
            token,
            &DecodingKey::from_secret(&self.jwt_secret),
            &Validation::new(Algorithm::HS256),
        )
        .map_err(|_| CoreError::Unauthorized("invalid or expired device JWT".into()))?;

        if !device_repo.is_device_active(&data.claims.sub)? {
            return Err(CoreError::Unauthorized(
                "paired device has been revoked".into(),
            ));
        }
        Ok(data.claims)
    }

    /// Constant-time check used to authenticate local VPS CLI admin bootstrap (`X-Andando-Admin-Key`).
    #[must_use]
    pub fn verify_admin_secret(&self, candidate: &str) -> bool {
        let a = self.jwt_secret.as_slice();
        let b = candidate.trim().as_bytes();
        if a.len() != b.len() || a.is_empty() {
            return false;
        }
        a.iter()
            .zip(b.iter())
            .fold(0_u8, |acc, (x, y)| acc | (x ^ y))
            == 0
    }
}

fn extract_query_token(query: Option<&str>) -> Option<&str> {
    query?.split('&').find_map(|pair| {
        let token = pair.strip_prefix("token=")?;
        let trimmed = token.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    })
}

pub async fn require_auth_on_remote_vps(
    State(state): State<SharedState>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let path = request.uri().path();
    let is_public = path == "/api/v1/health" || path == "/api/v1/auth/pair/exchange";

    if is_public {
        return Ok(next.run(request).await);
    }

    if path == "/api/v1/auth/pair/init" {
        if let Some(admin_key) = request
            .headers()
            .get("x-andando-admin-key")
            .and_then(|v| v.to_str().ok())
        {
            if state.pairing.verify_admin_secret(admin_key) {
                return Ok(next.run(request).await);
            }
            return Err(ApiError(CoreError::Unauthorized(
                "invalid X-Andando-Admin-Key header".into(),
            )));
        }
    }

    let bearer = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "));

    let ws_query_token = if path == "/api/v1/ws" {
        extract_query_token(request.uri().query())
    } else {
        None
    };

    let provided_token = bearer.or(ws_query_token);

    match (state.mode, provided_token) {
        (ServerMode::Local, None) => Ok(next.run(request).await),
        (_, Some(token)) => {
            state
                .pairing
                .verify_token(token, state.store.as_ref())
                .map_err(ApiError)?;
            Ok(next.run(request).await)
        }
        (ServerMode::RemoteVps, None) => Err(ApiError(CoreError::Unauthorized(
            "Bearer device JWT required when running in remote_vps mode".into(),
        ))),
    }
}
