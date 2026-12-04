//! Shared stream response models for OpenAI-compatible endpoints.

use super::{OpenAIToolCall, Usage};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Maximum JSON argument bytes retained by [`ToolCallAccumulator`] by default.
pub const DEFAULT_MAX_TOOL_ARGUMENT_BYTES: usize = 1024 * 1024;
/// Maximum simultaneous tool calls retained by [`ToolCallAccumulator`] by default.
pub const DEFAULT_MAX_STREAMED_TOOL_CALLS: usize = 128;
const MAX_TOOL_CALL_METADATA_BYTES: usize = 1024;
const MAX_TOTAL_TOOL_ARGUMENT_BYTES: usize = 8 * 1024 * 1024;

/// Usage payload in a Rainy native billing event.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct RainyBillingUsage {
    /// Prompt token count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_tokens: Option<u32>,
    /// Completion token count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completion_tokens: Option<u32>,
    /// Reasoning token count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_tokens: Option<u32>,
    /// Image units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_units: Option<u32>,
}

/// Rainy native billing event emitted during a Chat stream.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct RainyBillingStreamEvent {
    /// Billing plan identifier.
    #[serde(default, alias = "planId", skip_serializing_if = "Option::is_none")]
    pub plan_id: Option<String>,
    /// Credits charged so far.
    #[serde(
        default,
        alias = "chargedCredits",
        skip_serializing_if = "Option::is_none"
    )]
    pub charged_credits: Option<f64>,
    /// Usage snapshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<RainyBillingUsage>,
}

/// A typed Chat streaming event.
#[derive(Debug, Clone, PartialEq)]
pub enum ChatStreamEvent {
    /// Standard OpenAI-compatible chunk.
    Chunk(ChatCompletionStreamResponse),
    /// Rainy native billing event.
    Billing(RainyBillingStreamEvent),
    /// A named event not yet classified by this SDK.
    Unknown {
        /// Native SSE event name.
        event: String,
        /// Parsed event payload.
        data: Value,
    },
    /// An unnamed payload that did not match a known chunk.
    Raw(Value),
}

impl ChatStreamEvent {
    /// Classifies an unnamed JSON payload.
    pub fn from_value(value: Value) -> Self {
        if let Ok(chunk) = serde_json::from_value::<ChatCompletionStreamResponse>(value.clone()) {
            return Self::Chunk(chunk);
        }
        if let Ok(billing) = serde_json::from_value::<RainyBillingStreamEvent>(value.clone())
            && (billing.plan_id.is_some()
                || billing.charged_credits.is_some()
                || billing.usage.is_some())
        {
            return Self::Billing(billing);
        }
        Self::Raw(value)
    }

    /// Classifies a payload using the native event name before shape fallback.
    pub fn from_sse_event(event_name: Option<&str>, value: Value) -> Self {
        let Some(event_name) = event_name.filter(|name| !name.is_empty()) else {
            return Self::from_value(value);
        };

        if event_name.eq_ignore_ascii_case("rainy.billing")
            && let Ok(billing) = serde_json::from_value::<RainyBillingStreamEvent>(value.clone())
            && (billing.plan_id.is_some()
                || billing.charged_credits.is_some()
                || billing.usage.is_some())
        {
            return Self::Billing(billing);
        }

        if event_name.eq_ignore_ascii_case("message")
            || event_name.eq_ignore_ascii_case("chat.completion.chunk")
        {
            return match serde_json::from_value::<ChatCompletionStreamResponse>(value.clone()) {
                Ok(chunk) => Self::Chunk(chunk),
                Err(_) => Self::Unknown {
                    event: event_name.to_string(),
                    data: value,
                },
            };
        }

        Self::Unknown {
            event: event_name.to_string(),
            data: value,
        }
    }
}

/// Standard OpenAI-compatible Chat completion chunk.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChatCompletionStreamResponse {
    /// Completion identifier.
    pub id: String,
    /// Object label.
    pub object: String,
    /// Creation timestamp.
    pub created: u64,
    /// Model identifier.
    pub model: String,
    /// Stream choices.
    pub choices: Vec<ChatCompletionStreamChoice>,
    /// Optional terminal usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    /// Future-compatible chunk fields.
    #[serde(flatten, default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, Value>,
}

/// One Chat stream choice.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChatCompletionStreamChoice {
    /// Choice index.
    pub index: u32,
    /// Incremental delta.
    pub delta: ChatCompletionStreamDelta,
    /// Finish reason, when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
    /// Future-compatible choice fields.
    #[serde(flatten, default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, Value>,
}

/// Incremental Chat delta.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ChatCompletionStreamDelta {
    /// Role emitted in the first chunk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Text delta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// Generic reasoning text field used by some compatible endpoints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_content: Option<String>,
    /// Opaque structured reasoning details.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_details: Option<Value>,
    /// Legacy generic thought text retained as an opaque protocol field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought: Option<String>,
    /// Tool call deltas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    /// Future-compatible delta fields.
    #[serde(flatten, default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, Value>,
}

/// Incremental tool-call delta.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolCall {
    /// Tool-call index.
    pub index: u32,
    /// Tool-call identifier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Tool type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#type: Option<String>,
    /// Function delta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub function: Option<ToolCallFunction>,
}

/// Incremental function-call delta.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ToolCallFunction {
    /// Function name delta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// JSON argument delta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments: Option<String>,
}

/// Error while assembling fragmented tool calls from a Chat stream.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ToolCallAssemblyError {
    /// The stream exceeded the configured number of parallel calls.
    #[error("stream exceeded the configured limit of {max_calls} tool calls")]
    TooManyCalls {
        /// Configured maximum number of calls.
        max_calls: usize,
    },
    /// One tool call exceeded the configured argument size limit.
    #[error("tool call at index {index} exceeded the {max_bytes}-byte argument limit")]
    ArgumentsTooLarge {
        /// Stream index of the tool call.
        index: u32,
        /// Configured maximum argument size in bytes.
        max_bytes: usize,
    },
    /// The combined arguments exceeded the per-turn memory limit.
    #[error("tool-call arguments exceeded the {max_bytes}-byte per-turn limit")]
    TotalArgumentsTooLarge {
        /// Maximum combined argument size in bytes.
        max_bytes: usize,
    },
    /// A tool-call identifier or name exceeded the metadata limit.
    #[error("tool call {field} at index {index} exceeded the {max_bytes}-byte limit")]
    MetadataTooLarge {
        /// Stream index of the tool call.
        index: u32,
        /// Metadata field that exceeded its limit.
        field: &'static str,
        /// Maximum metadata size in bytes.
        max_bytes: usize,
    },
    /// A completed stream did not include an identifier for one tool call.
    #[error("tool call at index {index} is missing its identifier")]
    MissingId {
        /// Stream index of the tool call.
        index: u32,
    },
    /// A completed stream did not include a function name for one tool call.
    #[error("tool call at index {index} is missing its function name")]
    MissingName {
        /// Stream index of the tool call.
        index: u32,
    },
}

#[derive(Debug, Default)]
struct PartialToolCall {
    id: Option<String>,
    kind: Option<String>,
    name: String,
    arguments: String,
}

/// Bounded assembler for fragmented OpenAI-compatible streamed tool calls.
///
/// Feed each [`ToolCall`] delta from a [`ChatStreamEvent::Chunk`] into
/// [`push`](Self::push), then call [`finish`](Self::finish) when the assistant
/// turn ends. Calls are returned in stream index order. Argument JSON remains
/// a string for faithful protocol replay; parse it into an application type
/// only after applying the validation and authorization rules for that tool.
///
/// The default limits are 128 calls, 1 MiB of arguments per call, and 8 MiB
/// of arguments per turn. Call-count and per-call limits can be lowered for
/// applications handling untrusted or high-volume streams.
#[derive(Debug)]
pub struct ToolCallAccumulator {
    calls: BTreeMap<u32, PartialToolCall>,
    max_calls: usize,
    max_argument_bytes: usize,
    total_argument_bytes: usize,
}

impl Default for ToolCallAccumulator {
    fn default() -> Self {
        Self::new()
    }
}

impl ToolCallAccumulator {
    /// Creates an accumulator with conservative per-turn resource limits.
    pub fn new() -> Self {
        Self::with_limits(
            DEFAULT_MAX_STREAMED_TOOL_CALLS,
            DEFAULT_MAX_TOOL_ARGUMENT_BYTES,
        )
    }

    /// Creates an accumulator with explicit call-count and per-call byte limits.
    pub fn with_limits(max_calls: usize, max_argument_bytes: usize) -> Self {
        Self {
            calls: BTreeMap::new(),
            max_calls,
            max_argument_bytes,
            total_argument_bytes: 0,
        }
    }

    /// Adds one streamed tool-call delta, preserving argument fragments exactly.
    pub fn push(&mut self, delta: &ToolCall) -> Result<(), ToolCallAssemblyError> {
        if !self.calls.contains_key(&delta.index) && self.calls.len() >= self.max_calls {
            return Err(ToolCallAssemblyError::TooManyCalls {
                max_calls: self.max_calls,
            });
        }

        let function = delta.function.as_ref();
        if let Some(id) = delta.id.as_ref()
            && id.len() > MAX_TOOL_CALL_METADATA_BYTES
        {
            return Err(ToolCallAssemblyError::MetadataTooLarge {
                index: delta.index,
                field: "identifier",
                max_bytes: MAX_TOOL_CALL_METADATA_BYTES,
            });
        }
        if let Some(kind) = delta.r#type.as_ref()
            && kind.len() > MAX_TOOL_CALL_METADATA_BYTES
        {
            return Err(ToolCallAssemblyError::MetadataTooLarge {
                index: delta.index,
                field: "type",
                max_bytes: MAX_TOOL_CALL_METADATA_BYTES,
            });
        }
        let name_fragment = function
            .and_then(|value| value.name.as_deref())
            .unwrap_or_default();
        let existing_name_bytes = self
            .calls
            .get(&delta.index)
            .map_or(0, |call| call.name.len());
        if existing_name_bytes.saturating_add(name_fragment.len()) > MAX_TOOL_CALL_METADATA_BYTES {
            return Err(ToolCallAssemblyError::MetadataTooLarge {
                index: delta.index,
                field: "name",
                max_bytes: MAX_TOOL_CALL_METADATA_BYTES,
            });
        }
        let argument_fragment = function
            .and_then(|value| value.arguments.as_deref())
            .unwrap_or_default();
        let existing_bytes = self
            .calls
            .get(&delta.index)
            .map_or(0, |call| call.arguments.len());
        if existing_bytes.saturating_add(argument_fragment.len()) > self.max_argument_bytes {
            return Err(ToolCallAssemblyError::ArgumentsTooLarge {
                index: delta.index,
                max_bytes: self.max_argument_bytes,
            });
        }
        if self
            .total_argument_bytes
            .saturating_add(argument_fragment.len())
            > MAX_TOTAL_TOOL_ARGUMENT_BYTES
        {
            return Err(ToolCallAssemblyError::TotalArgumentsTooLarge {
                max_bytes: MAX_TOTAL_TOOL_ARGUMENT_BYTES,
            });
        }

        let call = self.calls.entry(delta.index).or_default();
        if let Some(id) = &delta.id {
            call.id = Some(id.clone());
        }
        if let Some(kind) = &delta.r#type {
            call.kind = Some(kind.clone());
        }
        if function.is_some() {
            call.name.push_str(name_fragment);
            call.arguments.push_str(argument_fragment);
            self.total_argument_bytes += argument_fragment.len();
        }
        Ok(())
    }

    /// Returns the number of tool calls seen so far.
    pub fn len(&self) -> usize {
        self.calls.len()
    }

    /// Returns whether no tool-call deltas have been added.
    pub fn is_empty(&self) -> bool {
        self.calls.is_empty()
    }

    /// Finishes assembly, validating required identifiers and names.
    pub fn finish(self) -> Result<Vec<OpenAIToolCall>, ToolCallAssemblyError> {
        self.calls
            .into_iter()
            .map(|(index, call)| {
                let id = call
                    .id
                    .filter(|id| !id.is_empty())
                    .ok_or(ToolCallAssemblyError::MissingId { index })?;
                if call.name.is_empty() {
                    return Err(ToolCallAssemblyError::MissingName { index });
                }
                Ok(OpenAIToolCall {
                    id,
                    r#type: call.kind.unwrap_or_else(|| "function".to_string()),
                    function: super::OpenAIFunctionCall {
                        name: call.name,
                        arguments: call.arguments,
                    },
                    extra_content: None,
                })
            })
            .collect()
    }
}

impl super::OpenAIFunctionCall {
    /// Parses the function arguments into an application-defined type.
    ///
    /// This helper only deserializes JSON; callers remain responsible for
    /// validating values and authorizing any resulting tool action.
    pub fn parse_arguments<T: serde::de::DeserializeOwned>(&self) -> serde_json::Result<T> {
        serde_json::from_str(&self.arguments)
    }
}
