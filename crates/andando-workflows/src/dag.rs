//! Deterministic DAG validation, Kahn topological wave layering, and prompt template rendering.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use andando_core::{CoreError, CoreResult, WorkflowSpec, WorkflowStepSpec};

/// Validates structural integrity and acyclicity of a [`WorkflowSpec`].
pub fn validate_workflow_spec(spec: &WorkflowSpec) -> CoreResult<()> {
    if spec.id.trim().is_empty() {
        return Err(CoreError::Validation(
            "workflow id must not be empty".into(),
        ));
    }
    if spec.name.trim().is_empty() {
        return Err(CoreError::Validation(
            "workflow name must not be empty".into(),
        ));
    }
    if spec.steps.is_empty() {
        return Err(CoreError::Validation(
            "workflow must define at least one step".into(),
        ));
    }

    for step in &spec.steps {
        if step.agent_slug.trim().is_empty() {
            return Err(CoreError::Validation(format!(
                "workflow step '{}' must declare an agent_slug",
                step.step_id
            )));
        }
        if step.prompt_template.trim().is_empty() {
            return Err(CoreError::Validation(format!(
                "workflow step '{}' must declare a non-empty prompt_template",
                step.step_id
            )));
        }
    }

    let _layers = topological_layers(&spec.steps)?;
    Ok(())
}

/// Groups [`WorkflowStepSpec`] nodes into parallel execution waves using Kahn's topological sort.
///
/// Steps within the same layer have zero unmet dependencies on each other and can be executed
/// concurrently once all preceding layers finish.
pub fn topological_layers<'a>(
    steps: &'a [WorkflowStepSpec],
) -> CoreResult<Vec<Vec<&'a WorkflowStepSpec>>> {
    if steps.is_empty() {
        return Err(CoreError::Validation(
            "cannot schedule an empty workflow DAG".into(),
        ));
    }

    let mut step_map: BTreeMap<&str, &'a WorkflowStepSpec> = BTreeMap::new();
    let mut order_index: BTreeMap<&str, usize> = BTreeMap::new();
    for (idx, step) in steps.iter().enumerate() {
        let id = step.step_id.trim();
        if id.is_empty() {
            return Err(CoreError::Validation(
                "workflow step_id must not be empty".into(),
            ));
        }
        if step_map.insert(id, step).is_some() {
            return Err(CoreError::Validation(format!(
                "duplicate workflow step_id '{id}'"
            )));
        }
        order_index.insert(id, idx);
    }

    let mut in_degree: BTreeMap<&str, usize> = BTreeMap::new();
    let mut dependents: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for step in steps {
        let id = step.step_id.trim();
        in_degree.entry(id).or_insert(0);
        dependents.entry(id).or_default();

        let mut unique_deps = BTreeSet::new();
        for dep in &step.depends_on {
            let dep_id = dep.trim();
            if dep_id == id {
                return Err(CoreError::Validation(format!(
                    "workflow step '{id}' cannot depend on itself"
                )));
            }
            if !step_map.contains_key(dep_id) {
                return Err(CoreError::Validation(format!(
                    "workflow step '{id}' depends on unknown step '{dep_id}'"
                )));
            }
            if unique_deps.insert(dep_id) {
                dependents.entry(dep_id).or_default().push(id);
                if let Some(deg) = in_degree.get_mut(id) {
                    *deg += 1;
                }
            }
        }
    }

    let mut ready: VecDeque<&str> = in_degree
        .iter()
        .filter_map(|(&id, &deg)| if deg == 0 { Some(id) } else { None })
        .collect();

    let mut layers: Vec<Vec<&'a WorkflowStepSpec>> = Vec::new();
    let mut visited_count = 0usize;

    while !ready.is_empty() {
        let mut current_wave_ids: Vec<&str> = ready.drain(..).collect();
        current_wave_ids.sort_by_key(|id| order_index.get(id).copied().unwrap_or(usize::MAX));

        let mut wave_steps = Vec::with_capacity(current_wave_ids.len());
        let mut next_ready = Vec::new();

        for id in current_wave_ids {
            visited_count += 1;
            if let Some(&step) = step_map.get(id) {
                wave_steps.push(step);
            }
            if let Some(children) = dependents.get(id) {
                for &child in children {
                    if let Some(deg) = in_degree.get_mut(child) {
                        *deg -= 1;
                        if *deg == 0 {
                            next_ready.push(child);
                        }
                    }
                }
            }
        }

        layers.push(wave_steps);
        for id in next_ready {
            ready.push_back(id);
        }
    }

    if visited_count != steps.len() {
        return Err(CoreError::Validation(
            "workflow DAG contains a dependency cycle".into(),
        ));
    }

    Ok(layers)
}

/// Expands `{{input}}` and `{{prev.<step_id>}}` placeholders in a workflow step prompt.
#[must_use]
pub fn render_step_prompt(
    template: &str,
    user_input: &str,
    previous_outputs: &BTreeMap<String, String>,
) -> String {
    let mut rendered = template.replace("{{input}}", user_input);
    for (step_id, output) in previous_outputs {
        let placeholder = format!("{{{{prev.{step_id}}}}}");
        rendered = rendered.replace(&placeholder, output);
    }
    rendered
}
