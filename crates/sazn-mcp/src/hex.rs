//! Minimal lowercase hex encoding and decoding.
//!
//! The crate stays dependency-frugal: hex is the only byte/text conversion the
//! tools need (public keys in, Merkle leaves out), so it lives here instead of
//! pulling a third-party crate.

use std::fmt;

/// Why a hex string could not be decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HexError {
    /// The input has an odd number of characters.
    OddLength,
    /// The input contains a character outside `0-9`, `a-f` or `A-F`.
    InvalidCharacter,
}

impl fmt::Display for HexError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::OddLength => "hex input must have an even number of characters",
            Self::InvalidCharacter => "hex input contains a non-hex character",
        })
    }
}

/// Encodes bytes as lowercase hex.
pub(crate) fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for &byte in bytes {
        out.push(digit(byte >> 4));
        out.push(digit(byte & 0x0f));
    }
    out
}

/// Decodes hex, accepting either case.
pub(crate) fn decode(text: &str) -> Result<Vec<u8>, HexError> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return Err(HexError::OddLength);
    }
    let mut out = Vec::with_capacity(bytes.len().div_ceil(2));
    for pair in bytes.as_chunks::<2>().0 {
        let [high, low] = *pair;
        out.push((value_of(high)? << 4) | value_of(low)?);
    }
    Ok(out)
}

/// Lowercase hex digit of a nibble.
fn digit(nibble: u8) -> char {
    match nibble {
        0..=9 => char::from(b'0' + nibble),
        _ => char::from(b'a' + (nibble - 10)),
    }
}

/// Numeric value of one hex byte.
fn value_of(byte: u8) -> Result<u8, HexError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(HexError::InvalidCharacter),
    }
}

#[cfg(test)]
mod tests {
    use super::{decode, encode, HexError};

    #[test]
    fn round_trips_bytes() {
        let bytes = [0x00, 0x0f, 0xa5, 0xff];
        assert_eq!(encode(&bytes), "000fa5ff");
        assert_eq!(decode("000fa5ff"), Ok(bytes.to_vec()));
    }

    #[test]
    fn decode_accepts_uppercase() {
        assert_eq!(decode("FF10"), Ok(vec![0xff, 0x10]));
    }

    #[test]
    fn decode_rejects_odd_length() {
        assert_eq!(decode("abc"), Err(HexError::OddLength));
    }

    #[test]
    fn decode_rejects_non_hex() {
        assert_eq!(decode("zz"), Err(HexError::InvalidCharacter));
    }
}
