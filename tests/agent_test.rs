#![cfg(feature = "agent")]

use futures::FutureExt;
use futures::future::BoxFuture;
use rainy_sdk::agent::{
    Agent, AgentHooks, AgentMessage, AgentModel, AgentToolCall, AgentToolChoice,
    AnthropicMessagesModel, AssistantTurn, FnTool, ModelRequest, ModelSettings, ModelTurn,
    NativeAssistant, OpenAIChatModel, RunStop, TokenUsage, ToolDecision, ToolHandler, ToolOutput,
    ToolSpec, Toolbox, TurnStop,
};
use rainy_sdk::{AuthConfig, RainyClient, RainyError};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Deterministic model double that replays scripted turns and records the
/// transcript length it was given.
struct ScriptedModel {
    turns: Mutex<VecDeque<ModelTurn>>,
    seen: Mutex<Vec<Vec<AgentMessage>>>,
}

impl ScriptedModel {
    fn new(turns: Vec<ModelTurn>) -> Arc<Self> {
        Arc::new(Self {
            turns: Mutex::new(turns.into()),
            seen: Mutex::new(Vec::new()),
        })
    }
}

impl AgentModel for ScriptedModel {
    fn generate<'a>(
        &'a self,
        request: ModelRequest<'a>,
    ) -> BoxFuture<'a, rainy_sdk::Result<ModelTurn>> {
        self.seen.lock().unwrap().push(request.messages.to_vec());
        let next = self.turns.lock().unwrap().pop_front();
        async move {
            next.ok_or_else(|| RainyError::ValidationError("script exhausted".to_string()))
        }
        .boxed()
    }
}

fn turn(text: &str, calls: Vec<AgentToolCall>, stop: TurnStop) -> ModelTurn {
    ModelTurn {
        message: AssistantTurn {
            text: text.to_string(),
            tool_calls: calls,
            native: None,
        },
        stop,
        usage: TokenUsage {
            input_tokens: 10,
            output_tokens: 5,
            ..TokenUsage::default()
        },
    }
}

fn object_schema() -> Value {
    json!({"type": "object", "properties": {"value": {"type": "string"}}})
}

fn echo_tool() -> FnTool {
    FnTool::new(
        ToolSpec::new("echo", "Echoes `value`.", object_schema()),
        |input: Value| async move { input["value"].as_str().unwrap_or_default().to_string() },
    )
}

fn results_of(message: &AgentMessage) -> Vec<(String, String, bool)> {
    match message {
        AgentMessage::ToolResults { results } => results
            .iter()
            .map(|result| {
                (
                    result.call_id.clone(),
                    result.output.content.clone(),
                    result.output.is_error,
                )
            })
            .collect(),
        other => panic!("expected tool results, got {other:?}"),
    }
}

#[tokio::test]
async fn runs_tools_and_returns_results_in_call_order() {
    let slow = FnTool::new(
        ToolSpec::new("slow", "Sleeps, then answers.", object_schema()),
        |_input: Value| async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            "slow done"
        },
    );
    let model = ScriptedModel::new(vec![
        turn(
            "",
            vec![
                AgentToolCall::new("c1", "slow", json!({})),
                AgentToolCall::new("c2", "echo", json!({"value": "fast"})),
                AgentToolCall::new("c3", "missing", json!({})),
            ],
            TurnStop::ToolUse,
        ),
        turn("all done", vec![], TurnStop::EndTurn),
    ]);
    let tools = Toolbox::new()
        .with_tool(slow)
        .unwrap()
        .with_tool(echo_tool())
        .unwrap();
    let agent = Agent::builder(model.clone()).tools(tools).build();

    let run = agent.run("go").await.expect("run");

    assert_eq!(run.stop, RunStop::Completed);
    assert_eq!(run.final_text, "all done");
    assert_eq!(run.turns, 2);
    assert_eq!(run.tool_calls, 3);
    assert_eq!(run.usage.input_tokens, 20);
    let results = results_of(&run.messages[2]);
    assert_eq!(results[0], ("c1".into(), "slow done".into(), false));
    assert_eq!(results[1], ("c2".into(), "fast".into(), false));
    assert_eq!(results[2].0, "c3");
    assert!(results[2].2, "unknown tools are reported as errors");
    // The second model call saw the user, assistant, and tool-result messages.
    assert_eq!(model.seen.lock().unwrap()[1].len(), 3);
}

#[tokio::test]
async fn stops_at_max_turns_while_tools_are_still_requested() {
    let looping = || {
        turn(
            "again",
            vec![AgentToolCall::new("c", "echo", json!({"value": "x"}))],
            TurnStop::ToolUse,
        )
    };
    let model = ScriptedModel::new(vec![looping(), looping(), looping()]);
    let agent = Agent::builder(model)
        .tools(Toolbox::new().with_tool(echo_tool()).unwrap())
        .max_turns(2)
        .build();

    let run = agent.run("loop").await.expect("run");

    assert_eq!(run.stop, RunStop::MaxTurns);
    assert_eq!(run.turns, 2);
    assert!(!run.is_completed());
}

#[tokio::test]
async fn never_executes_tools_from_truncated_or_refused_turns() {
    for (stop, expected) in [
        (TurnStop::MaxTokens, RunStop::MaxTokens),
        (TurnStop::Refusal, RunStop::Refusal),
    ] {
        let executed = Arc::new(Mutex::new(0));
        let counter = executed.clone();
        let tool = FnTool::new(
            ToolSpec::new("count", "Counts calls.", object_schema()),
            move |_input: Value| {
                *counter.lock().unwrap() += 1;
                async move { "counted" }
            },
        );
        let model = ScriptedModel::new(vec![turn(
            "",
            vec![AgentToolCall::new("c", "count", json!({}))],
            stop,
        )]);
        let agent = Agent::builder(model)
            .tools(Toolbox::new().with_tool(tool).unwrap())
            .build();

        let run = agent.run("go").await.expect("run");

        assert_eq!(run.stop, expected);
        assert_eq!(*executed.lock().unwrap(), 0);
    }
}

#[tokio::test]
async fn pause_turn_continues_without_new_input() {
    let model = ScriptedModel::new(vec![
        turn("partial", vec![], TurnStop::PauseTurn),
        turn("finished", vec![], TurnStop::EndTurn),
    ]);
    let agent = Agent::builder(model.clone()).build();

    let run = agent.run("long task").await.expect("run");

    assert_eq!(run.final_text, "finished");
    assert_eq!(run.turns, 2);
    assert_eq!(model.seen.lock().unwrap()[1].len(), 2);
}

struct DenyDangerous;

impl AgentHooks for DenyDangerous {
    fn before_tool_call<'a>(
        &'a self,
        _turn: usize,
        call: &'a AgentToolCall,
    ) -> BoxFuture<'a, ToolDecision> {
        let decision = match call.name.as_str() {
            "echo" if call.input["value"] == "rm -rf" => {
                ToolDecision::Deny("denied by policy".to_string())
            }
            "echo" if call.input["value"] == "cached" => {
                ToolDecision::Replace(ToolOutput::text("from cache"))
            }
            _ => ToolDecision::Allow,
        };
        futures::future::ready(decision).boxed()
    }
}

#[tokio::test]
async fn hooks_can_deny_or_replace_calls_and_limits_answer_every_call() {
    let model = ScriptedModel::new(vec![
        turn(
            "",
            vec![
                AgentToolCall::new("a", "echo", json!({"value": "rm -rf"})),
                AgentToolCall::new("b", "echo", json!({"value": "cached"})),
                AgentToolCall::new("c", "echo", json!({"value": "ok"})),
                AgentToolCall::new("d", "echo", json!({"value": "over limit"})),
            ],
            TurnStop::ToolUse,
        ),
        turn("done", vec![], TurnStop::EndTurn),
    ]);
    let agent = Agent::builder(model)
        .tools(Toolbox::new().with_tool(echo_tool()).unwrap())
        .hooks(DenyDangerous)
        .max_tool_calls_per_turn(3)
        .build();

    let run = agent.run("go").await.expect("run");
    let results = results_of(&run.messages[2]);

    assert_eq!(results.len(), 4, "every call must be answered");
    assert_eq!(results[0], ("a".into(), "denied by policy".into(), true));
    assert_eq!(results[1], ("b".into(), "from cache".into(), false));
    assert_eq!(results[2], ("c".into(), "ok".into(), false));
    assert!(results[3].2 && results[3].1.contains("at most 3"));
}

#[tokio::test]
async fn run_requires_a_message_and_propagates_model_errors() {
    let agent = Agent::builder(ScriptedModel::new(vec![])).build();
    assert!(matches!(
        agent.run_messages(vec![]).await,
        Err(RainyError::ValidationError(_))
    ));
    assert!(agent.run("hi").await.is_err());
}

#[derive(Deserialize)]
struct AddInput {
    a: i64,
    b: i64,
}

#[tokio::test]
async fn typed_tools_reject_mismatched_input_and_malformed_arguments() {
    let add = FnTool::typed(
        ToolSpec::new(
            "add",
            "Adds integers.",
            json!({"type": "object", "properties": {"a": {}, "b": {}}}),
        ),
        |input: AddInput| async move { (input.a + input.b).to_string() },
    );
    let toolbox = Toolbox::new().with_tool(add).unwrap();

    let ok = toolbox
        .execute(&AgentToolCall::new("1", "add", json!({"a": 2, "b": 3})), 1)
        .await;
    assert_eq!(ok.output, ToolOutput::text("5"));

    let wrong = toolbox
        .execute(&AgentToolCall::new("2", "add", json!({"a": "two"})), 1)
        .await;
    assert!(wrong.output.is_error && wrong.output.content.starts_with("invalid input"));

    let malformed = toolbox
        .execute(&AgentToolCall::from_arguments("3", "add", "{not json"), 1)
        .await;
    assert!(malformed.output.is_error && malformed.output.content.contains("not valid JSON"));

    let empty = AgentToolCall::from_arguments("4", "add", "  ");
    assert_eq!(empty.input, json!({}));
}

#[tokio::test]
async fn toolbox_enforces_names_duplicates_timeouts_and_output_limits() {
    let invalid = FnTool::new(
        ToolSpec::new("bad name!", "Invalid.", object_schema()),
        |_: Value| async move { "" },
    );
    assert!(Toolbox::new().with_tool(invalid).is_err());
    let no_description = FnTool::new(
        ToolSpec::new("blank", " ", object_schema()),
        |_: Value| async move { "" },
    );
    assert!(Toolbox::new().with_tool(no_description).is_err());
    assert!(
        Toolbox::new()
            .with_tool(echo_tool())
            .unwrap()
            .with_tool(echo_tool())
            .is_err()
    );

    let slow = FnTool::new(
        ToolSpec::new("slow", "Never finishes in time.", object_schema()),
        |_: Value| async move {
            tokio::time::sleep(Duration::from_secs(5)).await;
            "late"
        },
    );
    let big = FnTool::new(
        ToolSpec::new("big", "Returns multibyte text.", object_schema()),
        |_: Value| async move { "é".repeat(500) },
    );
    let toolbox = Toolbox::new()
        .with_tool(slow)
        .unwrap()
        .with_tool(big)
        .unwrap()
        .with_timeout(Duration::from_millis(20))
        .with_max_output_bytes(101);

    let timed_out = toolbox
        .execute(&AgentToolCall::new("t", "slow", json!({})), 1)
        .await;
    assert!(timed_out.output.is_error && timed_out.output.content.contains("timed out"));

    let truncated = toolbox
        .execute(&AgentToolCall::new("b", "big", json!({})), 1)
        .await;
    assert!(truncated.output.content.len() <= 101);
    assert!(truncated.output.content.ends_with("[output truncated]"));
}

#[test]
fn tool_specs_render_for_both_protocols() {
    let spec = ToolSpec::new("lookup", "Looks up a key.", object_schema()).with_strict(true);

    let openai = serde_json::to_value(spec.to_openai_tool()).unwrap();
    assert_eq!(
        openai,
        json!({
            "type": "function",
            "function": {
                "name": "lookup",
                "description": "Looks up a key.",
                "parameters": object_schema(),
                "strict": true
            }
        })
    );

    let anthropic = serde_json::to_value(spec.to_anthropic_tool()).unwrap();
    assert_eq!(
        anthropic,
        json!({
            "name": "lookup",
            "description": "Looks up a key.",
            "input_schema": object_schema(),
            "strict": true
        })
    );
}

#[test]
fn transcripts_round_trip_through_json() {
    let messages = vec![
        AgentMessage::user("hi"),
        AgentMessage::Assistant(AssistantTurn {
            text: "calling".into(),
            tool_calls: vec![AgentToolCall::new("c", "echo", json!({"value": "v"}))],
            native: Some(NativeAssistant::AnthropicMessages(vec![
                rainy_sdk::AnthropicContentBlock::tool_use("c", "echo", json!({"value": "v"})),
            ])),
        }),
    ];
    let encoded = serde_json::to_string(&messages).unwrap();
    let decoded: Vec<AgentMessage> = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, messages);
}

fn client_for(server: &mockito::Server, key: &str) -> Arc<RainyClient> {
    Arc::new(
        RainyClient::with_config(
            AuthConfig::new(key)
                .with_base_url(server.url())
                .with_retry(false),
        )
        .expect("client"),
    )
}

#[tokio::test]
async fn anthropic_backend_replays_native_blocks_and_batches_tool_results() {
    let mut server = mockito::Server::new_async().await;
    // Created first so it wins once the transcript contains tool results.
    let second = server
        .mock("POST", "/api/v1/messages")
        .match_header("x-api-key", "agent-secret")
        .match_header("authorization", mockito::Matcher::Missing)
        .match_body(mockito::Matcher::PartialJson(json!({
            "thinking": {"type": "adaptive"},
            "output_config": {"effort": "high"},
            "tool_choice": {"type": "auto", "disable_parallel_tool_use": true},
            "messages": [
                {"role": "user", "content": "weather in Paris?"},
                {"role": "assistant", "content": [
                    {"type": "thinking", "thinking": "need tool", "signature": "sig-1"},
                    {"type": "server_tool_use", "id": "srv_1", "name": "web_search", "input": {}},
                    {"type": "tool_use", "id": "tu_1", "name": "weather", "input": {"city": "Paris"}},
                    {"type": "tool_use", "id": "tu_2", "name": "missing", "input": {}}
                ]},
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "tu_1", "content": "18C"},
                    {"type": "tool_result", "tool_use_id": "tu_2", "is_error": true}
                ]}
            ]
        })))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"{"id":"msg_2","type":"message","role":"assistant","model":"m",
                "content":[{"type":"text","text":"It is 18C."}],
                "stop_reason":"end_turn","usage":{"input_tokens":30,"output_tokens":4,
                "cache_read_input_tokens":12}}"#,
        )
        .expect(1)
        .create_async()
        .await;
    let first = server
        .mock("POST", "/api/v1/messages")
        .match_header("anthropic-version", "2023-06-01")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"{"id":"msg_1","type":"message","role":"assistant","model":"m",
                "content":[
                  {"type":"thinking","thinking":"need tool","signature":"sig-1"},
                  {"type":"server_tool_use","id":"srv_1","name":"web_search","input":{}},
                  {"type":"tool_use","id":"tu_1","name":"weather","input":{"city":"Paris"}},
                  {"type":"tool_use","id":"tu_2","name":"missing","input":{}}
                ],
                "stop_reason":"tool_use","usage":{"input_tokens":20,"output_tokens":8}}"#,
        )
        .expect(1)
        .create_async()
        .await;

    let weather = FnTool::new(
        ToolSpec::new(
            "weather",
            "Returns the temperature for `city`.",
            object_schema(),
        ),
        |_: Value| async move { "18C" },
    );
    let model = AnthropicMessagesModel::new(client_for(&server, "agent-secret"), "m")
        .with_adaptive_thinking(true);
    let agent = Agent::builder(model)
        .tools(Toolbox::new().with_tool(weather).unwrap())
        .settings(ModelSettings {
            reasoning_effort: Some("high".into()),
            parallel_tool_calls: Some(false),
            ..ModelSettings::default()
        })
        .build();

    let run = agent.run("weather in Paris?").await.expect("run");

    assert_eq!(run.final_text, "It is 18C.");
    assert_eq!(run.usage.input_tokens, 50);
    assert_eq!(run.usage.cache_read_input_tokens, 12);
    first.assert_async().await;
    second.assert_async().await;
}

#[tokio::test]
async fn openai_backend_sends_tool_messages_and_preserves_reasoning_for_replay() {
    let mut server = mockito::Server::new_async().await;
    let second = server
        .mock("POST", "/api/v1/chat/completions")
        .match_header("authorization", "Bearer agent-secret")
        .match_body(mockito::Matcher::PartialJson(json!({
            "tool_choice": "required",
            "messages": [
                {"role": "system", "content": "be precise"},
                {"role": "user", "content": "sum"},
                {"role": "assistant", "reasoning_content": "opaque",
                 "tool_calls": [
                    {"id": "call_1", "type": "function", "function": {"name": "add", "arguments": "{\"a\":1,\"b\":2}"}},
                    {"id": "call_2", "type": "function", "function": {"name": "add", "arguments": "{oops"}}
                 ]},
                {"role": "tool", "tool_call_id": "call_1", "content": "3"},
                {"role": "tool", "tool_call_id": "call_2"}
            ]
        })))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"{"id":"c2","object":"chat.completion","created":1,"model":"m",
                "choices":[{"index":0,"message":{"role":"assistant","content":"3"},"finish_reason":"stop"}],
                "usage":{"prompt_tokens":9,"completion_tokens":1,"total_tokens":10}}"#,
        )
        .expect(1)
        .create_async()
        .await;
    let first = server
        .mock("POST", "/api/v1/chat/completions")
        .match_body(mockito::Matcher::PartialJson(json!({
            "max_completion_tokens": 16000,
            "tools": [{"type": "function", "function": {"name": "add"}}]
        })))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"{"id":"c1","object":"chat.completion","created":1,"model":"m",
                "choices":[{"index":0,"message":{"role":"assistant","content":null,
                  "reasoning_content":"opaque",
                  "tool_calls":[
                    {"id":"call_1","type":"function","function":{"name":"add","arguments":"{\"a\":1,\"b\":2}"}},
                    {"id":"call_2","type":"function","function":{"name":"add","arguments":"{oops"}}
                  ]},"finish_reason":"tool_calls"}],
                "usage":{"prompt_tokens":7,"completion_tokens":3,"total_tokens":10}}"#,
        )
        .expect(1)
        .create_async()
        .await;

    let add = FnTool::typed(
        ToolSpec::new(
            "add",
            "Adds integers `a` and `b`.",
            json!({"type": "object", "properties": {"a": {"type": "integer"}, "b": {"type": "integer"}}}),
        ),
        |input: AddInput| async move { (input.a + input.b).to_string() },
    );
    let agent = Agent::builder(OpenAIChatModel::new(
        client_for(&server, "agent-secret"),
        "m",
    ))
    .instructions("be precise")
    .tools(Toolbox::new().with_tool(add).unwrap())
    .settings(ModelSettings {
        tool_choice: AgentToolChoice::Required,
        ..ModelSettings::default()
    })
    .build();

    let run = agent.run("sum").await.expect("run");

    assert_eq!(run.final_text, "3");
    assert_eq!(run.usage.output_tokens, 4);
    let results = results_of(&run.messages[2]);
    assert!(!results[0].2);
    assert!(results[1].2, "malformed arguments become error results");
    first.assert_async().await;
    second.assert_async().await;
}

#[tokio::test]
async fn backend_http_errors_end_the_run_with_the_typed_error() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", "/api/v1/messages")
        .with_status(401)
        .with_header("content-type", "application/json")
        .with_body(
            r#"{"type":"error","error":{"type":"authentication_error","message":"bad key"}}"#,
        )
        .create_async()
        .await;
    let agent = Agent::builder(AnthropicMessagesModel::new(
        client_for(&server, "agent-secret"),
        "m",
    ))
    .build();

    let error = agent.run("hi").await.expect_err("401 must fail");

    assert!(matches!(error, RainyError::Authentication { .. }));
    mock.assert_async().await;
}

/// Ensures a custom `ToolHandler` (stateful struct) plugs into the toolbox.
struct Counter(Mutex<u32>, ToolSpec);

impl ToolHandler for Counter {
    fn spec(&self) -> &ToolSpec {
        &self.1
    }

    fn call(
        &self,
        _input: Value,
        context: rainy_sdk::agent::ToolContext,
    ) -> BoxFuture<'_, ToolOutput> {
        let mut count = self.0.lock().unwrap();
        *count += 1;
        let output = ToolOutput::text(format!("{}:{}:{}", context.call_id, context.turn, count));
        futures::future::ready(output).boxed()
    }
}

#[tokio::test]
async fn custom_handlers_receive_call_context() {
    let toolbox = Toolbox::new()
        .with_tool(Counter(
            Mutex::new(0),
            ToolSpec::new("count", "Counts.", object_schema()),
        ))
        .unwrap();
    let result = toolbox
        .execute(&AgentToolCall::new("id-9", "count", json!({})), 4)
        .await;
    assert_eq!(result.output.content, "id-9:4:1");
}
