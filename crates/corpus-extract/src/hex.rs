//! Minimal lowercase hex encoding/decoding.
//!
//! Kept in-tree instead of pulling the `hex` crate: the workspace only
//! declares versions that something already uses, and this is 30 lines.

use crate::error::{CorpusError, CorpusResult};

const DIGITS: &[u8; 16] = b"0123456789abcdef";

/// Encodes bytes as lowercase hex.
#[must_use]
pub fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        if let Some(hi) = DIGITS.get(usize::from(byte >> 4)) {
            out.push(char::from(*hi));
        }
        if let Some(lo) = DIGITS.get(usize::from(byte & 0x0f)) {
            out.push(char::from(*lo));
        }
    }
    out
}

/// Decodes a lowercase or uppercase hex string into bytes.
///
/// # Errors
///
/// Returns [`CorpusError::InvalidPayload`] on odd length or a non-hex digit.
pub fn decode(input: &str) -> CorpusResult<Vec<u8>> {
    let bytes = input.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return Err(CorpusError::InvalidPayload("hex de longitud impar".into()));
    }
    let mut out = Vec::with_capacity(bytes.len().checked_div(2).unwrap_or(0));
    for offset in (0..bytes.len()).step_by(2) {
        let hi = nibble(bytes.get(offset).copied().unwrap_or(b'0'))?;
        let lo = nibble(bytes.get(offset + 1).copied().unwrap_or(b'0'))?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

/// Value of one hex digit.
fn nibble(byte: u8) -> CorpusResult<u8> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(CorpusError::InvalidPayload("dígito hex inválido".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::{decode, encode};

    #[test]
    fn round_trips() {
        let bytes = [0x00_u8, 0x0f, 0xa5, 0xff];
        let hex = encode(&bytes);
        assert_eq!(hex, "000fa5ff");
        assert_eq!(decode(&hex).ok(), Some(bytes.to_vec()));
        assert_eq!(decode("ABCD").ok(), Some(vec![0xab, 0xcd]));
    }

    #[test]
    fn rejects_invalid() {
        assert!(decode("abc").is_err());
        assert!(decode("zz").is_err());
    }
}
