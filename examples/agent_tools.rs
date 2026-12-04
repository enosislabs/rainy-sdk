//! Tool-using agent over either protocol.
//!
//! ```bash
//! RAINY_API_KEY=... cargo run --example agent_tools --features agent -- anthropic
//! RAINY_API_KEY=... cargo run --example agent_tools --features agent -- openai
//! ```
//!
//! Optional: `RAINY_MODEL` overrides the model identifier.

use rainy_sdk::RainyClient;
use rainy_sdk::agent::{
    Agent, AgentModel, AnthropicMessagesModel, FnTool, OpenAIChatModel, ToolSpec, Toolbox,
};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

#[derive(Deserialize)]
struct Arithmetic {
    a: f64,
    b: f64,
    op: String,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = Arc::new(RainyClient::with_api_key(std::env::var("RAINY_API_KEY")?)?);
    let protocol = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "anthropic".into());

    let calculator = FnTool::typed(
        ToolSpec::new(
            "calculate",
            "Applies `op` (add, sub, mul, or div) to numbers `a` and `b` and returns the result.",
            json!({
                "type": "object",
                "properties": {
                    "a": {"type": "number"},
                    "b": {"type": "number"},
                    "op": {"type": "string", "enum": ["add", "sub", "mul", "div"]}
                },
                "required": ["a", "b", "op"],
                "additionalProperties": false
            }),
        )
        .with_strict(true),
        |input: Arithmetic| async move {
            match input.op.as_str() {
                "add" => Ok(input.a + input.b),
                "sub" => Ok(input.a - input.b),
                "mul" => Ok(input.a * input.b),
                "div" if input.b != 0.0 => Ok(input.a / input.b),
                "div" => Err("division by zero".to_string()),
                other => Err(format!("unsupported op `{other}`")),
            }
            .map(|value| value.to_string())
        },
    );
    let tools = Toolbox::new()
        .with_tool(calculator)?
        .with_timeout(Duration::from_secs(10));

    let model: Arc<dyn AgentModel> = match protocol.as_str() {
        "openai" => Arc::new(OpenAIChatModel::new(
            client,
            std::env::var("RAINY_MODEL").unwrap_or_else(|_| "openai/gpt-5".into()),
        )),
        _ => Arc::new(
            AnthropicMessagesModel::new(
                client,
                std::env::var("RAINY_MODEL").unwrap_or_else(|_| "claude-opus-5-5".into()),
            )
            .with_adaptive_thinking(true),
        ),
    };

    let agent = Agent::builder(model)
        .instructions("Use the calculator for every arithmetic step. Answer in one sentence.")
        .tools(tools)
        .max_turns(6)
        .build();

    let run = agent
        .run("What is (17.5 * 4) divided by 3, minus 2?")
        .await?;
    println!("{}", run.final_text);
    println!(
        "stop={:?} turns={} tool_calls={} input_tokens={} output_tokens={}",
        run.stop, run.turns, run.tool_calls, run.usage.input_tokens, run.usage.output_tokens
    );
    Ok(())
}
