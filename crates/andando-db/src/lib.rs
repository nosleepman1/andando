//! # `andando-db` — SQLite Persistence & `AES-256-GCM` Encrypted Secret Vault
//!
//! Provides thread-safe embedded SQLite storage ([`SqliteStore`]) implementing all persistence
//! ports from [`andando_core`], alongside authenticated [`Aes256GcmCipher`] encryption for
//! sensitive credentials (LLM API keys, VPS SSH keys, GitHub tokens, and SMTP passwords).
//!
//! ## Security Design
//! - Every secret write generates a fresh cryptographic 96-bit random nonce via `OsRng`.
//! - Ciphertexts carry a 128-bit Galois/Counter Mode authentication tag; any tampering fails
//!   closed with [`andando_core::CoreError::VaultFailure`].
//! - All SQL queries are strictly parameterized (`?1`, `?2`) with WAL mode enabled.
//!
//! ## Example
//!
//! ```rust
//! use andando_core::SecretVaultPort;
//! use andando_db::SqliteStore;
//!
//! let store = SqliteStore::open_in_memory("strong_master_passphrase_minimum_16b").unwrap();
//! let masked = store.put_secret("DEEPSEEK_API_KEY", "sk-live-9876543210fedcba").unwrap();
//! assert_eq!(masked.masked_preview, "sk-••••••••dcba");
//! assert_eq!(
//!     store.get_secret("DEEPSEEK_API_KEY").unwrap().as_deref(),
//!     Some("sk-live-9876543210fedcba")
//! );
//! ```

pub mod crypto;
pub mod storage;

pub use crypto::{mask_secret_preview, Aes256GcmCipher};
pub use storage::SqliteStore;

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use uuid::Uuid;

    use andando_core::{
        ActionKind, ApprovalRepositoryPort, ApprovalRequest, ApprovalStatus, AutonomyTier,
        ChatMessageRecord, ChatSession, ChatSessionRepositoryPort, CronJobSpec, CronRepositoryPort,
        CronRunRecord, CronRunRepositoryPort, DeviceRepositoryPort, McpServerConfig,
        McpServerRepositoryPort, ModelProviderId, PairedDevice, SecretVaultPort, TokenUsageRecord,
        UsageRepositoryPort, WorkflowRunRecord, WorkflowRunRepositoryPort, WorkflowStatus,
        WorkflowStepResult,
    };

    use super::*;

    const TEST_MASTER_KEY: &str = "andando_test_master_secret_32_bytes_minimum!";

    #[test]
    fn aes_256_gcm_cipher_roundtrips_with_unique_nonces_and_rejects_tampering() {
        assert!(Aes256GcmCipher::from_master_secret("short").is_err());

        let cipher =
            Aes256GcmCipher::from_master_secret(TEST_MASTER_KEY).expect("valid master secret");
        let secret = "sk-deepseek-super-secret-production-key-9921";
        let ct1 = cipher.encrypt(secret).expect("encrypt 1");
        let ct2 = cipher.encrypt(secret).expect("encrypt 2");
        assert_ne!(ct1, ct2, "each encryption must use a fresh random nonce");
        assert!(!ct1.contains("deepseek"));

        assert_eq!(cipher.decrypt(&ct1).expect("decrypt 1"), secret);
        assert_eq!(cipher.decrypt(&ct2).expect("decrypt 2"), secret);

        let wrong_cipher =
            Aes256GcmCipher::from_master_secret("different_master_secret_at_least_16_chars")
                .expect("valid second cipher");
        assert!(wrong_cipher.decrypt(&ct1).is_err());
    }

    #[test]
    fn sqlite_vault_stores_encrypted_and_lists_only_masked_previews() {
        let store = SqliteStore::open_in_memory(TEST_MASTER_KEY).expect("in-memory db");
        let masked = store
            .put_secret("deepseek_api_key", "sk-live-1234567890abcdef")
            .expect("store secret");

        assert_eq!(masked.key, "DEEPSEEK_API_KEY");
        assert_eq!(masked.masked_preview, "sk-••••••••cdef");
        assert!(!masked.masked_preview.contains("123456"));

        let listed = store.list_masked_secrets().expect("list secrets");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].masked_preview, "sk-••••••••cdef");

        let decrypted = store
            .get_secret("DEEPSEEK_API_KEY")
            .expect("read secret")
            .expect("present");
        assert_eq!(decrypted, "sk-live-1234567890abcdef");

        assert!(store.delete_secret("DEEPSEEK_API_KEY").expect("delete"));
        assert!(store
            .get_secret("DEEPSEEK_API_KEY")
            .expect("read")
            .is_none());
    }

    #[test]
    fn sqlite_repositories_persist_crons_approvals_usage_and_devices() {
        let store = SqliteStore::open_in_memory(TEST_MASTER_KEY).expect("in-memory db");

        // Crons
        let job = CronJobSpec::new(
            "Website Lead Scan",
            "0 30 7 * * *",
            "growth-prospector",
            ActionKind::AuditWebsite,
            "Audit top 20 local agencies",
            true,
        )
        .expect("cron spec");
        store.save_job(&job).expect("save cron");
        assert_eq!(store.list_jobs().expect("list crons").len(), 1);

        // Approvals
        let pending = ApprovalRequest::new_pending(
            "Send redesign pitch to Acme Corp",
            "growth-prospector",
            ActionKind::SendProspectEmail,
            AutonomyTier::OrangeApproval,
            "Email body...",
        );
        store.save_approval(&pending).expect("save approval");
        let approved = pending
            .approve(Some("Ship it".into()), false)
            .expect("approve");
        store.save_approval(&approved).expect("update approval");
        let loaded = store
            .get_approval(&pending.id)
            .expect("get approval")
            .expect("exists");
        assert_eq!(loaded.status, ApprovalStatus::Approved);

        // Usage ledger
        store
            .record_usage(&TokenUsageRecord {
                id: Uuid::new_v4().to_string(),
                provider: ModelProviderId::DeepSeek,
                model: "deepseek-chat".into(),
                prompt_tokens: 1200,
                completion_tokens: 800,
                cost_usd: 0.0042,
                recorded_at: Utc::now(),
            })
            .expect("record usage");
        let summary = store.summarize_today(2.50).expect("summarize");
        assert_eq!(summary.total_requests_today, 1);
        assert_eq!(summary.total_tokens_today, 2000);
        assert!((summary.today_cost_usd - 0.0042).abs() < 1e-6);

        // Paired mobile devices
        let phone = PairedDevice {
            id: "dev-iphone-1".into(),
            device_name: "Abdallah iPhone".into(),
            platform: "ios-pwa".into(),
            paired_at: Utc::now(),
            revoked: false,
        };
        store.save_device(&phone).expect("save device");
        assert!(store.is_device_active("dev-iphone-1").expect("active"));
        assert!(store.revoke_device("dev-iphone-1").expect("revoke"));
        assert!(!store.is_device_active("dev-iphone-1").expect("revoked"));

        // Cron runs audit history
        let run1 = CronRunRecord::new(
            &job.id,
            &job.name,
            &job.agent_slug,
            ActionKind::AuditWebsite,
            "executed_auto",
            "First run completed.",
            120,
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
        let run2 = CronRunRecord::new(
            &job.id,
            &job.name,
            &job.agent_slug,
            ActionKind::AuditWebsite,
            "queued_for_approval",
            "Second run queued.",
            240,
        );
        store.record_cron_run(&run1).expect("record run1");
        store.record_cron_run(&run2).expect("record run2");
        let runs = store.list_cron_runs(10).expect("list cron runs");
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].id, run2.id);
        assert_eq!(runs[1].id, run1.id);

        // Chat sessions lifecycle
        let session = ChatSession::new("NestJS AWS Pipeline", "fullstack-coder");
        let msg = ChatMessageRecord {
            id: Uuid::new_v4().to_string(),
            role: "user".into(),
            content: "Build ECS pipeline".into(),
            model: None,
            reasoning_content: None,
            tokens: 0,
            cost_usd: 0.0,
            latency_ms: 0,
            workspace_dir: None,
            written_files: Vec::new(),
            created_at: Utc::now(),
        };
        let updated_session = session.with_appended_messages(vec![msg]);
        store
            .save_chat_session(&updated_session)
            .expect("save chat session");
        let summaries = store.list_chat_sessions().expect("list chat sessions");
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].message_count, 1);
        assert!(store
            .get_chat_session(&updated_session.id)
            .expect("get session")
            .is_some());
        assert!(store
            .delete_chat_session(&updated_session.id)
            .expect("delete session"));

        // External MCP servers persistence
        let mcp = McpServerConfig::new(
            "GitHub Remote MCP",
            "https://mcp.example.com/github",
            Some("MCP_GITHUB_PAT".into()),
        )
        .expect("mcp config");
        store.save_mcp_server(&mcp).expect("save mcp");
        assert_eq!(store.list_mcp_servers().expect("list mcp").len(), 1);
        assert!(store.get_mcp_server(&mcp.id).expect("get mcp").is_some());
        assert!(store.delete_mcp_server(&mcp.id).expect("delete mcp"));

        // Workflow runs persistence
        let run = WorkflowRunRecord {
            run_id: Uuid::new_v4().to_string(),
            workflow_id: "clean-arch-feature-factory".into(),
            workflow_name: "Clean-Arch Feature Factory".into(),
            status: WorkflowStatus::Completed,
            user_input: "Add OAuth2 device flow".into(),
            step_results: vec![WorkflowStepResult {
                step_id: "design".into(),
                agent_slug: "architect".into(),
                status: WorkflowStatus::Completed,
                output: "Ports and adapters blueprint ready.".into(),
                provider: "deepseek".into(),
                model: "deepseek-reasoner".into(),
                cost_usd: 0.012,
                tool_traces: Vec::new(),
                approval_id: None,
            }],
            total_cost_usd: 0.012,
            started_at: Utc::now(),
            finished_at: Some(Utc::now()),
        };
        store.save_workflow_run(&run).expect("save workflow run");
        assert_eq!(
            store
                .list_workflow_runs(10)
                .expect("list workflow runs")
                .len(),
            1
        );
        assert!(store
            .get_workflow_run(&run.run_id)
            .expect("get workflow run")
            .is_some());
    }
}
