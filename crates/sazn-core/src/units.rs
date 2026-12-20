//! Units and conversions between mass, volume and count.

use crate::error::CoreError;
use crate::quant::Quantity;

/// Measurement family a unit belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Family {
    /// Weight.
    Mass,
    /// Liquid or granular volume.
    Volume,
    /// Discrete pieces.
    Count,
}

/// A unit with its exact ratio to the family base unit
/// (gram, millilitre or piece).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unit {
    family: Family,
    to_base: Quantity,
}

impl Unit {
    /// Gram.
    pub const G: Self = Self::mass(Quantity::from_parts(1, 1));
    /// Kilogram.
    pub const KG: Self = Self::mass(Quantity::from_parts(1_000, 1));
    /// Millilitre.
    pub const ML: Self = Self::volume(Quantity::from_parts(1, 1));
    /// Litre.
    pub const L: Self = Self::volume(Quantity::from_parts(1_000, 1));
    /// Tablespoon, 15 ml.
    pub const TBSP: Self = Self::volume(Quantity::from_parts(15, 1));
    /// Teaspoon, 5 ml.
    pub const TSP: Self = Self::volume(Quantity::from_parts(5, 1));
    /// One piece.
    pub const PIECE: Self = Self::count(Quantity::from_parts(1, 1));

    const fn mass(to_base: Quantity) -> Self {
        Self {
            family: Family::Mass,
            to_base,
        }
    }

    const fn volume(to_base: Quantity) -> Self {
        Self {
            family: Family::Volume,
            to_base,
        }
    }

    const fn count(to_base: Quantity) -> Self {
        Self {
            family: Family::Count,
            to_base,
        }
    }

    /// Measurement family.
    #[must_use]
    pub const fn family(self) -> Family {
        self.family
    }

    /// Exact ratio to the family base unit.
    #[must_use]
    pub const fn to_base(self) -> Quantity {
        self.to_base
    }

    /// Converts `quantity` from `self` to `dst`.
    ///
    /// Crosses volume and mass only when `density_g_per_ml` (grams per
    /// millilitre) is provided; count never converts to another family.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::IncompatibleUnits`] between count and another
    /// family, [`CoreError::DensityRequired`] when mass and volume are mixed
    /// without a density, and [`CoreError::Overflow`] on arithmetic overflow.
    pub fn convert(
        self,
        quantity: Quantity,
        dst: Self,
        density_g_per_ml: Option<Quantity>,
    ) -> Result<Quantity, CoreError> {
        if self.family == dst.family {
            return quantity.checked_mul(self.to_base)?.checked_div(dst.to_base);
        }
        match (self.family, dst.family) {
            (Family::Volume, Family::Mass) => {
                let millilitres = quantity.checked_mul(self.to_base)?;
                let density = density_g_per_ml.ok_or(CoreError::DensityRequired)?;
                millilitres.checked_mul(density)?.checked_div(dst.to_base)
            }
            (Family::Mass, Family::Volume) => {
                let grams = quantity.checked_mul(self.to_base)?;
                let density = density_g_per_ml.ok_or(CoreError::DensityRequired)?;
                grams.checked_div(density)?.checked_div(dst.to_base)
            }
            (Family::Mass | Family::Volume, Family::Count)
            | (Family::Count, Family::Mass | Family::Volume) => Err(CoreError::IncompatibleUnits),
            (Family::Mass, Family::Mass)
            | (Family::Volume, Family::Volume)
            | (Family::Count, Family::Count) => {
                quantity.checked_mul(self.to_base)?.checked_div(dst.to_base)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn grams(value: usize) -> Quantity {
        Quantity::whole(i64::try_from(value).unwrap_or(i64::MAX))
    }

    #[test]
    fn kilograms_convert_to_grams() {
        let converted = Unit::KG.convert(Quantity::whole(1), Unit::G, None);
        assert_eq!(converted, Ok(grams(1_000)));
    }

    #[test]
    fn tablespoons_convert_to_millilitres() {
        let converted = Unit::TBSP.convert(Quantity::whole(2), Unit::ML, None);
        assert_eq!(converted, Ok(grams(30)));
    }

    #[test]
    fn volume_converts_to_mass_with_density() {
        let converted = Unit::ML.convert(Quantity::whole(250), Unit::G, Some(Quantity::ONE));
        assert_eq!(converted, Ok(grams(250)));
    }

    #[test]
    fn mass_converts_to_volume_with_density() {
        let converted = Unit::G.convert(Quantity::whole(500), Unit::ML, Some(Quantity::ONE));
        assert_eq!(converted, Ok(grams(500)));
    }

    #[test]
    fn density_is_required_across_families() {
        let converted = Unit::ML.convert(Quantity::whole(250), Unit::G, None);
        assert_eq!(converted, Err(CoreError::DensityRequired));
    }

    #[test]
    fn pieces_never_convert_to_weight() {
        let converted = Unit::PIECE.convert(Quantity::whole(2), Unit::G, Some(Quantity::ONE));
        assert_eq!(converted, Err(CoreError::IncompatibleUnits));
    }

    proptest! {
        #[test]
        fn gram_kilogram_round_trip_is_identity(grams_value in 0_i64..1_000_000) {
            let original = Quantity::whole(grams_value);
            let Ok(kilos) = Unit::G.convert(original, Unit::KG, None) else {
                return Err(TestCaseError::fail("conversion must succeed"));
            };
            let back = Unit::KG.convert(kilos, Unit::G, None);
            prop_assert_eq!(back, Ok(original));
        }
    }
}
