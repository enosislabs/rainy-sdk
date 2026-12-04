use rainy_sdk::{ToolCall, ToolCallAccumulator, ToolCallAssemblyError, ToolCallFunction};

fn delta(index: u32, id: Option<&str>, name: Option<&str>, arguments: Option<&str>) -> ToolCall {
    ToolCall {
        index,
        id: id.map(str::to_owned),
        r#type: Some("function".to_string()),
        function: Some(ToolCallFunction {
            name: name.map(str::to_owned),
            arguments: arguments.map(str::to_owned),
        }),
    }
}

#[test]
fn assembles_interleaved_fragments_in_index_order_and_parses_typed_arguments() {
    let mut accumulator = ToolCallAccumulator::new();
    accumulator
        .push(&delta(
            1,
            Some("call_1"),
            Some("lookup"),
            Some("{\"path\":\""),
        ))
        .unwrap();
    accumulator
        .push(&delta(0, Some("call_0"), Some("read"), Some("{\"key\":\"")))
        .unwrap();
    accumulator
        .push(&delta(1, None, Some("_file"), Some("file.txt\"}")))
        .unwrap();
    accumulator
        .push(&delta(0, None, None, Some("value\"}")))
        .unwrap();

    let calls = accumulator.finish().unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].id, "call_0");
    assert_eq!(calls[0].function.name, "read");
    assert_eq!(calls[0].function.arguments, "{\"key\":\"value\"}");
    assert_eq!(calls[1].id, "call_1");
    assert_eq!(calls[1].function.name, "lookup_file");
    assert_eq!(calls[1].function.arguments, "{\"path\":\"file.txt\"}");

    let args: rainy_sdk::serde_json::Value = calls[1].function.parse_arguments().unwrap();
    assert_eq!(args["path"], "file.txt");
}

#[test]
fn enforces_call_and_argument_limits_without_appending_rejected_fragments() {
    let mut accumulator = ToolCallAccumulator::with_limits(1, 4);
    accumulator
        .push(&delta(0, Some("call_0"), Some("read"), Some("1234")))
        .unwrap();

    assert_eq!(
        accumulator.push(&delta(1, Some("call_1"), Some("write"), None)),
        Err(ToolCallAssemblyError::TooManyCalls { max_calls: 1 })
    );
    assert_eq!(
        accumulator.push(&delta(0, None, None, Some("5"))),
        Err(ToolCallAssemblyError::ArgumentsTooLarge {
            index: 0,
            max_bytes: 4
        })
    );

    let calls = accumulator.finish().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].function.arguments, "1234");
}

#[test]
fn rejects_oversized_tool_call_metadata() {
    let oversized_id = "x".repeat(1025);
    let mut accumulator = ToolCallAccumulator::new();

    assert_eq!(
        accumulator.push(&delta(0, Some(&oversized_id), Some("read"), None)),
        Err(ToolCallAssemblyError::MetadataTooLarge {
            index: 0,
            field: "identifier",
            max_bytes: 1024
        })
    );
    assert!(accumulator.is_empty());
}
