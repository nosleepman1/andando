use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use andando_core::{AgentProfile, CoreError, CoreResult, SkillDefinition, SkillRegistryPort};

use crate::parser::{parse_agent_markdown, parse_skill_markdown, render_skill_markdown};

pub struct FileSystemSkillRegistry {
    skills_dir: PathBuf,
    agents_dir: PathBuf,
}

impl FileSystemSkillRegistry {
    pub fn new(skills_dir: impl AsRef<Path>, agents_dir: impl AsRef<Path>) -> CoreResult<Self> {
        let skills_dir = skills_dir.as_ref().to_path_buf();
        let agents_dir = agents_dir.as_ref().to_path_buf();
        std::fs::create_dir_all(&skills_dir).map_err(|e| {
            CoreError::StorageFailure(format!("failed to initialize skills dir: {e}"))
        })?;
        std::fs::create_dir_all(&agents_dir).map_err(|e| {
            CoreError::StorageFailure(format!("failed to initialize agents dir: {e}"))
        })?;
        Ok(Self {
            skills_dir,
            agents_dir,
        })
    }

    /// Composes a complete system prompt combining the agent persona and its active ECC skills.
    pub fn compose_agent_prompt(
        &self,
        agent_slug: &str,
        extra_skill_slugs: &[String],
    ) -> CoreResult<(AgentProfile, Vec<String>, String)> {
        let agent = self
            .get_agent(agent_slug)?
            .ok_or_else(|| CoreError::NotFound(format!("agent '{agent_slug}' not found")))?;

        let mut ordered_slugs = Vec::new();
        let mut seen = BTreeSet::new();
        for slug in agent.skill_slugs.iter().chain(extra_skill_slugs.iter()) {
            let clean = slug.trim().to_lowercase();
            if !clean.is_empty() && seen.insert(clean.clone()) {
                ordered_slugs.push(clean);
            }
        }

        let mut prompt = String::with_capacity(2048);
        prompt.push_str(&format!(
            "# AGENT PERSONA: {} ({})\n{}\n",
            agent.name, agent.role, agent.system_directive
        ));

        let mut applied = Vec::new();
        for slug in ordered_slugs {
            if let Some(skill) = self.get_skill(&slug)? {
                prompt.push_str(&format!(
                    "\n---\n## ACTIVE SKILL: {} (`{}`)\n{}\n",
                    skill.name, skill.slug, skill.instructions_markdown
                ));
                applied.push(skill.slug);
            }
        }

        Ok((agent, applied, prompt))
    }
}

impl SkillRegistryPort for FileSystemSkillRegistry {
    fn list_skills(&self) -> CoreResult<Vec<SkillDefinition>> {
        let entries = std::fs::read_dir(&self.skills_dir).map_err(|e| {
            CoreError::StorageFailure(format!("failed to read skills directory: {e}"))
        })?;

        let mut skills = Vec::new();
        for entry in entries {
            let entry =
                entry.map_err(|e| CoreError::StorageFailure(format!("dir entry error: {e}")))?;
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(slug) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let skill_file = path.join("SKILL.md");
            if skill_file.is_file() {
                let raw = std::fs::read_to_string(&skill_file).map_err(|e| {
                    CoreError::StorageFailure(format!("failed reading {skill_file:?}: {e}"))
                })?;
                skills.push(parse_skill_markdown(slug, &raw)?);
            }
        }
        skills.sort_by(|a, b| a.slug.cmp(&b.slug));
        Ok(skills)
    }

    fn get_skill(&self, slug: &str) -> CoreResult<Option<SkillDefinition>> {
        let clean = slug.trim().to_lowercase();
        if clean.is_empty() || clean.contains("..") || clean.contains('/') || clean.contains('\\') {
            return Err(CoreError::Validation("invalid skill slug".into()));
        }
        let skill_file = self.skills_dir.join(&clean).join("SKILL.md");
        if !skill_file.is_file() {
            return Ok(None);
        }
        let raw = std::fs::read_to_string(&skill_file).map_err(|e| {
            CoreError::StorageFailure(format!("failed reading skill '{clean}': {e}"))
        })?;
        Ok(Some(parse_skill_markdown(&clean, &raw)?))
    }

    fn upsert_skill(&self, skill: &SkillDefinition) -> CoreResult<()> {
        let validated = SkillDefinition::new(
            &skill.slug,
            &skill.name,
            &skill.description,
            skill.tags.clone(),
            skill.default_tier,
            &skill.instructions_markdown,
        )?;
        let rendered = render_skill_markdown(&validated)?;
        let folder = self.skills_dir.join(&validated.slug);
        std::fs::create_dir_all(&folder)
            .map_err(|e| CoreError::StorageFailure(format!("failed creating skill folder: {e}")))?;
        std::fs::write(folder.join("SKILL.md"), rendered)
            .map_err(|e| CoreError::StorageFailure(format!("failed writing SKILL.md: {e}")))?;
        Ok(())
    }

    fn list_agents(&self) -> CoreResult<Vec<AgentProfile>> {
        let entries = std::fs::read_dir(&self.agents_dir).map_err(|e| {
            CoreError::StorageFailure(format!("failed to read agents directory: {e}"))
        })?;

        let mut agents = Vec::new();
        for entry in entries {
            let entry =
                entry.map_err(|e| CoreError::StorageFailure(format!("dir entry error: {e}")))?;
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("md") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let raw = std::fs::read_to_string(&path)
                .map_err(|e| CoreError::StorageFailure(format!("failed reading {path:?}: {e}")))?;
            agents.push(parse_agent_markdown(stem, &raw)?);
        }
        agents.sort_by(|a, b| a.slug.cmp(&b.slug));
        Ok(agents)
    }

    fn get_agent(&self, slug: &str) -> CoreResult<Option<AgentProfile>> {
        let clean = slug.trim().to_lowercase();
        if clean.is_empty() || clean.contains("..") || clean.contains('/') || clean.contains('\\') {
            return Err(CoreError::Validation("invalid agent slug".into()));
        }
        let file = self.agents_dir.join(format!("{clean}.md"));
        if !file.is_file() {
            return Ok(None);
        }
        let raw = std::fs::read_to_string(&file).map_err(|e| {
            CoreError::StorageFailure(format!("failed reading agent '{clean}': {e}"))
        })?;
        Ok(Some(parse_agent_markdown(&clean, &raw)?))
    }
}
