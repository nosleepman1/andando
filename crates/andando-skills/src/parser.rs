use serde::{Deserialize, Serialize};

use andando_core::{
    AgentProfile, AutonomyTier, CoreError, CoreResult, SkillDefinition, TaskIntent,
};

#[derive(Debug, Serialize, Deserialize)]
struct SkillFrontmatter {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default = "default_green_tier")]
    default_tier: AutonomyTier,
}

const fn default_green_tier() -> AutonomyTier {
    AutonomyTier::GreenAuto
}

#[derive(Debug, Serialize, Deserialize)]
struct AgentFrontmatter {
    name: String,
    role: String,
    default_intent: TaskIntent,
    #[serde(default)]
    skills: Vec<String>,
}

fn split_frontmatter(raw: &str) -> CoreResult<(&str, &str)> {
    let normalized = raw.trim_start_matches('\u{feff}');
    let rest = normalized
        .strip_prefix("---\n")
        .or_else(|| normalized.strip_prefix("---\r\n"))
        .ok_or_else(|| {
            CoreError::Validation("markdown file must start with YAML frontmatter '---'".into())
        })?;

    if let Some(idx) = rest.find("\n---\n") {
        let yaml = &rest[..idx];
        let body = &rest[idx + "\n---\n".len()..];
        return Ok((yaml, body.trim()));
    }
    if let Some(idx) = rest.find("\r\n---\r\n") {
        let yaml = &rest[..idx];
        let body = &rest[idx + "\r\n---\r\n".len()..];
        return Ok((yaml, body.trim()));
    }

    Err(CoreError::Validation(
        "closing YAML frontmatter delimiter '---' not found".into(),
    ))
}

pub fn parse_skill_markdown(slug: &str, raw: &str) -> CoreResult<SkillDefinition> {
    let (yaml_part, body) = split_frontmatter(raw)?;
    let fm: SkillFrontmatter = serde_yaml::from_str(yaml_part)
        .map_err(|e| CoreError::Validation(format!("invalid SKILL.md YAML ({slug}): {e}")))?;

    SkillDefinition::new(
        slug,
        fm.name,
        fm.description,
        fm.tags,
        fm.default_tier,
        body,
    )
}

pub fn render_skill_markdown(skill: &SkillDefinition) -> CoreResult<String> {
    let fm = SkillFrontmatter {
        name: skill.name.clone(),
        description: skill.description.clone(),
        tags: skill.tags.clone(),
        default_tier: skill.default_tier,
    };
    let yaml = serde_yaml::to_string(&fm)
        .map_err(|e| CoreError::Validation(format!("failed to serialize skill YAML: {e}")))?;
    Ok(format!(
        "---\n{}---\n\n{}\n",
        yaml,
        skill.instructions_markdown.trim()
    ))
}

pub fn parse_agent_markdown(slug: &str, raw: &str) -> CoreResult<AgentProfile> {
    let (yaml_part, body) = split_frontmatter(raw)?;
    let fm: AgentFrontmatter = serde_yaml::from_str(yaml_part)
        .map_err(|e| CoreError::Validation(format!("invalid AGENT.md YAML ({slug}): {e}")))?;

    if body.is_empty() {
        return Err(CoreError::Validation(format!(
            "agent '{slug}' directive body cannot be empty"
        )));
    }

    Ok(AgentProfile {
        slug: slug.trim().to_lowercase(),
        name: fm.name.trim().to_string(),
        role: fm.role.trim().to_string(),
        default_intent: fm.default_intent,
        skill_slugs: fm.skills,
        system_directive: body.to_string(),
    })
}
