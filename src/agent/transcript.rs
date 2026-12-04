//! Provider-neutral conversation transcript.

use super::tool::ToolOutput;
use crate::models::{AnthropicContentBlock, OpenAIChatMessage};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One message in a provider-neutral agent transcript.
///
/// Transcripts are serializable so a run can be persisted and resumed with
/// [`super::Agent::run_messages`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "snake_case")]
#[non_exhaustive]
pub enum AgentMessage {
    /// A user message.
    User {
        /// Message text.
        content: String,
    },
    /// An assistant turn, including any tool calls it requested.
    Assistant(AssistantTurn),
    /// Results for every tool call of the preceding assistant turn.
    ToolResults {
        /// Results in call order.
        results: Vec<AgentToolResult>,
    },
}

impl AgentMessage {
    /// Creates a user message.
    pub fn user(content: impl Into<String>) -> Self {
        Self::User {
            content: content.into(),
        }
    }
}

/// An assistant turn in neutral form plus the native payload that produced it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AssistantTurn {
    /// Concatenated visible text.
    pub text: String,
    /// Tool calls requested in this turn, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<AgentToolCall>,
    /// Exact protocol payload, replayed unchanged to the same protocol so
    /// reasoning, thinking signatures, and unknown blocks are never lost.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native: Option<NativeAssistant>,
}

/// Protocol-native assistant payload kept for lossless replay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "protocol", content = "payload", rename_all = "snake_case")]
#[non_exhaustive]
pub enum NativeAssistant {
    /// OpenAI-compatible Chat Completions assistant message.
    OpenAiChat(Box<OpenAIChatMessage>),
    /// Native Anthropic Messages content blocks.
    AnthropicMessages(Vec<AnthropicContentBlock>),
}

/// A tool call requested by the model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentToolCall {
    /// Protocol call identifier, echoed in the result.
    pub id: String,
    /// Tool name.
    pub name: String,
    /// Parsed JSON input (`null` when parsing failed).
    pub input: Value,
    /// Parse failure for protocols that send arguments as a JSON string.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parse_error: Option<String>,
}

impl AgentToolCall {
    /// Creates a call with already-parsed input.
    pub fn new(id: impl Into<String>, name: impl Into<String>, input: Value) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            input,
            parse_error: None,
        }
    }

    /// Creates a call from JSON-encoded arguments, recording parse failures
    /// instead of failing the run. Empty arguments are treated as `{}`.
    pub fn from_arguments(id: impl Into<String>, name: impl Into<String>, arguments: &str) -> Self {
        let trimmed = arguments.trim();
        let parsed = if trimmed.is_empty() {
            Ok(Value::Object(Default::default()))
        } else {
            serde_json::from_str(trimmed)
        };
        match parsed {
            Ok(input) => Self::new(id, name, input),
            Err(error) => Self {
                id: id.into(),
                name: name.into(),
                input: Value::Null,
                parse_error: Some(error.to_string()),
            },
        }
    }
}

/// The result of one tool call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentToolResult {
    /// Identifier of the call this result answers.
    pub call_id: String,
    /// Tool name.
    pub name: String,
    /// Output returned to the model.
    pub output: ToolOutput,
}

impl AgentToolResult {
    /// Creates a result for a call.
    pub fn new(call: &AgentToolCall, output: ToolOutput) -> Self {
        Self {
            call_id: call.id.clone(),
            name: call.name.clone(),
            output,
        }
    }
}
