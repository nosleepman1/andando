use serde_json::Value;

use andando_core::{CoreError, CoreResult};

/// Wraps system instructions with deterministic DeepSeek/Gemini guidance rules.
#[must_use]
pub fn build_guided_system_prompt(base_system: &str, expect_json: bool) -> String {
    let mut guided = String::with_capacity(base_system.len() + 320);
    guided.push_str(base_system.trim());
    guided.push_str(
        "\n\n[ANDANDO EXECUTION DISCIPLINE]\n\
         - Follow Clean Architecture, immutable data structures, and OWASP security rules.\n\
         - Never invent credentials, unverified URLs, or placeholder stubs.\n",
    );
    if expect_json {
        guided.push_str(
            "- OUTPUT FORMAT CONTRACT: Return ONLY a single valid JSON object or array. \
             Do NOT wrap in prose explanations outside the JSON structure.\n",
        );
    }
    guided
}

/// Strips optional `<think>...</think>` blocks (DeepSeek R1) and markdown code fences, then validates JSON.
pub fn extract_clean_json(raw: &str) -> CoreResult<Value> {
    let without_think = strip_think_block(raw).trim();
    let unfenced = strip_markdown_fence(without_think).trim();

    if let Ok(val) = serde_json::from_str::<Value>(unfenced) {
        return Ok(val);
    }

    if let Some(sliced) = slice_outer_json_bounds(unfenced) {
        if let Ok(val) = serde_json::from_str::<Value>(sliced) {
            return Ok(val);
        }
    }

    let err_detail = serde_json::from_str::<Value>(unfenced)
        .err()
        .map(|e| e.to_string())
        .unwrap_or_else(|| "no valid JSON object or array found".to_string());

    Err(CoreError::Validation(format!(
        "invalid JSON output: {err_detail}"
    )))
}

#[must_use]
pub fn build_json_repair_prompt(
    original_user_prompt: &str,
    bad_output: &str,
    error: &str,
) -> String {
    format!(
        "{original_user_prompt}\n\n\
         [JSON SELF-CORRECTION REQUIRED]\n\
         Your previous output failed strict JSON validation with error: {error}\n\
         Previous invalid output:\n{bad_output}\n\n\
         Respond ONLY with corrected, syntactically valid JSON."
    )
}

fn strip_think_block(input: &str) -> &str {
    if let Some(start) = input.find("<think>") {
        if let Some(end) = input.find("</think>") {
            let after = end + "</think>".len();
            if after <= input.len() && start == 0 {
                return &input[after..];
            }
        }
    }
    input
}

fn strip_markdown_fence(input: &str) -> &str {
    let trimmed = input.trim();
    if let Some(rest) = trimmed.strip_prefix("```json") {
        return rest.trim().strip_suffix("```").unwrap_or(rest).trim();
    }
    if let Some(rest) = trimmed.strip_prefix("```") {
        return rest.trim().strip_suffix("```").unwrap_or(rest).trim();
    }
    trimmed
}

fn slice_outer_json_bounds(input: &str) -> Option<&str> {
    let obj_bounds = input.find('{').zip(input.rfind('}'));
    let arr_bounds = input.find('[').zip(input.rfind(']'));

    match (obj_bounds, arr_bounds) {
        (Some((os, oe)), Some((as_, ae))) => {
            if os < as_ && oe >= os {
                Some(&input[os..=oe])
            } else if ae >= as_ {
                Some(&input[as_..=ae])
            } else {
                None
            }
        }
        (Some((os, oe)), None) if oe >= os => Some(&input[os..=oe]),
        (None, Some((as_, ae))) if ae >= as_ => Some(&input[as_..=ae]),
        _ => None,
    }
}
