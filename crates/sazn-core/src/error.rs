//! Error type shared by every `sazn-core` operation.

use core::fmt;

/// Failures that can happen while normalizing, scaling or converting.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoreError {
    /// A rational quantity was built with a zero denominator.
    ZeroDenominator,
    /// An exact integer operation left its representable range.
    Overflow,
    /// The units belong to different families (mass, volume, count).
    IncompatibleUnits,
    /// Converting between mass and volume needs the ingredient density.
    DensityRequired,
    /// The servings to scale to were zero.
    ServingsOutOfRange,
    /// An nth root could not be computed for the requested index.
    RootFailed,
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::ZeroDenominator => "el denominador debe ser mayor que cero",
            Self::Overflow => "la operación excede el rango representable",
            Self::IncompatibleUnits => "las unidades no son compatibles",
            Self::DensityRequired => "se requiere la densidad del ingrediente",
            Self::ServingsOutOfRange => "las porciones deben ser mayores que cero",
            Self::RootFailed => "no se pudo calcular la raíz solicitada",
        };
        f.write_str(message)
    }
}

impl core::error::Error for CoreError {}
