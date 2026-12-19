//! Exact integer representations for every number that crosses the wire.
//!
//! `NexusZT`'s `sort_and_check_value` rejects any JSON number that is not an
//! `i64`/`u64`, so decimals are carried as scaled integers or exact rationals
//! instead of floating point.

use core::fmt;

use serde::{Deserialize, Serialize};

use crate::error::CoreError;

/// Error produced when an exact integer violates its documented range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuantError {
    /// Confidence above 100 % (10 000 basis points).
    ConfidenceOutOfRange,
    /// Rating above five stars (500 centi-stars).
    RatingOutOfRange,
    /// A quantity with a zero denominator.
    ZeroDenominator,
}

impl fmt::Display for QuantError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ConfidenceOutOfRange => "confidence must be within 0..=10000 basis points",
            Self::RatingOutOfRange => "rating must be within 0..=500 centi-stars",
            Self::ZeroDenominator => "quantity denominator must be non-zero",
        })
    }
}

impl core::error::Error for QuantError {}

/// Confidence in basis points, `0.00 % ..= 100.00 %`: `0.70 -> 7000`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u16")]
pub struct ConfidenceBp(u16);

impl ConfidenceBp {
    /// Zero confidence (0 %).
    pub const ZERO: Self = Self(0);

    /// Maximum representable confidence (100 %).
    pub const MAX: u16 = 10_000;

    /// No confidence at all; the same value as [`Self::ZERO`].
    pub const UNKNOWN: Self = Self::ZERO;

    /// Full confidence, as a user edit provides.
    pub const CERTAIN: Self = Self(10_000);

    /// Safety threshold: below it a verdict can never be `Safe`.
    pub const THRESHOLD: u16 = 7000;

    /// Whether the confidence reaches the safety threshold.
    #[must_use]
    pub const fn is_verified(self) -> bool {
        self.0 >= Self::THRESHOLD
    }

    /// Subtracts basis points, saturating at zero.
    #[must_use]
    pub const fn sub_bp(self, delta: u16) -> Self {
        Self(self.0.saturating_sub(delta))
    }

    /// Creates a confidence, rejecting values above 100 %.
    ///
    /// # Errors
    /// Returns [`QuantError::ConfidenceOutOfRange`] when `value > 10_000`.
    pub fn new(value: u16) -> Result<Self, QuantError> {
        Self::try_from(value)
    }

    /// Raw basis points.
    #[must_use]
    pub const fn value(self) -> u16 {
        self.0
    }
}

impl TryFrom<u16> for ConfidenceBp {
    type Error = QuantError;

    fn try_from(value: u16) -> Result<Self, Self::Error> {
        if value <= Self::MAX {
            Ok(Self(value))
        } else {
            Err(QuantError::ConfidenceOutOfRange)
        }
    }
}

/// Half-star rating in centi-stars, `0 ..= 500`: `4.2 stars -> 420`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u16")]
pub struct CentiStars(u16);

impl CentiStars {
    /// Maximum rating (five stars).
    pub const MAX: u16 = 500;

    /// Creates a rating, rejecting values above five stars.
    ///
    /// # Errors
    /// Returns [`QuantError::RatingOutOfRange`] when `value > 500`.
    pub fn new(value: u16) -> Result<Self, QuantError> {
        Self::try_from(value)
    }

    /// Raw centi-stars.
    #[must_use]
    pub const fn value(self) -> u16 {
        self.0
    }
}

impl TryFrom<u16> for CentiStars {
    type Error = QuantError;

    fn try_from(value: u16) -> Result<Self, Self::Error> {
        if value <= Self::MAX {
            Ok(Self(value))
        } else {
            Err(QuantError::RatingOutOfRange)
        }
    }
}

/// Exact rational quantity, `num/den` with `den > 0` and no common divisor:
/// `1½ -> {3, 2}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "QuantityRaw")]
pub struct Quantity {
    num: i64,
    den: u32,
}

/// Wire representation of [`Quantity`], validated by [`Quantity::new`].
#[derive(Deserialize)]
struct QuantityRaw {
    num: i64,
    den: u32,
}

impl Quantity {
    /// The multiplicative identity, `1/1`.
    pub const ONE: Self = Self { num: 1, den: 1 };

    /// Creates a reduced quantity; the sign lives in the numerator.
    ///
    /// # Errors
    /// Returns [`CoreError::ZeroDenominator`] when `den` is zero.
    pub fn new(num: i64, den: u32) -> Result<Self, CoreError> {
        if den == 0 {
            return Err(CoreError::ZeroDenominator);
        }
        let divisor = gcd_u64(u64::from(den), num.unsigned_abs());
        let den =
            u32::try_from(u64::from(den).div_euclid(divisor)).map_err(|_| CoreError::Overflow)?;
        // `divisor` divides `num`, so euclidean and truncating division agree.
        let num = num.div_euclid(i64::try_from(divisor).map_err(|_| CoreError::Overflow)?);
        Ok(Self { num, den })
    }

    /// Numerator of the reduced fraction.
    #[must_use]
    pub const fn num(self) -> i64 {
        self.num
    }

    /// Denominator of the reduced fraction, always at least one.
    #[must_use]
    pub const fn den(self) -> u32 {
        self.den
    }

    /// A whole number as an exact quantity.
    #[must_use]
    pub const fn whole(value: i64) -> Self {
        Self { num: value, den: 1 }
    }

    /// Exact product of two quantities, reduced.
    ///
    /// # Errors
    /// Returns [`CoreError::Overflow`] when the result does not fit.
    pub fn checked_mul(self, other: Self) -> Result<Self, CoreError> {
        let num = i128::from(self.num) * i128::from(other.num);
        let den = i128::from(self.den) * i128::from(other.den);
        let divisor = gcd_i128(num.unsigned_abs(), den.unsigned_abs());
        // `divisor` divides both values, so euclidean and truncating division agree.
        let num = i64::try_from(num.div_euclid(divisor)).map_err(|_| CoreError::Overflow)?;
        let den = u32::try_from(den.div_euclid(divisor)).map_err(|_| CoreError::Overflow)?;
        Ok(Self { num, den })
    }

    /// Value in thousandths, rounded half away from zero.
    #[must_use]
    pub fn milli(self) -> i64 {
        let milli = div_round_i128(i128::from(self.num) * 1000, i128::from(self.den));
        i64::try_from(milli).unwrap_or(if milli < 0 { i64::MIN } else { i64::MAX })
    }
}

impl Quantity {
    /// Divides by another quantity.
    ///
    /// # Errors
    /// Returns [`CoreError::ZeroDenominator`] when `other` is zero and
    /// [`CoreError::Overflow`] when the result is not representable.
    pub fn checked_div(self, other: Self) -> Result<Self, CoreError> {
        if other.num == 0 {
            return Err(CoreError::ZeroDenominator);
        }
        let den = u32::try_from(other.num.unsigned_abs()).map_err(|_| CoreError::Overflow)?;
        let sign = other.num.signum();
        let reciprocal = Self::new(i64::from(other.den) * sign, den)?;
        self.checked_mul(reciprocal)
    }

    /// Internal unchecked constructor for compile-time constants.
    ///
    /// Callers must pass an already reduced fraction with a non-zero
    /// denominator.
    pub(crate) const fn from_parts(num: i64, den: u32) -> Self {
        Self { num, den }
    }
}

impl TryFrom<QuantityRaw> for Quantity {
    type Error = CoreError;

    fn try_from(raw: QuantityRaw) -> Result<Self, Self::Error> {
        Self::new(raw.num, raw.den)
    }
}

impl From<i64> for Quantity {
    fn from(value: i64) -> Self {
        Self { num: value, den: 1 }
    }
}

impl fmt::Display for Quantity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.den == 1 {
            write!(f, "{}", self.num)
        } else {
            write!(f, "{}/{}", self.num, self.den)
        }
    }
}

/// Euclidean greatest common divisor.
fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let remainder = a % b;
        a = b;
        b = remainder;
    }
    a
}

/// Euclidean greatest common divisor for 128-bit magnitudes.
fn gcd_i128(mut a: u128, mut b: u128) -> i128 {
    while b != 0 {
        let remainder = a % b;
        a = b;
        b = remainder;
    }
    i128::try_from(a).unwrap_or(1)
}

/// Rounds `n / d` half away from zero; a zero denominator yields zero.
pub(crate) fn div_round_i128(n: i128, d: i128) -> i128 {
    if d == 0 {
        return 0;
    }
    let divisor = d.unsigned_abs();
    let Some(sum) = n.unsigned_abs().checked_add(divisor.div_euclid(2)) else {
        return 0;
    };
    let rounded = sum.div_euclid(divisor);
    let Ok(rounded) = i128::try_from(rounded) else {
        return 0;
    };
    if (n < 0) == (d < 0) {
        rounded
    } else {
        -rounded
    }
}

/// Defines a plain scaled-integer newtype with no invariant beyond its width.
macro_rules! scaled_newtype {
    ($(#[$meta:meta])* $name:ident($inner:ty)) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub struct $name($inner);

        impl $name {
            /// Wraps the raw scaled value.
            #[must_use]
            pub const fn new(value: $inner) -> Self {
                Self(value)
            }

            /// Raw scaled value.
            #[must_use]
            pub const fn value(self) -> $inner {
                self.0
            }
        }
    };
}

scaled_newtype!(
    /// AI cost in millionths of a US dollar: `$0.001908 -> 1908`.
    MicroUsd(u64)
);
scaled_newtype!(
    /// Temperature in tenths of a degree Celsius: `180.0 °C -> 1800`.
    DeciCelsius(i16)
);
scaled_newtype!(
    /// Duration in whole seconds.
    Seconds(u32)
);
scaled_newtype!(
    /// Mass or volume in thousandths of a unit: `250 g -> 250_000`.
    MilliUnit(i64)
);
scaled_newtype!(
    /// Unix timestamp in whole seconds.
    EpochSecs(i64)
);
scaled_newtype!(
    /// Unix timestamp in milliseconds.
    EpochMs(i64)
);

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::{
        CentiStars, ConfidenceBp, DeciCelsius, EpochMs, EpochSecs, MicroUsd, MilliUnit, Quantity,
        Seconds,
    };

    /// (input basis points, expected round trip) - 0.70 is the safety threshold.
    const CONFIDENCE_FIXTURES: &[(u16, Option<u16>)] = &[
        (0, Some(0)),           // 0.00
        (1, Some(1)),           // 0.0001, the smallest non-zero confidence
        (4000, Some(4000)),     // 0.40 - AI without verifiable evidence
        (6999, Some(6999)),     // just below the safety threshold
        (7000, Some(7000)),     // 0.70 - safety threshold
        (7001, Some(7001)),     // just above the safety threshold
        (8500, Some(8500)),     // 0.85 - microdata
        (9500, Some(9500)),     // 0.95 - JSON-LD
        (9999, Some(9999)),     // 0.9999
        (10_000, Some(10_000)), // 1.00 - user edit
        (10_001, None),         // out of range
        (12_345, None),         // out of range
        (65_534, None),         // out of range
        (u16::MAX, None),       // out of range
    ];

    /// (input centi-stars, expected round trip).
    const RATING_FIXTURES: &[(u16, Option<u16>)] = &[
        (0, Some(0)),     // zero stars
        (1, Some(1)),     // smallest non-zero rating
        (99, Some(99)),   // 0.99 stars
        (250, Some(250)), // 2.5 stars
        (420, Some(420)), // 4.2 stars - the doc example
        (499, Some(499)), // 4.99 stars
        (500, Some(500)), // 5 stars
        (501, None),      // out of range
        (1000, None),     // out of range
        (u16::MAX, None), // out of range
    ];

    /// (numerator, denominator, expected reduced pair).
    type QuantityFixture = (i64, u32, Option<(i64, u32)>);

    /// (numerator, denominator, expected reduced pair).
    const QUANTITY_FIXTURES: &[QuantityFixture] = &[
        (3, 2, Some((3, 2))),   // 1½
        (2, 4, Some((1, 2))),   // reduces to 1/2
        (-2, 4, Some((-1, 2))), // the sign lives in the numerator
        (6, 3, Some((2, 1))),   // whole number
        (0, 5, Some((0, 1))),   // zero normalizes to 0/1
        (7, 7, Some((1, 1))),
        (10, 4, Some((5, 2))),
        (9, 6, Some((3, 2))),
        (12, 8, Some((3, 2))),
        (-12, 8, Some((-3, 2))),
        (-1, 2, Some((-1, 2))),
        (1, 0, None), // zero denominator rejected
        (0, 0, None),
        (i64::MIN, 1, Some((i64::MIN, 1))),
        (i64::MIN, 2, Some((-4_611_686_018_427_387_904, 1))),
        (i64::MAX, 2, Some((i64::MAX, 2))),
    ];

    fn confidence(value: u16) -> ConfidenceBp {
        match ConfidenceBp::new(value) {
            Ok(confidence) => confidence,
            Err(_) => unreachable!("valid confidence fixture"),
        }
    }

    fn rating(value: u16) -> CentiStars {
        match CentiStars::new(value) {
            Ok(rating) => rating,
            Err(_) => unreachable!("valid rating fixture"),
        }
    }

    fn quantity(num: i64, den: u32) -> Quantity {
        match Quantity::new(num, den) {
            Ok(quantity) => quantity,
            Err(_) => unreachable!("valid quantity fixture"),
        }
    }

    fn round_trip<T>(value: &T)
    where
        T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + core::fmt::Debug,
    {
        let Ok(text) = serde_json::to_string(value) else {
            unreachable!("fixture must serialize");
        };
        let Ok(back) = serde_json::from_str::<T>(&text) else {
            unreachable!("fixture must deserialize");
        };
        assert_eq!(*value, back);
    }

    #[test]
    fn fixture_tables_hold_at_least_forty_rows() {
        let total = CONFIDENCE_FIXTURES.len() + RATING_FIXTURES.len() + QUANTITY_FIXTURES.len();
        assert!(total >= 40, "total fixtures: {total}");
    }

    #[test]
    fn confidence_fixtures_hold() {
        for &(input, expected) in CONFIDENCE_FIXTURES {
            assert_eq!(
                ConfidenceBp::new(input).map(ConfidenceBp::value).ok(),
                expected,
                "confidence fixture {input}"
            );
        }
    }

    #[test]
    fn rating_fixtures_hold() {
        for &(input, expected) in RATING_FIXTURES {
            assert_eq!(
                CentiStars::new(input).map(CentiStars::value).ok(),
                expected,
                "rating fixture {input}"
            );
        }
    }

    #[test]
    fn quantity_fixtures_hold() {
        for &(num, den, expected) in QUANTITY_FIXTURES {
            assert_eq!(
                Quantity::new(num, den).map(|q| (q.num(), q.den())).ok(),
                expected,
                "quantity fixture {num}/{den}"
            );
        }
    }

    #[test]
    fn quantity_display_is_unambiguous() {
        assert_eq!(quantity(3, 2).to_string(), "3/2");
        assert_eq!(quantity(-3, 2).to_string(), "-3/2");
        assert_eq!(quantity(4, 2).to_string(), "2");
    }

    #[test]
    fn serde_round_trips_every_type() {
        round_trip(&confidence(7000));
        round_trip(&rating(420));
        round_trip(&quantity(3, 2));
        round_trip(&MicroUsd::new(1908));
        round_trip(&DeciCelsius::new(1800));
        round_trip(&Seconds::new(180));
        round_trip(&MilliUnit::new(250_000));
        round_trip(&EpochSecs::new(1_767_225_600));
        round_trip(&EpochMs::new(1_767_225_600_000));
    }

    #[test]
    fn serde_rejects_out_of_range_values() {
        assert!(serde_json::from_str::<ConfidenceBp>("10_001").is_err());
        assert!(serde_json::from_str::<CentiStars>("501").is_err());
        assert!(serde_json::from_str::<Quantity>(r#"{"num":1,"den":0}"#).is_err());
    }

    #[test]
    fn canonical_strict_accepts_payload() {
        let payload = serde_json::json!({
            "confidence_bp": confidence(7000),
            "cost_micro_usd": MicroUsd::new(1908),
            "duration_seconds": Seconds::new(180),
            "mass_milli_unit": MilliUnit::new(250_000),
            "quantity": quantity(3, 2),
            "rating_centi_stars": rating(420),
            "temperature_deci_celsius": DeciCelsius::new(1800),
            "timestamp_epoch_ms": EpochMs::new(1_767_225_600_000),
            "timestamp_epoch_secs": EpochSecs::new(1_767_225_600),
        });
        let Ok(text) = serde_json::to_string(&canonicalize(payload)) else {
            unreachable!("payload must serialize");
        };
        assert_canonical_strict(&text);
    }

    /// Sorts object keys recursively, as canonicalization requires.
    fn canonicalize(value: serde_json::Value) -> serde_json::Value {
        match value {
            serde_json::Value::Object(object) => {
                let mut entries: alloc::vec::Vec<_> = object.into_iter().collect();
                entries.sort_by(|a, b| a.0.cmp(&b.0));
                serde_json::Value::Object(
                    entries
                        .into_iter()
                        .map(|(key, child)| (key, canonicalize(child)))
                        .collect(),
                )
            }
            serde_json::Value::Array(items) => {
                serde_json::Value::Array(items.into_iter().map(canonicalize).collect())
            }
            other => other,
        }
    }

    /// Mirrors the `NexusZT` canonical check: integers only, sorted object keys.
    fn assert_canonical_strict(text: &str) {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
            unreachable!("canonical payload must be valid JSON");
        };
        check_canonical_value(&value);
    }

    fn check_canonical_value(value: &serde_json::Value) {
        match value {
            serde_json::Value::Number(number) => {
                assert!(
                    number.is_i64() || number.is_u64(),
                    "non-integer number in canonical payload: {number}"
                );
            }
            serde_json::Value::Object(object) => {
                let mut previous: Option<&str> = None;
                for (key, child) in object {
                    if let Some(previous) = previous {
                        assert!(
                            previous < key.as_str(),
                            "object keys must be sorted: {previous} >= {key}"
                        );
                    }
                    previous = Some(key);
                    check_canonical_value(child);
                }
            }
            serde_json::Value::Array(items) => {
                for item in items {
                    check_canonical_value(item);
                }
            }
            _ => {}
        }
    }
}
