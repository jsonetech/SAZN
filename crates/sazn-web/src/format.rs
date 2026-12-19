//! Locale-aware formatting of integer domain values.
//!
//! No floats anywhere: ratings, durations and temperatures are formatted
//! from their exact integer representations (RS-04).

use sazn_core::num::{CentiStars, DeciCelsius, Seconds};
use sazn_core::quantity::{Culinary, Quantity, ScaledQuantity};

use crate::i18n::{t_args, template, Locale};

/// Formats a rating with the locale decimal separator: `420 -> "4,2"` in
/// Spanish, `"4.2"` in English. Trailing zeros are dropped.
#[must_use]
pub fn centi_stars(locale: Locale, rating: CentiStars) -> String {
    let value = rating.value();
    let whole = value.div_euclid(100);
    let fraction = value.rem_euclid(100);
    if fraction == 0 {
        return whole.to_string();
    }
    let digits = format!("{fraction:02}");
    let trimmed = digits.trim_end_matches('0');
    format!("{whole}{}{trimmed}", locale.decimal_separator())
}

/// Formats an exact rational as a culinary fraction: `3/2 -> "1 1/2"`.
#[must_use]
pub fn fraction(quantity: Quantity) -> String {
    let num = quantity.num();
    let den = quantity.den();
    if den == 1 {
        return num.to_string();
    }
    let divisor = i64::from(den);
    let whole = num.div_euclid(divisor);
    let remainder = num.rem_euclid(divisor);
    if remainder == 0 {
        return whole.to_string();
    }
    if whole == 0 {
        format!("{remainder}/{den}")
    } else {
        format!("{whole} {remainder}/{den}")
    }
}

/// Localized short unit for a culinary interpretation.
#[must_use]
pub fn unit_label(locale: Locale, culinary: Culinary) -> &'static str {
    let key = match culinary {
        Culinary::Grams => "unit.grams",
        Culinary::Millilitres => "unit.millilitres",
        Culinary::Tablespoons => "unit.tablespoons",
        Culinary::Pieces => "unit.pieces",
        Culinary::Exact => return "",
    };
    template(locale, key)
}

/// Formats a scaled quantity with its unit: `"250 g"`, `"1 1/2 cda"`.
#[must_use]
pub fn scaled_quantity(locale: Locale, scaled: ScaledQuantity, culinary: Culinary) -> String {
    let quantity = match scaled {
        ScaledQuantity::Rounded(quantity) | ScaledQuantity::Exact(quantity) => quantity,
        ScaledQuantity::PieceRounded { rounded, .. } => Quantity::whole(rounded),
    };
    with_unit(locale, quantity, culinary)
}

/// Formats a quantity with its unit.
#[must_use]
pub fn with_unit(locale: Locale, quantity: Quantity, culinary: Culinary) -> String {
    let value = fraction(quantity);
    let unit = unit_label(locale, culinary);
    if unit.is_empty() {
        value
    } else {
        format!("{value} {unit}")
    }
}

/// Formats a duration as `"45 s"`, `"5 min"` or `"1 min 30 s"`.
#[must_use]
pub fn duration(locale: Locale, seconds: Seconds) -> String {
    let total = seconds.value();
    let minutes = total.div_euclid(60);
    let rest = total.rem_euclid(60);
    let minutes_text = t_args(
        locale,
        "duration.minutes",
        &[("count", &minutes.to_string())],
    );
    let seconds_text = t_args(locale, "duration.seconds", &[("count", &rest.to_string())]);
    match (minutes, rest) {
        (0, _) => seconds_text,
        (_, 0) => minutes_text,
        _ => format!("{minutes_text} {seconds_text}"),
    }
}

/// Formats a timer readout as `mm:ss` from exact whole seconds.
#[must_use]
pub fn timer_readout(seconds: Seconds) -> String {
    let total = seconds.value();
    let minutes = total.div_euclid(60);
    let rest = total.rem_euclid(60);
    format!("{minutes:02}:{rest:02}")
}

/// Formats a temperature from tenths of a degree: `1800 -> "180 °C"`.
#[must_use]
pub fn temperature(locale: Locale, value: DeciCelsius) -> String {
    let raw = value.value();
    let whole = raw.div_euclid(10);
    let tenth = raw.rem_euclid(10);
    if tenth == 0 {
        format!("{whole} °C")
    } else {
        format!("{whole}{}{tenth} °C", locale.decimal_separator())
    }
}

#[cfg(test)]
mod tests {
    use sazn_core::num::{CentiStars, DeciCelsius, Seconds};
    use sazn_core::quantity::{Culinary, Quantity, ScaledQuantity};

    use super::{centi_stars, duration, fraction, scaled_quantity, temperature, unit_label};
    use crate::i18n::Locale;

    #[test]
    fn ratings_use_the_locale_separator_without_trailing_zeros() {
        let Ok(rating) = CentiStars::new(420) else {
            unreachable!("420 is a valid rating");
        };
        assert_eq!(centi_stars(Locale::Es, rating), "4,2");
        assert_eq!(centi_stars(Locale::Ca, rating), "4,2");
        assert_eq!(centi_stars(Locale::En, rating), "4.2");
        let Ok(hundredths) = CentiStars::new(405) else {
            unreachable!("405 is a valid rating");
        };
        assert_eq!(centi_stars(Locale::Es, hundredths), "4,05");
        let Ok(whole) = CentiStars::new(500) else {
            unreachable!("500 is a valid rating");
        };
        assert_eq!(centi_stars(Locale::En, whole), "5");
    }

    #[test]
    fn fractions_stay_exact_and_readable() {
        assert_eq!(fraction(Quantity::whole(3)), "3");
        let Ok(half) = Quantity::new(1, 2) else {
            unreachable!("1/2 is valid");
        };
        assert_eq!(fraction(half), "1/2");
        let Ok(three_halves) = Quantity::new(3, 2) else {
            unreachable!("3/2 is valid");
        };
        assert_eq!(fraction(three_halves), "1 1/2");
    }

    #[test]
    fn scaled_quantities_carry_their_unit() {
        let scaled = ScaledQuantity::Rounded(Quantity::whole(250));
        assert_eq!(
            scaled_quantity(Locale::Es, scaled, Culinary::Grams),
            "250 g"
        );
        let pieces = ScaledQuantity::PieceRounded {
            rounded: 3,
            was_fractional: true,
        };
        assert_eq!(
            scaled_quantity(Locale::En, pieces, Culinary::Pieces),
            "3 pc"
        );
    }

    #[test]
    fn exact_quantities_have_no_unit_suffix() {
        let scaled = ScaledQuantity::Exact(Quantity::whole(2));
        assert_eq!(scaled_quantity(Locale::Es, scaled, Culinary::Exact), "2");
        assert_eq!(unit_label(Locale::Ca, Culinary::Tablespoons), "cullerada");
    }

    #[test]
    fn durations_mix_minutes_and_seconds() {
        assert_eq!(duration(Locale::Es, Seconds::new(45)), "45 s");
        assert_eq!(duration(Locale::Es, Seconds::new(300)), "5 min");
        assert_eq!(duration(Locale::En, Seconds::new(90)), "1 min 30 s");
    }

    #[test]
    fn timer_readouts_are_mm_ss() {
        use super::timer_readout;
        assert_eq!(timer_readout(Seconds::new(0)), "00:00");
        assert_eq!(timer_readout(Seconds::new(45)), "00:45");
        assert_eq!(timer_readout(Seconds::new(90)), "01:30");
        assert_eq!(timer_readout(Seconds::new(3_600)), "60:00");
    }

    #[test]
    fn temperatures_keep_one_decimal() {
        assert_eq!(temperature(Locale::Es, DeciCelsius::new(1800)), "180 °C");
        assert_eq!(temperature(Locale::Es, DeciCelsius::new(1805)), "180,5 °C");
        assert_eq!(temperature(Locale::En, DeciCelsius::new(1805)), "180.5 °C");
    }
}
