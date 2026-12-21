//! End-to-end: the built binary speaks MCP over stdio.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{json, Value};

#[test]
fn binary_handshakes_lists_tools_and_calls_one() -> Result<(), Box<dyn std::error::Error>> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sazn-mcp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut stdin = child.stdin.take().ok_or("the child must expose stdin")?;
    for request in [
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "0" }
            }
        }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "normalize_text", "arguments": { "text": "½ Taza Café" } }
        }),
    ] {
        writeln!(stdin, "{request}")?;
    }
    drop(stdin);
    let stdout = child.stdout.take().ok_or("the child must expose stdout")?;
    let lines = BufReader::new(stdout)
        .lines()
        .collect::<Result<Vec<_>, _>>()?;
    assert!(child.wait()?.success());
    assert_eq!(lines.len(), 3, "the notification must not answer");

    let initialize: Value = serde_json::from_str(lines.first().ok_or("initialize response")?)?;
    assert_eq!(initialize.get("id").and_then(Value::as_i64), Some(1));
    assert_eq!(
        initialize
            .pointer("/result/protocolVersion")
            .and_then(Value::as_str),
        Some("2025-06-18")
    );
    assert_eq!(
        initialize
            .pointer("/result/serverInfo/name")
            .and_then(Value::as_str),
        Some("sazn-mcp")
    );

    let listed: Value = serde_json::from_str(lines.get(1).ok_or("tools/list response")?)?;
    assert_eq!(
        listed
            .pointer("/result/tools")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(7)
    );

    let called: Value = serde_json::from_str(lines.get(2).ok_or("tools/call response")?)?;
    let text = called
        .pointer("/result/content/0/text")
        .and_then(Value::as_str)
        .ok_or("the tool result must carry text")?;
    let output: Value = serde_json::from_str(text)?;
    assert_eq!(
        output.get("normalized").and_then(Value::as_str),
        Some("1/2 taza cafe")
    );
    Ok(())
}
