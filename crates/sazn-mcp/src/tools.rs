//! Tool registry: JSON schemas and dispatch backed only by public crates.
//!
//! Every tool here is implemented with `sazn-core` or `sazn-receipt`. A tool
//! that needs `sazn-kkg` or `sazn-safety` knowledge must not be added: it has
//! to call the `sazn-server` HTTP API instead so the secret stays server-side.

use sazn_core::detectors::{detect_temperatures, detect_times, parse_quantity};
use sazn_core::normalize::normalize;
use sazn_core::quantity::{Culinary, Quantity, ScaledQuantity};
use sazn_core::scale::{scale_ingredient, ScalingKind, ScalingWarning};
use sazn_core::units::Unit;
use sazn_receipt::{TreeHead, VerdictBundle};
use serde_json::{json, Value};

use crate::hex;
use crate::protocol::RpcErrorCode;

/// Why a tool call failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ToolError {
    /// Protocol-level failure: unknown tool or malformed arguments.
    InvalidParams(String),
    /// Tool-level failure: the tool ran and could not complete.
    Execution(String),
}

impl ToolError {
    /// A malformed-arguments failure.
    fn invalid_params(message: impl Into<String>) -> Self {
        Self::InvalidParams(message.into())
    }

    /// A tool-execution failure.
    fn execution(message: impl Into<String>) -> Self {
        Self::Execution(message.into())
    }

    /// JSON-RPC code of the failure.
    ///
    /// [`Self::Execution`] never escapes [`call`] (it becomes an `isError`
    /// tool result), so the internal error here is only a fallback.
    pub(crate) const fn code(&self) -> RpcErrorCode {
        match self {
            Self::InvalidParams(_) => RpcErrorCode::InvalidParams,
            Self::Execution(_) => RpcErrorCode::InternalError,
        }
    }

    /// Human-readable failure message.
    pub(crate) fn message(&self) -> &str {
        match self {
            Self::InvalidParams(message) | Self::Execution(message) => message,
        }
    }
}

/// Every tool definition, in the shape `tools/list` returns them.
pub(crate) fn definitions() -> Vec<Value> {
    vec![
        definition(
            "normalize_text",
            "Normalizes culinary text: folds accents and ligatures, expands fraction glyphs, drops zero-width characters, collapses whitespace and lowercases.",
            json!({
                "type": "object",
                "properties": {
                    "text": { "type": "string", "description": "Text to normalize." }
                },
                "required": ["text"],
                "additionalProperties": false
            }),
        ),
        definition(
            "parse_quantity",
            "Parses one amount such as `2`, `1/2`, `1 1/2`, `1,5` or `1.5` into an exact rational.",
            json!({
                "type": "object",
                "properties": {
                    "text": { "type": "string", "description": "Amount to parse." }
                },
                "required": ["text"],
                "additionalProperties": false
            }),
        ),
        definition(
            "detect_times",
            "Detects time expressions (`10 min`, `1 h 30 min`, `90 s`, `25 minutos`) in Spanish, Catalan or English.",
            json!({
                "type": "object",
                "properties": {
                    "text": { "type": "string", "description": "Text to scan." }
                },
                "required": ["text"],
                "additionalProperties": false
            }),
        ),
        definition(
            "detect_temperatures",
            "Detects oven temperatures (`180 °C`, `200 grados`, `350 f`); Fahrenheit is converted to tenths of Celsius.",
            json!({
                "type": "object",
                "properties": {
                    "text": { "type": "string", "description": "Text to scan." }
                },
                "required": ["text"],
                "additionalProperties": false
            }),
        ),
        definition(
            "scale_ingredient",
            "Scales an ingredient quantity from one serving count to another. Seasoning scales sub-linearly and fixed processes do not scale; the warning says which rule applied.",
            json!({
                "type": "object",
                "properties": {
                    "quantity": quantity_schema(),
                    "orig_servings": { "type": "integer", "minimum": 1, "description": "Servings the quantity is written for." },
                    "new_servings": { "type": "integer", "minimum": 1, "description": "Servings to scale to." },
                    "unit": { "type": "string", "enum": ["grams", "millilitres", "tablespoons", "pieces", "exact"], "description": "Culinary unit used for display rounding." },
                    "kind": { "type": "string", "enum": ["linear", "seasoning", "fixed"], "description": "How the ingredient responds to more servings." }
                },
                "required": ["quantity", "orig_servings", "new_servings", "unit", "kind"],
                "additionalProperties": false
            }),
        ),
        definition(
            "convert_units",
            "Converts an exact quantity between mass, volume and count units. Crossing mass and volume requires a density in grams per millilitre.",
            json!({
                "type": "object",
                "properties": {
                    "quantity": quantity_schema(),
                    "from": { "type": "string", "enum": unit_names(), "description": "Source unit." },
                    "to": { "type": "string", "enum": unit_names(), "description": "Destination unit." },
                    "density_g_per_ml": quantity_schema()
                },
                "required": ["quantity", "from", "to"],
                "additionalProperties": false
            }),
        ),
        definition(
            "verify_bundle",
            "Verifies a signed SAZN verdict bundle offline: the receipt signature against the trusted Ed25519 public key and the Merkle inclusion proof against the bundle checkpoint. Proves authorship and log position, not that the evaluation was correct.",
            json!({
                "type": "object",
                "properties": {
                    "bundle": { "type": "object", "description": "A VerdictBundle as JSON: signed receipt, inclusion proof and checkpoint." },
                    "trusted_pubkey_hex": { "type": "string", "description": "Ed25519 public key of the signer, 64 hex characters." },
                    "anchored_checkpoint": { "type": "object", "description": "Optional tree head obtained out of band ({tree_size, root}): when present the bundle checkpoint must equal it." }
                },
                "required": ["bundle", "trusted_pubkey_hex"],
                "additionalProperties": false
            }),
        ),
    ]
}

/// Builds one `tools/list` entry.
fn definition(name: &str, description: &str, input_schema: Value) -> Value {
    let mut entry = serde_json::Map::new();
    entry.insert("name".to_owned(), Value::String(name.to_owned()));
    entry.insert(
        "description".to_owned(),
        Value::String(description.to_owned()),
    );
    entry.insert("inputSchema".to_owned(), input_schema);
    Value::Object(entry)
}

/// JSON schema of an exact `{num, den}` quantity.
fn quantity_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "num": { "type": "integer", "description": "Numerator; carries the sign." },
            "den": { "type": "integer", "minimum": 1, "description": "Positive denominator." }
        },
        "required": ["num", "den"],
        "additionalProperties": false
    })
}

/// Canonical unit names accepted by `convert_units`.
fn unit_names() -> Value {
    json!(["g", "kg", "ml", "l", "tbsp", "tsp", "piece"])
}

/// Runs one `tools/call` and returns the MCP result object.
///
/// Protocol-level failures (unknown tool, malformed arguments) return
/// [`ToolError::InvalidParams`]; tool-level failures return an `isError`
/// result, never an `Err`.
pub(crate) fn call(params: &Value) -> Result<Value, ToolError> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| ToolError::invalid_params("tools/call requires a string `name`"))?;
    let arguments = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    if !arguments.is_object() {
        return Err(ToolError::invalid_params("`arguments` must be an object"));
    }
    match dispatch(name, &arguments) {
        Ok(output) => Ok(json!({
            "content": [{ "type": "text", "text": output.to_string() }],
        })),
        Err(ToolError::Execution(message)) => Ok(json!({
            "content": [{ "type": "text", "text": message }],
            "isError": true,
        })),
        Err(error) => Err(error),
    }
}

/// Routes a tool name to its implementation.
fn dispatch(name: &str, arguments: &Value) -> Result<Value, ToolError> {
    match name {
        "normalize_text" => normalize_text(arguments),
        "parse_quantity" => parse_quantity_tool(arguments),
        "detect_times" => detect_times_tool(arguments),
        "detect_temperatures" => detect_temperatures_tool(arguments),
        "scale_ingredient" => scale_ingredient_tool(arguments),
        "convert_units" => convert_units_tool(arguments),
        "verify_bundle" => verify_bundle_tool(arguments),
        _ => Err(ToolError::invalid_params(format!("unknown tool: {name}"))),
    }
}

/// Applies culinary text normalization.
fn normalize_text(arguments: &Value) -> Result<Value, ToolError> {
    let text = require_str(arguments, "text")?;
    Ok(json!({ "normalized": normalize(text) }))
}

/// Parses one amount into an exact rational, or `null` when it is not one.
fn parse_quantity_tool(arguments: &Value) -> Result<Value, ToolError> {
    let text = require_str(arguments, "text")?;
    Ok(json!({
        "quantity": parse_quantity(text).map_or(Value::Null, quantity_json),
    }))
}

/// Detects time expressions.
fn detect_times_tool(arguments: &Value) -> Result<Value, ToolError> {
    let text = require_str(arguments, "text")?;
    let detections: Vec<Value> = detect_times(text)
        .into_iter()
        .map(|detection| {
            json!({
                "seconds": detection.value.value(),
                "start": detection.start,
                "end": detection.end,
            })
        })
        .collect();
    Ok(json!({ "detections": detections }))
}

/// Detects temperatures in tenths of Celsius.
fn detect_temperatures_tool(arguments: &Value) -> Result<Value, ToolError> {
    let text = require_str(arguments, "text")?;
    let detections: Vec<Value> = detect_temperatures(text)
        .into_iter()
        .map(|detection| {
            json!({
                "deci_celsius": detection.value.value(),
                "start": detection.start,
                "end": detection.end,
            })
        })
        .collect();
    Ok(json!({ "detections": detections }))
}

/// Scales an ingredient quantity across serving counts.
fn scale_ingredient_tool(arguments: &Value) -> Result<Value, ToolError> {
    let quantity = require_quantity(arguments, "quantity")?;
    let orig_servings = require_u32(arguments, "orig_servings")?;
    let new_servings = require_u32(arguments, "new_servings")?;
    let unit = require_culinary(arguments, "unit")?;
    let kind = require_scaling_kind(arguments, "kind")?;
    let scaled = scale_ingredient(quantity, orig_servings, new_servings, unit, kind)
        .map_err(|error| ToolError::execution(format!("scaling failed: {error}")))?;
    Ok(json!({
        "quantity": scaled_quantity_json(scaled.quantity),
        "warning": scaled.warning.map_or(Value::Null, |warning| Value::String(warning_name(warning).to_owned())),
    }))
}

/// Converts an exact quantity between units.
fn convert_units_tool(arguments: &Value) -> Result<Value, ToolError> {
    let quantity = require_quantity(arguments, "quantity")?;
    let from = require_unit(arguments, "from")?;
    let to = require_unit(arguments, "to")?;
    let density = optional_quantity(arguments, "density_g_per_ml")?;
    let converted = from
        .convert(quantity, to, density)
        .map_err(|error| ToolError::execution(format!("conversion failed: {error}")))?;
    Ok(json!({ "quantity": quantity_json(converted) }))
}

/// Verifies a verdict bundle against a trusted key and an optional anchored
/// checkpoint.
fn verify_bundle_tool(arguments: &Value) -> Result<Value, ToolError> {
    let bundle_value = arguments
        .get("bundle")
        .ok_or_else(|| ToolError::invalid_params("`bundle` is required"))?;
    let bundle: VerdictBundle = serde_json::from_value(bundle_value.clone()).map_err(|error| {
        ToolError::invalid_params(format!("`bundle` is not a VerdictBundle: {error}"))
    })?;
    let pubkey = public_key_from_hex(require_str(arguments, "trusted_pubkey_hex")?)?;
    let anchored = optional_tree_head(arguments, "anchored_checkpoint")?;
    let verified = match anchored {
        Some(head) => bundle.verify_anchored(&pubkey, &head),
        None => bundle.verify(&pubkey),
    }
    .map_err(|error| ToolError::execution(format!("bundle verification failed: {error}")))?;
    let attestation = serde_json::to_value(&verified.attestation).map_err(|error| {
        ToolError::execution(format!("attestation is not serializable: {error}"))
    })?;
    Ok(json!({
        "verified": true,
        "leaf_hex": hex::encode(&verified.leaf),
        "attestation": attestation,
    }))
}

/// Reads a required string argument.
fn require_str<'a>(arguments: &'a Value, key: &str) -> Result<&'a str, ToolError> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| ToolError::invalid_params(format!("`{key}` must be a string")))
}

/// Reads a required non-negative integer argument that fits in `u32`.
fn require_u32(arguments: &Value, key: &str) -> Result<u32, ToolError> {
    let raw = arguments.get(key).and_then(Value::as_u64).ok_or_else(|| {
        ToolError::invalid_params(format!("`{key}` must be a non-negative integer"))
    })?;
    u32::try_from(raw)
        .map_err(|_| ToolError::invalid_params(format!("`{key}` is out of range for u32")))
}

/// Reads a required `{num, den}` quantity argument.
fn require_quantity(arguments: &Value, key: &str) -> Result<Quantity, ToolError> {
    optional_quantity(arguments, key)?
        .ok_or_else(|| ToolError::invalid_params(format!("`{key}` is required")))
}

/// Reads an optional `{num, den}` quantity argument; `null` means absent.
fn optional_quantity(arguments: &Value, key: &str) -> Result<Option<Quantity>, ToolError> {
    match arguments.get(key) {
        Some(value) if !value.is_null() => serde_json::from_value::<Quantity>(value.clone())
            .map(Some)
            .map_err(|error| ToolError::invalid_params(format!("`{key}`: {error}"))),
        _ => Ok(None),
    }
}

/// Reads an optional `{tree_size, root}` tree head argument.
fn optional_tree_head(arguments: &Value, key: &str) -> Result<Option<TreeHead>, ToolError> {
    match arguments.get(key) {
        Some(value) if !value.is_null() => serde_json::from_value::<TreeHead>(value.clone())
            .map(Some)
            .map_err(|error| ToolError::invalid_params(format!("`{key}`: {error}"))),
        _ => Ok(None),
    }
}

/// Parses a 32-byte Ed25519 public key from hex.
fn public_key_from_hex(text: &str) -> Result<[u8; 32], ToolError> {
    let bytes = hex::decode(text)
        .map_err(|error| ToolError::invalid_params(format!("`trusted_pubkey_hex`: {error}")))?;
    <[u8; 32]>::try_from(bytes.as_slice())
        .map_err(|_| ToolError::invalid_params("`trusted_pubkey_hex` must decode to 32 bytes"))
}

/// Reads a required culinary unit argument.
fn require_culinary(arguments: &Value, key: &str) -> Result<Culinary, ToolError> {
    match require_str(arguments, key)? {
        "grams" => Ok(Culinary::Grams),
        "millilitres" => Ok(Culinary::Millilitres),
        "tablespoons" => Ok(Culinary::Tablespoons),
        "pieces" => Ok(Culinary::Pieces),
        "exact" => Ok(Culinary::Exact),
        other => Err(ToolError::invalid_params(format!(
            "`{key}` has unknown value `{other}`"
        ))),
    }
}

/// Reads a required scaling kind argument.
fn require_scaling_kind(arguments: &Value, key: &str) -> Result<ScalingKind, ToolError> {
    match require_str(arguments, key)? {
        "linear" => Ok(ScalingKind::Linear),
        "seasoning" => Ok(ScalingKind::Seasoning),
        "fixed" => Ok(ScalingKind::Fixed),
        other => Err(ToolError::invalid_params(format!(
            "`{key}` has unknown value `{other}`"
        ))),
    }
}

/// Reads a required unit argument.
fn require_unit(arguments: &Value, key: &str) -> Result<Unit, ToolError> {
    let name = require_str(arguments, key)?;
    parse_unit(name)
        .ok_or_else(|| ToolError::invalid_params(format!("`{key}` has unknown unit `{name}`")))
}

/// Maps a canonical unit name to a unit.
fn parse_unit(name: &str) -> Option<Unit> {
    match name {
        "g" => Some(Unit::G),
        "kg" => Some(Unit::KG),
        "ml" => Some(Unit::ML),
        "l" => Some(Unit::L),
        "tbsp" => Some(Unit::TBSP),
        "tsp" => Some(Unit::TSP),
        "piece" => Some(Unit::PIECE),
        _ => None,
    }
}

/// Wire shape of an exact quantity.
fn quantity_json(quantity: Quantity) -> Value {
    json!({ "num": quantity.num(), "den": quantity.den() })
}

/// Wire shape of a display-rounded quantity.
fn scaled_quantity_json(quantity: ScaledQuantity) -> Value {
    match quantity {
        ScaledQuantity::Rounded(quantity) => json!({
            "type": "rounded",
            "num": quantity.num(),
            "den": quantity.den(),
        }),
        ScaledQuantity::Exact(quantity) => json!({
            "type": "exact",
            "num": quantity.num(),
            "den": quantity.den(),
        }),
        ScaledQuantity::PieceRounded {
            rounded,
            was_fractional,
        } => json!({
            "type": "piece_rounded",
            "rounded": rounded,
            "was_fractional": was_fractional,
        }),
    }
}

/// Stable wire name of a scaling warning.
fn warning_name(warning: ScalingWarning) -> &'static str {
    match warning {
        ScalingWarning::NonLinearSeasoning => "non_linear_seasoning",
        ScalingWarning::NonLinearProcess => "non_linear_process",
        ScalingWarning::FractionalIndivisible => "fractional_indivisible",
        ScalingWarning::ConversionUnavailable => "conversion_unavailable",
        // The enum is non-exhaustive: a future variant is reported verbatim.
        _ => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::{call, definitions, ToolError};
    use serde_json::{json, Value};

    /// Calls a tool with object arguments.
    fn call_tool(name: &str, arguments: &Value) -> Result<Value, String> {
        call(&json!({ "name": name, "arguments": arguments })).map_err(|error| format!("{error:?}"))
    }

    /// Calls a tool and parses the JSON text content of a successful result.
    fn output_of(name: &str, arguments: &Value) -> Result<Value, String> {
        let result = call_tool(name, arguments)?;
        if result.get("isError").and_then(Value::as_bool) == Some(true) {
            return Err(format!("tool failed: {result}"));
        }
        let text = result
            .pointer("/content/0/text")
            .and_then(Value::as_str)
            .ok_or("missing text content")?;
        serde_json::from_str(text).map_err(|error| error.to_string())
    }

    /// Calls a tool that must fail at the tool level and returns the message.
    fn error_output_of(name: &str, arguments: &Value) -> Result<String, String> {
        let result = call_tool(name, arguments)?;
        assert_eq!(result.get("isError").and_then(Value::as_bool), Some(true));
        result
            .pointer("/content/0/text")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| "missing error text".to_owned())
    }

    #[test]
    fn every_tool_has_an_object_schema() {
        let names: Vec<String> = definitions()
            .iter()
            .filter_map(|tool| tool.get("name").and_then(Value::as_str).map(str::to_owned))
            .collect();
        assert_eq!(
            names,
            [
                "normalize_text",
                "parse_quantity",
                "detect_times",
                "detect_temperatures",
                "scale_ingredient",
                "convert_units",
                "verify_bundle"
            ]
        );
        for tool in definitions() {
            assert_eq!(
                tool.pointer("/inputSchema/type").and_then(Value::as_str),
                Some("object"),
                "tool {tool} must declare an object schema"
            );
            assert!(
                tool.pointer("/inputSchema/required")
                    .and_then(Value::as_array)
                    .is_some_and(|required| !required.is_empty()),
                "tool {tool} must declare required arguments"
            );
        }
    }

    #[test]
    fn normalize_text_happy_path() -> Result<(), String> {
        let output = output_of("normalize_text", &json!({ "text": "  ½ Taza  Café " }))?;
        assert_eq!(
            output.get("normalized").and_then(Value::as_str),
            Some("1/2 taza cafe")
        );
        Ok(())
    }

    #[test]
    fn parse_quantity_happy_path() -> Result<(), String> {
        let output = output_of("parse_quantity", &json!({ "text": "1 1/2" }))?;
        assert_eq!(output.get("quantity"), Some(&json!({ "num": 3, "den": 2 })));
        Ok(())
    }

    #[test]
    fn parse_quantity_without_a_number_is_null() -> Result<(), String> {
        let output = output_of("parse_quantity", &json!({ "text": "una pizca" }))?;
        assert_eq!(output.get("quantity"), Some(&Value::Null));
        Ok(())
    }

    #[test]
    fn detect_times_happy_path() -> Result<(), String> {
        let output = output_of("detect_times", &json!({ "text": "hornear 25 minutos" }))?;
        assert_eq!(output.pointer("/detections/0/seconds"), Some(&json!(1_500)));
        Ok(())
    }

    #[test]
    fn detect_temperatures_happy_path() -> Result<(), String> {
        let output = output_of("detect_temperatures", &json!({ "text": "horno a 180 °C" }))?;
        assert_eq!(
            output.pointer("/detections/0/deci_celsius"),
            Some(&json!(1_800))
        );
        Ok(())
    }

    #[test]
    fn scale_ingredient_happy_path() -> Result<(), String> {
        let output = output_of(
            "scale_ingredient",
            &json!({
                "quantity": { "num": 200, "den": 1 },
                "orig_servings": 2,
                "new_servings": 4,
                "unit": "grams",
                "kind": "linear"
            }),
        )?;
        assert_eq!(
            output.pointer("/quantity/type").and_then(Value::as_str),
            Some("rounded")
        );
        assert_eq!(output.pointer("/quantity/num"), Some(&json!(400)));
        assert_eq!(output.get("warning"), Some(&Value::Null));
        Ok(())
    }

    #[test]
    fn scale_ingredient_zero_servings_is_a_tool_error() -> Result<(), String> {
        let message = error_output_of(
            "scale_ingredient",
            &json!({
                "quantity": { "num": 1, "den": 1 },
                "orig_servings": 0,
                "new_servings": 4,
                "unit": "grams",
                "kind": "linear"
            }),
        )?;
        assert!(message.contains("scaling failed"), "message: {message}");
        Ok(())
    }

    #[test]
    fn convert_units_happy_path() -> Result<(), String> {
        let output = output_of(
            "convert_units",
            &json!({
                "quantity": { "num": 1, "den": 1 },
                "from": "kg",
                "to": "g"
            }),
        )?;
        assert_eq!(
            output.get("quantity"),
            Some(&json!({ "num": 1_000, "den": 1 }))
        );
        Ok(())
    }

    #[test]
    fn convert_units_across_families_needs_density() -> Result<(), String> {
        let message = error_output_of(
            "convert_units",
            &json!({
                "quantity": { "num": 250, "den": 1 },
                "from": "ml",
                "to": "g"
            }),
        )?;
        assert!(message.contains("conversion failed"), "message: {message}");
        Ok(())
    }

    #[test]
    fn unknown_tool_is_invalid_params() {
        assert!(matches!(
            call(&json!({ "name": "no_such_tool", "arguments": {} })),
            Err(ToolError::InvalidParams(_))
        ));
    }

    #[test]
    fn missing_name_is_invalid_params() {
        assert!(matches!(
            call(&json!({ "arguments": {} })),
            Err(ToolError::InvalidParams(_))
        ));
    }

    #[test]
    fn non_object_arguments_are_invalid_params() {
        assert!(matches!(
            call(&json!({ "name": "normalize_text", "arguments": [] })),
            Err(ToolError::InvalidParams(_))
        ));
    }

    #[test]
    fn malformed_arguments_are_invalid_params() {
        assert!(matches!(
            call(&json!({ "name": "normalize_text", "arguments": { "text": 3 } })),
            Err(ToolError::InvalidParams(_))
        ));
    }
}
