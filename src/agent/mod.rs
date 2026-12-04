//! Provider-neutral building blocks for tool-using agents.
//!
//! Enabled with the `agent` feature. The module is layered so each piece can
//! be reused on its own:
//!
//! - [`ToolSpec`], [`ToolHandler`], [`FnTool`], and [`Toolbox`] describe and
//!   execute tools. A spec is written once and rendered for either protocol.
//! - [`AgentMessage`] is a serializable, protocol-neutral transcript that keeps
//!   each assistant turn's native payload for lossless replay (reasoning,
//!   thinking signatures, and unknown blocks).
//! - [`AgentModel`] turns a transcript into one assistant turn.
//!   [`OpenAIChatModel`] and [`AnthropicMessagesModel`] are provided; any other
//!   backend or a test double can implement the trait.
//! - [`Agent`] runs the bounded loop with turn and per-turn tool limits,
//!   concurrent tool execution, and [`AgentHooks`] for guardrails and
//!   human-in-the-loop approval.
//!
//! The design follows the shared guidance of OpenAI and Anthropic: start with
//! the simplest composable loop, document tools clearly, return tool failures
//! to the model instead of dropping them, send all results of a turn together,
//! never execute tool input from a truncated or refused turn, and bound every
//! run.

mod model;
mod runner;
mod tool;
mod transcript;

pub use model::{
    AgentModel, AgentToolChoice, AnthropicMessagesModel, ModelRequest, ModelSettings, ModelTurn,
    OpenAIChatModel, TokenUsage, TurnStop,
};
pub use runner::{
    Agent, AgentBuilder, AgentHooks, AgentRun, DEFAULT_MAX_TOOL_CALLS_PER_TURN, DEFAULT_MAX_TURNS,
    RunStop, ToolDecision,
};
pub use tool::{
    DEFAULT_MAX_TOOL_OUTPUT_BYTES, FnTool, IntoToolOutput, MAX_TOOL_NAME_LEN, ToolContext,
    ToolHandler, ToolOutput, ToolSpec, Toolbox, validate_tool_name,
};
pub use transcript::{
    AgentMessage, AgentToolCall, AgentToolResult, AssistantTurn, NativeAssistant,
};
