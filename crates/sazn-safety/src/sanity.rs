//! Deterministic Sanity Engine: structural checks of a recipe before it is
//! evaluated.
//!
//! The rules are the ones in SAFETY.md §6: plausible ranges, incompatible
//! units, negative quantities, steps without a verb, ingredients used in steps
//! but not listed, and incoherent times. Findings carry a severity; `Warn` and
//! `Error` lower the RTS label and the confidence ([`crate::confidence`]).

use alloc::vec::Vec;

use sazn_core::detectors::{detect_temperatures, detect_times};
use sazn_core::ids::CanonicalId;
use sazn_core::normalize::normalize;
use sazn_core::quantity::Quantity;
use sazn_core::units::{Family, Unit};
use serde::{Deserialize, Serialize};

use crate::confidence::{SANITY_ERROR_DELTA_BP, SANITY_WARN_DELTA_BP};

/// Largest plausible ingredient amount, in thousandths of a unit (100 000
/// units). A recipe asking for more is almost certainly a parsing error.
pub const MAX_PLAUSIBLE_MILLI: i64 = 100_000_000;

/// Longest plausible single step duration in seconds (one day).
pub const MAX_PLAUSIBLE_STEP_TIME_S: u32 = 86_400;

/// Plausible cooking temperature range in tenths of °C (-50 °C to 600 °C).
pub const PLAUSIBLE_DECI_CELSIUS: core::ops::RangeInclusive<i16> = -500..=6000;

/// Minimum word length considered when matching names inside a step.
const MIN_WORD_LEN: usize = 3;

/// Severity of a sanity finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SanitySeverity {
    /// No problem.
    Ok,
    /// Suspicious: subtracts 1500 bp from the confidence.
    Warn,
    /// Wrong: subtracts 3000 bp from the confidence.
    Error,
}

impl SanitySeverity {
    /// Confidence basis points this severity subtracts (SAFETY.md §3.1).
    #[must_use]
    pub const fn confidence_delta(self) -> u16 {
        match self {
            Self::Ok => 0,
            Self::Warn => SANITY_WARN_DELTA_BP,
            Self::Error => SANITY_ERROR_DELTA_BP,
        }
    }
}

/// Stable code of a sanity rule violation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SanityCode {
    /// A quantity is negative.
    NegativeQuantity,
    /// A quantity or temperature is implausible.
    QuantityOutOfRange,
    /// The same ingredient is measured with inconvertible units.
    IncompatibleUnits,
    /// A step has no cooking verb.
    StepWithoutVerb,
    /// A step mentions an ingredient that is not in the list.
    UnlistedIngredientInStep,
    /// Declared and detected times disagree, or a step time is absurd.
    IncoherentTime,
}

/// Where in the recipe a finding points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldPath {
    /// The recipe as a whole.
    Recipe,
    /// The ingredient at this index.
    Ingredient(usize),
    /// The step at this index.
    Step(usize),
}

/// One rule violation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SanityFinding {
    /// Which rule was violated.
    pub code: SanityCode,
    /// How bad it is.
    pub severity: SanitySeverity,
    /// What it points at.
    pub field: FieldPath,
}

/// One ingredient as the sanity engine sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SanityIngredient<'a> {
    /// Free-text name, as written in the recipe.
    pub name: &'a str,
    /// Parsed amount, when the recipe states one.
    pub quantity: Option<Quantity>,
    /// Parsed unit, when the recipe states one.
    pub unit: Option<Unit>,
}

/// One step as the sanity engine sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SanityStep<'a> {
    /// Step text.
    pub text: &'a str,
}

/// The recipe slice the sanity engine checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SanityRecipe<'a> {
    /// Ingredients, in recipe order.
    pub ingredients: &'a [SanityIngredient<'a>],
    /// Steps, in recipe order.
    pub steps: &'a [SanityStep<'a>],
    /// Total time the recipe declares, in seconds.
    pub declared_total_time_s: Option<u32>,
}

/// Verbs (es/ca/en, normalized) that make a step an action.
///
/// A step with none of them is flagged: "200 g de harina" is not an instruction.
const STEP_VERBS: &[&str] = &[
    // Spanish
    "mezclar",
    "batir",
    "cortar",
    "picar",
    "sofreir",
    "freir",
    "asar",
    "hornear",
    "cocer",
    "hervir",
    "saltear",
    "remover",
    "anadir",
    "agregar",
    "echar",
    "verter",
    "servir",
    "emplatar",
    "marinar",
    "reposar",
    "enfriar",
    "calentar",
    "precalentar",
    "pelar",
    "lavar",
    "escurrir",
    "amasar",
    "extender",
    "rellenar",
    "alinar",
    "sazonar",
    "triturar",
    "licuar",
    "machacar",
    "rallar",
    "dorar",
    "caramelizar",
    "escaldar",
    "blanquear",
    "descongelar",
    "reservar",
    "montar",
    "envolver",
    "forrar",
    "engrasar",
    "espolvorear",
    "aderezar",
    "infusionar",
    "tostar",
    "gratinar",
    "reducir",
    "colar",
    // Catalan
    "mesclar",
    "tallar",
    "sofregir",
    "fregir",
    "rostir",
    "coure",
    "bullir",
    "afegir",
    "abocar",
    "empastar",
    "refredar",
    "escalfar",
    "rentar",
    "escorrer",
    "estendre",
    "farcir",
    "amanir",
    "condimentar",
    "lligar",
    "daurar",
    "descongelar",
    "reservar",
    "muntar",
    "embolicar",
    "untar",
    "empolvorar",
    "torrar",
    "reduir",
    "colar",
    // English
    "mix",
    "stir",
    "whisk",
    "chop",
    "cut",
    "slice",
    "dice",
    "bake",
    "fry",
    "boil",
    "simmer",
    "roast",
    "grill",
    "saute",
    "add",
    "pour",
    "serve",
    "plate",
    "marinate",
    "rest",
    "cool",
    "heat",
    "preheat",
    "peel",
    "wash",
    "drain",
    "knead",
    "roll",
    "spread",
    "fill",
    "season",
    "blend",
    "crush",
    "grate",
    "brown",
    "caramelize",
    "blanch",
    "thaw",
    "reserve",
    "fold",
    "wrap",
    "grease",
    "sprinkle",
    "dress",
    "infuse",
    "toast",
    "reduce",
    "strain",
    "combine",
    "beat",
    "cook",
    "remove",
    "transfer",
    "cover",
];

/// Runs every sanity rule and returns the findings in a stable order:
/// ingredient findings in index order, then step findings in index order,
/// then recipe-level findings.
#[must_use]
pub fn run_sanity(recipe: &SanityRecipe<'_>) -> Vec<SanityFinding> {
    let mut findings = Vec::new();
    check_ingredient_amounts(recipe.ingredients, &mut findings);
    check_incompatible_units(recipe.ingredients, &mut findings);
    check_steps(recipe, &mut findings);
    findings
}

/// Negative, zero and absurdly large amounts.
fn check_ingredient_amounts(
    ingredients: &[SanityIngredient<'_>],
    findings: &mut Vec<SanityFinding>,
) {
    for (index, ingredient) in ingredients.iter().enumerate() {
        let Some(quantity) = ingredient.quantity else {
            continue;
        };
        if quantity.num() < 0 {
            findings.push(SanityFinding {
                code: SanityCode::NegativeQuantity,
                severity: SanitySeverity::Error,
                field: FieldPath::Ingredient(index),
            });
        } else if quantity.num() == 0 || quantity.milli() > MAX_PLAUSIBLE_MILLI {
            findings.push(SanityFinding {
                code: SanityCode::QuantityOutOfRange,
                severity: SanitySeverity::Warn,
                field: FieldPath::Ingredient(index),
            });
        }
    }
}

/// The same ingredient measured with inconvertible unit families.
///
/// Two entries of one canonical ingredient are incompatible when one is a
/// count and the other is not, or when one is mass and the other volume and
/// the KKG has no density to convert between them.
fn check_incompatible_units(
    ingredients: &[SanityIngredient<'_>],
    findings: &mut Vec<SanityFinding>,
) {
    for (index, ingredient) in ingredients.iter().enumerate() {
        let Some(id) = sazn_kkg::resolve(ingredient.name) else {
            continue;
        };
        let Some(unit) = ingredient.unit else {
            continue;
        };
        let incompatible = ingredients.iter().skip(index + 1).any(|other| {
            sazn_kkg::resolve(other.name) == Some(id)
                && other
                    .unit
                    .is_some_and(|other_unit| !units_convertible(unit, other_unit, id))
        });
        if incompatible {
            findings.push(SanityFinding {
                code: SanityCode::IncompatibleUnits,
                severity: SanitySeverity::Warn,
                field: FieldPath::Ingredient(index),
            });
        }
    }
}

/// Whether two units can be reconciled for `id`, given the KKG density.
fn units_convertible(a: Unit, b: Unit, id: CanonicalId) -> bool {
    if a.family() == b.family() {
        return true;
    }
    match (a.family(), b.family()) {
        (Family::Mass, Family::Volume) | (Family::Volume, Family::Mass) => sazn_kkg::ingredient(id)
            .and_then(|ingredient| ingredient.density())
            .is_some(),
        (Family::Count, _) | (_, Family::Count) => false,
        (Family::Mass, Family::Mass) | (Family::Volume, Family::Volume) => true,
    }
}

/// Verb, unlisted-ingredient, time and temperature checks over the steps.
fn check_steps(recipe: &SanityRecipe<'_>, findings: &mut Vec<SanityFinding>) {
    let listed: Vec<CanonicalId> = recipe
        .ingredients
        .iter()
        .filter_map(|ingredient| sazn_kkg::resolve(ingredient.name))
        .collect();
    let mut detected_total_s: u32 = 0;
    for (index, step) in recipe.steps.iter().enumerate() {
        let normalized = normalize(step.text);
        if !words(&normalized).any(|word| STEP_VERBS.contains(&word)) {
            findings.push(SanityFinding {
                code: SanityCode::StepWithoutVerb,
                severity: SanitySeverity::Warn,
                field: FieldPath::Step(index),
            });
        }
        if mentions_unlisted_ingredient(&normalized, &listed) {
            findings.push(SanityFinding {
                code: SanityCode::UnlistedIngredientInStep,
                severity: SanitySeverity::Warn,
                field: FieldPath::Step(index),
            });
        }
        for detection in detect_times(step.text) {
            detected_total_s = detected_total_s.saturating_add(detection.value.value());
            if detection.value.value() > MAX_PLAUSIBLE_STEP_TIME_S {
                findings.push(SanityFinding {
                    code: SanityCode::IncoherentTime,
                    severity: SanitySeverity::Warn,
                    field: FieldPath::Step(index),
                });
            }
        }
        if detect_temperatures(step.text)
            .iter()
            .any(|detection| !PLAUSIBLE_DECI_CELSIUS.contains(&detection.value.value()))
        {
            findings.push(SanityFinding {
                code: SanityCode::QuantityOutOfRange,
                severity: SanitySeverity::Warn,
                field: FieldPath::Step(index),
            });
        }
    }
    if let Some(total) = recipe.declared_total_time_s {
        if detected_total_s > total {
            findings.push(SanityFinding {
                code: SanityCode::IncoherentTime,
                severity: SanitySeverity::Warn,
                field: FieldPath::Recipe,
            });
        }
    }
}

/// Whether any word of the step resolves to an ingredient that is not listed.
fn mentions_unlisted_ingredient(normalized_step: &str, listed: &[CanonicalId]) -> bool {
    let mut found: Vec<CanonicalId> = Vec::new();
    for word in words(normalized_step) {
        if word.chars().count() < MIN_WORD_LEN {
            continue;
        }
        if let Some(id) = sazn_kkg::resolve(word) {
            if !listed.contains(&id) && !found.contains(&id) {
                found.push(id);
            }
        }
    }
    !found.is_empty()
}

/// Splits text on non-alphanumeric characters, dropping empty words.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use sazn_core::quantity::Quantity;
    use sazn_core::units::Unit;

    use super::{
        run_sanity, FieldPath, SanityCode, SanityFinding, SanityIngredient, SanityRecipe,
        SanitySeverity, SanityStep,
    };

    /// A valid test quantity (a zero denominator would be a fixture bug).
    fn quantity(num: i64, den: u32) -> Quantity {
        match Quantity::new(num, den) {
            Ok(quantity) => quantity,
            Err(_) => unreachable!("valid test quantity"),
        }
    }

    fn bare(name: &'static str) -> SanityIngredient<'static> {
        SanityIngredient {
            name,
            quantity: None,
            unit: None,
        }
    }

    fn measured(
        name: &'static str,
        num: i64,
        den: u32,
        unit: Option<Unit>,
    ) -> SanityIngredient<'static> {
        SanityIngredient {
            name,
            quantity: Some(quantity(num, den)),
            unit,
        }
    }

    fn step(text: &'static str) -> SanityStep<'static> {
        SanityStep { text }
    }

    fn finding(code: SanityCode, severity: SanitySeverity, field: FieldPath) -> SanityFinding {
        SanityFinding {
            code,
            severity,
            field,
        }
    }

    struct Case {
        label: &'static str,
        ingredients: Vec<SanityIngredient<'static>>,
        steps: Vec<SanityStep<'static>>,
        declared_total_time_s: Option<u32>,
        expected: Vec<SanityFinding>,
    }

    /// Runs every case through the engine.
    fn assert_cases(cases: Vec<Case>) {
        for case in cases {
            let recipe = SanityRecipe {
                ingredients: &case.ingredients,
                steps: &case.steps,
                declared_total_time_s: case.declared_total_time_s,
            };
            assert_eq!(run_sanity(&recipe), case.expected, "{}", case.label);
        }
    }

    #[test]
    fn ingredient_sanity_table_holds() {
        assert_cases(vec![
            Case {
                label: "clean recipe produces no findings",
                ingredients: vec![measured("arroz", 200, 1, Some(Unit::G))],
                steps: vec![step("cocer el arroz 20 min")],
                declared_total_time_s: Some(1_800),
                expected: vec![],
            },
            Case {
                label: "negative quantity is an error",
                ingredients: vec![measured("harina de trigo", -1, 1, None)],
                steps: vec![],
                declared_total_time_s: None,
                expected: vec![finding(
                    SanityCode::NegativeQuantity,
                    SanitySeverity::Error,
                    FieldPath::Ingredient(0),
                )],
            },
            Case {
                label: "zero quantity is suspicious",
                ingredients: vec![measured("arroz", 0, 1, None)],
                steps: vec![],
                declared_total_time_s: None,
                expected: vec![finding(
                    SanityCode::QuantityOutOfRange,
                    SanitySeverity::Warn,
                    FieldPath::Ingredient(0),
                )],
            },
            Case {
                label: "absurdly large quantity is suspicious",
                ingredients: vec![measured("arroz", 200_000, 1, None)],
                steps: vec![],
                declared_total_time_s: None,
                expected: vec![finding(
                    SanityCode::QuantityOutOfRange,
                    SanitySeverity::Warn,
                    FieldPath::Ingredient(0),
                )],
            },
            Case {
                label: "mass and volume without density are incompatible",
                ingredients: vec![
                    measured("huevo", 100, 1, Some(Unit::G)),
                    measured("huevo", 100, 1, Some(Unit::ML)),
                ],
                steps: vec![],
                declared_total_time_s: None,
                expected: vec![finding(
                    SanityCode::IncompatibleUnits,
                    SanitySeverity::Warn,
                    FieldPath::Ingredient(0),
                )],
            },
            Case {
                // Exactly MAX_PLAUSIBLE_MILLI is still plausible: the range
                // check is exclusive at the top (mutation-testing boundary).
                label: "quantity exactly at the plausible maximum is accepted",
                ingredients: vec![measured("arroz", 100_000, 1, None)],
                steps: vec![],
                declared_total_time_s: None,
                expected: vec![],
            },
            Case {
                label: "count and mass are incompatible",
                ingredients: vec![
                    measured("arroz", 2, 1, Some(Unit::PIECE)),
                    measured("arroz", 100, 1, Some(Unit::G)),
                ],
                steps: vec![],
                declared_total_time_s: None,
                expected: vec![finding(
                    SanityCode::IncompatibleUnits,
                    SanitySeverity::Warn,
                    FieldPath::Ingredient(0),
                )],
            },
        ]);
    }

    #[test]
    fn step_sanity_table_holds() {
        assert_cases(vec![
            Case {
                label: "step without a verb is suspicious",
                ingredients: vec![bare("harina de trigo")],
                steps: vec![step("200 g de harina")],
                declared_total_time_s: None,
                expected: vec![finding(
                    SanityCode::StepWithoutVerb,
                    SanitySeverity::Warn,
                    FieldPath::Step(0),
                )],
            },
            Case {
                label: "ingredient used in a step but not listed",
                ingredients: vec![bare("ajo")],
                steps: vec![step("sofreir la cebolla")],
                declared_total_time_s: None,
                expected: vec![finding(
                    SanityCode::UnlistedIngredientInStep,
                    SanitySeverity::Warn,
                    FieldPath::Step(0),
                )],
            },
            Case {
                label: "step time above the declared total",
                ingredients: vec![],
                steps: vec![step("hornear 2 h")],
                declared_total_time_s: Some(1_800),
                expected: vec![finding(
                    SanityCode::IncoherentTime,
                    SanitySeverity::Warn,
                    FieldPath::Recipe,
                )],
            },
            Case {
                label: "absurd single step time",
                ingredients: vec![],
                steps: vec![step("hornear 25 h")],
                declared_total_time_s: None,
                expected: vec![finding(
                    SanityCode::IncoherentTime,
                    SanitySeverity::Warn,
                    FieldPath::Step(0),
                )],
            },
            Case {
                label: "absurd temperature",
                ingredients: vec![],
                steps: vec![step("hornear a 900 °C")],
                declared_total_time_s: None,
                expected: vec![finding(
                    SanityCode::QuantityOutOfRange,
                    SanitySeverity::Warn,
                    FieldPath::Step(0),
                )],
            },
            Case {
                // A fridge-cold temperature is inside the plausible range:
                // the lower bound is -50 °C, not +50 °C (mutation-testing
                // boundary on the range literal).
                label: "cold but plausible temperature",
                ingredients: vec![],
                steps: vec![step("hornear a 4 °C")],
                declared_total_time_s: None,
                expected: vec![],
            },
            Case {
                // Exactly one day is the plausible maximum of a single step:
                // the check is exclusive at the top.
                label: "step time exactly at the plausible maximum",
                ingredients: vec![],
                steps: vec![step("hornear 24 h")],
                declared_total_time_s: None,
                expected: vec![],
            },
            Case {
                // Detected and declared totals that agree are coherent: the
                // comparison is strict.
                label: "detected total equal to the declared total",
                ingredients: vec![],
                steps: vec![step("hornear 30 min")],
                declared_total_time_s: Some(1_800),
                expected: vec![],
            },
            Case {
                // A three-character ingredient name ("sal") is long enough to
                // be matched: MIN_WORD_LEN is a strict lower bound.
                label: "three-character ingredient is matched in a step",
                ingredients: vec![],
                steps: vec![step("sofreir la sal")],
                declared_total_time_s: None,
                expected: vec![finding(
                    SanityCode::UnlistedIngredientInStep,
                    SanitySeverity::Warn,
                    FieldPath::Step(0),
                )],
            },
        ]);
    }

    #[test]
    fn mass_and_volume_with_density_are_compatible() {
        let ingredients = vec![
            measured("harina de trigo", 200, 1, Some(Unit::G)),
            measured("harina de trigo", 1, 1, Some(Unit::ML)),
            measured("harina de trigo", 1, 1, Some(Unit::KG)),
        ];
        let recipe = SanityRecipe {
            ingredients: &ingredients,
            steps: &[],
            declared_total_time_s: None,
        };
        assert_eq!(run_sanity(&recipe), vec![]);
    }
}
