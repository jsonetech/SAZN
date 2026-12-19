//! Deterministic detectors for quantities, times and temperatures.

use alloc::vec::Vec;

use crate::normalize::normalize;
use crate::num::{DeciCelsius, Seconds};
use crate::quant::{div_round_i128, Quantity};

/// A detected value with its byte span in the normalized text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Detection<T> {
    /// Detected value.
    pub value: T,
    /// Start byte offset in the normalized text.
    pub start: usize,
    /// End byte offset in the normalized text.
    pub end: usize,
}

/// Parses a single amount: `2`, `1/2`, `1 1/2`, `1,5`, `1.5`.
#[must_use]
pub fn parse_quantity(text: &str) -> Option<Quantity> {
    let normalized = normalize(text);
    let mut parts = normalized.split_whitespace();
    let first = parts.next()?;
    let second = parts.next();
    if parts.next().is_some() {
        return None;
    }
    match second {
        Some(fraction) => {
            let whole: i64 = first.parse().ok()?;
            let (num, den) = parse_fraction(fraction)?;
            let num = whole.checked_mul(i64::from(den))?.checked_add(num)?;
            Quantity::new(num, den).ok()
        }
        None => parse_amount_token(first),
    }
}

/// Parses a range like `2-3` or `2 a 3` into its endpoints.
#[must_use]
pub fn parse_range(text: &str) -> Option<(Quantity, Quantity)> {
    let normalized = normalize(text);
    if let Some((start, end)) = normalized.split_once('-') {
        return Some((parse_quantity(start)?, parse_quantity(end)?));
    }
    if let Some((start, end)) = normalized.split_once(" a ") {
        return Some((parse_quantity(start)?, parse_quantity(end)?));
    }
    None
}

/// Detects time expressions: `10 min`, `1 h 30 min`, `90 s`, `25 minutos`.
///
/// Understands Spanish, Catalan and English unit words. Spans refer to the
/// normalized text.
#[must_use]
pub fn detect_times(text: &str) -> Vec<Detection<Seconds>> {
    detect(text, time_unit, |value| {
        u32::try_from(value).ok().map(Seconds::new)
    })
}

/// Detects temperatures: `180 °C`, `180 grados`, `350 f`.
///
/// Fahrenheit values are converted to Celsius tenths. Spans refer to the
/// normalized text.
#[must_use]
pub fn detect_temperatures(text: &str) -> Vec<Detection<DeciCelsius>> {
    detect(text, temperature_unit, |value| {
        i16::try_from(value).ok().map(DeciCelsius::new)
    })
}

/// Shared token scan: a number followed by a recognized unit word.
fn detect<T, U>(text: &str, unit: U, build: impl Fn(i128) -> Option<T>) -> Vec<Detection<T>>
where
    U: Fn(&str) -> Option<UnitSpec>,
{
    let normalized = normalize(text);
    let tokens: Vec<&str> = normalized.split(' ').collect();
    let mut out = Vec::new();
    let mut offset = 0usize;
    for (index, token) in tokens.iter().enumerate() {
        let start = offset;
        offset += token.len() + 1;
        let Some((number, rest)) = split_number_word(token) else {
            continue;
        };
        let (unit_word, unit_start) = if rest.is_empty() {
            match tokens.get(index + 1) {
                Some(next) => (*next, offset),
                None => continue,
            }
        } else {
            (rest, start + token.len() - rest.len())
        };
        let Some(spec) = unit(unit_word) else {
            continue;
        };
        let number = i128::from(number);
        let scaled = match spec {
            UnitSpec::Scale(multiplier) => number.saturating_mul(i128::from(multiplier)),
            UnitSpec::FahrenheitToDeciCelsius => {
                div_round_i128(number.saturating_sub(32).saturating_mul(50), 9)
            }
        };
        let Some(value) = build(scaled) else {
            continue;
        };
        out.push(Detection {
            value,
            start,
            end: unit_start + unit_word.len(),
        });
    }
    out
}

/// How a unit word turns a number into the target scaled integer.
#[derive(Debug, Clone, Copy)]
enum UnitSpec {
    /// Multiply by this factor.
    Scale(u32),
    /// Convert Fahrenheit to tenths of Celsius.
    FahrenheitToDeciCelsius,
}

fn time_unit(word: &str) -> Option<UnitSpec> {
    let multiplier = match word {
        "h" | "hr" | "hrs" | "hora" | "horas" | "hour" | "hours" => 3_600,
        "min" | "mins" | "minuto" | "minutos" | "minut" | "minuts" | "minute" | "minutes" => 60,
        "s" | "seg" | "segs" | "segon" | "segons" | "segundo" | "segundos" | "sec" | "secs"
        | "second" | "seconds" => 1,
        _ => return None,
    };
    Some(UnitSpec::Scale(multiplier))
}

fn temperature_unit(word: &str) -> Option<UnitSpec> {
    let trimmed = word.trim_start_matches(['°', 'º']);
    match trimmed {
        "c" | "celsius" | "centigrados" | "grados" | "grado" | "graus" | "grau" => {
            Some(UnitSpec::Scale(10))
        }
        "f" | "fahrenheit" => Some(UnitSpec::FahrenheitToDeciCelsius),
        _ => None,
    }
}

/// Splits a leading integer from the rest of a token: `10min -> (10, "min")`.
fn split_number_word(token: &str) -> Option<(u64, &str)> {
    let digits_len = token.chars().take_while(char::is_ascii_digit).count();
    if digits_len == 0 {
        return None;
    }
    let (digits, rest) = token.split_at(digits_len);
    Some((digits.parse().ok()?, rest))
}

fn parse_fraction(token: &str) -> Option<(i64, u32)> {
    let (num, den) = token.split_once('/')?;
    Some((num.parse().ok()?, den.parse().ok()?))
}

fn parse_amount_token(token: &str) -> Option<Quantity> {
    if let Some((num, den)) = parse_fraction(token) {
        return Quantity::new(num, den).ok();
    }
    let (whole, fraction) = match token.split_once(',') {
        Some(pair) => pair,
        None => token.split_once('.').unwrap_or((token, "")),
    };
    let whole: i64 = whole.parse().ok()?;
    if fraction.is_empty() {
        return Some(Quantity::whole(whole));
    }
    let den = 10u32.checked_pow(u32::try_from(fraction.len()).ok()?)?;
    let fraction: i64 = fraction.parse().ok()?;
    let num = whole.checked_mul(i64::from(den))?.checked_add(fraction)?;
    Quantity::new(num, den).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(values: &[Detection<Seconds>]) -> Vec<u32> {
        values.iter().map(|d| d.value.value()).collect()
    }

    #[test]
    fn detects_minutes_in_spanish() {
        assert_eq!(seconds(&detect_times("hornear 25 minutos")), [1_500]);
    }

    #[test]
    fn detects_hours_and_minutes_separately() {
        assert_eq!(seconds(&detect_times("1 h 30 min")), [3_600, 1_800]);
    }

    #[test]
    fn detects_catalan_and_english_units() {
        assert_eq!(seconds(&detect_times("coure 10 minuts")), [600]);
        assert_eq!(seconds(&detect_times("bake 90 seconds")), [90]);
    }

    #[test]
    fn detects_glued_units() {
        assert_eq!(seconds(&detect_times("reposar 5min")), [300]);
    }

    #[test]
    fn ignores_numbers_without_units() {
        assert_eq!(
            seconds(&detect_times("2 huevos y 200 g de harina")),
            Vec::<u32>::new()
        );
    }

    #[test]
    fn detects_celsius_temperatures() {
        let values = detect_temperatures("horno a 180 °C");
        assert_eq!(values.len(), 1);
        assert_eq!(values.first().map(|d| d.value.value()), Some(1_800));
    }

    #[test]
    fn detects_grados_as_celsius() {
        let values = detect_temperatures("precalentar a 200 grados");
        assert_eq!(values.first().map(|d| d.value.value()), Some(2_000));
    }

    #[test]
    fn converts_fahrenheit_to_celsius_tenths() {
        let values = detect_temperatures("bake at 350 f");
        assert_eq!(values.first().map(|d| d.value.value()), Some(1_767));
    }

    #[test]
    fn parses_integer_amounts() {
        assert_eq!(parse_quantity("2"), Some(Quantity::whole(2)));
    }

    #[test]
    fn parses_fractions_and_mixed_numbers() {
        assert_eq!(parse_quantity("1/2"), Quantity::new(1, 2).ok());
        assert_eq!(parse_quantity("1 1/2"), Quantity::new(3, 2).ok());
    }

    #[test]
    fn parses_decimal_comma_and_dot() {
        assert_eq!(parse_quantity("1,5"), Quantity::new(3, 2).ok());
        assert_eq!(parse_quantity("1.5"), Quantity::new(3, 2).ok());
    }

    #[test]
    fn parses_ranges_with_dash_and_a() {
        assert_eq!(
            parse_range("2-3"),
            Some((Quantity::whole(2), Quantity::whole(3)))
        );
        assert_eq!(
            parse_range("2 a 3"),
            Some((Quantity::whole(2), Quantity::whole(3)))
        );
    }

    #[test]
    fn a_pinch_is_not_a_number() {
        assert_eq!(parse_quantity("una pizca"), None);
    }
}
