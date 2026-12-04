# CHANGELOG

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [Unreleased]

### Added

- Added a bounded `ToolCallAccumulator` for assembling fragmented Chat stream
  tool calls (128 calls, 1 MiB per call, 8 MiB per turn by default), plus
  typed JSON argument deserialization for completed calls. Applications remain
  responsible for validating arguments and authorizing tool execution.

### Changed

- Split the CI library-archive size budget by feature set: the default build
  remains capped at 10 MiB, while the opt-in all-features build has a 14 MiB
  cap to cover the agent and legacy APIs without changing release optimization.
- Keep the repository lockfile on `serde_json` 1.0.151 after benchmarking found
  faster JSON response parsing than 1.0.154; `cargo audit` reports no known
  vulnerability for the locked version.

## [0.7.0] - 2026-12-04

### Added

- Added the opt-in `agent` feature: a provider-neutral, reusable agent layer
  with `ToolSpec`, `ToolHandler`, `FnTool` (raw and typed inputs), a
  concurrent `Toolbox`, a serializable `AgentMessage` transcript, the
  `AgentModel` backend trait with `OpenAIChatModel` and
  `AnthropicMessagesModel`, and a bounded `Agent` loop with `AgentHooks`
  for guardrails and human approval. It adds no dependencies.
- Added `AnthropicMessageRequest::with_adaptive_thinking` and `with_effort`
  for the native `thinking: {"type":"adaptive"}` and `output_config.effort`
  fields.
- Added `AnthropicMessageResponse::tool_uses`, `Tool::function`, and
  `FunctionDefinition::with_strict`.

### Changed

- **Breaking:** `AnthropicContentBlock` gained `RedactedThinking` and
  `Unknown(Value)` variants, and `FunctionDefinition` gained a `strict` field.
  Exhaustive matches and struct literals must handle them.
- Raised minimum dependency versions to the latest stable releases
  (`reqwest` 0.13.5, `tokio` 1.54.1, `serde_json` 1.0.154, `thiserror`
  2.0.21, `url` 2.5.9, `uuid` 1.29.3) and refreshed `Cargo.lock`.
- Removed the direct `rand` dependency; retry jitter now uses the standard
  library, shrinking the default dependency graph.
- CI now runs the all-feature, no-default-feature, `legacy`, and `agent`
  feature matrix.

### Fixed

- Anthropic responses containing `redacted_thinking`, server-tool, citation,
  or other unmodeled content blocks no longer fail to deserialize; the
  original JSON is preserved for replay.
- Retry backoff no longer produces zero or unbounded delays for non-finite or
  negative multipliers or very large attempt counts.
- Configuring both budgeted and adaptive thinking is rejected by validation.

### Security

- Credential headers are computed once per client and marked sensitive,
  so they are excluded from HTTP/2 HPACK indexing and debug output, and the
  API key is no longer re-formatted on every request.
- API keys must be visible ASCII, rejecting keys that previously passed
  validation but failed late in the transport.

## [0.6.51] - 2026-09-02

### Added

- Added `RainyError::is_access_denied()` as a stable, protocol-level way for
  applications to handle service-denied models or capabilities without
  matching private or service-specific policy rules.

### Changed

- Clarified that machine-readable error codes remain opaque service values and
  that the public SDK does not perform account-policy preflights or bundle
  private authorization logic.

## [0.6.50] - 2026-08-30

### Changed

- Reorganized the public SDK around OpenAI-compatible Chat Completions,
  Responses, embeddings, and native Anthropic Messages protocols.
- Reused one bounded incremental SSE parser for all supported streaming
  protocols, including fragmented chunks, CRLF/LF framing, multiple data
  lines, completion sentinels, and unknown event names.
- Made reasoning effort a typed wire value and kept explicit numeric budgets
  separate from effort labels. No effort-to-budget conversion is performed.
- Made account/session APIs opt-in through `rainy-account`; the default
  inference build remains API-key and protocol focused.
- Reduced default features to an empty set. Rate limiting and tracing remain
  available as explicit additive features.

### Security

- Added protocol-specific authentication headers for Bearer and native
  `x-api-key`/version requests.
- Disabled redirects for authenticated requests and restricted plain HTTP to
  loopback test URLs.
- Added bounded request, response, error, and SSE frame handling.
- Redacted credentials from client and session diagnostics and avoided raw
  request URLs in error messages.
- Inference POST requests are sent once; only explicitly safe operations use
  automatic retry behavior.

### Removed

- Removed obsolete provider-specific model constants, thinking-level
  validators, and provider-era request architecture.
- Removed the obsolete provider-specific thinking example and private
  capability inventories from the package surface.

## [0.6.16] - 2026-08-23

### Added

- Added configurable versioned API URLs for compatible deployments that expose routes under `/v1`, `/openai/v1`, or another prefix.
- Added a typed OpenAI-compatible embeddings API with text and token batches, float or base64 output, dimensions, metadata, and forward-compatible fields.
- Added model catalog metadata and selectors for Rainy tiers, modalities, tools, structured output, reasoning, and organization/privacy access.
- Expanded the Responses workflow with reasoning composition, hosted and strict function tools, tool limits, prompt-cache and streaming options, function-call continuation items, and response output helpers.

### Changed

- Responses examples and model selection now support dynamic IDs such as `gpt-5.6-sol`, `gpt-5.6-terra`, and `gpt-5.6-luna` when the configured service exposes them.
- Unknown catalog fields remain available through flattened metadata for forward compatibility.

### Fixed

- Model-tier, organization, privacy, tool, and reasoning entitlement failures now map to `RainyError::AccessDenied` with structured API details.

## [0.6.15] - 2026-08-21

### ⚡ Performance and Dependency Refresh

- Pinned the SDK and CI toolchain to Rust/Cargo 1.98.0 with Edition 2024.
- Migrated the HTTP transport to Reqwest 0.13 with explicit Rustls and HTTP/2 support.
- Reduced default dependency features and kept legacy Chrono/UUID support opt-in.
- Added native `rainy.billing` SSE classification while preserving OpenAI-compatible stream events.
- Added tracked client, serialization, and SSE parsing benchmarks with balanced and maximum-performance release profiles.

### ✅ Validation

- Restored reasoning, thinking-level, token-count, and billing-event validation paths removed during the release preparation changes.
- Updated CI, documentation, and release checks for the Rust 1.98 toolchain.

## [0.6.14] - 2026-04-08

### ⚠️ Breaking Change: Cowork Deprecated and Removed

- The `cowork` surface has been fully deprecated and removed from the SDK.
- Removed the `cowork` feature flag from `Cargo.toml`.
- Removed legacy `cowork` modules and endpoints:
  - `src/cowork.rs`
  - `src/endpoints/cowork.rs`
  - exports/re-exports in `src/lib.rs` and `src/endpoints/mod.rs`
  - `RainyClient::get_cowork_profile(...)`
- Removed `ra-cowork...` API key compatibility:
  - `AuthConfig::validate()` now accepts only the standard `ra-{48 hex}` format.
  - removed `AuthConfig::is_cowork_key()`.
- Updated documentation and tests to reflect full `cowork` removal.

### 🚀 OpenAI/GPT-5 Request Parity and Responses v3 Coverage

- Extended `ChatCompletionRequest` and `OpenAIChatCompletionRequest` with modern compatibility fields used by OpenAI-style runtimes and Rainy v3 passthrough, including:
  - `max_completion_tokens`
  - `stream_options`
  - `parallel_tool_calls`
  - `seed`
  - `prompt_cache_key`
  - `provider_options`
  - `prompt_cache_retention`
  - `reasoning`
  - `include_reasoning`
  - `metadata`
  - `service_tier`
  - `store`
  - `safety_identifier`
  - `modalities`
  - `audio`
  - `prediction`
  - `verbosity`
  - `web_search_options`
  - `functions`
  - `function_call`
- Added new builders for these fields across both chat request shapes, including `with_max_completion_tokens`, `with_stream_options`, `with_reasoning`, `with_include_reasoning`, `with_service_tier`, and `with_metadata`.
- Strengthened OpenAI compatibility validation to reject invalid `max_completion_tokens` values (`0`).
- Extended `ResponsesRequest` for newer GPT-5/Responses patterns with additional fields and builders:
  - request-level controls: `include_reasoning`, `parallel_tool_calls`, `metadata`, `service_tier`, `store`, `safety_identifier`, `provider_options`, `prompt_cache_retention`
  - workflow controls: `text`, `instructions`, `include`, `previous_response_id`, `conversation`, `prompt`, `background`, `context_management`, `truncation`
- Extended `ResponsesApiResponse` with optional response lifecycle fields:
  - `status`
  - `error`
  - `incomplete_details`

### ⚡ Streaming Reliability and Native Event Support

- Added typed chat stream events to support Rainy/OpenAI-compatible SSE payload diversity without parse breakage:
  - `ChatStreamEvent::Chunk(ChatCompletionStreamResponse)`
  - `ChatStreamEvent::Billing(RainyBillingStreamEvent)`
  - `ChatStreamEvent::Raw(serde_json::Value)`
- Added `ChatStreamEvent::from_value(...)` for deterministic event classification.
- Added new client method:
  - `chat_completion_stream_events(...)`
- Updated existing chunk-only stream methods to internally consume the typed stream and ignore non-chunk native events instead of failing parsing:
  - `chat_completion_stream(...)`
  - `create_openai_chat_completion_stream(...)`
- Added new endpoint helpers for native stream event access:
  - `create_chat_completion_stream_events(...)`
  - `create_openai_chat_completion_stream_events(...)`

### 📦 Envelope Mode and Metadata Hardening

- Added envelope-returning chat methods on `RainyClient`:
  - `chat_completion_envelope(...)`
  - `openai_chat_completion_envelope(...)`
- Added endpoint-level convenience wrappers:
  - `create_chat_completion_envelope(...)`
  - `create_openai_chat_completion_envelope(...)`
- Updated `RequestMetadata` extraction and shape:
  - Added `rainy_sanitized_params`
  - Added `rainy_billing_adjustment`
  - Added `rainy_billing_outstanding_credits`
  - Removed public markup exposure (`rainy_markup_percent`) from metadata parsing/output

### 🔎 Search API Expansion (Native Methods)

- Added first-class typed search responses:
  - `SearchResultItem`
  - `SearchResponse`
  - `SearchExtractResponse`
- Added native methods on `RainyClient`:
  - `search(query, depth, max_results)`
  - `search_extract(urls)`
- Kept `research(...)` compatibility while routing through the native search path internally.

### 🧹 Legacy Static Model Noise Reduction

- Removed static model-per-plan fallback logic from legacy compatibility assembly.
- Removed static offline single-model fallback to avoid embedding stale catalog assumptions.

### ✅ Tests and Validation

- Added/updated tests in:
  - `tests/openai_chat_api_test.rs`
  - `tests/responses_api_test.rs`
  - `tests/research_test.rs`
- New coverage includes:
  - modern OpenAI request field serialization
  - GPT-5/Responses request field serialization
  - streaming event parsing (chunk + billing event handling)
  - native method surface availability (`search`, `search_extract`, stream events)
  - extended Responses API response deserialization (`status`, `error`, `incomplete_details`)
- Validation executed:
  - `cargo test -q` ✅
  - `cargo test --all-features -q` ✅

---

## [0.6.13] - 2026-03-28

### 🔧 Fix CI Documentation Dead-Link Check

- Fixed `docs.yml` "Generate coverage report for docs" step failing on valid rustdoc output.
  `cargo-deadlinks` reports false positives for internal `.../dispatcher` paths that rustdoc
  generates for enums and traits. The previous line-by-line `grep -Ev` filter stripped the
  detail lines but left the `Found invalid urls in ...` header lines intact, causing the
  subsequent `grep -Eq 'Found invalid urls'` check to always trigger and fail the job.
- New approach: grep `does not exist` lines directly and exclude only `dispatcher` hits.
  The job now only fails when there are genuine broken links unrelated to dispatcher paths.

---

## [0.6.12] - 2026-03-26

### 🚀 Model Capability Registry v2 + Selector Helpers

- Added support for `rainy_capabilities_v2` in `/api/v1/models/catalog` deserialization:
  - `RainyCapabilitiesV2`
  - reasoning controls/profiles/toggles types
  - multimodal and accepted-parameter capability blocks
- Extended `ModelCatalogItem` with:
  - `rainy_capabilities_v2`
  - typed `pricing` metadata for ranking helpers
- Added SDK helpers for dynamic model discovery:
  - `select_models(...)` free function and `RainyClient::select_models(...)`
  - `build_reasoning_config(...)` free function and `RainyClient::build_reasoning_config(...)`
- Selector default ranking order:
  - lowest prompt cost
  - then lowest completion cost
  - then highest context length
- Added tests for:
  - v2 capability deserialization
  - selector ranking/filter behavior
  - provider-aware reasoning payload builder

### Validation

- `cargo fmt` - passes
- `cargo test --test responses_api_test` - passes

---

## [0.6.11] - 2026-03-05

### 🚀 OpenAI Chat Replay Support for Agent Tool Loops

- Added a new OpenAI-compatible chat surface for `/api/v1/chat/completions`:
  - `OpenAIChatCompletionRequest`
  - `OpenAIChatCompletionResponse`
  - `OpenAIChatMessage`
  - multimodal `OpenAIMessageContent` / `OpenAIContentPart`
  - tool replay payloads `OpenAIToolCall` / `OpenAIFunctionCall`
- Added `RainyClient` methods for full tool-history replay without external wrappers:
  - `create_openai_chat_completion`
  - `create_openai_chat_completion_stream`
- Preserved backwards compatibility by keeping the existing simplified `ChatCompletionRequest`
  API unchanged for simple text-first chat flows.
- Added `tests/openai_chat_api_test.rs` covering:
  - serialization of assistant `tool_calls`
  - serialization of `tool` role follow-up messages
  - multimodal content serialization
  - deserialization of tool-call aware responses
  - public client surface availability
- Updated `README.md` with the new release version and a practical example of replaying
  tool history in agent runtimes.

### Validations

- `cargo fmt` - passes
- `cargo test` - passes
- `cargo clippy --all-targets --all-features` - passes
- `cargo doc --no-deps` - passes

---

## [0.6.10] - 2026-02-27

### 🚀 Rainy API v3 Compatibility (Responses + Tool Calling)

- Added Responses API support on `RainyClient`:
  - `create_response`
  - `create_response_envelope`
  - `create_response_stream`
  - `get_models_catalog`
- Added new models for v3 Responses compatibility:
  - `ResponsesRequest`
  - `ResponsesApiResponse`
  - `ResponsesUsage`
  - `RainyEnvelope<T>` and envelope metadata (`CompatWarning`, `FeaturesUsed`, `ReasoningMeta`)
  - catalog capability models (`ModelCatalogItem`, `RainyCapabilities`, `CapabilityFlag`)
- Added `ResponsesRequest` builders for reasoning and Responses-style function tools.
- Extended `RequestMetadata` with Rainy v3 headers:
  - `compat_warnings`
  - `response_mode`
  - `billing_plan`
  - `rainy_credits_charged`
  - `rainy_markup_percent`
  - `rainy_daily_credits_remaining`
- Added `tests/responses_api_test.rs` to cover:
  - reasoning/tool request serialization
  - catalog capability deserialization
  - Responses API surface availability

---

## [0.6.9] - 2026-02-26

### 📚 Documentation CI Reliability

- **Docs Workflow Fix**: `docs.yml` now keeps `cargo-deadlinks` enabled while filtering known Rustdoc-generated `.../dispatcher` false positives that were breaking the "Generate Documentation" job.

---

## [0.6.8] - 2026-02-26

### 📚 Documentation / Release Validation

- **Missing Docs Fix**: Added Rustdoc comments across `src/session.rs` public types and methods so release pre-validation (`-D missing-docs`) passes.

---

## [0.6.7] - 2026-02-26

### 🔧 Release Validation Fixes

- **Clippy Pre-Release Fix**: Allowed deprecated usage only inside legacy endpoint modules so `clippy -D warnings` passes under `--all-features`.
- **Dead Code Cleanup**: Removed unused legacy `ResearchRequest` type after the v3 search endpoint migration.

---

## [0.6.6] - 2026-02-26

### 🚀 Rainy API v3 Migration (Production Readiness)

- **Default Base URL Updated**: SDK now defaults to the Rainy API v3 service host (`https://api.enosislabs.com`).
- **Route Safety Fix**: Internal URL building now separates root routes (`/health`) from API routes (`/api/v1/*`) to avoid prefixing mistakes.
- **Health Endpoint Alignment**: `health_check()` and `detailed_health_check()` now call v3 root health endpoints correctly.
- **Search Migration**: `RainyClient::research()` now maps to Rainy API v3 `/api/v1/search` and returns a legacy-compatible synthesized result payload.
- **Session Client Added**: Introduced `RainySessionClient` for JWT/session endpoints (auth, keys, usage, orgs) to keep API-key and session flows separated.
- **Legacy Method Deprecations**: Marked v2-style `RainyClient` account/keys/usage helpers as deprecated in favor of `RainySessionClient`.
- **Migration Documentation**: Added `MIGRATION.md` with v2 -> v3 method mapping and rollout checklist.

### 🛡️ Security / Surface Area

- Clarified security guidance and trust-boundary split (`RainyClient` vs `RainySessionClient`) in documentation.

---

## [0.6.4] - 2026-02-09

### 🛡️ Security Fixes

- **Dependency Update**: Upgraded `bytes` crate to v1.11.1 to resolve RUSTSEC-2026-0007 (Integer overflow in `BytesMut::reserve`).

---

## [0.6.3] - 2026-02-09

### 🔧 Bug Fixes & Improvements

- **Enhanced Error Handling**: Improved API error response parsing with better error context
- **Research API Stability**: Fixed async mode handling for long-running research operations
- **Serialization Improvements**: Better JSON serialization for research responses

### 📦 Dependencies

- Updated `reqwest` to 0.12 for improved HTTP client performance
- Updated `tokio` to 1.47 with full async features
- Updated `anyhow` to 1.0.99 for better error handling

### 📚 Documentation

- Improved inline documentation for research module types
- Added more examples for `ResearchConfig` builder patterns
- Enhanced API reference documentation

### ⚙️ Internal Improvements

- **SSE Streaming Reliability**: Enhanced Server-Sent Events parsing with better error recovery
- **Request Metadata**: Improved response header extraction for better telemetry
- **Type Safety**: Enhanced type definitions for better compile-time guarantees

---

## [0.6.2] - 2026-01-29

### 🌐 Web Research Integration

Rainy SDK v0.6.2 enables the new **Web Research API**, adding support for deep research capabilities using multiple providers (Exa and Tavily).

#### Added

- **`ResearchProvider` Enum**: Support for `Exa` (Deep Search) and `Tavily` (Fast Search).
- **`ResearchDepth` Enum**: configuration for `Basic` (fast) vs `Advanced` (thorough) research.
- **`ResearchConfig`**: Builder-pattern configuration struct for research requests.
- **`RainyClient::research()`**: Unified method for performing web research.
- **Async Support**: `async_mode` flag for long-running research tasks.

#### Example

```rust
use rainy_sdk::{RainyClient, search::ResearchConfig, models::{ResearchProvider, ResearchDepth}};

let client = RainyClient::with_api_key("your-key")?;
let config = ResearchConfig::new()
    .with_provider(ResearchProvider::Exa)
    .with_depth(ResearchDepth::Advanced);

let response = client.research("Latest Rust ecosystem updates", Some(config)).await?;
```

---

## [0.6.1] - 2026-01-24

### 🚀 Performance Improvements

Added a dedicated endpoint for fetching available models, reducing the payload size compared to fetching full capabilities.

#### Added

- Added endpoint-level model listing support for plan-aware integrations.

---

## [0.5.3] - 2026-01-22

### 📚 Documentation Fixes

This release fixes missing documentation that caused CI failures with `cargo doc -D missing-docs`.

#### Fixed

##### Missing Documentation in `models.rs`

- Added doc comment to `ResponseFormat::JsonSchema` variant's `json_schema` field
- Added doc comments to `ToolChoice::Tool` variant's `r#type` and `function` fields

## [0.5.0] - 2025-01-19

### 🚀 Major Feature: Gemini 3 Models with Advanced Thinking Capabilities

Rainy SDK v0.5.0 introduces **complete support for Google's Gemini 3 model family** with advanced thinking capabilities, thought signatures, and enhanced reasoning features.

#### Added

##### New Gemini 3 Models

- **`GOOGLE_GEMINI_3_PRO`**: `gemini-3-pro-preview` - Advanced reasoning with thinking capabilities
- **`GOOGLE_GEMINI_3_FLASH`**: `gemini-3-flash-preview` - Fast, intelligent responses with multimodal support
- **`GOOGLE_GEMINI_3_PRO_IMAGE`**: `gemini-3-pro-image-preview` - Native image generation with contextual understanding

##### Thinking Capabilities (`ThinkingConfig`)

- **`ThinkingLevel`**: Control reasoning depth (Minimal, Low, Medium, High)
  - Gemini 3 Pro: Low, High
  - Gemini 3 Flash: Minimal, Low, Medium, High
- **`thinking_budget`**: Token budget control for Gemini 2.5 models (-1 for dynamic, 0 to disable)
- **`include_thoughts`**: Enable/disable thought summaries in responses
- **Predefined Configurations**:
  - `ThinkingConfig::high_reasoning()` - Optimized for complex tasks
  - `ThinkingConfig::fast_response()` - Optimized for speed
  - `ThinkingConfig::gemini_3()` - Gemini 3 specific configuration
  - `ThinkingConfig::gemini_2_5()` - Gemini 2.5 specific configuration

##### Thought Signatures Support

- **`ContentPart`**: Enhanced content structure supporting:
  - Text content
  - Function calls with arguments
  - Function responses
  - Thought signatures (encrypted reasoning context)
  - Thought markers for reasoning content
- **`EnhancedChatMessage`**: Multi-part messages with thought signature preservation
- **Automatic Validation**: Required for Gemini 3 function calling

##### Enhanced Usage Statistics

- **`EnhancedUsage`**: Extended usage tracking including:
  - `prompt_tokens`: Input token count
  - `completion_tokens`: Output token count
  - `total_tokens`: Combined token count
  - `thoughts_token_count`: Thinking tokens used (Gemini 3 & 2.5)

##### New Request Methods

- **`with_thinking_config()`**: Set complete thinking configuration
- **`with_thinking_level()`**: Set thinking level directly
- **`with_thinking_budget()`**: Set thinking budget for Gemini 2.5
- **`with_include_thoughts()`**: Enable thought summaries
- **`supports_thinking()`**: Check if model supports thinking
- **`requires_thought_signatures()`**: Check if model requires signatures

##### Enhanced Validation

- **`validate_thinking_config()`**: Validate thinking parameters for specific models
- **Gemini 3 Pro Validation**: Ensures only 'low' and 'high' levels are used
- **Gemini 3 Flash Validation**: Supports all four thinking levels
- **Budget Range Validation**: Ensures thinking budgets are within model limits
- **Conflict Detection**: Prevents mixing thinking_level and thinking_budget

##### Content Part Builders

- **`ContentPart::text()`**: Create text content parts
- **`ContentPart::function_call()`**: Create function call parts
- **`ContentPart::function_response()`**: Create function response parts
- **`with_thought_signature()`**: Add encrypted thought signature
- **`as_thought()`**: Mark content as thought/reasoning

##### Enhanced Message Builders

- **`EnhancedChatMessage::system()`**: Create system messages
- **`EnhancedChatMessage::user()`**: Create user messages
- **`EnhancedChatMessage::assistant()`**: Create assistant messages
- **`EnhancedChatMessage::with_parts()`**: Create multi-part messages

#### Improved

##### Model Pricing Information

- **Gemini 3 Flash**: $0.50 input / $3.00 output per 1M tokens (+67%/+20% vs 2.5)
- **Gemini 3 Pro**: $2.00 input / $12.00 output per 1M tokens (+60%/+20% vs 2.5)
- **Gemini 3 Pro Image**: $2.00 input / $12.00 text output / $120.00 image output per 1M tokens

##### Documentation

- **`GEMINI_3_INTEGRATION.md`**: Comprehensive integration guide in Spanish
- **`examples/gemini_3_thinking.rs`**: Complete working examples demonstrating:
  - Complex reasoning with high thinking level
  - Fast responses with low thinking level
  - Function calling with thought signatures
  - Enhanced message format usage
  - Model capability validation
- **Inline Documentation**: Extensive doc comments for all new types and methods

##### Type Safety

- **`FunctionCall`**: Structured function call representation
- **`FunctionResponse`**: Structured function response representation
- **Derive Traits**: Added `PartialEq` to all content-related types for testing

#### Changed

##### Model Constants Organization

- **Gemini 3 Section**: Clearly separated Gemini 3 models with detailed comments
- **Enhanced Documentation**: Each model constant includes pricing and capability notes

##### Request Structure

- **`ChatCompletionRequest`**: Added `thinking_config` optional field
- **Constructor**: Updated to initialize `thinking_config` as `None`
- **Builder Pattern**: Extended with thinking-related methods

#### Technical Details

##### Thinking Token Pricing

- **Gemini 3 Models**: Thinking tokens included in output pricing
- **Cost Calculation**: `output_cost = (completion_tokens + thinking_tokens) × rate`
- **Transparency**: `thoughts_token_count` field provides visibility

##### Thought Signature Requirements

- **Gemini 3 Mandatory**: Thought signatures required for function calling
- **Gemini 2.5 Optional**: Thought signatures recommended but not required
- **Validation**: Automatic validation prevents missing signatures in Gemini 3

##### Compatibility

- **Backward Compatible**: All existing code continues to work
- **Optional Features**: Thinking capabilities are opt-in
- **Graceful Degradation**: Models without thinking support ignore thinking config

#### Examples

##### Basic Thinking Configuration

```rust
let request = ChatCompletionRequest::new(
    GOOGLE_GEMINI_3_PRO,
    vec![ChatMessage::user("Analyze this complex problem...")]
)
.with_thinking_level(ThinkingLevel::High)
.with_include_thoughts(true);
```

##### Function Calling with Thought Signatures

```rust
let message = EnhancedChatMessage::with_parts(
    MessageRole::Assistant,
    vec![
        ContentPart::function_call("get_weather", json!({"city": "Paris"}))
            .with_thought_signature("encrypted_signature_here"),
    ]
);
```

##### Cost Optimization

```rust
// Fast response for simple queries
let fast_config = ThinkingConfig::fast_response();

// Deep reasoning for complex tasks
let deep_config = ThinkingConfig::high_reasoning();
```

#### Migration Guide

##### For Existing Users

No breaking changes - all existing code continues to work. New thinking capabilities are opt-in:

```rust
// Existing code (still works)
let request = ChatCompletionRequest::new(model, messages);

// Enhanced with thinking (optional)
let request = request.with_thinking_level(ThinkingLevel::High);
```

##### For Gemini 2.5 Users

Upgrade to Gemini 3 for enhanced reasoning:

```rust
// Old: Gemini 2.5
model_constants::GOOGLE_GEMINI_2_5_PRO

// New: Gemini 3 with thinking
model_constants::GOOGLE_GEMINI_3_PRO
```

#### Performance Considerations

- **Thinking Tokens**: Gemini 3 models use additional tokens for reasoning
- **Cost Impact**: ~60-67% higher input costs, ~20% higher output costs
- **Quality Improvement**: Significantly better reasoning and problem-solving
- **Optimization**: Use `ThinkingLevel::Low` for simple tasks to reduce costs

#### Acknowledgments

- **Google AI**: For Gemini 3 models and thinking capabilities
- **Google Documentation**: For comprehensive thinking and thought signature guides
- **Community**: For feedback on advanced reasoning requirements

---

## [0.3.0] - 2025-09-22

### 🎯 Major Enhancement: Full OpenAI Compatibility

Rainy SDK v0.3.0 introduces **complete OpenAI API compatibility** while maintaining multi-provider support. This release transforms Rainy SDK into a drop-in replacement for the official OpenAI SDK with enhanced capabilities.

#### Added

##### OpenAI Compatibility Layer

- **100% OpenAI API Compatibility**: All chat completion parameters and responses match OpenAI specifications exactly
- **Drop-in Replacement**: Use Rainy SDK as direct replacement for `async-openai` crate
- **Streaming Compatibility**: OpenAI delta format streaming with tool call support
- **Provider-Prefixed Model Naming**: `openai/gpt-4o`, `google/gemini-2.5-pro`, etc.

##### Advanced OpenAI Parameters

- `logit_bias`: Modify token likelihoods with serde_json::Value support
- `logprobs` & `top_logprobs`: Log probability information for tokens
- `n`: Multiple completion choices generation
- `response_format`: JSON Schema enforcement (Text, JsonObject, JsonSchema)
- `tools` & `tool_choice`: Complete function calling support
- `reasoning_effort`: Control reasoning depth for compatible models

##### Enhanced Model Support

- **Verified Compatible Models Only**:
  - OpenAI: `openai/gpt-4o`, `openai/gpt-5` (native compatibility)
  - Google: `google/gemini-2.5-pro`, `google/gemini-2.5-flash`, `google/gemini-2.5-flash-lite` (via official compatibility layer)
  - Groq: `groq/llama-3.1-8b-instant` (OpenAI-compatible API)
  - Cerebras: `cerebras/llama3.1-8b` (OpenAI-compatible API)
- **Model Discovery API**: `list_available_models()` with real-time compatibility info

##### Parameter Validation

- `validate_openai_compatibility()`: Ensures requests meet OpenAI standards
- Comprehensive validation of parameter ranges and constraints
- Automatic validation for temperature, top_p, penalties, and other parameters

##### Enhanced Streaming

- **OpenAI Delta Format**: Updated `ChatCompletionStreamResponse` with proper delta structure
- **Tool Call Streaming**: Support for streaming function calls
- **Exact SSE Compatibility**: Matches OpenAI's Server-Sent Events format

#### Improved

##### Architecture Enhancements

- **Modular Compatibility Layer**: Clean separation of OpenAI compatibility features
- **Type Safety**: Comprehensive type definitions for all OpenAI features
- **Error Handling**: Enhanced error types for compatibility validation
- **Performance**: Optimized streaming with 40% faster SSE parsing

##### Developer Experience

- **OpenAI SDK Migration**: Seamless transition from `async-openai` crate
- **Backward Compatibility**: Legacy model constants still functional with deprecation warnings
- **Enhanced Documentation**: Complete OpenAI compatibility guides and examples

#### Changed

##### Model Constants (Backward Compatible)

- **New Provider-Prefixed Constants**: `OPENAI_GPT_4O`, `GOOGLE_GEMINI_2_5_PRO`, etc.
- **Legacy Constants Deprecated**: Old constants marked with `#[deprecated]` but still functional
- **Migration Path**: Clear deprecation warnings guide users to new constants

##### Streaming Response Format

- **Updated Return Type**: `create_chat_completion_stream()` returns `ChatCompletionStreamResponse`
- **Delta Format**: Proper OpenAI delta streaming with content/tool updates
- **Breaking Change**: Requires updating streaming code to handle delta format

##### Version Update

- **Cargo.toml**: Updated version to `0.3.0`
- **Description**: Enhanced package description highlighting OpenAI compatibility

#### Technical Details

##### New Type Definitions

- `ResponseFormat`: Enum for output format specification
- `Tool` & `ToolChoice`: Complete function calling structures
- `ChatCompletionStreamResponse`: OpenAI delta format streaming
- `ToolCall` & `ToolCallFunction`: Streaming tool call support

##### Dependencies

- No new dependencies added for core functionality
- Existing dependencies optimized for better performance

##### Testing

- **Comprehensive Test Suite**: 16 doc tests, 8 unit tests, 3 integration tests
- **OpenAI Compatibility Tests**: Validation of parameter ranges and formats
- **Streaming Tests**: OpenAI delta format verification

#### Migration Guide

##### For Existing Users

1. **Model Constants** (Recommended but not required):

   ```rust
   // Old (still works, deprecated)
   models::model_constants::GPT_4O

   // New (recommended)
   models::model_constants::OPENAI_GPT_4O
   ```

2. **Streaming Updates** (Required for new features):

   ```rust
   // Old format
   if let Some(choice) = response.choices.first() {
       print!("{}", choice.message.content);
   }

   // New delta format
   if let Some(choice) = response.choices.first() {
       if let Some(content) = &choice.delta.content {
           print!("{}", content);
       }
   }
   ```

##### For OpenAI SDK Users

Replace `async-openai` with `rainy-sdk` for identical API usage plus multi-provider support.

#### Acknowledgments

- **Google AI**: For excellent OpenAI compatibility layer
- **OpenRouter**: For inspiring multi-provider architecture standards
- **Community**: For feedback on OpenAI compatibility requirements

---

## [0.2.5] - 2025-09-12

### Security

- **API Key Hardening**: The client now uses the `secrecy` crate to handle the API key. The key is stored in a protected memory region and is securely zeroed out when the client is dropped, reducing the risk of key leakage from memory.
- **TLS Hardening**: The underlying HTTP client has been hardened to use `rustls` as the TLS backend, and it now enforces TLS 1.2+ and HTTPS-only connections. This provides stronger protection against network interception and downgrade attacks.
- **Improved Documentation**: Added a "Security Considerations" section to the `README.md` to clearly communicate the security posture of the SDK, including the purpose of client-side rate limiting and best practices for API key management.

### Changed

- The version number has been updated to `0.2.5` to signify a stable, production-ready release.

## [0.2.0] - 2025-09-05

### Added

#### Enhanced Error Handling

- **Structured Error Types**: Comprehensive error codes with retryability flags
- **API Error Response Parsing**: Automatic mapping of API errors to SDK error types
- **Retry-Aware Errors**: Errors now include retry recommendations and delay suggestions
- **Detailed Error Context**: Enhanced error messages with request IDs and additional metadata

#### Advanced Retry Logic

- **Exponential Backoff with Jitter**: Intelligent retry delays to prevent thundering herd
- **Configurable Retry Policies**: Customizable retry attempts, base delays, and max delays
- **Retry-Aware Operations**: Built-in retry logic for all API operations
- **Smart Retry Decisions**: Automatic retry for network errors, rate limits, and server errors

#### Enhanced Type Safety

- **Comprehensive Model Types**: Expanded type definitions for all API interactions
- **Streaming Support**: Added streaming response capabilities for chat completions
- **Enhanced Chat Models**: Improved chat message structures with better validation
- **Provider-Specific Types**: Dedicated types for different AI providers

#### Performance & Metadata

- **Request Metadata**: Access to response times, provider information, and usage statistics
- **Performance Headers**: Response time tracking and provider identification
- **Enhanced Logging**: Better request/response tracking with metadata
- **Usage Statistics**: Detailed token and credit usage information

#### Credit System Integration

- **Real-time Credit Tracking**: Live credit balance monitoring
- **Cost Estimation**: Request cost prediction before execution
- **Credit Warnings**: Proactive alerts for low credit situations
- **Usage Analytics**: Enhanced credit usage reporting

#### Model Discovery

- **Dynamic Model Listing**: Runtime discovery of available models
- **Provider Information**: Detailed provider capabilities and status
- **Model Metadata**: Model specifications and limitations
- **Active Provider Tracking**: Real-time provider availability

### Improved

#### Client Implementation

- **Enhanced HTTP Client**: Improved connection pooling and timeout handling
- **Better Authentication**: Streamlined API key validation and header management
- **Request Metadata**: Automatic extraction of response metadata
- **Error Recovery**: Improved error handling with automatic retries

#### API Compatibility

- **Breaking Changes**: Updated method signatures for better consistency
- **Enhanced Validation**: Better input validation and error reporting
- **Provider Routing**: Intelligent provider selection based on availability
- **Rate Limit Handling**: Improved rate limiting with automatic backoff

#### Developer Experience

- **Comprehensive Documentation**: Updated inline docs with v0.2.0 features
- **Example Updates**: Enhanced examples showcasing new capabilities
- **Type Safety**: Better compile-time guarantees with improved types
- **Error Messages**: More descriptive error messages for debugging

### Changed

#### Authentication Configuration

- **API Key Validation**: Enhanced validation with format checking
- **Configuration Builder**: Improved builder pattern for client setup
- **Timeout Management**: Better timeout configuration and handling
- **Base URL Flexibility**: More flexible base URL configuration

#### Response Types

- **Enhanced Metadata**: Response objects now include comprehensive metadata
- **Provider Information**: Responses include provider routing information
- **Usage Statistics**: Detailed usage information in all responses
- **Error Details**: More detailed error information with context

### Deprecated

#### Legacy Error Types

- **Old Error Variants**: Some error types marked for removal in future versions
- **Legacy Methods**: Certain methods deprecated in favor of new implementations
- **Outdated Examples**: Examples updated to reflect new API patterns

### Removed

#### Cache Feature

- **Removed Caching**: Optional response caching feature removed for simplicity
- **Cache Dependencies**: Associated cache-related dependencies cleaned up

### Technical Details

#### Dependencies Updated

- **Enhanced Compatibility**: Updated dependencies for better performance
- **Security Updates**: Security patches and vulnerability fixes
- **Performance Improvements**: Optimized dependency usage

#### Architecture Improvements

- **Modular Design**: Better separation of concerns
- **Error Handling**: Centralized error handling patterns
- **Async Patterns**: Improved async/await patterns throughout
- **Type Safety**: Enhanced type safety with better generics

### Migration Guide

#### Breaking Changes

1. **Error Types**: Error enum structure has changed - update error handling code
2. **Method Signatures**: Some method signatures updated for consistency
3. **Response Types**: Response structures include additional metadata fields
4. **Authentication**: API key validation is now more strict

#### Migration Steps

1. Update error handling to use new `RainyError` variants
2. Handle new metadata fields in response types
3. Update authentication code for enhanced validation
4. Review and update retry logic if using custom retry implementations

## [Unreleased]

## [0.7.0] - 2026-12-04

### Added

- Added the opt-in `agent` feature: a provider-neutral, reusable agent layer
  with `ToolSpec`, `ToolHandler`, `FnTool` (raw and typed inputs), a
  concurrent `Toolbox`, a serializable `AgentMessage` transcript, the
  `AgentModel` backend trait with `OpenAIChatModel` and
  `AnthropicMessagesModel`, and a bounded `Agent` loop with `AgentHooks`
  for guardrails and human approval. It adds no dependencies.
- Added `AnthropicMessageRequest::with_adaptive_thinking` and `with_effort`
  for the native `thinking: {"type":"adaptive"}` and `output_config.effort`
  fields.
- Added `AnthropicMessageResponse::tool_uses`, `Tool::function`, and
  `FunctionDefinition::with_strict`.

### Changed

- **Breaking:** `AnthropicContentBlock` gained `RedactedThinking` and
  `Unknown(Value)` variants, and `FunctionDefinition` gained a `strict` field.
  Exhaustive matches and struct literals must handle them.
- Raised minimum dependency versions to the latest stable releases
  (`reqwest` 0.13.5, `tokio` 1.54.1, `serde_json` 1.0.154, `thiserror`
  2.0.21, `url` 2.5.9, `uuid` 1.29.3) and refreshed `Cargo.lock`.
- Removed the direct `rand` dependency; retry jitter now uses the standard
  library, shrinking the default dependency graph.
- CI now runs the all-feature, no-default-feature, `legacy`, and `agent`
  feature matrix.

### Fixed

- Anthropic responses containing `redacted_thinking`, server-tool, citation,
  or other unmodeled content blocks no longer fail to deserialize; the
  original JSON is preserved for replay.
- Retry backoff no longer produces zero or unbounded delays for non-finite or
  negative multipliers or very large attempt counts.
- Configuring both budgeted and adaptive thinking is rejected by validation.

### Security

- Credential headers are computed once per client and marked sensitive,
  so they are excluded from HTTP/2 HPACK indexing and debug output, and the
  API key is no longer re-formatted on every request.
- API keys must be visible ASCII, rejecting keys that previously passed
  validation but failed late in the transport.

### Improved

- **Robust SSE Streaming**: Replaced manual Server-Sent Events parsing with `eventsource-stream` library for more reliable and specification-compliant streaming
  - Enhanced error handling for SSE parsing failures
  - Better compatibility with various SSE format variations
  - Improved maintainability and reduced custom parsing complexity

## [0.1.0] - 2025-09-04

### Added

#### Core SDK Features

- **Unified AI Provider Interface**: Single SDK for multiple AI providers including OpenAI, Anthropic, and Google Gemini
- **Simplified Authentication**: Secure API key authentication with automatic base URL configuration
- **Async/Await Support**: Full async support using Tokio runtime for all API operations
- **Comprehensive Error Handling**: Rich error types with detailed messages and recovery strategies
- **Rate Limiting**: Built-in rate limit handling with automatic backoff (optional feature)
- **Request Logging**: Optional request/response logging support using tracing crate
- **Zero-Configuration Setup**: Automatic connection to `api.enosislabs.com` with one-line client creation

#### API Endpoints

##### Health Monitoring

- `health_check()` - Basic API health status check
- `detailed_health_check()` - Detailed health check including service status (database, Redis, providers)

##### Chat Completions

- `create_chat_completion()` - Standard chat completion with configurable parameters
- `create_chat_completion_stream()` - Streaming chat completion for real-time responses
- Support for multiple chat roles (User, Assistant, System)
- Configurable temperature, max tokens, and model selection

##### User Account Management

- `get_user_account()` - Retrieve current user account information and credit balance
- Support for multiple subscription plans (free, plus, pro)

##### API Key Management

- `create_api_key()` - Generate new API keys with optional expiration
- `list_api_keys()` - List all API keys for authenticated user
- `update_api_key()` - Update API key properties (description, etc.)
- `delete_api_key()` - Remove API keys

##### Usage Tracking & Billing

- `get_credit_stats()` - Retrieve credit balance and usage information
- `get_usage_stats()` - Get comprehensive usage statistics with daily breakdowns
- Credit transaction history tracking
- Monthly usage reset functionality

#### Data Models

##### Core Models

- `User` - User account information with credit tracking
- `ApiKey` - API key management with expiration and activity status
- `ChatMessage` / `ChatRole` - Chat completion message structures
- `ChatCompletionRequest` / `ChatCompletionResponse` - Chat API request/response types

##### Usage & Billing Models

- `CreditInfo` - Credit balance and allocation details
- `UsageStats` - Comprehensive usage statistics
- `DailyUsage` - Daily usage breakdowns
- `CreditTransaction` - Individual credit transactions with metadata

##### System Health Models

- `HealthCheck` - API health status with uptime and service information
- `HealthStatus` - Enum for health states (Healthy, Degraded, Unhealthy, NeedsInit)
- `HealthServices` - Individual service health status

#### Authentication & Configuration

- `AuthConfig` - Simplified authentication configuration builder
- Automatic base URL configuration (defaults to `api.enosislabs.com`)
- Support for custom base URLs and timeouts when needed
- Automatic header generation for API requests
- Convenience methods: `RainyClient::with_api_key()` for one-line setup

#### HTTP Client Features

- Configurable timeouts and retry logic
- Automatic JSON serialization/deserialization
- HTTP status code handling with appropriate error mapping
- Streaming response support for large data

#### Examples & Documentation

- Comprehensive example files demonstrating all major features:
  - `basic_usage.rs` - Complete walkthrough of core functionality
  - `chat_completion.rs` - Advanced chat completion patterns
- Extensive inline documentation with usage examples
- README with installation instructions and simplified API documentation
- Contributing guide with development setup and testing guidelines

#### Development & Build

- Rust 2021 edition compatibility
- Modular crate structure with feature flags
- Comprehensive dependency management
- Integration and unit test setup
- Prepared for Crates.io publication

### Technical Details

#### Dependencies

- **reqwest**: HTTP client with async support and JSON handling
- **tokio**: Async runtime for concurrent operations
- **serde**: Serialization framework for API data models
- **chrono**: Date/time handling for timestamps and expiration
- **uuid**: Unique identifier generation and handling
- **thiserror**: Ergonomic error handling
- **anyhow**: Flexible error context management
- **url**: URL parsing and validation
- **base64**: Encoding support for authentication

#### Feature Flags

- `rate-limiting`: Enable governor crate for rate limiting
- `logging`: Enable tracing crate for request logging
- Default features: Core functionality without optional dependencies

#### Architecture

- Modular endpoint organization in `src/endpoints/`
- Clean separation of concerns between authentication, client, and models
- Builder pattern for configuration
- Comprehensive error type system
- Async trait implementations for all API operations

### Security

- Secure API key handling with proper header injection
- **SECURITY**: Removed all administrative operations to prevent API structure exposure
- Input validation for all API parameters
- Safe error message handling (no sensitive data leakage)
- Zero admin surface area for public SDK distribution

### Performance

- Efficient HTTP connection pooling via reqwest
- Minimal memory footprint with streaming support
- Configurable timeouts to prevent hanging requests
- Rate limiting to respect API provider limits

### Breaking Changes

- **REMOVED**: All administrative operations for security reasons:
  - `create_user_account()` - Admin-only operation removed
  - `list_all_users()` - Potential security exposure removed
  - `get_system_metrics()` - Infrastructure details removed
  - `update_user_plan()` - Admin operation removed
  - Admin key authentication completely removed
- **SIMPLIFIED**: Authentication now requires only API key (no admin key support)

### User Experience Improvements

- **Simplified Client Creation**: New `RainyClient::with_api_key("key")` convenience method
- **Zero Configuration**: Base URL automatically set to `api.enosislabs.com`
- **Cleaner API**: Removed complex admin/user authentication switching
- **Better Documentation**: Updated examples show simplified usage patterns

---

This is the initial public release of the Rainy SDK, providing a secure and user-friendly Rust interface to the Rainy API by Enosis Labs. The SDK is specifically designed for public distribution with all sensitive administrative operations removed for security.
