import React, { useState } from "react";
import type { AutonomyTier, SkillDefinition } from "../types";

interface SkillsViewProps {
  readonly skills: readonly SkillDefinition[];
  readonly onSaveSkill: (skill: SkillDefinition) => Promise<void>;
}

export function SkillsView({ skills, onSaveSkill }: SkillsViewProps): React.ReactElement {
  const [selectedSlug, setSelectedSlug] = useState<string>(skills[0]?.slug ?? "");
  const active = skills.find((s) => s.slug === selectedSlug) ?? skills[0] ?? null;

  const [slug, setSlug] = useState<string>(active?.slug ?? "custom-skill");
  const [name, setName] = useState<string>(active?.name ?? "Custom Skill");
  const [description, setDescription] = useState<string>(active?.description ?? "");
  const [tier, setTier] = useState<AutonomyTier>(active?.default_tier ?? "green_auto");
  const [markdown, setMarkdown] = useState<string>(
    active?.instructions_markdown ?? "# Rules\n"
  );
  const [savedNotice, setSavedNotice] = useState<string | null>(null);

  const selectSkill = (skill: SkillDefinition): void => {
    setSelectedSlug(skill.slug);
    setSlug(skill.slug);
    setName(skill.name);
    setDescription(skill.description);
    setTier(skill.default_tier);
    setMarkdown(skill.instructions_markdown);
    setSavedNotice(null);
  };

  const handleSave = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault();
    await onSaveSkill({
      slug,
      name,
      description,
      tags: active?.tags ?? ["custom"],
      default_tier: tier,
      instructions_markdown: markdown,
    });
    setSavedNotice(`Saved skills/${slug}/SKILL.md live — zero Rust recompile required.`);
  };

  return (
    <div className="andando-grid-sidebar">
      <aside className="andando-card andando-stack">
        <h3>ECC Skill Packs ({skills.length})</h3>
        {skills.map((skill) => (
          <button
            key={skill.slug}
            type="button"
            onClick={() => selectSkill(skill)}
            className={`andando-list-btn ${
              skill.slug === slug ? "andando-list-btn-active" : ""
            }`}
          >
            <strong>{skill.name}</strong>
            <span className="andando-subtle">{skill.slug}</span>
          </button>
        ))}
      </aside>

      <form className="andando-card andando-stack" onSubmit={handleSave}>
        <h3>Live SKILL.md Studio</h3>
        <div className="andando-grid-2">
          <label className="andando-field">
            <span>Skill Slug</span>
            <input value={slug} onChange={(e) => setSlug(e.target.value)} required />
          </label>
          <label className="andando-field">
            <span>Display Name</span>
            <input value={name} onChange={(e) => setName(e.target.value)} required />
          </label>
        </div>

        <div className="andando-grid-2">
          <label className="andando-field">
            <span>Description</span>
            <input
              value={description}
              onChange={(e) => setDescription(e.target.value)}
              required
            />
          </label>
          <label className="andando-field">
            <span>Default Autonomy Tier</span>
            <select
              value={tier}
              onChange={(e) => setTier(e.target.value as AutonomyTier)}
            >
              <option value="green_auto">Green Auto</option>
              <option value="orange_approval">Orange Approval</option>
              <option value="red_restricted">Red Restricted</option>
            </select>
          </label>
        </div>

        <label className="andando-field">
          <span>Markdown Architectural Instructions</span>
          <textarea
            rows={12}
            value={markdown}
            onChange={(e) => setMarkdown(e.target.value)}
            required
          />
        </label>

        <div className="andando-row-between">
          <span className="andando-subtle">{savedNotice ?? "Hot-reloaded on disk"}</span>
          <button type="submit" className="andando-btn andando-btn-primary">
            Save SKILL.md
          </button>
        </div>
      </form>
    </div>
  );
}
