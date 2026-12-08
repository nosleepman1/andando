//! Bounded ReAct (`Thought -> Tool Call -> Observation -> Final Answer`) execution engine.

use std::sync::Arc;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use andando_core::{
    AgentToolExecutorPort, ChatTurn, CompletionRequest, CoreError, CoreResult, RoutingPreference,
    TaskIntent, ToolCallTrace,
};
use andando_llm::{extract_clean_json, MultiModelRouter};

const MAX_OBSERVATION_CHARS: usize = 2_400;

/// Structured JSON decision emitted by a ReAct-enabled LLM turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ReactDecision {
    /// Requests invocation of a sandboxed workspace, memory, DevOps, or MCP tool.
    CallTool {
        /// Optional internal reasoning trace.
        #[serde(default)]
        thought: String,
        /// Canonical tool identifier to execute.
        tool: String,
        /// JSON arguments passed to [`AgentToolExecutorPort::execute_tool`].
        #[serde(default)]
        arguments: Value,
    },
    /// Concludes the ReAct loop with a synthesized final response.
    FinalAnswer {
        /// Optional internal reasoning trace.
        #[serde(default)]
        thought: String,
        /// Final answer text returned to the caller or downstream DAG steps.
        answer: String,
    },
}

/// Completed outcome of a single [`ReactAgentRunner::run`] invocation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReactExecutionResult {
    /// Final synthesized answer from the agent.
    pub answer: String,
    /// Provider identifier that fulfilled the final turn.
    pub provider: String,
    /// Model identifier that fulfilled the final turn.
    pub model: String,
    /// Summed USD cost across every ReAct LLM turn.
    pub total_cost_usd: f64,
    /// Chronological list of tool invocations and sandboxed observations.
    pub tool_traces: Vec<ToolCallTrace>,
}

/// Executes multi-step ReAct reasoning-and-tool loops over [`MultiModelRouter`].
pub struct ReactAgentRunner {
    router: Arc<MultiModelRouter>,
    tools: Arc<dyn AgentToolExecutorPort>,
}

impl ReactAgentRunner {
    /// Creates a new [`ReactAgentRunner`] backed by the shared LLM router and sandboxed tool port.
    #[must_use]
    pub fn new(router: Arc<MultiModelRouter>, tools: Arc<dyn AgentToolExecutorPort>) -> Self {
        Self { router, tools }
    }

    /// Executes up to `max_steps` (clamped `1..=8`) ReAct iterations until a `final_answer` JSON payload arrives.
    pub async fn run(
        &self,
        system_prompt: &str,
        user_prompt: &str,
        intent: TaskIntent,
        routing: RoutingPreference,
        max_steps: u8,
    ) -> CoreResult<ReactExecutionResult> {
        let steps_limit = max_steps.clamp(1, 8);
        let available = self.tools.available_tools();
        let tool_list = if available.is_empty() {
            "none".to_string()
        } else {
            available.join(", ")
        };

        let react_system = format!(
            "{system_prompt}\n\n\
            # REACT TOOL-CALLING PROTOCOL\n\
            You MUST respond ONLY with a single valid JSON object matching one of two schemas:\n\
            1) Call a tool:\n\
               {{\"action\":\"call_tool\",\"thought\":\"why you need this tool\",\"tool\":\"<tool_name>\",\"arguments\":{{...}}}}\n\
            2) Return final answer:\n\
               {{\"action\":\"final_answer\",\"thought\":\"summary of synthesis\",\"answer\":\"your complete Markdown response\"}}\n\
            Available tools: [{tool_list}].\n\
            Never invent file contents or command output; inspect via tools when unsure."
        );

        let mut history: Vec<ChatTurn> = Vec::new();
        let mut tool_traces: Vec<ToolCallTrace> = Vec::new();
        let mut total_cost_usd = 0.0f64;
        let mut scratchpad = String::new();

        for step_index in 1..=steps_limit {
            let force_final_hint = if step_index == steps_limit {
                "\n\nFINAL STEP BUDGET REACHED: You MUST respond now with {\"action\":\"final_answer\", ...}."
            } else {
                ""
            };

            let turn_prompt = if scratchpad.is_empty() {
                format!("TASK:\n{user_prompt}\n\n(ReAct step {step_index}/{steps_limit}){force_final_hint}")
            } else {
                format!(
                    "TASK:\n{user_prompt}\n\n# PREVIOUS TOOL OBSERVATIONS\n{scratchpad}\n\
                    (ReAct step {step_index}/{steps_limit}){force_final_hint}"
                )
            };

            let req = CompletionRequest {
                system_prompt: react_system.clone(),
                history: history.clone(),
                user_prompt: turn_prompt.clone(),
                intent,
                routing: routing.clone(),
                expect_json: true,
                temperature: 0.15,
                estimated_context_tokens: (react_system.len() + turn_prompt.len()) / 4,
                stream_id: None,
            };

            let resp = self.router.execute(&req).await?;
            total_cost_usd += resp.estimated_cost_usd;

            let parsed_value = extract_clean_json(&resp.content)?;
            let decision: ReactDecision = serde_json::from_value(parsed_value).map_err(|e| {
                CoreError::SchemaGuardrailFailure {
                    attempts: step_index,
                    reason: format!("invalid ReAct JSON decision schema: {e}"),
                }
            })?;

            match decision {
                ReactDecision::FinalAnswer { answer, .. } => {
                    return Ok(ReactExecutionResult {
                        answer,
                        provider: resp.provider.as_str().to_string(),
                        model: resp.model,
                        total_cost_usd,
                        tool_traces,
                    });
                }
                ReactDecision::CallTool {
                    tool, arguments, ..
                } => {
                    let args_json = serde_json::to_string(&arguments).map_err(|e| {
                        CoreError::Validation(format!("failed serializing tool arguments: {e}"))
                    })?;
                    let started = Instant::now();
                    let observation = match self.tools.execute_tool(&tool, &args_json).await {
                        Ok(obs) => truncate_chars(&obs, MAX_OBSERVATION_CHARS),
                        Err(err) => {
                            truncate_chars(&format!("TOOL_ERROR: {err}"), MAX_OBSERVATION_CHARS)
                        }
                    };
                    let duration_ms =
                        u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

                    tool_traces.push(ToolCallTrace {
                        step_index,
                        tool_name: tool.clone(),
                        arguments_json: args_json,
                        observation: observation.clone(),
                        duration_ms,
                    });

                    history.push(ChatTurn {
                        role: "user".into(),
                        content: turn_prompt,
                    });
                    history.push(ChatTurn {
                        role: "assistant".into(),
                        content: resp.content,
                    });
                    scratchpad.push_str(&format!(
                        "\n[Step {step_index} -> `{tool}`]:\n{observation}\n"
                    ));
                }
            }
        }

        Err(CoreError::SchemaGuardrailFailure {
            attempts: steps_limit,
            reason: format!(
                "ReAct loop exhausted {steps_limit} steps without emitting a final_answer"
            ),
        })
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let prefix: String = text.chars().take(max_chars).collect();
    format!("{prefix}\n...[truncated]")
}
