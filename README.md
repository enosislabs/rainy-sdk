# Rainy SDK

[![Crates.io](https://img.shields.io/crates/v/rainy-sdk.svg)](https://crates.io/crates/rainy-sdk)
[![Documentation](https://docs.rs/rainy-sdk/badge.svg)](https://docs.rs/rainy-sdk)
[![CI](https://github.com/enosislabs/rainy-sdk/actions/workflows/ci.yml/badge.svg)](https://github.com/enosislabs/rainy-sdk/actions/workflows/ci.yml)
[![Security](https://github.com/enosislabs/rainy-sdk/actions/workflows/security.yml/badge.svg)](https://github.com/enosislabs/rainy-sdk/actions/workflows/security.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

`rainy-sdk` is an asynchronous Rust client for protocol-compatible inference
services. It keeps the wire protocol at the center of the API:

- OpenAI-compatible Chat Completions
- OpenAI-compatible Responses
- native Anthropic-compatible Messages
- OpenAI-compatible embeddings
- optional Rainy model discovery, health, search, and response-envelope helpers

The same `RainyClient` can speak to the default Rainy service or to a compatible
custom endpoint. It sends the request you build; it does not perform model
discovery or account calls before inference.

## Installation

```toml
[dependencies]
rainy-sdk = "0.7.0"
tokio = { version = "1.54", features = ["macros", "rt-multi-thread"] }
futures = "0.3"
```

The crate requires Rust 1.98.0 or newer and uses Rustls for HTTPS.

Optional features are additive and disabled by default:

| Feature | Purpose |
| --- | --- |
| `rate-limiting` | Opt-in local request limiting using `governor`. |
| `tracing` | Opt-in retry diagnostics through `tracing`. |
| `cache` | Compatibility feature for future cache integrations. |
| `rainy-account` | Opt-in JWT/session, profile, usage, and API-key management. |
| `agent` | Opt-in provider-neutral tool-using agent loop (no extra dependencies). |
| `legacy` | Opt-in compatibility types and older helper methods. |

For example, enable account/session APIs only in an application that needs
them:

```toml
rainy-sdk = { version = "0.7.0", features = ["rainy-account"] }
```

## Quick start

Keep the API key in an environment variable and create a client:

```rust,no_run
use rainy_sdk::{ChatCompletionRequest, ChatMessage, RainyClient};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = RainyClient::with_api_key(std::env::var("RAINY_API_KEY")?)?;
    let request = ChatCompletionRequest::new(
        "compatible/chat-model",
        vec![ChatMessage::user("Explain ownership in Rust in two sentences.")],
    )
    .with_max_completion_tokens(200)
    .with_temperature(0.2);

    let response = client.create_chat_completion(request).await?;
    println!("{}", response.choices[0].message.content);
    Ok(())
}
```

## Configuration and compatible endpoints

Rainy is the default backend. Configure an exact versioned base URL when using
another OpenAI-compatible service:

```rust,no_run
use rainy_sdk::{AuthConfig, RainyClient};

# fn example() -> Result<(), Box<dyn std::error::Error>> {
let config = AuthConfig::new(std::env::var("API_KEY")?)
    .with_api_base_url("https://example-compatible-provider.com/v1")
    .with_timeout(60)
    .with_retry(false);
let client = RainyClient::with_config(config)?;
# let _ = client;
# Ok(())
# }
```

If `api_base_url` is not set, a root host is routed to `/api/v1`. A configured
base URL that already has a path, such as `/v1`, is used directly. HTTPS is
required by default; plain HTTP is accepted only for loopback test servers.

Authentication is selected by protocol. Chat, Responses, embeddings, and
Rainy extensions use `Authorization: Bearer ...`. Messages uses
`x-api-key: ...` and `anthropic-version: 2023-06-01`.

To target a compatible Messages deployment that requires another API version,
configure it on the client:

```rust,no_run
use rainy_sdk::{AuthConfig, RainyClient};

# fn example() -> Result<(), Box<dyn std::error::Error>> {
let client = RainyClient::with_config(AuthConfig::new(std::env::var("API_KEY")?))?
    .with_anthropic_version("2024-10-22")?;
# let _ = client;
# Ok(())
# }
```

## Chat Completions

Use `ChatCompletionRequest` for compact text messages. Use
`OpenAIChatCompletionRequest` when replaying full tool-call history or sending
multimodal content:

```rust,no_run
use rainy_sdk::{
    FunctionDefinition, OpenAIChatCompletionRequest, OpenAIChatMessage, OpenAIContentPart,
    OpenAIMessageContent,
    ReasoningConfig, ResponseFormat, Tool, ToolType,
};

# fn example() -> rainy_sdk::Result<()> {
let request = OpenAIChatCompletionRequest::new(
    "compatible/chat-model",
    vec![OpenAIChatMessage::user(r#"Describe this image."#)],
)
.with_response_format(ResponseFormat::JsonObject)
.with_reasoning_config(ReasoningConfig::effort("high"))
.with_tools(vec![Tool {
    r#type: ToolType::Function,
    function: FunctionDefinition::new("lookup")
        .with_description("Look up a value")
        .with_parameters(rainy_sdk::serde_json::json!({
            "type": "object",
            "properties": {"key": {"type": "string"}}
        })),
}]);

let multimodal = OpenAIChatMessage::user(OpenAIMessageContent::parts(vec![
    OpenAIContentPart::text("This is text"),
]));
let _ = (request, multimodal);
# Ok(())
# }
```

`OpenAIContentPart` also provides image URL, input audio, and file variants.
Tool calls and tool results are retained as typed message fields, while
provider-specific replay metadata remains available through opaque extension
fields.

For streamed Chat tool calls, `ToolCallAccumulator` combines indexed argument
and name fragments and bounds memory use (128 calls, 1 MiB per call, and 8 MiB
per turn by default). After the assistant turn ends, deserialize arguments
into your own type; validate them and apply your tool authorization policy
before executing anything:

```rust,no_run
use rainy_sdk::ToolCallAccumulator;

fn finish_tool_calls(accumulator: ToolCallAccumulator) -> Result<(), Box<dyn std::error::Error>> {
    for call in accumulator.finish()? {
        let args: rainy_sdk::serde_json::Value = call.function.parse_arguments()?;
        let key = args
            .get("key")
            .and_then(|value| value.as_str())
            .unwrap_or_default();
        println!("Requested key: {key}");
    }
    Ok(())
}
```

Feed each streamed `ToolCall` delta into `push`. Use `with_limits` to set
smaller call-count and per-call limits when handling untrusted model output.

## Reasoning controls

OpenAI-compatible requests expose `reasoning`, `reasoning_effort`, and
`include_reasoning` directly. Stable effort values include `none`, `minimal`,
`low`, `medium`, `high`, `xhigh`, and `max`; unknown service-defined values can
be preserved with `ReasoningEffort::Custom` or a string conversion.

Effort and numeric budgets are intentionally different controls. The SDK never
converts an effort label into a guessed token count:

```rust,no_run
use rainy_sdk::{ChatCompletionRequest, ChatMessage, ReasoningConfig, RainyClient};

# fn example(client: &RainyClient) -> rainy_sdk::Result<()> {
let effort_request = ChatCompletionRequest::new(
    "compatible/reasoning-model",
    vec![ChatMessage::user("Think carefully, then answer.")],
)
.with_reasoning_effort("high")
.with_include_reasoning(true);

let explicit_budget = ChatCompletionRequest::new(
    "compatible/reasoning-model",
    vec![ChatMessage::user("Use an explicit budget.")],
)
.with_reasoning_config(ReasoningConfig::manual_budget(2048));

# let _ = (client, effort_request, explicit_budget);
# Ok(())
# }
```

## Responses

`ResponsesRequest` keeps the Responses wire shape open for built-in tools and
future-compatible input items:

```rust,no_run
use rainy_sdk::{RainyClient, ResponsesRequest};

# async fn example(client: &RainyClient) -> rainy_sdk::Result<()> {
let request = ResponsesRequest::text(
    "compatible/responses-model",
    "Summarize the supplied context.",
)
.with_reasoning_effort("medium")
.with_max_output_tokens(800)
.add_function_tool(
    "lookup",
    "Look up a value",
    rainy_sdk::serde_json::json!({"type": "object", "properties": {}}),
);

let response = client.create_response(request).await?.0;
println!("{}", response.text().unwrap_or_default());
# Ok(())
# }
```

Use `ResponsesRequest::function_call_output` together with
`with_previous_response_id` for a tool-call continuation. Responses streaming
returns `ResponsesEvent`, preserving the native event name and payload.

## Native Anthropic Messages

Messages has its own request and response types. Native thinking is never
translated into OpenAI reasoning. Current models use adaptive thinking with
`output_config.effort`; older models take an explicit `thinking.budget_tokens`:

```rust,no_run
use rainy_sdk::{AnthropicMessage, AnthropicMessageRequest, RainyClient};

# async fn example(client: &RainyClient) -> rainy_sdk::Result<()> {
let request = AnthropicMessageRequest::new(
    "compatible/messages-model",
    vec![AnthropicMessage::user("Give a concise answer.")],
    1024,
)
.with_system("You are concise.")
.with_adaptive_thinking()
.with_effort("medium");
// Older models: `.with_thinking(1024)` sends `{"type":"enabled","budget_tokens":1024}`.

let response = client.create_message(request).await?;
println!("{}", response.text());
# Ok(())
# }
```

`create_message_stream` returns native Anthropic event objects such as
`message_start`, `content_block_delta`, and `message_stop`.

Response content blocks the SDK does not model yet (server-tool results,
citations, compaction, and future types) decode as
`AnthropicContentBlock::Unknown` with their original JSON, and
`redacted_thinking` decodes as `RedactedThinking`, so they can be replayed
unchanged in the next request.

## Agents

The opt-in `agent` feature adds a small, provider-neutral agent loop built on
the same client. A tool is declared once with `ToolSpec` and rendered for
either protocol; `OpenAIChatModel` and `AnthropicMessagesModel` translate a
serializable transcript, and you can implement `AgentModel` for any other
backend or a test double.

```rust,no_run
use rainy_sdk::agent::{Agent, AnthropicMessagesModel, FnTool, Toolbox, ToolSpec};
use rainy_sdk::RainyClient;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
struct Weather {
    city: String,
}

# async fn example() -> Result<(), Box<dyn std::error::Error>> {
let client = Arc::new(RainyClient::with_api_key(std::env::var("RAINY_API_KEY")?)?);

let weather = FnTool::typed(
    ToolSpec::new(
        "get_weather",
        "Returns the current temperature in Celsius for a city name.",
        json!({
            "type": "object",
            "properties": {"city": {"type": "string"}},
            "required": ["city"],
            "additionalProperties": false
        }),
    )
    .with_strict(true),
    |input: Weather| async move { format!("18C in {}", input.city) },
);

let agent = Agent::builder(
    AnthropicMessagesModel::new(client, "claude-opus-5-5").with_adaptive_thinking(true),
)
.instructions("Answer briefly and use tools for live data.")
.tools(Toolbox::new().with_tool(weather)?)
.reasoning_effort("high")
.max_turns(8)
.build();

let run = agent.run("What's the weather in Paris?").await?;
println!("{} [{:?}, {} turns]", run.final_text, run.stop, run.turns);
# Ok(())
# }
```

The loop follows the guidance OpenAI and Anthropic publish for tool use:

- tool calls from one turn run concurrently (bounded by
  `Toolbox::with_concurrency`) and all results are returned together, in call
  order;
- unknown tools, malformed arguments, schema mismatches, timeouts, and handler
  errors are returned to the model as `is_error` results instead of aborting;
- tools from a turn that hit `max_tokens` or was refused are never executed,
  and `pause_turn` continues without new input;
- each assistant turn keeps its native payload, so reasoning content, thinking
  signatures, and unknown blocks are replayed exactly;
- runs are bounded by `max_turns`, `max_tool_calls_per_turn`, per-tool
  timeouts, and an output-size cap; `AgentHooks::before_tool_call` can allow,
  deny, or replace any call for guardrails and human approval.

`AgentRun::messages` is serializable; append `AgentMessage::user(...)` and pass
it to `Agent::run_messages` to continue a conversation.

## Streaming

All protocol streams use one bounded incremental SSE parser. It handles
fragmented network chunks, CRLF/LF line endings, multiple `data:` lines,
`[DONE]`, and future event names without exposing credentials in parser errors:

```rust,no_run
use futures::StreamExt;
use rainy_sdk::{ChatCompletionRequest, ChatMessage, RainyClient};

# async fn example(client: &RainyClient) -> rainy_sdk::Result<()> {
let request = ChatCompletionRequest::new(
    "compatible/chat-model",
    vec![ChatMessage::user("Write a short haiku about Rust.")],
);
let mut stream = client.chat_completion_stream(request).await?;
while let Some(chunk) = stream.next().await {
    if let Some(delta) = chunk?.choices.first().and_then(|choice| choice.delta.content.as_deref()) {
        print!("{delta}");
    }
}
# Ok(())
# }
```

Use `chat_completion_stream_events` when billing or unknown named events are
useful. Standard inference POSTs are sent once; only explicitly safe discovery
operations use the configured retry policy.

## Embeddings

```rust,no_run
use rainy_sdk::{EmbeddingEncodingFormat, EmbeddingsRequest, RainyClient};

# async fn example(client: &RainyClient) -> rainy_sdk::Result<()> {
let request = EmbeddingsRequest::text("compatible/embedding-model", "Rainy embeddings")
    .with_encoding_format(EmbeddingEncodingFormat::Float)
    .with_dimensions(768);
let response = client.create_embeddings(request).await?;
println!("{} embedding(s)", response.data.len());
# Ok(())
# }
```

## Explicit Rainy extensions

Model discovery is an explicit opt-in operation, not an inference preflight:

```rust,no_run
use rainy_sdk::{ModelSelectionCriteria, RainyClient};

# async fn example(client: &RainyClient) -> rainy_sdk::Result<()> {
let models = client
    .select_models(ModelSelectionCriteria {
        required_input_modalities: vec!["text".to_string()],
        require_tools: Some(true),
        ..Default::default()
    })
    .await?;
for model in models {
    println!("{}", model.id);
}
# Ok(())
# }
```

The catalog helpers operate only on public model identifiers, architecture,
pricing, supported parameters, and generic capability flags. Health, search,
and Rainy response-envelope helpers are similarly additive extensions.

## Optional session/account APIs

`RainySessionClient` is not compiled into the default feature set. Enable
`rainy-account` when a separate application component needs JWT login, profile,
usage, or API-key management:

```rust,no_run
use rainy_sdk::RainySessionClient;

# async fn example() -> Result<(), Box<dyn std::error::Error>> {
let mut session = RainySessionClient::new()?;
let login = session
    .login(
        &std::env::var("RAINY_EMAIL")?,
        &std::env::var("RAINY_PASSWORD")?,
    )
    .await?;
println!("signed in as {}", login.user.email);
# Ok(())
# }
```

Session tokens are held in memory, redacted from the session client's `Debug`
output, and should never be logged or committed.

## Errors and security

Fallible methods return `Result<T, RainyError>`. Error bodies and successful
JSON responses are bounded, SSE frames are bounded, redirects are disabled,
and diagnostic messages avoid raw request URLs and credential values. API keys
must be visible ASCII; credential headers are encoded once per client and
marked sensitive so HTTP/2 header compression never indexes them.

Use `RainyError::is_retryable` and `retry_after` for explicit recovery logic.
Use `RainyError::is_access_denied` when the service rejects a model or
capability; retain `RainyError::code` only as an opaque service-defined value.
The SDK does not perform account-policy preflights or encode private
authorization rules.
Do not automatically replay an inference POST: a retry can duplicate model work
or billing when the server accepted the original request.

## Development

See [`CONTRIBUTING.md`](CONTRIBUTING.md) for the contribution workflow and
[`SECURITY.md`](SECURITY.md) for security reports. The release validation matrix
includes minimal/default, no-default-feature, legacy, and all-feature checks.

```bash
cargo fmt --all -- --check
cargo check --locked --all-targets --all-features
cargo test --locked --all-features
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo doc --locked --all-features --no-deps
cargo package --locked --list
```

## License

Apache-2.0. See [LICENSE](LICENSE).
