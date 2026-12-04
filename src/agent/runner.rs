//! The bounded agent loop.

use super::model::{AgentModel, ModelRequest, ModelSettings, ModelTurn, TokenUsage, TurnStop};
use super::tool::{ToolOutput, Toolbox};
use super::transcript::{AgentMessage, AgentToolCall, AgentToolResult};
use crate::error::{RainyError, Result};
use crate::models::ReasoningEffort;
use futures::FutureExt;
use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::Arc;

/// Default maximum number of model turns in one run.
pub const DEFAULT_MAX_TURNS: usize = 16;

/// Default maximum number of tool calls executed from one model turn.
pub const DEFAULT_MAX_TOOL_CALLS_PER_TURN: usize = 32;

/// A guardrail decision for one tool call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolDecision {
    /// Execute the call.
    Allow,
    /// Skip execution and tell the model why.
    Deny(String),
    /// Skip execution and return this output instead (for example a cached or
    /// human-provided answer).
    Replace(ToolOutput),
}

/// Lifecycle hooks for observability, guardrails, and human approval.
///
/// Every method has a no-op default, so implement only what you need.
pub trait AgentHooks: Send + Sync {
    /// Called after each model turn, before any tool runs.
    fn on_model_turn<'a>(&'a self, _turn: usize, _response: &'a ModelTurn) -> BoxFuture<'a, ()> {
        futures::future::ready(()).boxed()
    }

    /// Decides whether a tool call may run. Use it for allowlists, argument
    /// checks, or human-in-the-loop approval of consequential actions.
    fn before_tool_call<'a>(
        &'a self,
        _turn: usize,
        _call: &'a AgentToolCall,
    ) -> BoxFuture<'a, ToolDecision> {
        futures::future::ready(ToolDecision::Allow).boxed()
    }

    /// Called with every tool result before it is returned to the model.
    fn after_tool_call<'a>(
        &'a self,
        _turn: usize,
        _result: &'a AgentToolResult,
    ) -> BoxFuture<'a, ()> {
        futures::future::ready(()).boxed()
    }
}

/// Why a run ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum RunStop {
    /// The model produced a final answer.
    Completed,
    /// The run reached its turn limit while the model still wanted tools.
    MaxTurns,
    /// A model turn hit its output-token limit.
    MaxTokens,
    /// The model or a safety system declined to continue.
    Refusal,
    /// Another protocol stop reason ended the run.
    Other(String),
}

/// The outcome of one agent run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentRun {
    /// Text of the last assistant turn.
    pub final_text: String,
    /// Full transcript, including the input messages. Pass it back to
    /// [`Agent::run_messages`] (after appending a user message) to continue.
    pub messages: Vec<AgentMessage>,
    /// Number of model turns taken.
    pub turns: usize,
    /// Number of tool calls answered.
    pub tool_calls: usize,
    /// Usage summed over every turn.
    pub usage: TokenUsage,
    /// Why the run ended.
    pub stop: RunStop,
}

impl AgentRun {
    /// Returns whether the model produced a final answer.
    pub fn is_completed(&self) -> bool {
        self.stop == RunStop::Completed
    }
}

/// A reusable, provider-neutral tool-using agent.
///
/// The loop follows the pattern both OpenAI and Anthropic recommend for
/// augmented LLMs: send the transcript and tool declarations, run every
/// requested tool (concurrently, results in call order, failures reported
/// with `is_error`), append all results as one message, and repeat until the
/// model answers or a limit is reached. `Agent` is cheap to clone and safe to
/// share across tasks; each run owns its transcript.
///
/// ```rust,no_run
/// use rainy_sdk::agent::{Agent, AnthropicMessagesModel, FnTool, Toolbox, ToolSpec};
/// use rainy_sdk::RainyClient;
/// use serde_json::{Value, json};
/// use std::sync::Arc;
///
/// # async fn example() -> rainy_sdk::Result<()> {
/// let client = Arc::new(RainyClient::with_api_key(std::env::var("RAINY_API_KEY").unwrap())?);
/// let tools = Toolbox::new().with_tool(FnTool::new(
///     ToolSpec::new(
///         "get_time",
///         "Returns the current UTC time as an RFC 3339 string. Takes no input.",
///         json!({"type": "object", "properties": {}}),
///     ),
///     |_input: Value| async move { "2026-01-01T00:00:00Z" },
/// ))?;
///
/// let agent = Agent::builder(AnthropicMessagesModel::new(client, "claude-opus-5-5"))
///     .instructions("Answer briefly. Use tools when they help.")
///     .tools(tools)
///     .max_turns(8)
///     .build();
///
/// let run = agent.run("What time is it?").await?;
/// println!("{} ({} turns)", run.final_text, run.turns);
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct Agent {
    model: Arc<dyn AgentModel>,
    tools: Arc<Toolbox>,
    instructions: Option<Arc<str>>,
    settings: ModelSettings,
    max_turns: usize,
    max_tool_calls_per_turn: usize,
    hooks: Option<Arc<dyn AgentHooks>>,
}

impl Agent {
    /// Starts building an agent around a model backend.
    pub fn builder(model: impl AgentModel + 'static) -> AgentBuilder {
        AgentBuilder::new(Arc::new(model))
    }

    /// Returns the registered tools.
    pub fn tools(&self) -> &Toolbox {
        &self.tools
    }

    /// Returns the model settings.
    pub fn settings(&self) -> &ModelSettings {
        &self.settings
    }

    /// Runs the agent on a single user input.
    pub async fn run(&self, input: impl Into<String>) -> Result<AgentRun> {
        self.run_messages(vec![AgentMessage::user(input)]).await
    }

    /// Runs the agent on an existing transcript, such as a persisted run with
    /// a new user message appended.
    pub async fn run_messages(&self, mut messages: Vec<AgentMessage>) -> Result<AgentRun> {
        if messages.is_empty() {
            return Err(RainyError::ValidationError(
                "an agent run needs at least one message".to_string(),
            ));
        }

        let mut usage = TokenUsage::default();
        let mut tool_calls = 0usize;
        let mut final_text = String::new();

        for turn in 1..=self.max_turns {
            let response = self
                .model
                .generate(ModelRequest {
                    instructions: self.instructions.as_deref(),
                    messages: &messages,
                    tools: self.tools.specs(),
                    settings: &self.settings,
                })
                .await?;
            usage += response.usage;
            if let Some(hooks) = &self.hooks {
                hooks.on_model_turn(turn, &response).await;
            }

            let ModelTurn { message, stop, .. } = response;
            final_text.clone_from(&message.text);
            let calls = message.tool_calls.clone();
            messages.push(AgentMessage::Assistant(message));

            let outcome = match stop {
                // A paused server-side turn continues from the appended
                // assistant content without new input.
                TurnStop::PauseTurn => continue,
                // Truncated or refused turns may carry partial tool inputs;
                // never execute them.
                TurnStop::MaxTokens => Some(RunStop::MaxTokens),
                TurnStop::Refusal => Some(RunStop::Refusal),
                _ if !calls.is_empty() => None,
                TurnStop::EndTurn | TurnStop::StopSequence | TurnStop::ToolUse => {
                    Some(RunStop::Completed)
                }
                TurnStop::Other(reason) => Some(RunStop::Other(reason)),
            };
            if let Some(stop) = outcome {
                return Ok(self.finish(messages, final_text, turn, tool_calls, usage, stop));
            }

            let results = self.execute_tools(turn, &calls).await;
            tool_calls = tool_calls.saturating_add(results.len());
            messages.push(AgentMessage::ToolResults { results });
        }

        Ok(self.finish(
            messages,
            final_text,
            self.max_turns,
            tool_calls,
            usage,
            RunStop::MaxTurns,
        ))
    }

    async fn execute_tools(&self, turn: usize, calls: &[AgentToolCall]) -> Vec<AgentToolResult> {
        let limit = self.max_tool_calls_per_turn;
        let mut results: Vec<Option<AgentToolResult>> = vec![None; calls.len()];
        let mut approved = Vec::with_capacity(calls.len().min(limit));
        let mut approved_slots = Vec::with_capacity(calls.len().min(limit));

        for (index, call) in calls.iter().enumerate() {
            // Every call needs an answer for the transcript to stay valid.
            let decision = if index >= limit {
                ToolDecision::Deny(format!(
                    "skipped: at most {limit} tool calls run per turn; request fewer"
                ))
            } else if let Some(hooks) = &self.hooks {
                hooks.before_tool_call(turn, call).await
            } else {
                ToolDecision::Allow
            };
            match decision {
                ToolDecision::Allow => {
                    approved.push(call.clone());
                    approved_slots.push(index);
                }
                ToolDecision::Deny(reason) => {
                    results[index] = Some(AgentToolResult::new(call, ToolOutput::error(reason)));
                }
                ToolDecision::Replace(output) => {
                    results[index] = Some(AgentToolResult::new(call, output));
                }
            }
        }

        let executed = self.tools.execute_all(&approved, turn).await;
        for (slot, result) in approved_slots.into_iter().zip(executed) {
            results[slot] = Some(result);
        }

        let results: Vec<AgentToolResult> = results.into_iter().flatten().collect();
        if let Some(hooks) = &self.hooks {
            for result in &results {
                hooks.after_tool_call(turn, result).await;
            }
        }
        results
    }

    fn finish(
        &self,
        messages: Vec<AgentMessage>,
        final_text: String,
        turns: usize,
        tool_calls: usize,
        usage: TokenUsage,
        stop: RunStop,
    ) -> AgentRun {
        AgentRun {
            final_text,
            messages,
            turns,
            tool_calls,
            usage,
            stop,
        }
    }
}

impl fmt::Debug for Agent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Agent")
            .field("tools", &self.tools)
            .field("has_instructions", &self.instructions.is_some())
            .field("settings", &self.settings)
            .field("max_turns", &self.max_turns)
            .field("max_tool_calls_per_turn", &self.max_tool_calls_per_turn)
            .field("hooks", &self.hooks.is_some())
            .finish_non_exhaustive()
    }
}

/// Builder for [`Agent`].
pub struct AgentBuilder {
    agent: Agent,
}

impl AgentBuilder {
    fn new(model: Arc<dyn AgentModel>) -> Self {
        Self {
            agent: Agent {
                model,
                tools: Arc::new(Toolbox::new()),
                instructions: None,
                settings: ModelSettings::default(),
                max_turns: DEFAULT_MAX_TURNS,
                max_tool_calls_per_turn: DEFAULT_MAX_TOOL_CALLS_PER_TURN,
                hooks: None,
            },
        }
    }

    /// Sets system/developer instructions. Keep them stable across runs so
    /// provider prompt caches can reuse the prefix.
    pub fn instructions(mut self, instructions: impl Into<String>) -> Self {
        self.agent.instructions = Some(Arc::from(instructions.into()));
        self
    }

    /// Sets the tool registry.
    pub fn tools(mut self, tools: Toolbox) -> Self {
        self.agent.tools = Arc::new(tools);
        self
    }

    /// Shares an existing tool registry between agents.
    pub fn shared_tools(mut self, tools: Arc<Toolbox>) -> Self {
        self.agent.tools = tools;
        self
    }

    /// Replaces all model settings.
    pub fn settings(mut self, settings: ModelSettings) -> Self {
        self.agent.settings = settings;
        self
    }

    /// Sets the maximum output tokens per turn (minimum 1).
    pub fn max_output_tokens(mut self, tokens: u32) -> Self {
        self.agent.settings.max_output_tokens = tokens.max(1);
        self
    }

    /// Sets the reasoning/thinking effort.
    pub fn reasoning_effort(mut self, effort: impl Into<ReasoningEffort>) -> Self {
        self.agent.settings.reasoning_effort = Some(effort.into());
        self
    }

    /// Sets the sampling temperature.
    pub fn temperature(mut self, temperature: f32) -> Self {
        self.agent.settings.temperature = Some(temperature);
        self
    }

    /// Sets the maximum number of model turns (minimum 1).
    pub fn max_turns(mut self, turns: usize) -> Self {
        self.agent.max_turns = turns.max(1);
        self
    }

    /// Sets the maximum tool calls executed per turn (minimum 1). Extra calls
    /// are answered with an error result instead of running.
    pub fn max_tool_calls_per_turn(mut self, calls: usize) -> Self {
        self.agent.max_tool_calls_per_turn = calls.max(1);
        self
    }

    /// Installs lifecycle hooks.
    pub fn hooks(mut self, hooks: impl AgentHooks + 'static) -> Self {
        self.agent.hooks = Some(Arc::new(hooks));
        self
    }

    /// Builds the agent.
    pub fn build(self) -> Agent {
        self.agent
    }
}

impl fmt::Debug for AgentBuilder {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AgentBuilder")
            .field("agent", &self.agent)
            .finish()
    }
}
