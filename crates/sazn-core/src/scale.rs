//! Scaling ingredients by servings, with non-linear warnings.

use crate::error::CoreError;
use crate::quant::Quantity;
use crate::quantity::{round_culinary, Culinary, ScaledQuantity};

/// How an ingredient responds to a change in servings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScalingKind {
    /// Scales proportionally.
    Linear,
    /// Scales sub-linearly: salt, spices.
    Seasoning,
    /// Does not scale: processes and times.
    Fixed,
}

/// Non-fatal problems found while scaling.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScalingWarning {
    /// Seasoning was scaled by a non-linear factor.
    NonLinearSeasoning,
    /// A process or time parameter was not scaled.
    NonLinearProcess,
    /// A piece count became fractional and was rounded.
    FractionalIndivisible,
    /// A conversion needed a density that was not provided.
    ConversionUnavailable,
}

/// A scaled quantity plus any warning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScaledIngredient {
    /// Scaled and display-rounded quantity.
    pub quantity: ScaledQuantity,
    /// Non-fatal issue, when present.
    pub warning: Option<ScalingWarning>,
}

/// Scales `original` from `orig_servings` to `new_servings`.
///
/// Seasoning scales by `k^(4/5)` where `k` is the servings ratio: doubling a
/// recipe multiplies salt by less than two. Fixed parameters are returned
/// unchanged with a warning.
///
/// # Errors
///
/// Returns [`CoreError::ServingsOutOfRange`] for zero servings,
/// [`CoreError::Overflow`] when the arithmetic exceeds the integer range and
/// [`CoreError::RootFailed`] when the seasoning root cannot be computed.
pub fn scale_ingredient(
    original: Quantity,
    orig_servings: u32,
    new_servings: u32,
    unit: Culinary,
    kind: ScalingKind,
) -> Result<ScaledIngredient, CoreError> {
    if orig_servings == 0 || new_servings == 0 {
        return Err(CoreError::ServingsOutOfRange);
    }
    let factor = Quantity::new(i64::from(new_servings), orig_servings)?;
    match kind {
        ScalingKind::Fixed => Ok(ScaledIngredient {
            quantity: ScaledQuantity::Exact(original),
            warning: Some(ScalingWarning::NonLinearProcess),
        }),
        ScalingKind::Linear => Ok(round_scaled(original.checked_mul(factor)?, unit)),
        ScalingKind::Seasoning => {
            let factor = rational_pow_four_fifths(factor)?;
            let mut ingredient = round_scaled(original.checked_mul(factor)?, unit);
            ingredient.warning = Some(ScalingWarning::NonLinearSeasoning);
            Ok(ingredient)
        }
    }
}

/// Rounds a scaled quantity and normalizes piece counts into whole pieces.
fn round_scaled(scaled: Quantity, unit: Culinary) -> ScaledIngredient {
    let mut warning = None;
    let quantity = match round_culinary(scaled.milli(), unit) {
        ScaledQuantity::PieceRounded {
            rounded,
            was_fractional,
        } => {
            if was_fractional {
                warning = Some(ScalingWarning::FractionalIndivisible);
            }
            ScaledQuantity::Rounded(Quantity::whole(rounded))
        }
        other => other,
    };
    ScaledIngredient { quantity, warning }
}

/// Computes `k^(4/5)` as an exact rational using integer fifth roots.
fn rational_pow_four_fifths(k: Quantity) -> Result<Quantity, CoreError> {
    let num = i128::from(k.num())
        .checked_pow(4)
        .ok_or(CoreError::Overflow)?;
    let den = u32_to_i128(k.den())
        .checked_pow(4)
        .ok_or(CoreError::Overflow)?;
    let num_root = iroot(num, 5).ok_or(CoreError::RootFailed)?;
    let den_root = iroot(den, 5).ok_or(CoreError::RootFailed)?;
    let num = i64::try_from(num_root).map_err(|_| CoreError::Overflow)?;
    let den = u32::try_from(den_root).map_err(|_| CoreError::Overflow)?;
    Quantity::new(num, den)
}

/// Widens a `u32` into `i128` without lossy casts.
fn u32_to_i128(value: u32) -> i128 {
    i128::from(value)
}

/// Floor integer `n`-th root by Newton iteration.
///
/// Returns `None` for `n == 0`, negative input or arithmetic overflow.
#[must_use]
pub fn iroot(x: i128, n: u32) -> Option<i128> {
    if n == 0 || x < 0 {
        return None;
    }
    if x <= 1 {
        return Some(x);
    }
    let bits = i128::BITS - x.leading_zeros();
    let mut guess = 1i128.checked_shl(bits.div_ceil(n))?;
    loop {
        let power = guess.checked_pow(n - 1)?;
        let numerator = guess
            .checked_mul(i128::from(n) - 1)?
            .checked_add(x.checked_div(power)?)?;
        let next = numerator.checked_div(i128::from(n))?;
        if next >= guess {
            return Some(guess);
        }
        guess = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fifth_roots_of_exact_powers_are_exact() {
        assert_eq!(iroot(32, 5), Some(2));
        assert_eq!(iroot(100_000, 5), Some(10));
        assert_eq!(iroot(0, 5), Some(0));
        assert_eq!(iroot(1, 5), Some(1));
    }

    #[test]
    fn fifth_roots_floor_between_powers() {
        assert_eq!(iroot(31, 5), Some(1));
        assert_eq!(iroot(33, 5), Some(2));
    }

    #[test]
    fn zero_degree_root_is_rejected() {
        assert_eq!(iroot(32, 0), None);
    }

    #[test]
    fn doubling_a_linear_ingredient_doubles_it() {
        let Ok(scaled) = scale_ingredient(
            Quantity::whole(200),
            2,
            4,
            Culinary::Grams,
            ScalingKind::Linear,
        ) else {
            unreachable!("valid servings scale");
        };
        assert_eq!(
            scaled.quantity,
            ScaledQuantity::Rounded(Quantity::whole(400))
        );
        assert_eq!(scaled.warning, None);
    }

    #[test]
    fn seasoning_scales_sub_linearly() {
        let Ok(scaled) = scale_ingredient(
            Quantity::whole(10),
            2,
            4,
            Culinary::Grams,
            ScalingKind::Seasoning,
        ) else {
            unreachable!("valid servings scale");
        };
        assert_eq!(scaled.warning, Some(ScalingWarning::NonLinearSeasoning));
        let ScaledQuantity::Rounded(quantity) = scaled.quantity else {
            unreachable!("grams always round");
        };
        assert!(quantity.num() <= 20, "seasoning never exceeds linear");
    }

    #[test]
    fn fixed_ingredients_do_not_scale() {
        let Ok(scaled) = scale_ingredient(
            Quantity::whole(30),
            2,
            4,
            Culinary::Exact,
            ScalingKind::Fixed,
        ) else {
            unreachable!("valid servings scale");
        };
        assert_eq!(scaled.warning, Some(ScalingWarning::NonLinearProcess));
        assert_eq!(scaled.quantity, ScaledQuantity::Exact(Quantity::whole(30)));
    }

    #[test]
    fn zero_servings_are_rejected() {
        let result = scale_ingredient(
            Quantity::whole(1),
            0,
            4,
            Culinary::Grams,
            ScalingKind::Linear,
        );
        assert_eq!(result, Err(CoreError::ServingsOutOfRange));
    }

    #[test]
    fn fractional_pieces_warn() {
        let Ok(scaled) = scale_ingredient(
            Quantity::whole(3),
            2,
            3,
            Culinary::Pieces,
            ScalingKind::Linear,
        ) else {
            unreachable!("valid servings scale");
        };
        assert_eq!(scaled.warning, Some(ScalingWarning::FractionalIndivisible));
    }
}
