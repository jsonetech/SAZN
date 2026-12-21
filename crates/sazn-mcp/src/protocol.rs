//! JSON-RPC 2.0 message shapes for the MCP stdio transport.

use serde_json::{json, Value};

/// JSON-RPC version every message carries.
pub(crate) const JSONRPC_VERSION: &str = "2.0";

/// Error codes defined by JSON-RPC 2.0 that this server emits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RpcErrorCode {
    /// The payload is not valid JSON (`-32700`).
    ParseError,
    /// The payload is JSON but not a valid JSON-RPC request (`-32600`).
    InvalidRequest,
    /// The method is not supported (`-32601`).
    MethodNotFound,
    /// The method parameters are missing or malformed (`-32602`).
    InvalidParams,
    /// The server failed unexpectedly (`-32603`).
    InternalError,
}

impl RpcErrorCode {
    /// Numeric code on the wire.
    pub(crate) const fn code(self) -> i64 {
        match self {
            Self::ParseError => -32_700,
            Self::InvalidRequest => -32_600,
            Self::MethodNotFound => -32_601,
            Self::InvalidParams => -32_602,
            Self::InternalError => -32_603,
        }
    }
}

/// Builds a successful JSON-RPC response.
pub(crate) fn success(id: &Value, result: &Value) -> Value {
    json!({ "jsonrpc": JSONRPC_VERSION, "id": id, "result": result })
}

/// Builds a JSON-RPC error response.
pub(crate) fn error(id: &Value, code: RpcErrorCode, message: &str) -> Value {
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": id,
        "error": { "code": code.code(), "message": message },
    })
}

#[cfg(test)]
mod tests {
    use super::{error, success, RpcErrorCode};
    use serde_json::{json, Value};

    #[test]
    fn success_echoes_the_id_and_result() {
        let response = success(&json!(7), &json!({ "ok": true }));
        assert_eq!(response.get("id"), Some(&json!(7)));
        assert_eq!(response.pointer("/result/ok"), Some(&Value::Bool(true)));
    }

    #[test]
    fn error_carries_the_numeric_code() {
        let response = error(&Value::Null, RpcErrorCode::ParseError, "bad json");
        assert_eq!(response.pointer("/error/code"), Some(&json!(-32_700)));
        assert_eq!(
            response.pointer("/error/message").and_then(Value::as_str),
            Some("bad json")
        );
    }
}
