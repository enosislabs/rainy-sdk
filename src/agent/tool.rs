//! Tool definitions, handlers, and the concurrent tool registry.

use super::transcript::{AgentToolCall, AgentToolResult};
use crate::error::{RainyError, Result};
use crate::models::{AnthropicTool, FunctionDefinition, Tool};
use futures::future::BoxFuture;
use futures::{FutureExt, StreamExt};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

/// Maximum tool-name length accepted by both OpenAI and Anthropic.
pub const MAX_TOOL_NAME_LEN: usize = 64;

/// Default upper bound for one tool result returned to the model.
pub const DEFAULT_MAX_TOOL_OUTPUT_BYTES: usize = 64 * 1024;

/// Provider-neutral tool declaration.
///
/// One `ToolSpec` is rendered as an OpenAI function tool or a native Anthropic
/// tool by the selected [`super::AgentModel`], so a tool is described once and
/// reused across protocols.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    /// Tool name: 1-64 characters of `[A-Za-z0-9_-]`.
    pub name: String,
    /// What the tool does, when to use it, and what it returns. Both provider
    /// guides call this the single most important input for tool selection.
    pub description: String,
    /// JSON Schema object describing the tool input.
    pub input_schema: Value,
    /// Requests strict schema adherence where the protocol supports it.
    #[serde(default)]
    pub strict: bool,
}

impl ToolSpec {
    /// Creates a tool declaration.
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        input_schema: Value,
    ) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            input_schema,
            strict: false,
        }
    }

    /// Requests strict schema adherence for generated inputs.
    ///
    /// Strict schemas should set `additionalProperties: false` and list every
    /// property in `required`.
    pub fn with_strict(mut self, strict: bool) -> Self {
        self.strict = strict;
        self
    }

    /// Validates the name and schema shape shared by both protocols.
    pub fn validate(&self) -> Result<()> {
        validate_tool_name(&self.name)?;
        if self.description.trim().is_empty() {
            return Err(RainyError::ValidationError(format!(
                "tool `{}` must have a description",
                self.name
            )));
        }
        if !self.input_schema.is_object() {
            return Err(RainyError::ValidationError(format!(
                "tool `{}` input_schema must be a JSON object",
                self.name
            )));
        }
        Ok(())
    }

    /// Renders an OpenAI-compatible function tool.
    pub fn to_openai_tool(&self) -> Tool {
        let mut function = FunctionDefinition::new(self.name.clone())
            .with_description(self.description.clone())
            .with_parameters(self.input_schema.clone());
        if self.strict {
            function = function.with_strict(true);
        }
        Tool::function(function)
    }

    /// Renders a native Anthropic tool.
    pub fn to_anthropic_tool(&self) -> AnthropicTool {
        let mut tool = AnthropicTool::new(self.name.clone(), self.input_schema.clone())
            .with_description(self.description.clone());
        if self.strict {
            tool.extra.insert("strict".to_string(), Value::Bool(true));
        }
        tool
    }
}

/// Validates a tool name against the intersection of provider rules.
pub fn validate_tool_name(name: &str) -> Result<()> {
    let valid = !name.is_empty()
        && name.len() <= MAX_TOOL_NAME_LEN
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'));
    if valid {
        Ok(())
    } else {
        Err(RainyError::ValidationError(format!(
            "tool name must be 1-{MAX_TOOL_NAME_LEN} characters of [A-Za-z0-9_-]: {name:?}"
        )))
    }
}

/// Result of one tool execution, returned to the model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolOutput {
    /// Text content shown to the model.
    pub content: String,
    /// Marks a failed call. Failures are reported to the model rather than
    /// dropped so it can recover, as both provider guides recommend.
    #[serde(default)]
    pub is_error: bool,
}

impl ToolOutput {
    /// Creates a successful text result.
    pub fn text(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            is_error: false,
        }
    }

    /// Creates a successful JSON result.
    pub fn json(value: &Value) -> Self {
        Self::text(value.to_string())
    }

    /// Creates a failed result with an actionable message for the model.
    pub fn error(message: impl Into<String>) -> Self {
        Self {
            content: message.into(),
            is_error: true,
        }
    }

    /// Truncates the content to at most `max_bytes`, on a UTF-8 boundary.
    pub(crate) fn truncate(mut self, max_bytes: usize) -> Self {
        if self.content.len() > max_bytes {
            const MARKER: &str = "\n[output truncated]";
            let mut cut = max_bytes.saturating_sub(MARKER.len());
            while cut > 0 && !self.content.is_char_boundary(cut) {
                cut -= 1;
            }
            self.content.truncate(cut);
            self.content.push_str(MARKER);
        }
        self
    }
}

/// Conversion into a [`ToolOutput`], implemented for common return types so
/// tool closures can return `String`, `serde_json::Value`, or a `Result`.
pub trait IntoToolOutput {
    /// Converts the value.
    fn into_tool_output(self) -> ToolOutput;
}

impl IntoToolOutput for ToolOutput {
    fn into_tool_output(self) -> ToolOutput {
        self
    }
}

impl IntoToolOutput for String {
    fn into_tool_output(self) -> ToolOutput {
        ToolOutput::text(self)
    }
}

impl IntoToolOutput for &str {
    fn into_tool_output(self) -> ToolOutput {
        ToolOutput::text(self)
    }
}

impl IntoToolOutput for Value {
    fn into_tool_output(self) -> ToolOutput {
        match self {
            Value::String(text) => ToolOutput::text(text),
            other => ToolOutput::json(&other),
        }
    }
}

impl<T: IntoToolOutput, E: fmt::Display> IntoToolOutput for std::result::Result<T, E> {
    fn into_tool_output(self) -> ToolOutput {
        match self {
            Ok(value) => value.into_tool_output(),
            Err(error) => ToolOutput::error(error.to_string()),
        }
    }
}

/// Per-call context handed to a tool handler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolContext {
    /// Protocol tool-call identifier.
    pub call_id: String,
    /// One-based model turn that produced the call.
    pub turn: usize,
}

/// An executable tool.
///
/// Implement this trait for stateful tools (database handles, HTTP clients,
/// sandboxes). For closures, use [`FnTool`].
pub trait ToolHandler: Send + Sync {
    /// Returns the tool declaration.
    fn spec(&self) -> &ToolSpec;

    /// Executes the tool with already-parsed JSON input.
    fn call(&self, input: Value, context: ToolContext) -> BoxFuture<'_, ToolOutput>;
}

type ToolFn = dyn Fn(Value, ToolContext) -> BoxFuture<'static, ToolOutput> + Send + Sync;

/// A tool backed by an async closure.
#[derive(Clone)]
pub struct FnTool {
    spec: ToolSpec,
    handler: Arc<ToolFn>,
}

impl FnTool {
    /// Creates a tool from a closure over raw JSON input.
    ///
    /// ```rust
    /// use rainy_sdk::agent::{FnTool, ToolSpec};
    /// use serde_json::{Value, json};
    ///
    /// let echo = FnTool::new(
    ///     ToolSpec::new("echo", "Returns its input unchanged.", json!({"type": "object"})),
    ///     |input: Value| async move { input },
    /// );
    /// # let _ = echo;
    /// ```
    pub fn new<F, Fut, O>(spec: ToolSpec, handler: F) -> Self
    where
        F: Fn(Value) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = O> + Send + 'static,
        O: IntoToolOutput + 'static,
    {
        Self::with_context(spec, move |input, _| handler(input))
    }

    /// Creates a tool whose closure also receives the [`ToolContext`].
    pub fn with_context<F, Fut, O>(spec: ToolSpec, handler: F) -> Self
    where
        F: Fn(Value, ToolContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = O> + Send + 'static,
        O: IntoToolOutput + 'static,
    {
        Self {
            spec,
            handler: Arc::new(move |input, context| {
                handler(input, context)
                    .map(IntoToolOutput::into_tool_output)
                    .boxed()
            }),
        }
    }

    /// Creates a tool whose input is deserialized into `I` first.
    ///
    /// Inputs that do not match `I` are reported to the model as an error
    /// result instead of reaching the handler.
    ///
    /// ```rust
    /// use rainy_sdk::agent::{FnTool, ToolSpec};
    /// use serde::Deserialize;
    /// use serde_json::json;
    ///
    /// #[derive(Deserialize)]
    /// struct Add { a: i64, b: i64 }
    ///
    /// let add = FnTool::typed(
    ///     ToolSpec::new(
    ///         "add",
    ///         "Adds two integers and returns the sum.",
    ///         json!({
    ///             "type": "object",
    ///             "properties": {"a": {"type": "integer"}, "b": {"type": "integer"}},
    ///             "required": ["a", "b"],
    ///             "additionalProperties": false
    ///         }),
    ///     ),
    ///     |input: Add| async move { (input.a + input.b).to_string() },
    /// );
    /// # let _ = add;
    /// ```
    pub fn typed<I, F, Fut, O>(spec: ToolSpec, handler: F) -> Self
    where
        I: DeserializeOwned + Send + 'static,
        F: Fn(I) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = O> + Send + 'static,
        O: IntoToolOutput + 'static,
    {
        let handler = Arc::new(handler);
        Self {
            spec,
            handler: Arc::new(move |input, _| match serde_json::from_value::<I>(input) {
                Ok(input) => handler(input).map(IntoToolOutput::into_tool_output).boxed(),
                Err(error) => {
                    futures::future::ready(ToolOutput::error(format!("invalid input: {error}")))
                        .boxed()
                }
            }),
        }
    }
}

impl ToolHandler for FnTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(&self, input: Value, context: ToolContext) -> BoxFuture<'_, ToolOutput> {
        (self.handler)(input, context)
    }
}

impl fmt::Debug for FnTool {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FnTool")
            .field("spec", &self.spec)
            .finish_non_exhaustive()
    }
}

/// A registry of tools with bounded, concurrent, order-preserving execution.
///
/// Every call always yields a result: unknown tools, malformed arguments,
/// timeouts, and handler errors become `is_error` results so the
/// transcript stays valid for both protocols.
#[derive(Clone)]
pub struct Toolbox {
    tools: Vec<Arc<dyn ToolHandler>>,
    index: HashMap<String, usize>,
    specs: Arc<[ToolSpec]>,
    max_output_bytes: usize,
    timeout: Option<Duration>,
    concurrency: usize,
}

impl Default for Toolbox {
    fn default() -> Self {
        Self::new()
    }
}

impl Toolbox {
    /// Creates an empty registry.
    pub fn new() -> Self {
        Self {
            tools: Vec::new(),
            index: HashMap::new(),
            specs: Arc::from(Vec::new()),
            max_output_bytes: DEFAULT_MAX_TOOL_OUTPUT_BYTES,
            timeout: None,
            concurrency: 8,
        }
    }

    /// Registers a tool, rejecting invalid specs and duplicate names.
    pub fn register(&mut self, tool: impl ToolHandler + 'static) -> Result<&mut Self> {
        self.register_shared(Arc::new(tool))
    }

    /// Registers an already shared tool.
    pub fn register_shared(&mut self, tool: Arc<dyn ToolHandler>) -> Result<&mut Self> {
        let spec = tool.spec().clone();
        spec.validate()?;
        if self.index.contains_key(&spec.name) {
            return Err(RainyError::ValidationError(format!(
                "duplicate tool name `{}`",
                spec.name
            )));
        }
        self.index.insert(spec.name.clone(), self.tools.len());
        self.tools.push(tool);
        let mut specs = self.specs.to_vec();
        specs.push(spec);
        self.specs = Arc::from(specs);
        Ok(self)
    }

    /// Consuming variant of [`Self::register`] for builder-style setup.
    pub fn with_tool(mut self, tool: impl ToolHandler + 'static) -> Result<Self> {
        self.register(tool)?;
        Ok(self)
    }

    /// Sets the maximum bytes of one tool result (minimum 64).
    pub fn with_max_output_bytes(mut self, max_bytes: usize) -> Self {
        self.max_output_bytes = max_bytes.max(64);
        self
    }

    /// Sets a per-call timeout. Requires a Tokio runtime with time enabled.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Sets how many tool calls from one turn may run at once (minimum 1).
    pub fn with_concurrency(mut self, concurrency: usize) -> Self {
        self.concurrency = concurrency.max(1);
        self
    }

    /// Returns the declarations in registration order.
    pub fn specs(&self) -> &[ToolSpec] {
        &self.specs
    }

    /// Returns a registered tool by name.
    pub fn get(&self, name: &str) -> Option<&Arc<dyn ToolHandler>> {
        self.index.get(name).map(|index| &self.tools[*index])
    }

    /// Returns the number of registered tools.
    pub fn len(&self) -> usize {
        self.tools.len()
    }

    /// Returns whether no tools are registered.
    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }

    /// Executes one call and always returns a result for its identifier.
    pub async fn execute(&self, call: &AgentToolCall, turn: usize) -> AgentToolResult {
        let output = match (self.get(&call.name), &call.parse_error) {
            (_, Some(error)) => ToolOutput::error(format!(
                "tool arguments were not valid JSON ({error}); retry with a JSON object"
            )),
            (None, None) => ToolOutput::error(format!(
                "unknown tool `{}`; use one of the declared tools",
                call.name
            )),
            (Some(tool), None) => {
                let context = ToolContext {
                    call_id: call.id.clone(),
                    turn,
                };
                let future = tool.call(call.input.clone(), context);
                match self.timeout {
                    Some(limit) => tokio::time::timeout(limit, future)
                        .await
                        .unwrap_or_else(|_| {
                            ToolOutput::error(format!(
                                "tool timed out after {} ms",
                                limit.as_millis()
                            ))
                        }),
                    None => future.await,
                }
            }
        };
        AgentToolResult::new(call, output.truncate(self.max_output_bytes))
    }

    /// Executes calls concurrently and returns results in call order.
    pub async fn execute_all(&self, calls: &[AgentToolCall], turn: usize) -> Vec<AgentToolResult> {
        futures::stream::iter(calls.iter().map(|call| self.execute(call, turn)))
            .buffered(self.concurrency)
            .collect()
            .await
    }
}

impl fmt::Debug for Toolbox {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Toolbox")
            .field(
                "tools",
                &self.specs.iter().map(|spec| &spec.name).collect::<Vec<_>>(),
            )
            .field("max_output_bytes", &self.max_output_bytes)
            .field("timeout", &self.timeout)
            .field("concurrency", &self.concurrency)
            .finish()
    }
}
