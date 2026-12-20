//! Culinary quantities: exact rationals and display rounding.

use crate::quant::div_round_i128;
use serde::{Deserialize, Serialize};

pub use crate::quant::Quantity;

/// Physical interpretation used when rounding a scaled quantity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Culinary {
    /// Mass in grams.
    Grams,
    /// Volume in millilitres.
    Millilitres,
    /// Volume in tablespoons.
    Tablespoons,
    /// Count of pieces.
    Pieces,
    /// No rounding: keep the exact rational.
    Exact,
}

/// Result of rounding a scaled quantity for display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaledQuantity {
    /// Rounded to a readable value.
    Rounded(Quantity),
    /// Kept exact because no readable rounding exists.
    Exact(Quantity),
    /// Count rounded to whole pieces.
    PieceRounded {
        /// Rounded whole pieces.
        rounded: i64,
        /// Whether the exact value had a fractional part.
        was_fractional: bool,
    },
}

/// Rounds a value in thousandths of a unit for display.
///
/// Grams and millilitres round to whole units, or to five-unit steps above
/// 50 units; tablespoons round to quarters; pieces round to whole counts and
/// report whether the exact value was fractional.
#[must_use]
pub fn round_culinary(milli: i64, unit: Culinary) -> ScaledQuantity {
    match unit {
        Culinary::Grams | Culinary::Millilitres => {
            if milli >= 50_000 {
                let steps = div_round_i128(i128::from(milli), 5_000);
                rounded(steps.saturating_mul(5_000), 1_000, milli)
            } else {
                let units = div_round_i128(i128::from(milli), 1_000);
                rounded(units.saturating_mul(1_000), 1_000, milli)
            }
        }
        Culinary::Tablespoons => {
            // `milli` is thousandths of a millilitre and one tablespoon is 15 ml,
            // so quarters of a tablespoon are `milli * 4 / 15_000`.
            let quarters = div_round_i128(i128::from(milli).saturating_mul(4), 15_000);
            rounded(quarters, 4, milli)
        }
        Culinary::Pieces => {
            let pieces = div_round_i128(i128::from(milli), 1_000);
            ScaledQuantity::PieceRounded {
                rounded: i64::try_from(pieces).unwrap_or(0),
                was_fractional: milli.rem_euclid(1_000) != 0,
            }
        }
        Culinary::Exact => exact(milli),
    }
}

/// Keeps the value as an exact reduced rational of thousandths.
fn exact(milli: i64) -> ScaledQuantity {
    match Quantity::new(milli, 1_000) {
        Ok(quantity) => ScaledQuantity::Exact(quantity),
        Err(_) => ScaledQuantity::Exact(Quantity::from(0)),
    }
}

/// Builds a rounded quantity from `num/den`, falling back to the exact
/// value when the pair cannot be represented.
fn rounded(num: i128, den: i128, fallback_milli: i64) -> ScaledQuantity {
    match (i64::try_from(num), u32::try_from(den)) {
        (Ok(num), Ok(den)) => match Quantity::new(num, den) {
            Ok(quantity) => ScaledQuantity::Rounded(quantity),
            Err(_) => exact(fallback_milli),
        },
        _ => exact(fallback_milli),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grams_round_to_whole_units_below_fifty() {
        let ScaledQuantity::Rounded(quantity) = round_culinary(12_400, Culinary::Grams) else {
            unreachable!("grams always round");
        };
        assert_eq!(quantity, Quantity::whole(12));
    }

    #[test]
    fn grams_round_to_five_unit_steps_above_fifty() {
        let rounded = round_culinary(123_000, Culinary::Grams);
        assert_eq!(rounded, ScaledQuantity::Rounded(Quantity::whole(125)));
    }

    #[test]
    fn tablespoons_round_to_quarters() {
        let rounded = round_culinary(30_000, Culinary::Tablespoons);
        assert_eq!(rounded, ScaledQuantity::Rounded(Quantity::whole(2)));
        let ScaledQuantity::Rounded(half) = round_culinary(8_000, Culinary::Tablespoons) else {
            unreachable!("tablespoons always round");
        };
        assert_eq!((half.num(), half.den()), (1, 2));
    }

    #[test]
    fn pieces_report_fractional_remainders() {
        assert_eq!(
            round_culinary(2_500, Culinary::Pieces),
            ScaledQuantity::PieceRounded {
                rounded: 3,
                was_fractional: true
            }
        );
        assert_eq!(
            round_culinary(2_000, Culinary::Pieces),
            ScaledQuantity::PieceRounded {
                rounded: 2,
                was_fractional: false
            }
        );
    }

    #[test]
    fn exact_keeps_thousandths_as_a_reduced_fraction() {
        let ScaledQuantity::Exact(quantity) = round_culinary(1_500, Culinary::Exact) else {
            unreachable!("exact never rounds");
        };
        assert_eq!((quantity.num(), quantity.den()), (3, 2));
    }

    #[test]
    fn negative_values_round_away_from_zero() {
        let rounded = round_culinary(-1_500, Culinary::Grams);
        assert_eq!(rounded, ScaledQuantity::Rounded(Quantity::whole(-2)));
    }

    #[test]
    fn zero_millilitres_is_zero() {
        assert_eq!(
            round_culinary(0, Culinary::Millilitres),
            ScaledQuantity::Rounded(Quantity::from(0))
        );
    }
}
