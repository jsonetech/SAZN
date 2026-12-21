//! Country registry: variant ownership, tiers, thresholds and names.
//!
//! Ownership rule (contract E8/v3.3): a country belongs to a variant through
//! its T1/T2 list only. T3 lists are diaspora queries and never claim
//! ownership. Thresholds: 150 recipes for T1, 40 for T2, 20 otherwise (K3).

/// The six regional variants.
pub const VARIANTS: &[&str] = &["LATAM", "AFRICA", "SEA", "MENA", "EAST_ASIA", "EU"];

/// Ownership table: variant, tier, countries.
const OWNERSHIP: &[(&str, &str, &[&str])] = &[
    (
        "LATAM",
        "T1",
        &["MX", "PE", "CO", "AR", "BR", "CL", "VE", "CU", "DO", "GT"],
    ),
    (
        "LATAM",
        "T2",
        &["EC", "BO", "PY", "UY", "CR", "PA", "HN", "SV", "NI", "PR"],
    ),
    ("AFRICA", "T1", &["NG", "GH", "SN", "ET", "KE", "ZA"]),
    (
        "AFRICA",
        "T2",
        &["CM", "TZ", "UG", "CD", "CI", "RW", "ML", "ZW", "NA", "BW"],
    ),
    ("SEA", "T1", &["ID", "TH", "VN", "PH", "MY", "SG"]),
    ("SEA", "T2", &["KH", "LA", "MM", "BN", "TL"]),
    (
        "MENA",
        "T1",
        &[
            "SA", "AE", "LB", "IQ", "JO", "MA", "DZ", "TN", "EG", "TR", "IR",
        ],
    ),
    (
        "MENA",
        "T2",
        &["KW", "QA", "BH", "OM", "YE", "PS", "IL", "SY", "LY", "SD"],
    ),
    ("EAST_ASIA", "T1", &["CN", "JP", "KR", "TW", "HK"]),
    ("EAST_ASIA", "T2", &["MO", "MN"]),
    (
        "EU",
        "T1",
        &[
            "ES", "FR", "IT", "DE", "PT", "GR", "PL", "NL", "BE", "AT", "SE", "NO", "DK", "FI",
            "IE", "CZ", "HU", "RO", "HR", "GB",
        ],
    ),
    (
        "EU",
        "T2",
        &[
            "SK", "SI", "EE", "LV", "LT", "MT", "CY", "LU", "BG", "RS", "UA", "CH",
        ],
    ),
];

/// Country metadata for query generation.
#[derive(Debug, Clone, Copy)]
pub struct CountryMeta {
    /// ISO2 code.
    pub iso2: &'static str,
    /// English name.
    pub en: &'static str,
    /// Local name.
    pub local: &'static str,
    /// Main language code.
    pub lang: &'static str,
}

/// Names of the countries in the ownership table (fallback: the ISO2 code).
const NAMES: &[(&str, &str, &str, &str)] = &[
    ("MX", "Mexico", "México", "es"),
    ("PE", "Peru", "Perú", "es"),
    ("CO", "Colombia", "Colombia", "es"),
    ("AR", "Argentina", "Argentina", "es"),
    ("BR", "Brazil", "Brasil", "pt"),
    ("CL", "Chile", "Chile", "es"),
    ("VE", "Venezuela", "Venezuela", "es"),
    ("CU", "Cuba", "Cuba", "es"),
    ("DO", "Dominican Republic", "República Dominicana", "es"),
    ("GT", "Guatemala", "Guatemala", "es"),
    ("EC", "Ecuador", "Ecuador", "es"),
    ("BO", "Bolivia", "Bolivia", "es"),
    ("PY", "Paraguay", "Paraguay", "es"),
    ("UY", "Uruguay", "Uruguay", "es"),
    ("CR", "Costa Rica", "Costa Rica", "es"),
    ("PA", "Panama", "Panamá", "es"),
    ("HN", "Honduras", "Honduras", "es"),
    ("SV", "El Salvador", "El Salvador", "es"),
    ("NI", "Nicaragua", "Nicaragua", "es"),
    ("PR", "Puerto Rico", "Puerto Rico", "es"),
    ("NG", "Nigeria", "Nigeria", "en"),
    ("GH", "Ghana", "Ghana", "en"),
    ("SN", "Senegal", "Sénégal", "fr"),
    ("ET", "Ethiopia", "ኢትዮጵያ", "am"),
    ("KE", "Kenya", "Kenya", "sw"),
    ("ZA", "South Africa", "South Africa", "en"),
    ("MA", "Morocco", "المغرب", "ar"),
    ("EG", "Egypt", "مصر", "ar"),
    ("CM", "Cameroon", "Cameroun", "fr"),
    ("TZ", "Tanzania", "Tanzania", "sw"),
    ("DZ", "Algeria", "الجزائر", "ar"),
    ("TN", "Tunisia", "تونس", "ar"),
    ("UG", "Uganda", "Uganda", "en"),
    ("CD", "DR Congo", "République démocratique du Congo", "fr"),
    ("CI", "Côte d'Ivoire", "Côte d'Ivoire", "fr"),
    ("RW", "Rwanda", "Rwanda", "rw"),
    ("ML", "Mali", "Mali", "fr"),
    ("ZW", "Zimbabwe", "Zimbabwe", "en"),
    ("NA", "Namibia", "Namibia", "en"),
    ("BW", "Botswana", "Botswana", "en"),
    ("ID", "Indonesia", "Indonesia", "id"),
    ("TH", "Thailand", "ประเทศไทย", "th"),
    ("VN", "Vietnam", "Việt Nam", "vi"),
    ("PH", "Philippines", "Pilipinas", "tl"),
    ("MY", "Malaysia", "Malaysia", "ms"),
    ("SG", "Singapore", "Singapore", "en"),
    ("KH", "Cambodia", "កម្ពុជា", "km"),
    ("LA", "Laos", "ລາວ", "lo"),
    ("MM", "Myanmar", "မြန်မာ", "my"),
    ("BN", "Brunei", "Brunei", "ms"),
    ("TL", "Timor-Leste", "Timor-Leste", "pt"),
    ("SA", "Saudi Arabia", "السعودية", "ar"),
    ("AE", "United Arab Emirates", "الإمارات", "ar"),
    ("LB", "Lebanon", "لبنان", "ar"),
    ("IQ", "Iraq", "العراق", "ar"),
    ("JO", "Jordan", "الأردن", "ar"),
    ("TR", "Turkey", "Türkiye", "tr"),
    ("IR", "Iran", "ایران", "fa"),
    ("KW", "Kuwait", "الكويت", "ar"),
    ("QA", "Qatar", "قطر", "ar"),
    ("BH", "Bahrain", "البحرين", "ar"),
    ("OM", "Oman", "عُمان", "ar"),
    ("YE", "Yemen", "اليمن", "ar"),
    ("PS", "Palestine", "فلسطين", "ar"),
    ("IL", "Israel", "ישראל", "he"),
    ("SY", "Syria", "سوريا", "ar"),
    ("LY", "Libya", "ليبيا", "ar"),
    ("SD", "Sudan", "السودان", "ar"),
    ("CN", "China", "中国", "zh"),
    ("JP", "Japan", "日本", "ja"),
    ("KR", "South Korea", "한국", "ko"),
    ("TW", "Taiwan", "臺灣", "zh"),
    ("HK", "Hong Kong", "香港", "zh"),
    ("MO", "Macau", "澳門", "zh"),
    ("MN", "Mongolia", "Монгол улс", "mn"),
    ("ES", "Spain", "España", "es"),
    ("FR", "France", "France", "fr"),
    ("IT", "Italy", "Italia", "it"),
    ("DE", "Germany", "Deutschland", "de"),
    ("PT", "Portugal", "Portugal", "pt"),
    ("GR", "Greece", "Ελλάδα", "el"),
    ("PL", "Poland", "Polska", "pl"),
    ("NL", "Netherlands", "Nederland", "nl"),
    ("BE", "Belgium", "België", "nl"),
    ("AT", "Austria", "Österreich", "de"),
    ("SE", "Sweden", "Sverige", "sv"),
    ("NO", "Norway", "Norge", "no"),
    ("DK", "Denmark", "Danmark", "da"),
    ("FI", "Finland", "Suomi", "fi"),
    ("IE", "Ireland", "Ireland", "en"),
    ("CZ", "Czechia", "Česko", "cs"),
    ("HU", "Hungary", "Magyarország", "hu"),
    ("RO", "Romania", "România", "ro"),
    ("HR", "Croatia", "Hrvatska", "hr"),
    ("GB", "United Kingdom", "United Kingdom", "en"),
    ("SK", "Slovakia", "Slovensko", "sk"),
    ("SI", "Slovenia", "Slovenija", "sl"),
    ("EE", "Estonia", "Eesti", "et"),
    ("LV", "Latvia", "Latvija", "lv"),
    ("LT", "Lithuania", "Lietuva", "lt"),
    ("MT", "Malta", "Malta", "mt"),
    ("CY", "Cyprus", "Κύπρος", "el"),
    ("LU", "Luxembourg", "Luxembourg", "fr"),
    ("BG", "Bulgaria", "България", "bg"),
    ("RS", "Serbia", "Србија", "sr"),
    ("UA", "Ukraine", "Україна", "uk"),
    ("CH", "Switzerland", "Schweiz", "de"),
];

/// Metadata of a country (fallback: the code itself).
#[must_use]
pub fn country_meta(iso2: &str) -> CountryMeta {
    NAMES.iter().find(|(code, _, _, _)| *code == iso2).map_or(
        CountryMeta {
            iso2: "??",
            en: "Unknown",
            local: "Unknown",
            lang: "en",
        },
        |(code, en, local, lang)| CountryMeta {
            iso2: code,
            en,
            local,
            lang,
        },
    )
}

/// Tier of a country (`T1`, `T2`) or `T3` when only diaspora/other.
#[must_use]
pub fn tier_of(iso2: &str) -> &'static str {
    for (_, tier, countries) in OWNERSHIP {
        if countries.contains(&iso2) {
            return tier;
        }
    }
    "T3"
}

/// Owning variant of a country.
#[must_use]
pub fn variant_of(iso2: &str) -> Option<&'static str> {
    OWNERSHIP
        .iter()
        .find(|(_, _, countries)| countries.contains(&iso2))
        .map(|(variant, _, _)| *variant)
}

/// Recipe threshold for a country (K3).
#[must_use]
pub fn threshold_for(iso2: &str) -> usize {
    match tier_of(iso2) {
        "T1" => 150,
        "T2" => 40,
        _ => 20,
    }
}

/// Home (T1/T2) countries of a variant.
#[must_use]
pub fn home_countries(variant: &str) -> Vec<&'static str> {
    OWNERSHIP
        .iter()
        .filter(|(code, _, _)| code.eq_ignore_ascii_case(variant))
        .flat_map(|(_, _, countries)| countries.iter().copied())
        .collect()
}

/// Every owned country, sorted and deduplicated.
#[must_use]
pub fn all_home_countries() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = OWNERSHIP
        .iter()
        .flat_map(|(_, _, countries)| countries.iter().copied())
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::{all_home_countries, home_countries, threshold_for, tier_of, variant_of};

    #[test]
    fn ownership_is_unique() {
        let all = all_home_countries();
        let unique: std::collections::BTreeSet<&str> = all.iter().copied().collect();
        assert_eq!(
            all.len(),
            unique.len(),
            "un país pertenece a una sola variante"
        );
        for country in &all {
            assert!(variant_of(country).is_some(), "{country}");
        }
    }

    #[test]
    fn thresholds_follow_the_tiers() {
        assert_eq!(threshold_for("MX"), 150);
        assert_eq!(threshold_for("EC"), 40);
        assert_eq!(threshold_for("ZZ"), 20);
        assert_eq!(tier_of("JP"), "T1");
    }

    #[test]
    fn variants_have_home_countries() {
        for variant in ["LATAM", "AFRICA", "SEA", "MENA", "EAST_ASIA", "EU"] {
            assert!(!home_countries(variant).is_empty(), "{variant}");
        }
        // Diaspora-only overlap resolved: Spain owns EU, Morocco owns MENA.
        assert_eq!(variant_of("ES"), Some("EU"));
        assert_eq!(variant_of("MA"), Some("MENA"));
    }
}
