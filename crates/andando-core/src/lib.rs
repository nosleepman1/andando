//! # `andando-core` — Pure Clean Architecture Domain Layer
//!
//! `andando-core` is the innermost dependency-free layer of the **Andando** Personal AI Agent OS.
//! It contains **zero** HTTP, SQL, filesystem, or third-party SDK dependencies, ensuring that
//! every business rule and safety invariant can be tested deterministically in microseconds.
//!
//! ## Architectural Guarantees
//! - **Strict Inward Dependency Rule**: Outer crates (`andando-db`, `andando-llm`, `andando-coder`,
//!   `andando-devops`, `andando-api`) depend on [`ports`] traits defined here — never the reverse.
//! - **Immutability by Default**: Domain entities such as [`ApprovalRequest`] and [`CronJobSpec`]
//!   transition state by returning new validated instances rather than mutating in place.
//! - **3-Tier Safety Gate**: [`SafetyPolicy`] classifies every autonomous action into
//!   [`AutonomyTier::GreenAuto`], [`AutonomyTier::OrangeApproval`], or [`AutonomyTier::RedRestricted`],
//!   and forbids downgrading destructive operations to `GreenAuto`.
//!
//! ## Quick Example
//!
//! ```rust
//! use andando_core::{ActionKind, ApprovalRequest, ApprovalStatus, AutonomyTier, SafetyPolicy};
//!
//! let policy = SafetyPolicy::new();
//! assert_eq!(policy.evaluate(ActionKind::ReadFeed), AutonomyTier::GreenAuto);
//! assert_eq!(policy.classify_ssh_command("rm -rf /srv/app"), AutonomyTier::RedRestricted);
//!
//! let pending = ApprovalRequest::new_pending(
//!     "Open feature Pull Request",
//!     "fullstack-coder",
//!     ActionKind::OpenGitHubPr,
//!     AutonomyTier::OrangeApproval,
//!     "PR #42: Add NestJS hexagonal billing module",
//! );
//! let approved = pending.approve(Some("Reviewed diff".into()), false).unwrap();
//! assert_eq!(approved.status, ApprovalStatus::Approved);
//! ```

pub mod error;
pub mod models;
pub mod ports;
pub mod safety;

pub use error::{CoreError, CoreResult};
pub use models::*;
pub use ports::*;
pub use safety::{ActionKind, AutonomyTier, SafetyPolicy};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safety_policy_classifies_defaults_and_blocks_red_downgrade() {
        let policy = SafetyPolicy::new();
        assert_eq!(
            policy.evaluate(ActionKind::ReadFeed),
            AutonomyTier::GreenAuto
        );
        assert_eq!(
            policy.evaluate(ActionKind::PublishLinkedIn),
            AutonomyTier::OrangeApproval
        );
        assert_eq!(
            policy.evaluate(ActionKind::SshSystemMutation),
            AutonomyTier::RedRestricted
        );

        let downgrade = policy
            .clone()
            .with_override(ActionKind::DatabaseDestructive, AutonomyTier::GreenAuto);
        assert!(downgrade.is_err());

        let stricter = policy
            .with_override(ActionKind::AuditWebsite, AutonomyTier::OrangeApproval)
            .expect("upgrading green to orange is valid");
        assert_eq!(
            stricter.evaluate(ActionKind::AuditWebsite),
            AutonomyTier::OrangeApproval
        );
    }

    #[test]
    fn ssh_command_classifier_catches_destructive_and_service_commands() {
        let policy = SafetyPolicy::new();
        assert_eq!(
            policy.classify_ssh_command("docker ps --format '{{.Names}}'"),
            AutonomyTier::GreenAuto
        );
        assert_eq!(
            policy.classify_ssh_command("sudo systemctl restart nginx"),
            AutonomyTier::OrangeApproval
        );
        assert_eq!(
            policy.classify_ssh_command("rm -rf /var/www/html"),
            AutonomyTier::RedRestricted
        );
    }

    #[test]
    fn approval_request_enforces_immutability_and_red_double_confirmation() {
        let orange = ApprovalRequest::new_pending(
            "Publish LinkedIn post",
            "tech-content-editor",
            ActionKind::PublishLinkedIn,
            AutonomyTier::OrangeApproval,
            "Post preview...",
        );
        let approved_orange = orange
            .approve(Some("Looks sharp".into()), false)
            .expect("orange approves with single click");
        assert_eq!(orange.status, ApprovalStatus::Pending);
        assert_eq!(approved_orange.status, ApprovalStatus::Approved);
        assert!(approved_orange.approve(None, false).is_err());

        let red = ApprovalRequest::new_pending(
            "Rotate production SSH key",
            "devops-vps-operator",
            ActionKind::SecretRotation,
            AutonomyTier::RedRestricted,
            "Rotate key...",
        );
        assert!(red.approve(Some("ok".into()), true).is_err());
        assert!(red
            .approve(Some("Rotating compromised key".into()), false)
            .is_err());

        let approved_red = red
            .approve(Some("Rotating compromised key on VPS".into()), true)
            .expect("red approves with double confirm + reason");
        assert_eq!(approved_red.status, ApprovalStatus::Approved);
    }

    #[test]
    fn skill_and_cron_validation_reject_invalid_inputs() {
        assert!(SkillDefinition::new(
            "../traversal",
            "Bad",
            "Desc",
            vec![],
            AutonomyTier::GreenAuto,
            "Body"
        )
        .is_err());

        let skill = SkillDefinition::new(
            "clean-architecture",
            "Clean Architecture",
            "Domain-first patterns",
            vec!["architecture".into()],
            AutonomyTier::GreenAuto,
            "# Rules",
        )
        .expect("valid skill");
        assert_eq!(skill.slug, "clean-architecture");

        assert!(CronJobSpec::new(
            "Bad Cron",
            "* * *",
            "architect",
            ActionKind::ReadFeed,
            "Prompt",
            true
        )
        .is_err());

        let job = CronJobSpec::new(
            "Morning Tech Digest",
            "0 0 8 * * *",
            "tech-content-editor",
            ActionKind::ReadFeed,
            "Summarize AI & Rust news",
            true,
        )
        .expect("valid cron");
        let paused = job.with_enabled(false);
        assert!(job.enabled);
        assert!(!paused.enabled);
    }
}
