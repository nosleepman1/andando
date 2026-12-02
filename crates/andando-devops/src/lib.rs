//! # `andando-devops` — Pure-Rust SSHv2 VPS Operator & GitHub Automation
//!
//! Delivers Phase 2's infrastructure and repository automation capabilities while upholding
//! Andando's strict 3-tier autonomy boundaries:
//!
//! - **Guarded VPS SSH ([`VpsSshOperator`])**: Uses pure-Rust `russh` + `ring` (zero OpenSSL C
//!   dependency), decrypts SSH private keys exclusively in RAM from [`andando_core::SecretVaultPort`],
//!   runs curated read-only [`VpsPlaybook`] diagnostics immediately (`GreenAuto`), and intercepts
//!   any service-restart, chained, or destructive command into the persistent approval queue.
//! - **GitHub REST v3 ([`GitHubConnector`])**: Inspects repository health, open Pull Requests,
//!   and recent GitHub Actions CI runs (`GreenAuto`), and gates Pull Request creation through
//!   1-click `OrangeApproval`.
//!
//! ## Example
//!
//! ```rust
//! use andando_devops::{validate_github_slug, VpsPlaybook};
//!
//! assert_eq!(VpsPlaybook::NginxStatus.command(), "systemctl is-active nginx");
//! assert!(validate_github_slug("owner", "nosleepman1").is_ok());
//! ```

pub mod github;
pub mod ssh;

pub use github::{
    validate_github_slug, GitHubConnector, GitHubPullRequestSummary, GitHubRepoDashboard,
    GitHubWorkflowRunSummary, PullRequestProposal,
};
pub use ssh::{
    RusshTransport, SshExecOutput, SshTargetConfig, SshTransportPort, VpsCommandOutcome,
    VpsPlaybook, VpsSshOperator,
};

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use async_trait::async_trait;
    use axum::routing::get;
    use axum::{Json, Router};
    use serde_json::json;
    use tokio::net::TcpListener;

    use andando_core::{
        ApprovalRepositoryPort, AutonomyTier, CoreResult, SafetyPolicy, SecretVaultPort,
    };
    use andando_db::SqliteStore;

    use super::*;

    struct MockSshTransport;

    #[async_trait]
    impl SshTransportPort for MockSshTransport {
        async fn exec_remote(
            &self,
            target: &SshTargetConfig,
            command: &str,
        ) -> CoreResult<SshExecOutput> {
            Ok(SshExecOutput {
                exit_code: 0,
                stdout: format!("[{}@{}] ran: {command}", target.username, target.host),
                stderr: String::new(),
            })
        }
    }

    #[tokio::test]
    async fn ssh_operator_executes_green_playbooks_blocks_chained_smuggling_and_runs_approved_ops()
    {
        let store = Arc::new(
            SqliteStore::open_in_memory("devops_ssh_test_master_key_32_bytes!").expect("db"),
        );
        store
            .put_secret("VPS_SSH_HOST", "203.0.113.42")
            .expect("host");
        store.put_secret("VPS_SSH_USER", "ubuntu").expect("user");
        store
            .put_secret("VPS_SSH_PRIVATE_KEY", "-----BEGIN OPENSSH PRIVATE KEY-----")
            .expect("key");

        let operator = VpsSshOperator::new(
            store.clone(),
            store.clone(),
            Arc::new(MockSshTransport),
            SafetyPolicy::new(),
        );

        // 1. Read-only playbook executes immediately
        let diag = operator
            .run_playbook(VpsPlaybook::DockerContainers)
            .await
            .expect("playbook");
        assert!(matches!(
            diag,
            VpsCommandOutcome::ExecutedAuto { exit_code: 0, .. }
        ));

        // 2. Shell-chained command (`uptime; whoami`) is promoted to OrangeApproval!
        let chained = operator
            .submit_command("uptime; whoami")
            .await
            .expect("chained");
        let approval_id = match chained {
            VpsCommandOutcome::QueuedForApproval {
                approval_id,
                tier: AutonomyTier::OrangeApproval,
                ..
            } => approval_id,
            other => panic!("expected OrangeApproval queue, got {other:?}"),
        };

        // 3. Cannot execute before human approval
        assert!(operator
            .execute_approved_command(&approval_id)
            .await
            .is_err());

        // 4. Approve in store -> execution now succeeds!
        let pending = store
            .get_approval(&approval_id)
            .expect("get")
            .expect("exists");
        let approved = pending
            .approve(Some("Verified safe".into()), false)
            .expect("approve");
        store.save_approval(&approved).expect("save");

        let ran = operator
            .execute_approved_command(&approval_id)
            .await
            .expect("approved ssh exec");
        assert!(matches!(ran, VpsCommandOutcome::ExecutedAuto { .. }));

        // 5. Destructive command (`rm -rf`) is classified RedRestricted
        let red = operator
            .submit_command("rm -rf /var/lib/postgresql")
            .await
            .expect("red");
        assert!(matches!(
            red,
            VpsCommandOutcome::QueuedForApproval {
                tier: AutonomyTier::RedRestricted,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn github_connector_fetches_dashboard_and_enforces_orange_approval_before_opening_pr() {
        let mock_gh = Router::new()
            .route(
                "/repos/nosleepman1/andando",
                get(|| async {
                    Json(json!({
                        "full_name": "nosleepman1/andando",
                        "description": "Rust AI Agent OS",
                        "default_branch": "main",
                        "stargazers_count": 42,
                        "open_issues_count": 1
                    }))
                }),
            )
            .route(
                "/repos/nosleepman1/andando/pulls",
                get(|| async {
                    Json(json!([{
                        "number": 7,
                        "title": "feat: add AdonisJS skill",
                        "state": "open",
                        "html_url": "https://github.com/nosleepman1/andando/pull/7",
                        "head": { "ref": "feat/adonis" },
                        "base": { "ref": "main" }
                    }]))
                })
                .post(|| async {
                    Json(json!({
                        "number": 8,
                        "title": "feat(devops): native russh operator",
                        "state": "open",
                        "html_url": "https://github.com/nosleepman1/andando/pull/8"
                    }))
                }),
            )
            .route(
                "/repos/nosleepman1/andando/actions/runs",
                get(|| async {
                    Json(json!({
                        "workflow_runs": [{
                            "id": 9001,
                            "name": "Andando CI",
                            "status": "completed",
                            "conclusion": "success",
                            "html_url": "https://github.com/nosleepman1/andando/actions/runs/9001"
                        }]
                    }))
                }),
            );

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, mock_gh).await;
        });

        let store = Arc::new(
            SqliteStore::open_in_memory("devops_gh_test_master_key_32_bytes!!").expect("db"),
        );
        store
            .put_secret("GITHUB_TOKEN", "gho_test_secret_token_123456")
            .expect("token");

        let gh = GitHubConnector::new(store.clone(), store.clone(), format!("http://{addr}"))
            .expect("gh connector");

        let dashboard = gh
            .get_repo_dashboard("nosleepman1", "andando")
            .await
            .expect("dashboard");
        assert_eq!(dashboard.stars, 42);
        assert_eq!(dashboard.open_prs.len(), 1);
        assert_eq!(
            dashboard.recent_runs[0].conclusion.as_deref(),
            Some("success")
        );

        let proposal = PullRequestProposal {
            owner: "nosleepman1".into(),
            repo: "andando".into(),
            title: "feat(devops): native russh operator".into(),
            head_branch: "feat/devops".into(),
            base_branch: "main".into(),
            body: "Full Clean Architecture DevOps module.".into(),
        };
        let queued = gh.propose_pull_request(&proposal).expect("propose pr");
        assert!(gh.execute_approved_pull_request(&queued.id).await.is_err());

        let approved = queued
            .approve(Some("Ship PR".into()), false)
            .expect("approve");
        store.save_approval(&approved).expect("save");

        let created = gh
            .execute_approved_pull_request(&queued.id)
            .await
            .expect("create approved pr");
        assert_eq!(created.number, 8);
    }
}
