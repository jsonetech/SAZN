//! Canonical (RFC 8785-style) JSON and reproducible SHA-256 hashing.
//!
//! The signed payload domain is restricted to strings, booleans, null,
//! arrays, objects and integers, so this implementation of JCS is exact for
//! that domain: object keys are sorted, no whitespace is emitted and every
//! non-integer number is rejected. Key sorting uses Rust's byte order, which
//! equals UTF-16 code-unit order for the ASCII keys the contract uses.
//!
//! `serde_jcs` is not declared in the workspace (the document only proposes
//! it); this module implements the same canonical form for the integer-only
//! payload domain and is tested byte to byte.

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::error::{CorpusError, CorpusResult};
use crate::hex;

/// Serializes a JSON value to its canonical form.
///
/// # Errors
///
/// Returns [`CorpusError::Float`] if any number is not an integer and
/// [`CorpusError::Json`] if a string cannot be serialized.
pub fn canonical_json(value: &Value) -> CorpusResult<String> {
    let mut out = String::new();
    write_value(value, &mut out)?;
    Ok(out)
}

/// Recursive writer behind [`canonical_json`].
fn write_value(value: &Value, out: &mut String) -> CorpusResult<()> {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(boolean) => out.push_str(if *boolean { "true" } else { "false" }),
        Value::Number(number) => {
            if let Some(int) = number.as_i64() {
                out.push_str(&int.to_string());
            } else if let Some(uint) = number.as_u64() {
                out.push_str(&uint.to_string());
            } else {
                return Err(CorpusError::Float);
            }
        }
        Value::String(text) => out.push_str(&serde_json::to_string(text)?),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_value(item, out)?;
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (index, key) in keys.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key)?);
                out.push(':');
                if let Some(item) = map.get(*key) {
                    write_value(item, out)?;
                }
            }
            out.push('}');
        }
    }
    Ok(())
}

/// Canonical UTF-8 bytes of a JSON value.
///
/// # Errors
///
/// Same as [`canonical_json`].
pub fn canonical_bytes(value: &Value) -> CorpusResult<Vec<u8>> {
    Ok(canonical_json(value)?.into_bytes())
}

/// SHA-256 of arbitrary bytes as lowercase hex.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(&hasher.finalize())
}

/// SHA-256 of the canonical form of a JSON value, as lowercase hex.
///
/// # Errors
///
/// Same as [`canonical_json`].
pub fn canonical_sha256_hex(value: &Value) -> CorpusResult<String> {
    Ok(sha256_hex(canonical_bytes(value)?.as_slice()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{canonical_json, canonical_sha256_hex};

    #[test]
    fn sorts_keys_and_drops_whitespace() {
        let value = json!({"b": 2, "a": 1, "c": [true, null, "x"]});
        assert_eq!(
            canonical_json(&value).ok().as_deref(),
            Some(r#"{"a":1,"b":2,"c":[true,null,"x"]}"#)
        );
    }

    #[test]
    fn rejects_floats() {
        assert!(canonical_json(&json!({"a": 1.5})).is_err());
        assert!(canonical_json(&json!({"a": 1.0})).is_err());
    }

    #[test]
    fn same_content_same_hash_regardless_of_key_order() {
        let a = json!({"x": "s", "n": 7});
        let b = json!({"n": 7, "x": "s"});
        assert_eq!(canonical_sha256_hex(&a).ok(), canonical_sha256_hex(&b).ok());
        let hash = canonical_sha256_hex(&a).unwrap_or_default();
        assert_eq!(hash.len(), 64);
        assert!(hash.chars().all(|c| c.is_ascii_hexdigit()));
    }
}
