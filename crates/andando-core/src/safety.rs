use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};

/// Three-tier autonomy policy governing every autonomous or scheduled action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutonomyTier {
    /// Safe read-only monitoring, local analysis, drafts, and self-addressed email digests.
    GreenAuto,
    /// Outbound publishing, client outreach, job applications, PR creation, or service restarts.
    OrangeApproval,
    /// Destructive infrastructure, database mutations, or secret rotations requiring double confirm.
    RedRestricted,
}

/// High-level categories of actions performed by Andando agents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    ReadFeed,
    AuditWebsite,
    SshReadDiagnostic,
    SendSelfEmailReport,
    DraftContent,
    GenerateCodeDraft,
    PublishLinkedIn,
    SendProspectEmail,
    SubmitJobApplication,
    OpenGitHubPr,
    SshRestartService,
    SshSystemMutation,
    DatabaseDestructive,
    SecretRotation,
}

impl ActionKind {
    #[must_use]
    pub const fn default_tier(self) -> AutonomyTier {
        match self {
            Self::ReadFeed
            | Self::AuditWebsite
            | Self::SshReadDiagnostic
            | Self::SendSelfEmailReport
            | Self::DraftContent
            | Self::GenerateCodeDraft => AutonomyTier::GreenAuto,

            Self::PublishLinkedIn
            | Self::SendProspectEmail
            | Self::SubmitJobApplication
            | Self::OpenGitHubPr
            | Self::SshRestartService => AutonomyTier::OrangeApproval,

            Self::SshSystemMutation | Self::DatabaseDestructive | Self::SecretRotation => {
                AutonomyTier::RedRestricted
            }
        }
    }
}

/// Immutable policy evaluator with optional per-action user overrides.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SafetyPolicy {
    overrides: BTreeMap<ActionKind, AutonomyTier>,
}

impl SafetyPolicy {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a new `SafetyPolicy` with an updated tier override (never downgrading Red actions to Green).
    pub fn with_override(self, action: ActionKind, tier: AutonomyTier) -> CoreResult<Self> {
        if action.default_tier() == AutonomyTier::RedRestricted && tier == AutonomyTier::GreenAuto {
            return Err(CoreError::Forbidden(format!(
                "restricted action {action:?} cannot be downgraded to green_auto"
            )));
        }
        let mut next_overrides = self.overrides;
        next_overrides.insert(action, tier);
        Ok(Self {
            overrides: next_overrides,
        })
    }

    #[must_use]
    pub fn evaluate(&self, action: ActionKind) -> AutonomyTier {
        self.overrides
            .get(&action)
            .copied()
            .unwrap_or_else(|| action.default_tier())
    }

    /// Evaluates raw SSH command text to detect dangerous operations even if misclassified.
    #[must_use]
    pub fn classify_ssh_command(&self, command: &str) -> AutonomyTier {
        let normalized = command.trim().to_lowercase();
        let red_markers = [
            "rm -rf",
            "mkfs",
            "dd if=",
            "shutdown",
            "reboot",
            "ufw disable",
            "iptables -f",
            "drop table",
            "drop database",
            "truncate ",
            "chmod 777",
        ];
        if red_markers.iter().any(|m| normalized.contains(m)) {
            return AutonomyTier::RedRestricted;
        }

        let orange_markers = [
            "systemctl restart",
            "systemctl stop",
            "docker restart",
            "docker compose up",
            "docker compose down",
            "git push",
            "apt install",
            "apt upgrade",
        ];
        if orange_markers.iter().any(|m| normalized.contains(m)) {
            return AutonomyTier::OrangeApproval;
        }

        self.evaluate(ActionKind::SshReadDiagnostic)
    }
}
