//! Bridge to `sazn-core`: the single place where the corpus pipeline calls
//! the shared culinary engine.
//!
//! Real API (verified in `crates/sazn-core`): `normalize::normalize`,
//! `detectors::{parse_quantity, detect_times, detect_temperatures}`,
//! `units::Unit::convert` and the exact-rational `Quantity`. The contract's
//! assumed `parse_quantity::parse` returning a struct with unit and name does
//! not exist; the split between amount, unit and name is done here around the
//! real `detectors::parse_quantity`, and the discrepancy is documented.

use sazn_core::detectors::{detect_temperatures, detect_times, parse_quantity};
use sazn_core::normalize::normalize;
use sazn_core::quantity::Quantity;
use sazn_core::units::{Family, Unit};

/// Normalizes culinary text with the shared engine.
#[must_use]
pub fn normalize_text(text: &str) -> String {
    normalize(text)
}

/// Parses an amount literal (`2`, `1/2`, `1 1/2`, `1,5`) exactly.
#[must_use]
pub fn parse_amount(literal: &str) -> Option<Quantity> {
    parse_quantity(literal)
}

/// A unit token mapped into the shared unit model plus a local multiplier
/// (for units `sazn-core` does not model, such as cups or ounces).
#[derive(Debug, Clone, Copy)]
pub struct LocalUnit {
    /// Base unit of the shared model.
    pub unit: Unit,
    /// Numerator of the multiplier applied before conversion.
    pub mul_num: i64,
    /// Denominator of the multiplier.
    pub mul_den: u32,
    /// Canonical token (`cup`, `oz`, ...).
    pub token: &'static str,
}

/// Maps a unit word (Spanish/English, singular/plural) to the shared model.
///
/// Conversion factors are the documented culinary table (cup US = 240 ml,
/// tablespoon = 15 ml, teaspoon = 5 ml, ounce = 28.35 g, pound = 453.6 g).
#[must_use]
pub fn unit_from_token(token: &str) -> Option<LocalUnit> {
    let lower = token.trim().to_lowercase();
    let key = lower.trim_end_matches('.').trim();
    let (unit, mul_num, mul_den, canon) = match key {
        "g" | "gr" | "gramo" | "gramos" | "gram" | "grams" => (Unit::G, 1, 1, "g"),
        "kg" | "kilo" | "kilos" | "kilogramo" | "kilogramos" => (Unit::KG, 1, 1, "kg"),
        "mg" | "miligramo" | "miligramos" => (Unit::G, 1, 1_000, "mg"),
        "ml" | "mililitro" | "mililitros" | "milliliter" => (Unit::ML, 1, 1, "ml"),
        "l" | "lt" | "litro" | "litros" | "liter" | "liters" => (Unit::L, 1, 1, "l"),
        "tbsp" | "cda" | "cucharada" | "cucharadas" | "tablespoon" | "tablespoons" => {
            (Unit::TBSP, 1, 1, "tbsp")
        }
        "tsp" | "cdta" | "cucharadita" | "cucharaditas" | "teaspoon" | "teaspoons" => {
            (Unit::TSP, 1, 1, "tsp")
        }
        "cup" | "cups" | "taza" | "tazas" => (Unit::ML, 240, 1, "cup"),
        "oz" | "onza" | "onzas" | "ounce" | "ounces" => (Unit::G, 2_835, 100, "oz"),
        "lb" | "libra" | "libras" | "pound" | "pounds" => (Unit::G, 4_536, 10, "lb"),
        "piece" | "pieces" | "ud" | "uds" | "unidad" | "unidades" | "diente" | "dientes"
        | "pieza" | "piezas" | "clove" | "cloves" => (Unit::PIECE, 1, 1, "ud"),
        _ => return None,
    };
    Some(LocalUnit {
        unit,
        mul_num,
        mul_den,
        token: canon,
    })
}

/// Base unit and label of a family: grams, millilitres or pieces.
#[must_use]
pub const fn base_of(family: Family) -> (Unit, &'static str) {
    match family {
        Family::Mass => (Unit::G, "g"),
        Family::Volume => (Unit::ML, "ml"),
        Family::Count => (Unit::PIECE, "ud"),
    }
}

/// Converts an amount in `local` to the family base unit.
///
/// Returns the exact quantity and the base unit label (`g`, `ml`, `ud`).
/// Cross-family conversion (mass <-> volume) needs a density and is not
/// performed here: the ingredient keeps its original system instead.
#[must_use]
pub fn convert_to_base(amount: Quantity, local: LocalUnit) -> Option<(Quantity, &'static str)> {
    let multiplier = Quantity::new(local.mul_num, local.mul_den).ok()?;
    let scaled = amount.checked_mul(multiplier).ok()?;
    let (target, label) = base_of(local.unit.family());
    let converted = local.unit.convert(scaled, target, None).ok()?;
    Some((converted, label))
}

/// Ingredient line split around the shared detectors.
#[derive(Debug, Clone)]
pub struct ParsedLine {
    /// Exact amount, when the line starts with one.
    pub cantidad: Option<Quantity>,
    /// Unit mapped into the shared model.
    pub unidad: Option<LocalUnit>,
    /// Unit token as written (normalized).
    pub unidad_original: String,
    /// Remaining canonical name (normalized).
    pub nombre: String,
    /// Amount literal as written (normalized prefix).
    pub cantidad_original: String,
}

/// Splits `"1 1/2 tazas de harina"` into amount, unit and name using the real
/// `sazn-core` amount parser.
#[must_use]
pub fn parse_ingredient_line(line: &str) -> ParsedLine {
    let normalized = normalize(line);
    let tokens: Vec<&str> = normalized.split_whitespace().collect();

    let mut consumed = 0_usize;
    let mut cantidad = None;
    let mut prefix = String::new();
    if let (Some(first), Some(second)) = (tokens.first(), tokens.get(1)) {
        if second.contains('/') {
            let joined = format!("{first} {second}");
            if let Some(value) = parse_amount(&joined) {
                cantidad = Some(value);
                prefix = joined;
                consumed = 2;
            }
        }
    }
    if consumed == 0 {
        if let Some(first) = tokens.first() {
            if let Some(value) = parse_amount(first) {
                cantidad = Some(value);
                prefix = (*first).to_string();
                consumed = 1;
            }
        }
    }

    let unidad_token = tokens.get(consumed).copied().unwrap_or_default();
    let unidad = unit_from_token(unidad_token);
    if unidad.is_some() {
        consumed += 1;
    }

    ParsedLine {
        cantidad,
        unidad,
        unidad_original: unidad_token.to_string(),
        nombre: tokens
            .iter()
            .skip(consumed)
            .copied()
            .collect::<Vec<_>>()
            .join(" "),
        cantidad_original: if cantidad.is_some() {
            prefix
        } else {
            String::new()
        },
    }
}

/// First detected time of a step, floored to whole minutes.
#[must_use]
pub fn detect_time_minutes(text: &str) -> Option<u32> {
    let seconds = detect_times(text)
        .first()
        .map(|detection| detection.value.value())?;
    seconds.checked_div(60)
}

/// First detected temperature of a step: deci-Celsius value and the exact
/// literal from the normalized text.
#[must_use]
pub fn detect_temperature(text: &str) -> Option<(i16, String)> {
    let detection = detect_temperatures(text).first().copied()?;
    let normalized = normalize(text);
    let literal = normalized
        .get(detection.start..detection.end)
        .unwrap_or("")
        .to_string();
    Some((detection.value.value(), literal))
}

#[cfg(test)]
mod tests {
    use super::{
        convert_to_base, detect_temperature, detect_time_minutes, parse_amount,
        parse_ingredient_line, unit_from_token,
    };
    use sazn_core::quantity::Quantity;

    #[test]
    fn parses_amounts_exactly() {
        assert_eq!(
            parse_amount("1/2").map(|q| (q.num(), q.den())),
            Some((1, 2))
        );
        assert_eq!(parse_amount("2").map(|q| (q.num(), q.den())), Some((2, 1)));
    }

    #[test]
    fn splits_ingredient_lines() {
        let parsed = parse_ingredient_line("1 1/2 tazas de harina");
        let amount = parsed.cantidad;
        assert_eq!(amount.map(|q| (q.num(), q.den())), Some((3, 2)));
        assert_eq!(parsed.unidad.map(|u| u.token), Some("cup"));
        assert_eq!(parsed.nombre, "de harina");

        let parsed = parse_ingredient_line("200 g de pollo");
        assert_eq!(parsed.cantidad.map(Quantity::num), Some(200));
        assert_eq!(parsed.unidad.map(|u| u.token), Some("g"));
        assert_eq!(parsed.nombre, "de pollo");
    }

    #[test]
    fn converts_cups_to_millilitres() {
        let amount = parse_amount("2").unwrap_or(Quantity::whole(0));
        let unit = unit_from_token("tazas").unwrap_or_else(|| unreachable!());
        let (value, label) = convert_to_base(amount, unit).unwrap_or((Quantity::whole(0), "?"));
        assert_eq!(label, "ml");
        assert_eq!(value.milli(), 480_000);
    }

    #[test]
    fn detects_times_and_temperatures() {
        assert_eq!(detect_time_minutes("hornear 25 minutos"), Some(25));
        let (decic, literal) = detect_temperature("horno a 180 °C").unwrap_or((0, String::new()));
        assert_eq!(decic, 1_800);
        assert!(literal.contains("180"));
    }
}
