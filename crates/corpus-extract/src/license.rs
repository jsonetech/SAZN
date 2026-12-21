//! SPDX decision matrix (contract §4.1), evaluated per source.

use serde::{Deserialize, Serialize};

/// License verdict of a source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
    /// W1: full ingest.
    W1,
    /// W2: ingest with restriction marks.
    W2,
    /// W3: metadata only (discovery seed).
    W3,
    /// B: prohibited, never store recipe text.
    B,
}

impl Verdict {
    /// Short literal used in manifests and reports.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::W1 => "W1",
            Self::W2 => "W2",
            Self::W3 => "W3",
            Self::B => "B",
        }
    }

    /// Whether recipe text may be ingested (W1/W2 only).
    #[must_use]
    pub const fn allows_text_ingest(self) -> bool {
        matches!(self, Self::W1 | Self::W2)
    }

    /// Whether the source is restricted to R&D (`uso_restringido`).
    #[must_use]
    pub const fn restricted(self) -> bool {
        matches!(self, Self::W2)
    }
}

/// Evidence captured for one source's license.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LicenseEvidence {
    /// SPDX id, when declared.
    pub spdx: Option<String>,
    /// Exact URL of the consulted terms/license.
    pub evidence_url: String,
    /// SHA-256 of the captured snapshot.
    pub snapshot_hash: String,
    /// Whether TDM opt-out was evaluated and respected.
    pub tdm_optout_respetado: Option<bool>,
    /// Whether database (sui generis) rights apply.
    pub db_rights: Option<bool>,
    /// Whether third-party material is embedded.
    pub terceros_en_obra: Option<bool>,
    /// Verdict of the matrix.
    pub veredicto: Verdict,
    /// Literal restrictions, when the license imposes them.
    pub restricciones_uso: Option<String>,
}

/// Classifies a source from its SPDX id and terms text.
///
/// The order of the checks is the prelation rule: anti-scraping terms win,
/// then unknown licenses, then non-commercial/derivative restrictions.
#[must_use]
pub fn classify(spdx: Option<&str>, terms: &str) -> Verdict {
    let spdx_upper = spdx.unwrap_or("").trim().to_uppercase();
    let terms_upper = terms.to_uppercase();
    let combined = format!("{spdx_upper} {terms_upper}");

    if ["PAYWALL", "DRM", "PROHIBITS SCRAPING", "NO SCRAPING"]
        .iter()
        .any(|key| combined.contains(key))
    {
        return Verdict::B;
    }
    if spdx_upper.contains("NC")
        || spdx_upper.contains("ND")
        || combined.contains("NON-COMMERCIAL")
        || combined.contains("NONCOMMERCIAL")
        || combined.contains("NON-CONSUMPTIVE")
        || combined.contains("NONCONSUMPTIVE")
    {
        return Verdict::W2;
    }
    if spdx_upper.is_empty()
        || spdx_upper.contains("UNKNOWN")
        || spdx_upper == "NOASSERTION"
        || terms_upper.contains("FAIR USE")
    {
        return Verdict::W3;
    }
    if spdx_upper == "MIT"
        || spdx_upper.starts_with("MIT-")
        || spdx_upper.starts_with("APACHE")
        || combined.contains("PUBLIC DOMAIN")
        || combined.contains("CC0")
        || combined.contains("CC BY")
        || combined.contains("CC-BY")
        || combined.contains("ODBL")
    {
        return Verdict::W1;
    }
    Verdict::W3
}

/// TASL attribution string for CC-BY / CC-BY-SA sources (contract §4.2).
#[must_use]
pub fn atribucion_tasl(titulo: &str, autor: &str, fuente: &str, licencia: &str) -> String {
    format!(
        "«{titulo}» por {autor}, vía {fuente} ({licencia}). Modificado: normalizado y traducido por SAZN."
    )
}

#[cfg(test)]
mod tests {
    use super::{atribucion_tasl, classify, Verdict};

    #[test]
    fn matrix_prelation() {
        assert_eq!(classify(Some("CC-BY-NC-SA-4.0"), ""), Verdict::W2);
        assert_eq!(classify(Some("CC-BY-SA-4.0"), ""), Verdict::W1);
        assert_eq!(classify(Some("CC0-1.0"), ""), Verdict::W1);
        assert_eq!(classify(None, "non-consumptive research only"), Verdict::W2);
        assert_eq!(classify(Some("Unknown"), ""), Verdict::W3);
        assert_eq!(
            classify(Some("CC-BY-4.0"), "prohibits scraping"),
            Verdict::B
        );
    }

    #[test]
    fn verdict_capabilities() {
        assert!(Verdict::W1.allows_text_ingest());
        assert!(Verdict::W2.restricted());
        assert!(!Verdict::W3.allows_text_ingest());
        assert!(!Verdict::B.allows_text_ingest());
    }

    #[test]
    fn tasl_contains_title_author_source_license() {
        let text = atribucion_tasl("Libro", "Autora", "https://x", "CC BY 4.0");
        for part in ["Libro", "Autora", "https://x", "CC BY 4.0"] {
            assert!(text.contains(part));
        }
    }
}
