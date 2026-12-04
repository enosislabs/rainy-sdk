//! Model backends that translate the neutral transcript to wire protocols.

use super::tool::ToolSpec;
use super::transcript::{AgentMessage, AgentToolCall, AssistantTurn, NativeAssistant};
use crate::client::RainyClient;
use crate::error::{RainyError, Result};
use crate::models::{
    AnthropicContent, AnthropicContentBlock, AnthropicMessage, AnthropicMessageRequest,
    AnthropicToolChoice, OpenAIChatCompletionRequest, OpenAIChatMessage, OpenAIContentPart,
    OpenAIFunctionCall, OpenAIMessageContent, OpenAIToolCall, ReasoningEffort, ToolChoice,
};
use futures::FutureExt;
use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt;
use std::sync::Arc;

/// Provider-neutral tool-choice policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentToolChoice {
    /// The model decides whether to call tools.
    #[default]
    Auto,
    /// The model must call at least one tool. Some current models reject
    /// forced tool use; prefer `Auto` with clear instructions there.
    Required,
    /// The model must not call tools.
    None,
}

/// Sampling and tool settings shared by every backend.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelSettings {
    /// Maximum output tokens per model turn.
    pub max_output_tokens: u32,
    /// Optional sampling temperature. Several current reasoning models reject
    /// sampling parameters, so it is unset by default.
    pub temperature: Option<f32>,
    /// Reasoning or thinking effort, mapped to each protocol's native field.
    pub reasoning_effort: Option<ReasoningEffort>,
    /// Tool-choice policy.
    pub tool_choice: AgentToolChoice,
    /// Whether one turn may request several tool calls.
    pub parallel_tool_calls: Option<bool>,
}

impl Default for ModelSettings {
    fn default() -> Self {
        Self {
            max_output_tokens: 16_000,
            temperature: None,
            reasoning_effort: None,
            tool_choice: AgentToolChoice::Auto,
            parallel_tool_calls: None,
        }
    }
}

/// Input for one model turn.
#[derive(Debug, Clone, Copy)]
pub struct ModelRequest<'a> {
    /// System/developer instructions.
    pub instructions: Option<&'a str>,
    /// Transcript so far.
    pub messages: &'a [AgentMessage],
    /// Tools available in this turn.
    pub tools: &'a [ToolSpec],
    /// Sampling and tool settings.
    pub settings: &'a ModelSettings,
}

/// Why a model turn ended, normalized across protocols.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum TurnStop {
    /// The model finished its answer.
    EndTurn,
    /// The model requested tool calls.
    ToolUse,
    /// Output hit the token limit; tool inputs may be truncated.
    MaxTokens,
    /// A stop sequence matched.
    StopSequence,
    /// The model or a safety system declined to continue.
    Refusal,
    /// A long server-side turn paused and can be continued as-is.
    PauseTurn,
    /// A protocol value without a neutral equivalent.
    Other(String),
}

impl TurnStop {
    fn from_anthropic(reason: Option<&str>) -> Self {
        match reason {
            None | Some("end_turn") => Self::EndTurn,
            Some("tool_use") => Self::ToolUse,
            Some("max_tokens") | Some("model_context_window_exceeded") => Self::MaxTokens,
            Some("stop_sequence") => Self::StopSequence,
            Some("refusal") => Self::Refusal,
            Some("pause_turn") => Self::PauseTurn,
            Some(other) => Self::Other(other.to_string()),
        }
    }

    fn from_openai(reason: Option<&str>) -> Self {
        match reason {
            None | Some("stop") => Self::EndTurn,
            Some("tool_calls") | Some("function_call") => Self::ToolUse,
            Some("length") => Self::MaxTokens,
            Some("content_filter") => Self::Refusal,
            Some(other) => Self::Other(other.to_string()),
        }
    }
}

/// Token usage accumulated across turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TokenUsage {
    /// Input tokens.
    pub input_tokens: u64,
    /// Output tokens.
    pub output_tokens: u64,
    /// Input tokens read from a prompt cache, when reported.
    pub cache_read_input_tokens: u64,
    /// Input tokens written to a prompt cache, when reported.
    pub cache_creation_input_tokens: u64,
}

impl std::ops::AddAssign for TokenUsage {
    fn add_assign(&mut self, other: Self) {
        self.input_tokens = self.input_tokens.saturating_add(other.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(other.output_tokens);
        self.cache_read_input_tokens = self
            .cache_read_input_tokens
            .saturating_add(other.cache_read_input_tokens);
        self.cache_creation_input_tokens = self
            .cache_creation_input_tokens
            .saturating_add(other.cache_creation_input_tokens);
    }
}

/// Output of one model turn.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelTurn {
    /// The assistant turn, including its native payload.
    pub message: AssistantTurn,
    /// Why the turn ended.
    pub stop: TurnStop,
    /// Usage for this turn.
    pub usage: TokenUsage,
}

/// A model that can produce one assistant turn from a neutral transcript.
///
/// Implement this trait to plug in any backend (another HTTP client, a local
/// model, or a deterministic test double) without touching the agent loop.
pub trait AgentModel: Send + Sync {
    /// Generates the next assistant turn.
    fn generate<'a>(&'a self, request: ModelRequest<'a>) -> BoxFuture<'a, Result<ModelTurn>>;
}

impl<T: AgentModel + ?Sized> AgentModel for Arc<T> {
    fn generate<'a>(&'a self, request: ModelRequest<'a>) -> BoxFuture<'a, Result<ModelTurn>> {
        (**self).generate(request)
    }
}

type OpenAIHook = dyn Fn(OpenAIChatCompletionRequest) -> OpenAIChatCompletionRequest + Send + Sync;
type AnthropicHook = dyn Fn(AnthropicMessageRequest) -> AnthropicMessageRequest + Send + Sync;

/// Agent backend over OpenAI-compatible Chat Completions.
#[derive(Clone)]
pub struct OpenAIChatModel {
    client: Arc<RainyClient>,
    model: String,
    hook: Option<Arc<OpenAIHook>>,
}

impl OpenAIChatModel {
    /// Creates a backend for `model` sharing `client`.
    pub fn new(client: Arc<RainyClient>, model: impl Into<String>) -> Self {
        Self {
            client,
            model: model.into(),
            hook: None,
        }
    }

    /// Adjusts every outgoing request (provider routing, prompt-cache keys,
    /// metadata, or any field the neutral settings do not cover).
    pub fn with_request_hook<F>(mut self, hook: F) -> Self
    where
        F: Fn(OpenAIChatCompletionRequest) -> OpenAIChatCompletionRequest + Send + Sync + 'static,
    {
        self.hook = Some(Arc::new(hook));
        self
    }

    /// Builds the protocol request without sending it.
    pub fn build_request(&self, request: ModelRequest<'_>) -> OpenAIChatCompletionRequest {
        let mut messages = Vec::with_capacity(request.messages.len() + 1);
        if let Some(instructions) = request.instructions {
            messages.push(OpenAIChatMessage::system(instructions));
        }
        for message in request.messages {
            match message {
                AgentMessage::User { content } => {
                    messages.push(OpenAIChatMessage::user(content.as_str()))
                }
                AgentMessage::Assistant(turn) => messages.push(openai_assistant(turn)),
                AgentMessage::ToolResults { results } => {
                    // OpenAI expects one `tool` message per call.
                    messages.extend(results.iter().map(|result| {
                        OpenAIChatMessage::tool(
                            result.call_id.as_str(),
                            result.output.content.as_str(),
                        )
                    }));
                }
            }
        }

        let settings = request.settings;
        let mut body = OpenAIChatCompletionRequest::new(self.model.clone(), messages)
            .with_max_completion_tokens(settings.max_output_tokens);
        if let Some(temperature) = settings.temperature {
            body = body.with_temperature(temperature);
        }
        if let Some(effort) = &settings.reasoning_effort {
            body = body.with_reasoning_effort(effort.clone());
        }
        if !request.tools.is_empty() {
            body = body
                .with_tools(request.tools.iter().map(ToolSpec::to_openai_tool).collect())
                .with_tool_choice(match settings.tool_choice {
                    AgentToolChoice::Auto => ToolChoice::Auto,
                    AgentToolChoice::Required => ToolChoice::Required,
                    AgentToolChoice::None => ToolChoice::None,
                });
            if let Some(parallel) = settings.parallel_tool_calls {
                body = body.with_parallel_tool_calls(parallel);
            }
        }
        match &self.hook {
            Some(hook) => hook(body),
            None => body,
        }
    }
}

fn openai_assistant(turn: &AssistantTurn) -> OpenAIChatMessage {
    if let Some(NativeAssistant::OpenAiChat(message)) = &turn.native {
        return (**message).clone();
    }
    if turn.tool_calls.is_empty() {
        OpenAIChatMessage::assistant(turn.text.as_str())
    } else {
        let mut message = OpenAIChatMessage::assistant_with_tool_calls(
            turn.tool_calls
                .iter()
                .map(|call| OpenAIToolCall {
                    id: call.id.clone(),
                    r#type: "function".to_string(),
                    function: OpenAIFunctionCall {
                        name: call.name.clone(),
                        arguments: call.input.to_string(),
                    },
                    extra_content: None,
                })
                .collect(),
        );
        if !turn.text.is_empty() {
            message.content = Some(OpenAIMessageContent::Text(turn.text.clone()));
        }
        message
    }
}

fn openai_text(content: Option<&OpenAIMessageContent>) -> String {
    match content {
        Some(OpenAIMessageContent::Text(text)) => text.clone(),
        Some(OpenAIMessageContent::Parts(parts)) => parts
            .iter()
            .filter_map(|part| match part {
                OpenAIContentPart::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect(),
        None => String::new(),
    }
}

impl AgentModel for OpenAIChatModel {
    fn generate<'a>(&'a self, request: ModelRequest<'a>) -> BoxFuture<'a, Result<ModelTurn>> {
        let body = self.build_request(request);
        async move {
            let response = self.client.create_openai_chat_completion(body).await?;
            let usage = response
                .usage
                .as_ref()
                .map(|usage| TokenUsage {
                    input_tokens: usage.prompt_tokens.into(),
                    output_tokens: usage.completion_tokens.into(),
                    ..TokenUsage::default()
                })
                .unwrap_or_default();
            let choice =
                response
                    .choices
                    .into_iter()
                    .next()
                    .ok_or_else(|| RainyError::Serialization {
                        message: "chat completion returned no choices".to_string(),
                        source_error: None,
                    })?;
            let message = choice.message;
            let tool_calls: Vec<AgentToolCall> = message
                .tool_calls
                .iter()
                .flatten()
                .map(|call| {
                    AgentToolCall::from_arguments(
                        call.id.as_str(),
                        call.function.name.as_str(),
                        &call.function.arguments,
                    )
                })
                .collect();
            let mut stop = TurnStop::from_openai(choice.finish_reason.as_deref());
            if !tool_calls.is_empty() && stop == TurnStop::EndTurn {
                stop = TurnStop::ToolUse;
            }
            if message.refusal.is_some() && tool_calls.is_empty() {
                stop = TurnStop::Refusal;
            }
            let text = match openai_text(message.content.as_ref()) {
                text if text.is_empty() => message.refusal.clone().unwrap_or_default(),
                text => text,
            };
            Ok(ModelTurn {
                message: AssistantTurn {
                    text,
                    tool_calls,
                    native: Some(NativeAssistant::OpenAiChat(Box::new(message))),
                },
                stop,
                usage,
            })
        }
        .boxed()
    }
}

impl fmt::Debug for OpenAIChatModel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OpenAIChatModel")
            .field("model", &self.model)
            .field("hook", &self.hook.is_some())
            .finish()
    }
}

/// Agent backend over native Anthropic-compatible Messages.
#[derive(Clone)]
pub struct AnthropicMessagesModel {
    client: Arc<RainyClient>,
    model: String,
    adaptive_thinking: bool,
    hook: Option<Arc<AnthropicHook>>,
}

impl AnthropicMessagesModel {
    /// Creates a backend for `model` sharing `client`.
    pub fn new(client: Arc<RainyClient>, model: impl Into<String>) -> Self {
        Self {
            client,
            model: model.into(),
            adaptive_thinking: false,
            hook: None,
        }
    }

    /// Requests adaptive thinking on every turn.
    pub fn with_adaptive_thinking(mut self, enabled: bool) -> Self {
        self.adaptive_thinking = enabled;
        self
    }

    /// Adjusts every outgoing request (cache control, metadata, betas via
    /// extra fields, or anything the neutral settings do not cover).
    pub fn with_request_hook<F>(mut self, hook: F) -> Self
    where
        F: Fn(AnthropicMessageRequest) -> AnthropicMessageRequest + Send + Sync + 'static,
    {
        self.hook = Some(Arc::new(hook));
        self
    }

    /// Builds the protocol request without sending it.
    pub fn build_request(&self, request: ModelRequest<'_>) -> AnthropicMessageRequest {
        let mut messages: Vec<AnthropicMessage> = Vec::with_capacity(request.messages.len());
        for message in request.messages {
            match message {
                AgentMessage::User { content } => {
                    messages.push(AnthropicMessage::user(content.as_str()))
                }
                AgentMessage::Assistant(turn) => {
                    messages.push(AnthropicMessage::assistant(anthropic_assistant(turn)))
                }
                AgentMessage::ToolResults { results } => {
                    // All results go in a single user message; splitting them
                    // discourages parallel tool use.
                    let blocks = results
                        .iter()
                        .map(|result| {
                            AnthropicContentBlock::tool_result(
                                result.call_id.as_str(),
                                Value::String(result.output.content.clone()),
                                result.output.is_error.then_some(true),
                            )
                        })
                        .collect();
                    messages.push(AnthropicMessage::user(AnthropicContent::Blocks(blocks)));
                }
            }
        }

        let settings = request.settings;
        let mut body =
            AnthropicMessageRequest::new(self.model.clone(), messages, settings.max_output_tokens);
        if let Some(instructions) = request.instructions {
            body = body.with_system(instructions);
        }
        if let Some(temperature) = settings.temperature {
            body = body.with_temperature(temperature);
        }
        if self.adaptive_thinking {
            body = body.with_adaptive_thinking();
        }
        if let Some(effort) = &settings.reasoning_effort {
            body = body.with_effort(effort.clone());
        }
        if !request.tools.is_empty() {
            body = body.with_tools(
                request
                    .tools
                    .iter()
                    .map(ToolSpec::to_anthropic_tool)
                    .collect(),
            );
            let kind = match settings.tool_choice {
                AgentToolChoice::Auto => "auto",
                AgentToolChoice::Required => "any",
                AgentToolChoice::None => "none",
            };
            let choice = match settings.parallel_tool_calls {
                Some(false) if kind != "none" => AnthropicToolChoice::Raw(
                    json!({"type": kind, "disable_parallel_tool_use": true}),
                ),
                _ if kind == "auto" => AnthropicToolChoice::auto(),
                _ if kind == "any" => AnthropicToolChoice::any(),
                _ => AnthropicToolChoice::Raw(json!({"type": kind})),
            };
            body = body.with_tool_choice(choice);
        }
        match &self.hook {
            Some(hook) => hook(body),
            None => body,
        }
    }
}

fn anthropic_assistant(turn: &AssistantTurn) -> AnthropicContent {
    if let Some(NativeAssistant::AnthropicMessages(blocks)) = &turn.native {
        return AnthropicContent::Blocks(blocks.clone());
    }
    let mut blocks = Vec::with_capacity(turn.tool_calls.len() + 1);
    if !turn.text.is_empty() {
        blocks.push(AnthropicContentBlock::text(turn.text.as_str()));
    }
    blocks.extend(turn.tool_calls.iter().map(|call| {
        AnthropicContentBlock::tool_use(call.id.as_str(), call.name.as_str(), call.input.clone())
    }));
    AnthropicContent::Blocks(blocks)
}

impl AgentModel for AnthropicMessagesModel {
    fn generate<'a>(&'a self, request: ModelRequest<'a>) -> BoxFuture<'a, Result<ModelTurn>> {
        let body = self.build_request(request);
        async move {
            let response = self.client.create_message(body).await?;
            let usage = TokenUsage {
                input_tokens: response.usage.input_tokens.into(),
                output_tokens: response.usage.output_tokens.into(),
                cache_read_input_tokens: response
                    .usage
                    .cache_read_input_tokens
                    .unwrap_or_default()
                    .into(),
                cache_creation_input_tokens: response
                    .usage
                    .cache_creation_input_tokens
                    .unwrap_or_default()
                    .into(),
            };
            let tool_calls = response
                .tool_uses()
                .map(|(id, name, input)| AgentToolCall::new(id, name, input.clone()))
                .collect();
            Ok(ModelTurn {
                message: AssistantTurn {
                    text: response.text(),
                    tool_calls,
                    native: Some(NativeAssistant::AnthropicMessages(response.content)),
                },
                stop: TurnStop::from_anthropic(response.stop_reason.as_deref()),
                usage,
            })
        }
        .boxed()
    }
}

impl fmt::Debug for AnthropicMessagesModel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AnthropicMessagesModel")
            .field("model", &self.model)
            .field("adaptive_thinking", &self.adaptive_thinking)
            .field("hook", &self.hook.is_some())
            .finish()
    }
}
