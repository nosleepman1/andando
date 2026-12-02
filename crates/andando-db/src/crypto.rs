use aes_gcm::aead::{Aead, KeyInit, OsRng};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use rand::RngCore;
use sha2::{Digest, Sha256};

use andando_core::{CoreError, CoreResult};

const NONCE_LEN: usize = 12;
const MIN_MASTER_SECRET_LEN: usize = 16;

#[derive(Clone)]
pub struct Aes256GcmCipher {
    key_bytes: [u8; 32],
}

impl Aes256GcmCipher {
    pub fn from_master_secret(master_secret: &str) -> CoreResult<Self> {
        let trimmed = master_secret.trim();
        if trimmed.len() < MIN_MASTER_SECRET_LEN {
            return Err(CoreError::VaultFailure(format!(
                "master secret must be at least {MIN_MASTER_SECRET_LEN} characters"
            )));
        }
        let mut hasher = Sha256::new();
        hasher.update(b"andando-vault-v1:");
        hasher.update(trimmed.as_bytes());
        let digest = hasher.finalize();
        let mut key_bytes = [0u8; 32];
        key_bytes.copy_from_slice(&digest);
        Ok(Self { key_bytes })
    }

    pub fn encrypt(&self, plaintext: &str) -> CoreResult<String> {
        if plaintext.is_empty() {
            return Err(CoreError::Validation(
                "secret value cannot be empty".to_string(),
            ));
        }
        let cipher = Aes256Gcm::new_from_slice(&self.key_bytes)
            .map_err(|e| CoreError::VaultFailure(format!("cipher init error: {e}")))?;

        let mut nonce_bytes = [0u8; NONCE_LEN];
        OsRng.fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);

        let ciphertext = cipher
            .encrypt(nonce, plaintext.as_bytes())
            .map_err(|_| CoreError::VaultFailure("AES-256-GCM encryption failed".into()))?;

        let mut payload = Vec::with_capacity(NONCE_LEN + ciphertext.len());
        payload.extend_from_slice(&nonce_bytes);
        payload.extend_from_slice(&ciphertext);
        Ok(BASE64.encode(payload))
    }

    pub fn decrypt(&self, encoded_payload: &str) -> CoreResult<String> {
        let raw = BASE64
            .decode(encoded_payload)
            .map_err(|_| CoreError::VaultFailure("invalid base64 vault payload".into()))?;
        if raw.len() <= NONCE_LEN {
            return Err(CoreError::VaultFailure("truncated vault payload".into()));
        }

        let (nonce_bytes, ciphertext) = raw.split_at(NONCE_LEN);
        let cipher = Aes256Gcm::new_from_slice(&self.key_bytes)
            .map_err(|e| CoreError::VaultFailure(format!("cipher init error: {e}")))?;
        let nonce = Nonce::from_slice(nonce_bytes);

        let plaintext = cipher.decrypt(nonce, ciphertext).map_err(|_| {
            CoreError::VaultFailure("AES-256-GCM authentication or decryption failed".into())
        })?;

        String::from_utf8(plaintext)
            .map_err(|_| CoreError::VaultFailure("decrypted secret is not valid UTF-8".into()))
    }
}

/// Produces a redacted preview (`sk-****9f2a`) safe for UI display.
#[must_use]
pub fn mask_secret_preview(plaintext: &str) -> String {
    let chars: Vec<char> = plaintext.chars().collect();
    if chars.len() <= 8 {
        return "••••••••".to_string();
    }
    let prefix: String = chars.iter().take(3).collect();
    let suffix: String = chars.iter().skip(chars.len().saturating_sub(4)).collect();
    format!("{prefix}••••••••{suffix}")
}
