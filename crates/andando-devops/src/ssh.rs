//! Pure-Rust SSHv2 VPS diagnostic & maintenance operator gated by 3-tier [`SafetyPolicy`].

use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use russh::client;
use russh::keys::{
    decode_secret_key, parse_public_key_base64, PrivateKeyWithHashAlg, PublicKeyOrCertificate,
};
use russh::{ChannelMsg, Disconnect, Preferred};
use serde::{Deserialize, Serialize};
use tracing::info;

use andando_core::{
    ActionKind, ApprovalRepositoryPort, ApprovalRequest, ApprovalStatus, AutonomyTier, CoreError,
    CoreResult, SafetyPolicy, SecretVaultPort,
};

const MAX_SSH_OUTPUT_CHARS: usize = 8_000;

/// Curated, read-only Linux diagnostic playbooks safe for immediate `GreenAuto` execution.
///
/// # Example
///
/// ```rust
/// use andando_devops::VpsPlaybook;
///
/// assert!(VpsPlaybook::DockerContainers.command().starts_with("docker ps"));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VpsPlaybook {
    /// Uptime, memory usage (`free -m`), and filesystem disk capacity (`df -h`).
    SystemOverview,
    /// Running Docker containers with status and exposed ports.
    DockerContainers,
    /// Systemd active state for `nginx`.
    NginxStatus,
    /// Last 25 error-priority systemd journal entries (`--no-pager`).
    RecentJournalErrors,
}

impl VpsPlaybook {
    /// Returns the fixed, non-destructive shell command associated with this playbook.
    #[must_use]
    pub const fn command(self) -> &'static str {
        match self {
            Self::SystemOverview => "uptime && free -m && df -h",
            Self::DockerContainers => {
                "docker ps --format 'table {{.Names}}\\t{{.Status}}\\t{{.Ports}}'"
            }
            Self::NginxStatus => "systemctl is-active nginx",
            Self::RecentJournalErrors => "journalctl -p err -n 25 --no-pager",
        }
    }
}

/// Connection parameters resolved in memory from the encrypted vault or environment.
#[derive(Debug, Clone)]
pub struct SshTargetConfig {
    /// Remote VPS hostname or IPv4/IPv6 address.
    pub host: String,
    /// Remote SSH port (defaults to `22`).
    pub port: u16,
    /// Login username (defaults to `root` or `ubuntu`).
    pub username: String,
    /// PEM / OpenSSH private key decrypted exclusively in memory.
    pub private_key_pem: String,
    /// Optional pinned OpenSSH host public key (`ssh-ed25519 AAAA...`) for strict MITM protection.
    pub expected_host_key: Option<String>,
}

/// Raw stdout, stderr, and exit status captured from an SSH `exec` channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshExecOutput {
    /// Remote process exit code (`0` indicates success).
    pub exit_code: i32,
    /// Bounded UTF-8 standard output.
    pub stdout: String,
    /// Bounded UTF-8 standard error.
    pub stderr: String,
}

/// Outcome returned when submitting a playbook or custom SSH command to [`VpsSshOperator`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum VpsCommandOutcome {
    /// Command passed `GreenAuto` checks and executed directly on the VPS.
    ExecutedAuto {
        /// Executed command string.
        command: String,
        /// Remote exit status code.
        exit_code: i32,
        /// Captured stdout.
        stdout: String,
        /// Captured stderr.
        stderr: String,
    },
    /// Command requires human confirmation (`OrangeApproval` or `RedRestricted`) and was queued.
    QueuedForApproval {
        /// Identifier of the persisted [`ApprovalRequest`].
        approval_id: String,
        /// Evaluated safety tier (`orange_approval` or `red_restricted`).
        tier: AutonomyTier,
        /// Command parked awaiting approval.
        command: String,
    },
}

/// Clean Architecture outbound port abstracting SSHv2 wire execution for testability.
#[async_trait]
pub trait SshTransportPort: Send + Sync {
    /// Connects, authenticates via public-key cryptography, executes `command`, and disconnects.
    async fn exec_remote(
        &self,
        target: &SshTargetConfig,
        command: &str,
    ) -> CoreResult<SshExecOutput>;
}

struct PinnedClientHandler {
    expected_host_key: Option<String>,
}

impl client::Handler for PinnedClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let Some(ref pinned_raw) = self.expected_host_key else {
            return Ok(true);
        };
        let b64_part = pinned_raw
            .split_whitespace()
            .nth(1)
            .unwrap_or(pinned_raw.as_str());
        let Ok(expected_pk) = parse_public_key_base64(b64_part) else {
            return Ok(false);
        };
        match server_public_key {
            PublicKeyOrCertificate::PublicKey {
                key: actual,
                hash_alg: _,
            } => Ok(actual == &expected_pk),
            PublicKeyOrCertificate::Certificate(_) => Ok(false),
        }
    }
}

/// Production pure-Rust SSHv2 transport powered by `russh` + `ring` (zero OpenSSL C dependency).
#[derive(Default)]
pub struct RusshTransport;

impl RusshTransport {
    /// Constructs a new [`RusshTransport`].
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

#[async_trait]
impl SshTransportPort for RusshTransport {
    async fn exec_remote(
        &self,
        target: &SshTargetConfig,
        command: &str,
    ) -> CoreResult<SshExecOutput> {
        let key_pair = decode_secret_key(&target.private_key_pem, None)
            .map_err(|e| CoreError::VaultFailure(format!("invalid VPS_SSH_PRIVATE_KEY: {e}")))?;

        let client_cfg = Arc::new(client::Config {
            inactivity_timeout: Some(Duration::from_secs(20)),
            preferred: Preferred {
                kex: Cow::Owned(vec![
                    russh::kex::CURVE25519_PRE_RFC_8731,
                    russh::kex::EXTENSION_SUPPORT_AS_CLIENT,
                ]),
                ..Preferred::default()
            },
            ..client::Config::default()
        });

        let handler = PinnedClientHandler {
            expected_host_key: target.expected_host_key.clone(),
        };

        let mut session = tokio::time::timeout(
            Duration::from_secs(15),
            client::connect(client_cfg, (target.host.as_str(), target.port), handler),
        )
        .await
        .map_err(|_| CoreError::ProviderFailure {
            provider: "vps-ssh".into(),
            reason: format!(
                "SSH connection to {}:{} timed out",
                target.host, target.port
            ),
        })?
        .map_err(|e| CoreError::ProviderFailure {
            provider: "vps-ssh".into(),
            reason: format!("SSH connect failed: {e}"),
        })?;

        let rsa_hash = session
            .best_supported_rsa_hash()
            .await
            .map_err(|e| CoreError::ProviderFailure {
                provider: "vps-ssh".into(),
                reason: format!("RSA hash negotiation error: {e}"),
            })?
            .flatten();

        let auth_res = session
            .authenticate_publickey(
                &target.username,
                PrivateKeyWithHashAlg::new(Arc::new(key_pair), rsa_hash),
            )
            .await
            .map_err(|e| CoreError::Unauthorized(format!("SSH publickey auth error: {e}")))?;

        if !auth_res.success() {
            return Err(CoreError::Unauthorized(
                "VPS SSH public-key authentication rejected".into(),
            ));
        }

        let mut channel =
            session
                .channel_open_session()
                .await
                .map_err(|e| CoreError::ProviderFailure {
                    provider: "vps-ssh".into(),
                    reason: format!("SSH channel open error: {e}"),
                })?;

        channel
            .exec(true, command)
            .await
            .map_err(|e| CoreError::ProviderFailure {
                provider: "vps-ssh".into(),
                reason: format!("SSH exec error: {e}"),
            })?;

        let mut stdout_bytes = Vec::new();
        let mut stderr_bytes = Vec::new();
        let mut exit_code: i32 = 0;

        while let Some(msg) = channel.wait().await {
            match msg {
                ChannelMsg::Data { ref data } => stdout_bytes.extend_from_slice(data),
                ChannelMsg::ExtendedData { ref data, ext: 1 } => {
                    stderr_bytes.extend_from_slice(data);
                }
                ChannelMsg::ExitStatus { exit_status } => {
                    exit_code = i32::try_from(exit_status).unwrap_or(1);
                }
                _ => {}
            }
        }

        let _ = session
            .disconnect(Disconnect::ByApplication, "andando done", "en")
            .await;

        Ok(SshExecOutput {
            exit_code,
            stdout: bound_utf8(&stdout_bytes, MAX_SSH_OUTPUT_CHARS),
            stderr: bound_utf8(&stderr_bytes, MAX_SSH_OUTPUT_CHARS),
        })
    }
}

/// High-level VPS SSH operator enforcing 3-tier command safety and approval gating.
pub struct VpsSshOperator {
    vault: Arc<dyn SecretVaultPort>,
    approvals: Arc<dyn ApprovalRepositoryPort>,
    transport: Arc<dyn SshTransportPort>,
    policy: SafetyPolicy,
}

impl VpsSshOperator {
    /// Creates a new [`VpsSshOperator`].
    #[must_use]
    pub fn new(
        vault: Arc<dyn SecretVaultPort>,
        approvals: Arc<dyn ApprovalRepositoryPort>,
        transport: Arc<dyn SshTransportPort>,
        policy: SafetyPolicy,
    ) -> Self {
        Self {
            vault,
            approvals,
            transport,
            policy,
        }
    }

    /// Executes one of the curated read-only [`VpsPlaybook`] diagnostics (`GreenAuto`).
    pub async fn run_playbook(&self, playbook: VpsPlaybook) -> CoreResult<VpsCommandOutcome> {
        let target = self.resolve_target()?;
        let cmd = playbook.command();
        info!(playbook = ?playbook, host = %target.host, "running read-only VPS SSH playbook");
        let out = self.transport.exec_remote(&target, cmd).await?;
        Ok(VpsCommandOutcome::ExecutedAuto {
            command: cmd.to_string(),
            exit_code: out.exit_code,
            stdout: out.stdout,
            stderr: out.stderr,
        })
    }

    /// Classifies an arbitrary SSH command and either executes it (`GreenAuto`) or queues it.
    ///
    /// Defense-in-depth: any custom command containing shell chaining/redirection metacharacters
    /// (`;`, `&&`, `||`, `` ` ``, `$(`, `>`, `|`) is promoted to at least `OrangeApproval` so a
    /// write mutation can never piggyback on a benign prefix.
    pub async fn submit_command(&self, raw_command: &str) -> CoreResult<VpsCommandOutcome> {
        let cleaned = raw_command.trim();
        if cleaned.is_empty() {
            return Err(CoreError::Validation("SSH command cannot be empty".into()));
        }

        let base_tier = self.policy.classify_ssh_command(cleaned);
        let tier = if base_tier == AutonomyTier::GreenAuto && contains_shell_chaining(cleaned) {
            AutonomyTier::OrangeApproval
        } else {
            base_tier
        };

        match tier {
            AutonomyTier::GreenAuto => {
                let target = self.resolve_target()?;
                let out = self.transport.exec_remote(&target, cleaned).await?;
                Ok(VpsCommandOutcome::ExecutedAuto {
                    command: cleaned.to_string(),
                    exit_code: out.exit_code,
                    stdout: out.stdout,
                    stderr: out.stderr,
                })
            }
            AutonomyTier::OrangeApproval | AutonomyTier::RedRestricted => {
                let action_kind = if tier == AutonomyTier::RedRestricted {
                    ActionKind::SshSystemMutation
                } else {
                    ActionKind::SshRestartService
                };
                let pending = ApprovalRequest::new_pending(
                    format!("VPS SSH: {cleaned}"),
                    "devops-vps-operator",
                    action_kind,
                    tier,
                    cleaned.to_string(),
                );
                let approval_id = pending.id.clone();
                self.approvals.save_approval(&pending)?;
                Ok(VpsCommandOutcome::QueuedForApproval {
                    approval_id,
                    tier,
                    command: cleaned.to_string(),
                })
            }
        }
    }

    /// Executes a previously queued SSH [`ApprovalRequest`] after verifying it was approved.
    pub async fn execute_approved_command(
        &self,
        approval_id: &str,
    ) -> CoreResult<VpsCommandOutcome> {
        let req = self
            .approvals
            .get_approval(approval_id)?
            .ok_or_else(|| CoreError::NotFound(format!("approval '{approval_id}' not found")))?;

        if req.status != ApprovalStatus::Approved {
            return Err(CoreError::Forbidden(
                "SSH command cannot execute until ApprovalRequest status is approved".into(),
            ));
        }

        let target = self.resolve_target()?;
        let out = self
            .transport
            .exec_remote(&target, &req.payload_preview)
            .await?;

        Ok(VpsCommandOutcome::ExecutedAuto {
            command: req.payload_preview,
            exit_code: out.exit_code,
            stdout: out.stdout,
            stderr: out.stderr,
        })
    }

    fn resolve_target(&self) -> CoreResult<SshTargetConfig> {
        let host = self.read_secret_or_env("VPS_SSH_HOST").ok_or_else(|| {
            CoreError::Validation("VPS_SSH_HOST is not configured in Vault".into())
        })?;
        let port = self
            .read_secret_or_env("VPS_SSH_PORT")
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(22);
        let username = self
            .read_secret_or_env("VPS_SSH_USER")
            .unwrap_or_else(|| "root".to_string());
        let private_key_pem = self
            .read_secret_or_env("VPS_SSH_PRIVATE_KEY")
            .ok_or_else(|| {
                CoreError::Validation("VPS_SSH_PRIVATE_KEY is not configured in Vault".into())
            })?;
        let expected_host_key = self.read_secret_or_env("VPS_SSH_HOST_PUBLIC_KEY");

        Ok(SshTargetConfig {
            host,
            port,
            username,
            private_key_pem,
            expected_host_key,
        })
    }

    fn read_secret_or_env(&self, key: &str) -> Option<String> {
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

fn contains_shell_chaining(cmd: &str) -> bool {
    [";", "&&", "||", "`", "$(", ">", "|"]
        .iter()
        .any(|tok| cmd.contains(tok))
}

fn bound_utf8(bytes: &[u8], max_chars: usize) -> String {
    let text = String::from_utf8_lossy(bytes);
    let count = text.chars().count();
    if count <= max_chars {
        text.into_owned()
    } else {
        text.chars().skip(count - max_chars).collect()
    }
}
