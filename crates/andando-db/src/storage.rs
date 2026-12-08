use std::path::Path;
use std::sync::Mutex;

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};

use andando_core::{
    ApprovalRepositoryPort, ApprovalRequest, ChatSession, ChatSessionRepositoryPort,
    ChatSessionSummary, CoreError, CoreResult, CronJobSpec, CronRepositoryPort, CronRunRecord,
    CronRunRepositoryPort, DeviceRepositoryPort, MaskedSecret, McpServerConfig,
    McpServerRepositoryPort, MemoryEntry, MemoryRepositoryPort, PairedDevice, SecretVaultPort,
    TokenUsageRecord, UsageRepositoryPort, UsageSummary, WorkflowRunRecord,
    WorkflowRunRepositoryPort,
};

use crate::crypto::{mask_secret_preview, Aes256GcmCipher};

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS secrets_vault (
    secret_key      TEXT PRIMARY KEY NOT NULL,
    ciphertext      TEXT NOT NULL,
    masked_preview  TEXT NOT NULL,
    updated_at      TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS cron_jobs (
    id              TEXT PRIMARY KEY NOT NULL,
    payload_json    TEXT NOT NULL,
    created_at      TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS approval_queue (
    id              TEXT PRIMARY KEY NOT NULL,
    status          TEXT NOT NULL,
    payload_json    TEXT NOT NULL,
    created_at      TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS llm_usage_ledger (
    id              TEXT PRIMARY KEY NOT NULL,
    provider        TEXT NOT NULL,
    model           TEXT NOT NULL,
    prompt_tokens   INTEGER NOT NULL,
    completion_tokens INTEGER NOT NULL,
    cost_usd        REAL NOT NULL,
    recorded_day    TEXT NOT NULL,
    recorded_at     TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS paired_devices (
    id              TEXT PRIMARY KEY NOT NULL,
    device_name     TEXT NOT NULL,
    platform        TEXT NOT NULL,
    paired_at       TEXT NOT NULL,
    revoked         INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS knowledge_memories (
    id              TEXT PRIMARY KEY NOT NULL,
    category        TEXT NOT NULL,
    payload_json    TEXT NOT NULL,
    created_at      TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS cron_runs (
    id              TEXT PRIMARY KEY NOT NULL,
    job_id          TEXT NOT NULL,
    payload_json    TEXT NOT NULL,
    ran_at          TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS chat_sessions (
    id              TEXT PRIMARY KEY NOT NULL,
    title           TEXT NOT NULL,
    agent_slug      TEXT NOT NULL,
    payload_json    TEXT NOT NULL,
    updated_at      TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS mcp_servers (
    id              TEXT PRIMARY KEY NOT NULL,
    name            TEXT NOT NULL,
    payload_json    TEXT NOT NULL,
    created_at      TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS workflow_runs (
    run_id          TEXT PRIMARY KEY NOT NULL,
    workflow_id     TEXT NOT NULL,
    status          TEXT NOT NULL,
    payload_json    TEXT NOT NULL,
    started_at      TEXT NOT NULL
);
"#;

pub struct SqliteStore {
    conn: Mutex<Connection>,
    cipher: Aes256GcmCipher,
}

impl SqliteStore {
    pub fn open(db_path: impl AsRef<Path>, master_secret: &str) -> CoreResult<Self> {
        let cipher = Aes256GcmCipher::from_master_secret(master_secret)?;
        if let Some(parent) = db_path.as_ref().parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    CoreError::StorageFailure(format!("failed to create data directory: {e}"))
                })?;
            }
        }
        let conn = Connection::open(db_path)
            .map_err(|e| CoreError::StorageFailure(format!("sqlite open error: {e}")))?;
        Self::init_connection(conn, cipher)
    }

    pub fn open_in_memory(master_secret: &str) -> CoreResult<Self> {
        let cipher = Aes256GcmCipher::from_master_secret(master_secret)?;
        let conn = Connection::open_in_memory()
            .map_err(|e| CoreError::StorageFailure(format!("sqlite memory open error: {e}")))?;
        Self::init_connection(conn, cipher)
    }

    fn init_connection(conn: Connection, cipher: Aes256GcmCipher) -> CoreResult<Self> {
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")
            .map_err(|e| CoreError::StorageFailure(format!("sqlite pragma error: {e}")))?;
        conn.execute_batch(SCHEMA_SQL)
            .map_err(|e| CoreError::StorageFailure(format!("sqlite schema error: {e}")))?;
        Ok(Self {
            conn: Mutex::new(conn),
            cipher,
        })
    }

    fn lock_conn(&self) -> CoreResult<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| CoreError::StorageFailure("database mutex poisoned".into()))
    }
}

impl SecretVaultPort for SqliteStore {
    fn put_secret(&self, key: &str, plaintext: &str) -> CoreResult<MaskedSecret> {
        let normalized_key = key.trim().to_uppercase();
        if normalized_key.is_empty() {
            return Err(CoreError::Validation("secret key cannot be empty".into()));
        }
        let ciphertext = self.cipher.encrypt(plaintext)?;
        let masked_preview = mask_secret_preview(plaintext);
        let updated_at = Utc::now();

        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO secrets_vault (secret_key, ciphertext, masked_preview, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(secret_key) DO UPDATE SET
                ciphertext = excluded.ciphertext,
                masked_preview = excluded.masked_preview,
                updated_at = excluded.updated_at",
            params![
                normalized_key,
                ciphertext,
                masked_preview,
                updated_at.to_rfc3339()
            ],
        )
        .map_err(|e| CoreError::StorageFailure(format!("vault write error: {e}")))?;

        Ok(MaskedSecret {
            key: normalized_key,
            masked_preview,
            updated_at,
        })
    }

    fn get_secret(&self, key: &str) -> CoreResult<Option<String>> {
        let normalized_key = key.trim().to_uppercase();
        let conn = self.lock_conn()?;
        let encoded: Option<String> = conn
            .query_row(
                "SELECT ciphertext FROM secrets_vault WHERE secret_key = ?1",
                params![normalized_key],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| CoreError::StorageFailure(format!("vault read error: {e}")))?;

        match encoded {
            Some(ct) => Ok(Some(self.cipher.decrypt(&ct)?)),
            None => Ok(None),
        }
    }

    fn list_masked_secrets(&self) -> CoreResult<Vec<MaskedSecret>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT secret_key, masked_preview, updated_at
                 FROM secrets_vault ORDER BY secret_key ASC",
            )
            .map_err(|e| CoreError::StorageFailure(format!("vault list prepare error: {e}")))?;

        let rows = stmt
            .query_map([], |row| {
                let key: String = row.get(0)?;
                let masked_preview: String = row.get(1)?;
                let raw_ts: String = row.get(2)?;
                Ok((key, masked_preview, raw_ts))
            })
            .map_err(|e| CoreError::StorageFailure(format!("vault list query error: {e}")))?;

        let mut items = Vec::new();
        for item in rows {
            let (key, masked_preview, raw_ts) =
                item.map_err(|e| CoreError::StorageFailure(format!("vault row error: {e}")))?;
            let updated_at = DateTime::parse_from_rfc3339(&raw_ts)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now());
            items.push(MaskedSecret {
                key,
                masked_preview,
                updated_at,
            });
        }
        Ok(items)
    }

    fn delete_secret(&self, key: &str) -> CoreResult<bool> {
        let normalized_key = key.trim().to_uppercase();
        let conn = self.lock_conn()?;
        let affected = conn
            .execute(
                "DELETE FROM secrets_vault WHERE secret_key = ?1",
                params![normalized_key],
            )
            .map_err(|e| CoreError::StorageFailure(format!("vault delete error: {e}")))?;
        Ok(affected > 0)
    }
}

impl CronRepositoryPort for SqliteStore {
    fn list_jobs(&self) -> CoreResult<Vec<CronJobSpec>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare("SELECT payload_json FROM cron_jobs ORDER BY created_at DESC")
            .map_err(|e| CoreError::StorageFailure(format!("cron list error: {e}")))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| CoreError::StorageFailure(format!("cron query error: {e}")))?;

        let mut out = Vec::new();
        for row in rows {
            let raw = row.map_err(|e| CoreError::StorageFailure(format!("cron row: {e}")))?;
            let spec: CronJobSpec = serde_json::from_str(&raw)
                .map_err(|e| CoreError::StorageFailure(format!("cron deserialize: {e}")))?;
            out.push(spec);
        }
        Ok(out)
    }

    fn get_job(&self, id: &str) -> CoreResult<Option<CronJobSpec>> {
        let conn = self.lock_conn()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT payload_json FROM cron_jobs WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| CoreError::StorageFailure(format!("cron get error: {e}")))?;

        raw.map(|json| {
            serde_json::from_str(&json)
                .map_err(|e| CoreError::StorageFailure(format!("cron parse error: {e}")))
        })
        .transpose()
    }

    fn save_job(&self, job: &CronJobSpec) -> CoreResult<()> {
        let payload = serde_json::to_string(job)
            .map_err(|e| CoreError::StorageFailure(format!("cron serialize error: {e}")))?;
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO cron_jobs (id, payload_json, created_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET payload_json = excluded.payload_json",
            params![job.id, payload, job.created_at.to_rfc3339()],
        )
        .map_err(|e| CoreError::StorageFailure(format!("cron save error: {e}")))?;
        Ok(())
    }

    fn delete_job(&self, id: &str) -> CoreResult<bool> {
        let conn = self.lock_conn()?;
        let affected = conn
            .execute("DELETE FROM cron_jobs WHERE id = ?1", params![id])
            .map_err(|e| CoreError::StorageFailure(format!("cron delete error: {e}")))?;
        Ok(affected > 0)
    }
}

impl ApprovalRepositoryPort for SqliteStore {
    fn list_approvals(&self) -> CoreResult<Vec<ApprovalRequest>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare("SELECT payload_json FROM approval_queue ORDER BY created_at DESC")
            .map_err(|e| CoreError::StorageFailure(format!("approval list error: {e}")))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| CoreError::StorageFailure(format!("approval query error: {e}")))?;

        let mut out = Vec::new();
        for row in rows {
            let raw = row.map_err(|e| CoreError::StorageFailure(format!("approval row: {e}")))?;
            let item: ApprovalRequest = serde_json::from_str(&raw)
                .map_err(|e| CoreError::StorageFailure(format!("approval parse: {e}")))?;
            out.push(item);
        }
        Ok(out)
    }

    fn get_approval(&self, id: &str) -> CoreResult<Option<ApprovalRequest>> {
        let conn = self.lock_conn()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT payload_json FROM approval_queue WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| CoreError::StorageFailure(format!("approval get error: {e}")))?;

        raw.map(|json| {
            serde_json::from_str(&json)
                .map_err(|e| CoreError::StorageFailure(format!("approval parse: {e}")))
        })
        .transpose()
    }

    fn save_approval(&self, request: &ApprovalRequest) -> CoreResult<()> {
        let payload = serde_json::to_string(request)
            .map_err(|e| CoreError::StorageFailure(format!("approval serialize: {e}")))?;
        let status_str =
            serde_json::to_string(&request.status).unwrap_or_else(|_| "\"pending\"".to_string());
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO approval_queue (id, status, payload_json, created_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET
                status = excluded.status,
                payload_json = excluded.payload_json",
            params![
                request.id,
                status_str,
                payload,
                request.created_at.to_rfc3339()
            ],
        )
        .map_err(|e| CoreError::StorageFailure(format!("approval save error: {e}")))?;
        Ok(())
    }
}

impl UsageRepositoryPort for SqliteStore {
    fn record_usage(&self, record: &TokenUsageRecord) -> CoreResult<()> {
        let day_key = record.recorded_at.format("%Y-%m-%d").to_string();
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO llm_usage_ledger
             (id, provider, model, prompt_tokens, completion_tokens, cost_usd, recorded_day, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                record.id,
                record.provider.as_str(),
                record.model,
                record.prompt_tokens,
                record.completion_tokens,
                record.cost_usd,
                day_key,
                record.recorded_at.to_rfc3339(),
            ],
        )
        .map_err(|e| CoreError::StorageFailure(format!("usage insert error: {e}")))?;
        Ok(())
    }

    fn summarize_today(&self, daily_limit_usd: f64) -> CoreResult<UsageSummary> {
        let today = Utc::now().format("%Y-%m-%d").to_string();
        let conn = self.lock_conn()?;
        let (cost, reqs, tokens): (f64, i64, i64) = conn
            .query_row(
                "SELECT COALESCE(SUM(cost_usd), 0.0),
                        COUNT(*),
                        COALESCE(SUM(prompt_tokens + completion_tokens), 0)
                 FROM llm_usage_ledger WHERE recorded_day = ?1",
                params![today],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .map_err(|e| CoreError::StorageFailure(format!("usage summary error: {e}")))?;

        Ok(UsageSummary {
            today_cost_usd: cost,
            daily_limit_usd,
            total_requests_today: u64::try_from(reqs).unwrap_or(0),
            total_tokens_today: u64::try_from(tokens).unwrap_or(0),
        })
    }
}

impl DeviceRepositoryPort for SqliteStore {
    fn list_devices(&self) -> CoreResult<Vec<PairedDevice>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, device_name, platform, paired_at, revoked
                 FROM paired_devices ORDER BY paired_at DESC",
            )
            .map_err(|e| CoreError::StorageFailure(format!("device list error: {e}")))?;

        let rows = stmt
            .query_map([], |row| {
                let id: String = row.get(0)?;
                let device_name: String = row.get(1)?;
                let platform: String = row.get(2)?;
                let paired_raw: String = row.get(3)?;
                let revoked_int: i64 = row.get(4)?;
                Ok((id, device_name, platform, paired_raw, revoked_int != 0))
            })
            .map_err(|e| CoreError::StorageFailure(format!("device query error: {e}")))?;

        let mut out = Vec::new();
        for row in rows {
            let (id, device_name, platform, paired_raw, revoked) =
                row.map_err(|e| CoreError::StorageFailure(format!("device row error: {e}")))?;
            let paired_at = DateTime::parse_from_rfc3339(&paired_raw)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now());
            out.push(PairedDevice {
                id,
                device_name,
                platform,
                paired_at,
                revoked,
            });
        }
        Ok(out)
    }

    fn save_device(&self, device: &PairedDevice) -> CoreResult<()> {
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO paired_devices (id, device_name, platform, paired_at, revoked)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
                device_name = excluded.device_name,
                revoked = excluded.revoked",
            params![
                device.id,
                device.device_name,
                device.platform,
                device.paired_at.to_rfc3339(),
                i64::from(device.revoked),
            ],
        )
        .map_err(|e| CoreError::StorageFailure(format!("device save error: {e}")))?;
        Ok(())
    }

    fn revoke_device(&self, id: &str) -> CoreResult<bool> {
        let conn = self.lock_conn()?;
        let affected = conn
            .execute(
                "UPDATE paired_devices SET revoked = 1 WHERE id = ?1",
                params![id],
            )
            .map_err(|e| CoreError::StorageFailure(format!("device revoke error: {e}")))?;
        Ok(affected > 0)
    }

    fn is_device_active(&self, id: &str) -> CoreResult<bool> {
        let conn = self.lock_conn()?;
        let revoked: Option<i64> = conn
            .query_row(
                "SELECT revoked FROM paired_devices WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| CoreError::StorageFailure(format!("device active check error: {e}")))?;
        Ok(matches!(revoked, Some(0)))
    }
}

impl MemoryRepositoryPort for SqliteStore {
    fn save_memory(&self, entry: &MemoryEntry) -> CoreResult<()> {
        let payload = serde_json::to_string(entry)
            .map_err(|e| CoreError::StorageFailure(format!("memory serialize error: {e}")))?;
        let cat = serde_json::to_string(&entry.category).unwrap_or_else(|_| "\"note\"".into());
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO knowledge_memories (id, category, payload_json, created_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET
                category = excluded.category,
                payload_json = excluded.payload_json",
            params![entry.id, cat, payload, entry.created_at.to_rfc3339()],
        )
        .map_err(|e| CoreError::StorageFailure(format!("memory save error: {e}")))?;
        Ok(())
    }

    fn list_memories(&self) -> CoreResult<Vec<MemoryEntry>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare("SELECT payload_json FROM knowledge_memories ORDER BY created_at DESC")
            .map_err(|e| CoreError::StorageFailure(format!("memory list error: {e}")))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| CoreError::StorageFailure(format!("memory query error: {e}")))?;

        let mut out = Vec::new();
        for row in rows {
            let raw = row.map_err(|e| CoreError::StorageFailure(format!("memory row: {e}")))?;
            let entry: MemoryEntry = serde_json::from_str(&raw)
                .map_err(|e| CoreError::StorageFailure(format!("memory parse: {e}")))?;
            out.push(entry);
        }
        Ok(out)
    }

    fn delete_memory(&self, id: &str) -> CoreResult<bool> {
        let conn = self.lock_conn()?;
        let affected = conn
            .execute("DELETE FROM knowledge_memories WHERE id = ?1", params![id])
            .map_err(|e| CoreError::StorageFailure(format!("memory delete error: {e}")))?;
        Ok(affected > 0)
    }
}

impl CronRunRepositoryPort for SqliteStore {
    fn record_cron_run(&self, run: &CronRunRecord) -> CoreResult<()> {
        let payload = serde_json::to_string(run)
            .map_err(|e| CoreError::StorageFailure(format!("cron run serialize error: {e}")))?;
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO cron_runs (id, job_id, payload_json, ran_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![run.id, run.job_id, payload, run.ran_at.to_rfc3339()],
        )
        .map_err(|e| CoreError::StorageFailure(format!("cron run insert error: {e}")))?;
        Ok(())
    }

    fn list_cron_runs(&self, limit: usize) -> CoreResult<Vec<CronRunRecord>> {
        let bounded = i64::try_from(limit.clamp(1, 200)).unwrap_or(50);
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare("SELECT payload_json FROM cron_runs ORDER BY ran_at DESC LIMIT ?1")
            .map_err(|e| CoreError::StorageFailure(format!("cron runs prepare error: {e}")))?;
        let rows = stmt
            .query_map(params![bounded], |row| row.get::<_, String>(0))
            .map_err(|e| CoreError::StorageFailure(format!("cron runs query error: {e}")))?;

        let mut out = Vec::new();
        for row in rows {
            let raw = row.map_err(|e| CoreError::StorageFailure(format!("cron run row: {e}")))?;
            let item: CronRunRecord = serde_json::from_str(&raw)
                .map_err(|e| CoreError::StorageFailure(format!("cron run parse: {e}")))?;
            out.push(item);
        }
        Ok(out)
    }
}

impl ChatSessionRepositoryPort for SqliteStore {
    fn list_chat_sessions(&self) -> CoreResult<Vec<ChatSessionSummary>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare("SELECT payload_json FROM chat_sessions ORDER BY updated_at DESC LIMIT 100")
            .map_err(|e| CoreError::StorageFailure(format!("chat sessions prepare error: {e}")))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| CoreError::StorageFailure(format!("chat sessions query error: {e}")))?;

        let mut out = Vec::new();
        for row in rows {
            let raw =
                row.map_err(|e| CoreError::StorageFailure(format!("chat session row: {e}")))?;
            let session: ChatSession = serde_json::from_str(&raw)
                .map_err(|e| CoreError::StorageFailure(format!("chat session parse: {e}")))?;
            out.push(ChatSessionSummary {
                id: session.id,
                title: session.title,
                agent_slug: session.agent_slug,
                message_count: session.messages.len(),
                updated_at: session.updated_at,
            });
        }
        Ok(out)
    }

    fn get_chat_session(&self, id: &str) -> CoreResult<Option<ChatSession>> {
        let conn = self.lock_conn()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT payload_json FROM chat_sessions WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| CoreError::StorageFailure(format!("chat session get error: {e}")))?;

        raw.map(|json| {
            serde_json::from_str(&json)
                .map_err(|e| CoreError::StorageFailure(format!("chat session parse: {e}")))
        })
        .transpose()
    }

    fn save_chat_session(&self, session: &ChatSession) -> CoreResult<()> {
        let payload = serde_json::to_string(session)
            .map_err(|e| CoreError::StorageFailure(format!("chat session serialize: {e}")))?;
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO chat_sessions (id, title, agent_slug, payload_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                agent_slug = excluded.agent_slug,
                payload_json = excluded.payload_json,
                updated_at = excluded.updated_at",
            params![
                session.id,
                session.title,
                session.agent_slug,
                payload,
                session.updated_at.to_rfc3339()
            ],
        )
        .map_err(|e| CoreError::StorageFailure(format!("chat session save error: {e}")))?;
        Ok(())
    }

    fn delete_chat_session(&self, id: &str) -> CoreResult<bool> {
        let conn = self.lock_conn()?;
        let affected = conn
            .execute("DELETE FROM chat_sessions WHERE id = ?1", params![id])
            .map_err(|e| CoreError::StorageFailure(format!("chat session delete error: {e}")))?;
        Ok(affected > 0)
    }
}

impl McpServerRepositoryPort for SqliteStore {
    fn list_mcp_servers(&self) -> CoreResult<Vec<McpServerConfig>> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare("SELECT payload_json FROM mcp_servers ORDER BY created_at DESC")
            .map_err(|e| CoreError::StorageFailure(format!("mcp list prepare error: {e}")))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| CoreError::StorageFailure(format!("mcp list query error: {e}")))?;

        let mut out = Vec::new();
        for row in rows {
            let raw = row.map_err(|e| CoreError::StorageFailure(format!("mcp row error: {e}")))?;
            let cfg: McpServerConfig = serde_json::from_str(&raw)
                .map_err(|e| CoreError::StorageFailure(format!("mcp parse error: {e}")))?;
            out.push(cfg);
        }
        Ok(out)
    }

    fn get_mcp_server(&self, id: &str) -> CoreResult<Option<McpServerConfig>> {
        let conn = self.lock_conn()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT payload_json FROM mcp_servers WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| CoreError::StorageFailure(format!("mcp get error: {e}")))?;

        raw.map(|json| {
            serde_json::from_str(&json)
                .map_err(|e| CoreError::StorageFailure(format!("mcp parse error: {e}")))
        })
        .transpose()
    }

    fn save_mcp_server(&self, server: &McpServerConfig) -> CoreResult<()> {
        let payload = serde_json::to_string(server)
            .map_err(|e| CoreError::StorageFailure(format!("mcp serialize error: {e}")))?;
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO mcp_servers (id, name, payload_json, created_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                payload_json = excluded.payload_json",
            params![
                server.id,
                server.name,
                payload,
                server.created_at.to_rfc3339()
            ],
        )
        .map_err(|e| CoreError::StorageFailure(format!("mcp save error: {e}")))?;
        Ok(())
    }

    fn delete_mcp_server(&self, id: &str) -> CoreResult<bool> {
        let conn = self.lock_conn()?;
        let affected = conn
            .execute("DELETE FROM mcp_servers WHERE id = ?1", params![id])
            .map_err(|e| CoreError::StorageFailure(format!("mcp delete error: {e}")))?;
        Ok(affected > 0)
    }
}

impl WorkflowRunRepositoryPort for SqliteStore {
    fn list_workflow_runs(&self, limit: usize) -> CoreResult<Vec<WorkflowRunRecord>> {
        let conn = self.lock_conn()?;
        let capped = i64::try_from(limit.max(1)).unwrap_or(50);
        let mut stmt = conn
            .prepare("SELECT payload_json FROM workflow_runs ORDER BY started_at DESC LIMIT ?1")
            .map_err(|e| {
                CoreError::StorageFailure(format!("workflow run list prepare error: {e}"))
            })?;
        let rows = stmt
            .query_map(params![capped], |row| row.get::<_, String>(0))
            .map_err(|e| {
                CoreError::StorageFailure(format!("workflow run list query error: {e}"))
            })?;

        let mut out = Vec::new();
        for row in rows {
            let raw =
                row.map_err(|e| CoreError::StorageFailure(format!("workflow run row error: {e}")))?;
            let rec: WorkflowRunRecord = serde_json::from_str(&raw)
                .map_err(|e| CoreError::StorageFailure(format!("workflow run parse error: {e}")))?;
            out.push(rec);
        }
        Ok(out)
    }

    fn get_workflow_run(&self, run_id: &str) -> CoreResult<Option<WorkflowRunRecord>> {
        let conn = self.lock_conn()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT payload_json FROM workflow_runs WHERE run_id = ?1",
                params![run_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| CoreError::StorageFailure(format!("workflow run get error: {e}")))?;

        raw.map(|json| {
            serde_json::from_str(&json)
                .map_err(|e| CoreError::StorageFailure(format!("workflow run parse error: {e}")))
        })
        .transpose()
    }

    fn save_workflow_run(&self, record: &WorkflowRunRecord) -> CoreResult<()> {
        let payload = serde_json::to_string(record)
            .map_err(|e| CoreError::StorageFailure(format!("workflow run serialize error: {e}")))?;
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO workflow_runs (run_id, workflow_id, status, payload_json, started_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(run_id) DO UPDATE SET
                workflow_id = excluded.workflow_id,
                status = excluded.status,
                payload_json = excluded.payload_json",
            params![
                record.run_id,
                record.workflow_id,
                record.status.as_str(),
                payload,
                record.started_at.to_rfc3339()
            ],
        )
        .map_err(|e| CoreError::StorageFailure(format!("workflow run save error: {e}")))?;
        Ok(())
    }
}
