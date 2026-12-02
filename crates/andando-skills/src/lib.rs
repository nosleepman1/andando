//! # `andando-skills` — Dynamic ECC-Compatible `SKILL.md` & `AGENT.md` Engine
//!
//! Separates Andando's compiled Rust runtime from domain knowledge by loading hot-editable
//! Markdown + YAML frontmatter packs (`skills/<slug>/SKILL.md` and `agents/<slug>.md`) modeled
//! after **Everything Claude Code (ECC)**.
//!
//! Changes saved from the Desktop or Mobile UI immediately update the `SKILL.md` files on disk
//! and take effect on the very next agent execution without recompiling Rust.
//!
//! ## Example
//!
//! ```rust
//! use andando_skills::parse_skill_markdown;
//!
//! let md = "---\nname: Rust Axum\ndescription: Clean API handlers\ntags: [rust]\n---\n# Rules\nAvoid unwrap.";
//! let skill = parse_skill_markdown("rust-axum", md).unwrap();
//! assert_eq!(skill.name, "Rust Axum");
//! ```

pub mod parser;
pub mod registry;

pub use parser::{parse_agent_markdown, parse_skill_markdown, render_skill_markdown};
pub use registry::FileSystemSkillRegistry;

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use uuid::Uuid;

    use andando_core::{AutonomyTier, SkillDefinition, SkillRegistryPort};

    use super::*;

    fn workspace_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("workspace root")
            .to_path_buf()
    }

    #[test]
    fn loads_all_bundled_workspace_skills_and_agents_and_composes_prompt() {
        let root = workspace_root();
        let registry = FileSystemSkillRegistry::new(root.join("skills"), root.join("agents"))
            .expect("registry");

        let skills = registry.list_skills().expect("list skills");
        assert!(
            skills.len() >= 11,
            "expected at least 11 starter skills, found {}",
            skills.len()
        );

        let agents = registry.list_agents().expect("list agents");
        assert!(
            agents.len() >= 6,
            "expected at least 6 starter agents, found {}",
            agents.len()
        );

        let (agent, applied, prompt) = registry
            .compose_agent_prompt("fullstack-coder", &["security-review".to_string()])
            .expect("compose prompt");
        assert_eq!(agent.slug, "fullstack-coder");
        assert!(applied.contains(&"laravel-clean-arch".to_string()));
        assert!(applied.contains(&"nestjs-patterns".to_string()));
        assert!(applied.contains(&"adonisjs-patterns".to_string()));
        assert!(applied.contains(&"springboot-enterprise".to_string()));
        assert!(applied.contains(&"rust-axum-clean".to_string()));
        assert!(applied.contains(&"security-review".to_string()));
        assert!(prompt.contains("ACTIVE SKILL: Laravel Clean Architecture"));
    }

    #[test]
    fn hot_upserts_custom_skill_and_roundtrips_yaml_frontmatter() {
        let temp_root = std::env::temp_dir().join(format!("andando-skills-{}", Uuid::new_v4()));
        let registry =
            FileSystemSkillRegistry::new(temp_root.join("skills"), temp_root.join("agents"))
                .expect("temp registry");

        let custom = SkillDefinition::new(
            "custom-graphql",
            "Custom GraphQL Federation",
            "Federation rules",
            vec!["graphql".into()],
            AutonomyTier::GreenAuto,
            "# GraphQL Rules\nUse DataLoader to avoid N+1.",
        )
        .expect("valid custom skill");

        registry.upsert_skill(&custom).expect("save skill");
        let reloaded = registry
            .get_skill("custom-graphql")
            .expect("read")
            .expect("exists");
        assert_eq!(reloaded, custom);

        let _ = std::fs::remove_dir_all(temp_root);
    }
}
