//! Closed registry of receipt kinds.
//!
//! Same pattern as `NexusZT`'s `AlgorithmId`: an unknown code is a typed
//! rejection, never a guess. Adding a kind is a deliberate, versioned schema
//! change, not a new string at runtime.

use serde::{Deserialize, Serialize};

/// Every fact type SAZN can attest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiptKind {
    /// The engine issued a verdict for a household. This kind already existed.
    SafetyEvaluation,
    /// An account completed a cooking session with every member SAFE.
    VerifiedCook,
    /// A participant completed a Cook-Along.
    CookAlongParticipant,
    /// A household won a challenge, measured by verified cooks.
    ChallengeWinner,
    /// A substitution was tried by at least two households with a Verified
    /// Cook.
    SubstitutionVerified,
    /// An answer was written by someone with a Verified Cook of that recipe.
    AnswerVerified,
    /// A family registered an inherited recipe at date T.
    HeritageRegistration,
    /// SAZN asserted the deletion of an account at date T.
    AccountDeletion,
    /// Certificate for a collective (B2B).
    CollectiveCertificate,
}

impl ReceiptKind {
    /// Stable wire code. Never reuse a retired code.
    #[must_use]
    pub const fn code(self) -> u32 {
        match self {
            Self::SafetyEvaluation => 1,
            Self::VerifiedCook => 2,
            Self::CookAlongParticipant => 3,
            Self::ChallengeWinner => 4,
            Self::SubstitutionVerified => 5,
            Self::AnswerVerified => 6,
            Self::HeritageRegistration => 7,
            Self::AccountDeletion => 8,
            Self::CollectiveCertificate => 9,
        }
    }

    /// Stable wire name, identical to the serde representation.
    ///
    /// It is the single source of truth for the `kind` string of a receipt
    /// payload: [`crate::receipt::SAFETY_EVALUATION_KIND`] is derived from
    /// [`Self::SafetyEvaluation`] instead of being a second literal.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SafetyEvaluation => "safety_evaluation",
            Self::VerifiedCook => "verified_cook",
            Self::CookAlongParticipant => "cook_along_participant",
            Self::ChallengeWinner => "challenge_winner",
            Self::SubstitutionVerified => "substitution_verified",
            Self::AnswerVerified => "answer_verified",
            Self::HeritageRegistration => "heritage_registration",
            Self::AccountDeletion => "account_deletion",
            Self::CollectiveCertificate => "collective_certificate",
        }
    }

    /// # Errors
    /// Returns [`UnknownKind`] if the code is not registered. Fail-closed.
    pub const fn from_code(code: u32) -> Result<Self, UnknownKind> {
        match code {
            1 => Ok(Self::SafetyEvaluation),
            2 => Ok(Self::VerifiedCook),
            3 => Ok(Self::CookAlongParticipant),
            4 => Ok(Self::ChallengeWinner),
            5 => Ok(Self::SubstitutionVerified),
            6 => Ok(Self::AnswerVerified),
            7 => Ok(Self::HeritageRegistration),
            8 => Ok(Self::AccountDeletion),
            9 => Ok(Self::CollectiveCertificate),
            _ => Err(UnknownKind),
        }
    }

    /// What this kind proves. It is written into the bundle's `VERIFY.md`.
    ///
    /// None of them proves correctness: only authorship, date and position.
    /// The strings are product copy from the handoff spec (Spanish is the
    /// default locale) and are kept verbatim.
    #[must_use]
    pub const fn proves(self) -> &'static str {
        match self {
            Self::SafetyEvaluation => "que SAZN emitio este veredicto en esta fecha",
            Self::VerifiedCook => "que esta cuenta completo esta sesion con todos SAFE",
            Self::CookAlongParticipant => "que esta cuenta completo el Cook-Along",
            Self::ChallengeWinner => "que este hogar gano por cocciones verificadas",
            Self::SubstitutionVerified => "que N hogares probaron esta sustitucion",
            Self::AnswerVerified => "que el autor tenia Verified Cook de la receta",
            Self::HeritageRegistration => "que esta familia registro esta receta en T",
            Self::AccountDeletion => {
                "que SAZN afirmo el borrado en T, no que los datos desaparezcan de los backups"
            }
            Self::CollectiveCertificate => "que SAZN emitio este veredicto para este colectivo",
        }
    }
}

/// A kind code this build does not know.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("unknown receipt kind code")]
pub struct UnknownKind;

#[cfg(test)]
mod tests {
    use super::{ReceiptKind, UnknownKind};

    /// Every registered kind, in code order.
    const ALL: [ReceiptKind; 9] = [
        ReceiptKind::SafetyEvaluation,
        ReceiptKind::VerifiedCook,
        ReceiptKind::CookAlongParticipant,
        ReceiptKind::ChallengeWinner,
        ReceiptKind::SubstitutionVerified,
        ReceiptKind::AnswerVerified,
        ReceiptKind::HeritageRegistration,
        ReceiptKind::AccountDeletion,
        ReceiptKind::CollectiveCertificate,
    ];

    #[test]
    fn unknown_codes_stay_rejected_by_default() {
        for code in 10..256 {
            assert_eq!(
                ReceiptKind::from_code(code),
                Err(UnknownKind),
                "code {code}"
            );
        }
        assert_eq!(ReceiptKind::from_code(0), Err(UnknownKind));
    }

    #[test]
    fn roundtrip_every_registered_kind() {
        for kind in ALL {
            assert_eq!(ReceiptKind::from_code(kind.code()), Ok(kind));
        }
    }

    #[test]
    fn codes_are_unique_and_start_at_one() {
        let mut seen = std::collections::BTreeSet::new();
        for kind in ALL {
            assert!(seen.insert(kind.code()), "duplicate code {}", kind.code());
        }
        assert_eq!(seen.len(), ALL.len());
        assert_eq!(seen.first(), Some(&1));
    }

    #[test]
    fn serde_names_match_as_str() {
        for kind in ALL {
            let Ok(json) = serde_json::to_value(kind) else {
                unreachable!("a kind must serialize");
            };
            assert_eq!(json, serde_json::Value::from(kind.as_str()));
            let Ok(back) = serde_json::from_value::<ReceiptKind>(json) else {
                unreachable!("a kind must deserialize");
            };
            assert_eq!(back, kind);
        }
        assert!(serde_json::from_str::<ReceiptKind>("\"unknown_kind\"").is_err());
    }

    #[test]
    fn safety_evaluation_kind_matches_the_receipt_constant() {
        assert_eq!(
            crate::receipt::SAFETY_EVALUATION_KIND,
            ReceiptKind::SafetyEvaluation.as_str()
        );
    }
}
