//! SAZN MCP server: the public SAZN cooking tools over the Model Context
//! Protocol (MCP), speaking JSON-RPC 2.0 on stdio.
//!
//! The transport is one JSON object per line: requests arrive on stdin and
//! responses leave on stdout. Notifications (for example
//! `notifications/initialized`) never produce a response.
//!
//! # Tool policy
//!
//! Every tool is backed by a public crate (`sazn-core` or `sazn-receipt`).
//! This process must never link `sazn-kkg` or `sazn-safety`: the allergen
//! knowledge graph and the safety engine are the server's secret. A future
//! tool that needs secret knowledge has to call the `sazn-server` HTTP API
//! instead of living here.
//!
//! # Protocol methods
//!
//! - `initialize` negotiates the protocol version and advertises the `tools`
//!   capability.
//! - `ping` answers with an empty result.
//! - `tools/list` publishes every tool with its JSON input schema.
//! - `tools/call` runs one tool. Tool-level failures come back as content
//!   with `isError: true`; protocol-level failures use JSON-RPC errors
//!   (`-32700` parse error, `-32600` invalid request, `-32601` method not
//!   found, `-32602` invalid params).

mod hex;
mod protocol;
mod tools;

use std::io::{self, BufRead, Write};

use serde_json::{json, Value};

/// Name reported in `initialize` under `serverInfo`.
pub const SERVER_NAME: &str = "sazn-mcp";

/// Newest MCP protocol version this server speaks.
pub const LATEST_PROTOCOL_VERSION: &str = "2025-06-18";

/// Every MCP protocol version this server accepts.
pub const SUPPORTED_PROTOCOL_VERSIONS: [&str; 3] = ["2024-11-05", "2025-03-26", "2025-06-18"];

/// Serves JSON-RPC over the MCP stdio transport until end of input.
///
/// Reads one JSON object per line from `reader` and writes one response per
/// line to `writer`; notifications produce no output.
///
/// # Errors
///
/// Returns the I/O error of the underlying reader or writer.
pub fn serve<R: BufRead, W: Write>(mut reader: R, mut writer: W) -> io::Result<()> {
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            return Ok(());
        }
        if let Some(response) = handle_line(&line) {
            writeln!(writer, "{response}")?;
            writer.flush()?;
        }
    }
}

/// Handles one JSON-RPC line and returns the response, if any.
///
/// Blank lines and notifications produce no response. A line that is not
/// valid JSON produces a `-32700` parse error with a null id.
#[must_use]
pub fn handle_line(line: &str) -> Option<Value> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    match serde_json::from_str::<Value>(trimmed) {
        Ok(message) => handle_message(&message),
        Err(_) => Some(protocol::error(
            &Value::Null,
            protocol::RpcErrorCode::ParseError,
            "parse error: the line is not valid JSON",
        )),
    }
}

/// Handles one decoded JSON-RPC message and returns the response, if any.
///
/// Notifications (messages without an `id`) never produce a response, even
/// when their method is unknown.
#[must_use]
pub fn handle_message(message: &Value) -> Option<Value> {
    let Some(object) = message.as_object() else {
        return Some(protocol::error(
            &Value::Null,
            protocol::RpcErrorCode::InvalidRequest,
            "invalid request: expected a JSON object",
        ));
    };
    let id = object.get("id").cloned();
    if object.get("jsonrpc").and_then(Value::as_str) != Some(protocol::JSONRPC_VERSION) {
        return id.map(|id| {
            protocol::error(
                &id,
                protocol::RpcErrorCode::InvalidRequest,
                "invalid request: jsonrpc must be \"2.0\"",
            )
        });
    }
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        return id.map(|id| {
            protocol::error(
                &id,
                protocol::RpcErrorCode::InvalidRequest,
                "invalid request: missing method",
            )
        });
    };
    let params = object.get("params").cloned().unwrap_or(Value::Null);
    let id = id?;
    Some(match method {
        "initialize" => protocol::success(&id, &initialize(&params)),
        "ping" => protocol::success(&id, &json!({})),
        "tools/list" => protocol::success(&id, &json!({ "tools": tools::definitions() })),
        "tools/call" => match tools::call(&params) {
            Ok(result) => protocol::success(&id, &result),
            Err(error) => protocol::error(&id, error.code(), error.message()),
        },
        _ => protocol::error(
            &id,
            protocol::RpcErrorCode::MethodNotFound,
            "method not found",
        ),
    })
}

/// `initialize` result: negotiated version, capabilities and server identity.
fn initialize(params: &Value) -> Value {
    let requested = params.get("protocolVersion").and_then(Value::as_str);
    let negotiated = match requested {
        Some(version) if SUPPORTED_PROTOCOL_VERSIONS.contains(&version) => version,
        _ => LATEST_PROTOCOL_VERSION,
    };
    json!({
        "protocolVersion": negotiated,
        "capabilities": { "tools": {} },
        "serverInfo": { "name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION") },
        "instructions": "SAZN cooking tools. Safety verdicts are evaluated server-side; this server only exposes public, non-secret helpers.",
    })
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use serde_json::{json, Value};

    use super::{handle_line, handle_message, serve};

    /// Runs a request and returns its `result`.
    fn result_of(message: &Value) -> Result<Value, String> {
        let response = handle_message(message).ok_or("expected a response")?;
        response
            .get("result")
            .cloned()
            .ok_or_else(|| format!("expected a result, got {response}"))
    }

    /// Runs a request and returns its JSON-RPC error code.
    fn error_code_of(message: &Value) -> Result<i64, String> {
        let response = handle_message(message).ok_or("expected a response")?;
        response
            .pointer("/error/code")
            .and_then(Value::as_i64)
            .ok_or_else(|| format!("expected an error, got {response}"))
    }

    #[test]
    fn initialize_negotiates_a_supported_version() -> Result<(), String> {
        let result = result_of(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": "2025-03-26" }
        }))?;
        assert_eq!(
            result.get("protocolVersion").and_then(Value::as_str),
            Some("2025-03-26")
        );
        assert_eq!(result.pointer("/capabilities/tools"), Some(&json!({})));
        assert_eq!(
            result.pointer("/serverInfo/name").and_then(Value::as_str),
            Some("sazn-mcp")
        );
        Ok(())
    }

    #[test]
    fn initialize_falls_back_to_the_latest_version() -> Result<(), String> {
        let result = result_of(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": "1999-01-01" }
        }))?;
        assert_eq!(
            result.get("protocolVersion").and_then(Value::as_str),
            Some("2025-06-18")
        );
        Ok(())
    }

    #[test]
    fn initialized_notification_has_no_response() {
        assert_eq!(
            handle_message(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })),
            None
        );
    }

    #[test]
    fn unknown_notification_has_no_response() {
        assert_eq!(
            handle_message(&json!({ "jsonrpc": "2.0", "method": "notifications/whatever" })),
            None
        );
    }

    #[test]
    fn ping_returns_an_empty_result() -> Result<(), String> {
        let result = result_of(&json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" }))?;
        assert_eq!(result, json!({}));
        Ok(())
    }

    #[test]
    fn tools_list_publishes_the_tools() -> Result<(), String> {
        let result = result_of(&json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" }))?;
        let tools = result
            .get("tools")
            .and_then(Value::as_array)
            .ok_or("missing tools array")?;
        assert_eq!(tools.len(), 7);
        Ok(())
    }

    #[test]
    fn unknown_method_is_method_not_found() -> Result<(), String> {
        assert_eq!(
            error_code_of(&json!({ "jsonrpc": "2.0", "id": 4, "method": "no/such" }))?,
            -32_601
        );
        Ok(())
    }

    #[test]
    fn parse_error_carries_a_null_id() {
        let response = handle_line("{not json");
        assert_eq!(
            response.as_ref().and_then(|value| value.get("id")),
            Some(&Value::Null)
        );
        assert_eq!(
            response
                .as_ref()
                .and_then(|value| value.pointer("/error/code"))
                .and_then(Value::as_i64),
            Some(-32_700)
        );
    }

    #[test]
    fn a_non_object_line_is_invalid_request() {
        let response = handle_line("[1, 2, 3]");
        assert_eq!(
            response
                .as_ref()
                .and_then(|value| value.pointer("/error/code"))
                .and_then(Value::as_i64),
            Some(-32_600)
        );
    }

    #[test]
    fn blank_lines_are_ignored() {
        assert_eq!(handle_line("   \n"), None);
    }

    #[test]
    fn serve_round_trips_lines_and_skips_notifications() -> Result<(), String> {
        let input = concat!(
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n",
            "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"no/such\"}\n"
        );
        let mut output = Vec::new();
        serve(Cursor::new(input), &mut output).map_err(|error| error.to_string())?;
        let text = String::from_utf8(output).map_err(|error| error.to_string())?;
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        let first: Value = serde_json::from_str(lines.first().copied().ok_or("first line")?)
            .map_err(|error| error.to_string())?;
        assert_eq!(first.get("id").and_then(Value::as_i64), Some(1));
        assert!(first.get("result").is_some());
        let second: Value = serde_json::from_str(lines.get(1).copied().ok_or("second line")?)
            .map_err(|error| error.to_string())?;
        assert_eq!(
            second.pointer("/error/code").and_then(Value::as_i64),
            Some(-32_601)
        );
        Ok(())
    }
}
