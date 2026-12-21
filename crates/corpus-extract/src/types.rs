//! Shared domain types of the corpus pipeline.
//!
//! Every number that reaches an attestation payload is an integer: quantities
//! are exact rationals (`cantidad_num`/`cantidad_den`) with a milligram or
//! millilitre projection, temperatures are milli-degrees Celsius, confidences
//! are basis points and ratings are centi-stars. No `f64` field exists on a
//! signed path (workspace invariant).

use serde::{Deserialize, Serialize};

/// Schema version emitted by F5.
pub const SCHEMA_VERSION: &str = "3.0.0";
/// Prompt id of the contract this crate implements.
pub const PROMPT_ID: &str = "SAZN-CORPUS-CRAWLER/3.0.0";
/// Extraction pipeline version.
pub const PIPELINE_VERSION: &str = "3.0.0";
/// Safety rules version stamped on every safety fact.
pub const SAFETY_RULES_VERSION: &str = "safety-rules-3.0.0";

/// Raw recipe as it leaves an adapter (F2-F4 -> F5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawRecipe {
    /// Stable source id from the registry.
    pub source_id: String,
    /// Identifier inside the source.
    pub external_id: String,
    /// Title exactly as published.
    pub titulo: String,
    /// Country hint when the source declares one; never inferred.
    #[serde(default)]
    pub iso2: Option<String>,
    /// Language declared by the source.
    #[serde(default)]
    pub lang: Option<String>,
    /// Ingredient lines, sanitized but not normalized.
    pub ingredientes: Vec<String>,
    /// Direction lines, sanitized but not normalized.
    pub pasos: Vec<String>,
    /// Canonical source URL.
    #[serde(default)]
    pub link: Option<String>,
    /// Parse confidence in basis points (`0..=10_000`).
    pub confianza_bp: u16,
    /// Machine flags (`incompleta`, `posible_prompt_injection`, ...).
    #[serde(default)]
    pub flags: Vec<String>,
}

/// One normalized ingredient.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizedIngredient {
    /// 1-based position in the list.
    pub orden: usize,
    /// Line as published (evidence, never overwritten).
    pub nombre_original: String,
    /// Canonical name produced with `sazn-core` normalization.
    pub nombre_canonico: String,
    /// Exact quantity numerator.
    #[serde(default)]
    pub cantidad_num: Option<i64>,
    /// Exact quantity denominator.
    #[serde(default)]
    pub cantidad_den: Option<u32>,
    /// Quantity projected to milligrams (mass) or microlitres (volume) x1000.
    #[serde(default)]
    pub cantidad_mg: Option<i64>,
    /// Base unit after conversion: `g`, `ml` or `ud`.
    #[serde(default)]
    pub unidad: Option<String>,
    /// Quantity literal as published.
    pub cantidad_original: String,
    /// Unit literal as published.
    pub unidad_original: String,
    /// Original measurement system (`metrico`, `us_cups`, `desconocido`, ...).
    pub sistema_original: String,
    /// Conversion table or function used.
    pub fuente_conversion: String,
    /// Mapping confidence in basis points.
    pub confianza_mapeo_bp: u16,
    /// Big-14 allergens detected in this ingredient.
    #[serde(default)]
    pub alergenos: Vec<String>,
    /// Functional group (`masa`, `base`, `aderezo`, ...).
    pub grupo: String,
    /// Whether the line says "opcional".
    #[serde(default)]
    pub es_opcional: bool,
}

/// A temperature detected in a step, integer-only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizedTemperature {
    /// Tenths of degree Celsius (from `sazn-core`).
    pub valor_decic: i16,
    /// Unit literal (`C`).
    pub unidad: String,
    /// Kind of temperature (`horno`, `internacarne`, `ambiente`, ...).
    pub tipo: String,
    /// Milli-degrees Celsius.
    pub millic: i64,
    /// Original literal in the step.
    pub literal: String,
}

/// Critical control point detected in a step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ccp {
    /// Whether this is a CCP at all.
    pub ccp: bool,
    /// Hazard type (`biologico`, `quimico`, `fisico`, `alergeno`).
    pub tipo_peligro: String,
    /// CCP type (`coccion`, `enfriamiento`, ...).
    pub tipo_ccp: String,
    /// Human description.
    pub descripcion: String,
    /// Critical limit in milli-degrees Celsius.
    #[serde(default)]
    pub limite_critico_temp_millic: Option<i64>,
    /// Critical limit in minutes.
    #[serde(default)]
    pub limite_critico_tiempo_min: Option<u32>,
    /// How it is monitored.
    pub monitorizacion: String,
    /// Corrective action.
    pub accion_correctiva: String,
    /// Normative source.
    pub fuente: String,
}

/// One normalized step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizedStep {
    /// 1-based position.
    pub orden: usize,
    /// 0-based position (contract `step_index`).
    pub step_index: usize,
    /// Whether the step is mandatory.
    pub es_obligatorio: bool,
    /// Step text, sanitized.
    pub texto: String,
    /// Culinary technique (closed enum literal or `otro`).
    pub tecnica: String,
    /// Detected duration in minutes.
    #[serde(default)]
    pub tiempo_min: Option<u32>,
    /// Detected temperature.
    #[serde(default)]
    pub temperatura: Option<NormalizedTemperature>,
    /// Sensorial doneness signals.
    #[serde(default)]
    pub senales_sensoriales: Vec<String>,
    /// CCP, when detected.
    #[serde(default)]
    pub punto_critico_seguridad: Option<Ccp>,
    /// Parse confidence in basis points.
    pub confianza_bp: u16,
}

/// Times of a recipe, in minutes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizedTimes {
    /// Preparation time.
    #[serde(default)]
    pub prep_min: Option<u32>,
    /// Cooking time.
    #[serde(default)]
    pub coccion_min: Option<u32>,
    /// Resting time.
    #[serde(default)]
    pub reposo_min: Option<u32>,
    /// Total time.
    #[serde(default)]
    pub total_min: Option<u32>,
    /// Original literal.
    #[serde(default)]
    pub literal: String,
}

/// Yield of a recipe.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizedYield {
    /// Number of servings/pieces.
    #[serde(default)]
    pub cantidad: Option<i64>,
    /// Unit of the yield (`raciones`, ...).
    #[serde(default)]
    pub unidad: Option<String>,
    /// Approximate weight in grams.
    #[serde(default)]
    pub peso_aprox_g: Option<i64>,
    /// Original literal.
    #[serde(default)]
    pub literal: String,
}

/// Nutrition per serving. Every value stays `None` unless the source provides
/// it with a calculation method (`null` + `no_disponible`, never estimated).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NutritionFacts {
    /// Kilocalories.
    #[serde(default)]
    pub kcal: Option<i64>,
    /// Protein, grams.
    #[serde(default)]
    pub proteinas_g: Option<i64>,
    /// Carbohydrates, grams.
    #[serde(default)]
    pub carbohidratos_g: Option<i64>,
    /// Fat, grams.
    #[serde(default)]
    pub grasas_g: Option<i64>,
    /// Sugars, grams.
    #[serde(default)]
    pub azucares_g: Option<i64>,
    /// Fiber, grams.
    #[serde(default)]
    pub fibra_g: Option<i64>,
    /// Salt, grams.
    #[serde(default)]
    pub sal_g: Option<i64>,
    /// How it was obtained, or `no_disponible`.
    pub fuente_calculo: String,
    /// Method, when calculated.
    #[serde(default)]
    pub metodo: Option<String>,
}

impl Default for NutritionFacts {
    fn default() -> Self {
        Self {
            kcal: None,
            proteinas_g: None,
            carbohidratos_g: None,
            grasas_g: None,
            azucares_g: None,
            fibra_g: None,
            sal_g: None,
            fuente_calculo: "no_disponible".to_string(),
            metodo: None,
        }
    }
}

/// Safety block persisted with the normalized recipe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SafetySummary {
    /// Minimum internal temperature in milli-degrees Celsius.
    #[serde(default)]
    pub temp_interna_min_millic: Option<i64>,
    /// Conservative preliminary verdict.
    pub veredicto_safety_preeliminar: String,
    /// Reference authority.
    pub autoridad_referencia: String,
    /// Data explicitly marked as unavailable.
    #[serde(default)]
    pub no_disponible: Vec<String>,
    /// Rules version.
    pub version_reglas: String,
}

/// Where a recipe came from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRef {
    /// Source type (`dataset`, `libro`, `web`, ...).
    pub tipo: String,
    /// Source name.
    pub nombre: String,
    /// Canonical URL.
    #[serde(default)]
    pub url: Option<String>,
    /// Page or external id.
    #[serde(default)]
    pub pagina_o_id_externo: Option<String>,
    /// Access date (YYYY-MM-DD).
    pub fecha_acceso: String,
    /// SHA-256 of the source artifact.
    pub hash_archivo_sha256: String,
    /// SHA-256 of the exact text this record derives from.
    pub content_sha256: String,
    /// Epoch seconds of the fetch.
    pub fetched_at_epoch_s: i64,
    /// Parser id and version.
    pub parser: String,
    /// Source tier (A-E).
    pub tier: String,
    /// Reported trust of the source (`alta`, `media`, `baja`).
    pub confianza_fuente: String,
}

/// Provenance block (W3C PROV-O aligned).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provenance {
    /// Ingest agent id.
    pub agente_ingesta: String,
    /// Pipeline version.
    pub pipeline_version: String,
    /// Run id.
    pub run_id: String,
    /// Derivation chain.
    pub derivation_chain: Vec<String>,
    /// Cluster id assigned by F6 (never null after dedupe).
    #[serde(default)]
    pub dedupe_cluster_id: Option<String>,
}

/// QA block.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QaBlock {
    /// Weighted score 0-100.
    #[serde(default)]
    pub score: Option<i32>,
    /// Per-dimension scores 0-100.
    #[serde(default)]
    pub dimensiones: Option<serde_json::Value>,
    /// Machine flags.
    #[serde(default)]
    pub flags: Vec<String>,
    /// Parse confidence in basis points.
    pub confianza_parseo_bp: u16,
}

/// Normalized recipe (output of F5, input of F6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizedRecipe {
    /// Deterministic id (sha256-derived, not random).
    pub id: String,
    /// SHA-256 of the canonical content.
    pub hash_contenido: String,
    /// Schema version.
    pub schema_version: String,
    /// Title as published.
    pub titulo_original: String,
    /// Title after `sazn-core` normalization.
    pub titulo_normalizado: String,
    /// Original language.
    #[serde(default)]
    pub idioma_original: Option<String>,
    /// Country hint from the source.
    #[serde(default)]
    pub pais_hint: Option<String>,
    /// ISO2 country.
    #[serde(default)]
    pub iso2: Option<String>,
    /// Dish type (taxonomy literal).
    pub tipo_plato: String,
    /// Dessert category, if sweet.
    #[serde(default)]
    pub categoria_postre: Option<String>,
    /// Meal moment.
    pub momento_comida: String,
    /// Knowledge profile.
    pub perfil_conocimiento: String,
    /// Ingredients.
    pub ingredientes: Vec<NormalizedIngredient>,
    /// Steps.
    pub pasos: Vec<NormalizedStep>,
    /// Number of steps as declared by the source.
    pub declared_steps: usize,
    /// Times.
    pub tiempos: NormalizedTimes,
    /// Yield.
    pub rendimiento: NormalizedYield,
    /// Nutrition per serving.
    pub nutricion_por_racion: NutritionFacts,
    /// Dietary tags.
    #[serde(default)]
    pub etiquetas_dieteticas: Vec<String>,
    /// Big-14 allergen names.
    #[serde(default)]
    pub alergenos_big14: Vec<String>,
    /// Safety block.
    pub seguridad_alimentaria: SafetySummary,
    /// Difficulty (`facil`, `media`, `dificil`, `profesional`).
    pub dificultad: String,
    /// Cultural context, when sourced.
    #[serde(default)]
    pub contexto_cultural: Option<String>,
    /// Source reference.
    pub fuente: SourceRef,
    /// Provenance.
    pub procedencia: Provenance,
    /// SPDX license of the source.
    #[serde(default)]
    pub licencia_spdx: Option<String>,
    /// Whether the source is restricted.
    pub uso_restringido: bool,
    /// Verification state machine value.
    pub estado_verificacion: String,
    /// Confidence score 0-100.
    pub puntuacion_confianza: i32,
    /// QA block.
    pub qa: QaBlock,
    /// Chained record hash (sha256 hex).
    pub record_hash: String,
    /// Previous record hash of the batch.
    #[serde(default)]
    pub prev_record_hash: Option<String>,
}

/// Conservative safety verdict of the corpus.
///
/// The definitive verdict is computed server-side by SAZN; the corpus only
/// contributes conservative facts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SafetyVerdict {
    /// Not enough data.
    #[serde(rename = "no_disponible")]
    #[default]
    NoDisponible,
    /// All CCP covered, no critical gaps.
    #[serde(rename = "SAFE")]
    Safe,
    /// Missing critical information or risk for a vulnerable group.
    #[serde(rename = "CAUTION")]
    Caution,
    /// Uncontrolled microbiological hazard or below-threshold temperature.
    #[serde(rename = "UNSAFE")]
    Unsafe,
}

impl SafetyVerdict {
    /// Numeric code used in the signed payload (`0..=3`).
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::NoDisponible => 0,
            Self::Safe => 1,
            Self::Caution => 2,
            Self::Unsafe => 3,
        }
    }

    /// Canonical literal.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NoDisponible => "no_disponible",
            Self::Safe => "SAFE",
            Self::Caution => "CAUTION",
            Self::Unsafe => "UNSAFE",
        }
    }

    /// Parses the canonical literal.
    #[must_use]
    pub fn from_str_lossy(raw: &str) -> Self {
        match raw {
            "SAFE" => Self::Safe,
            "CAUTION" => Self::Caution,
            "UNSAFE" => Self::Unsafe,
            _ => Self::NoDisponible,
        }
    }
}

/// Risk level for vulnerable groups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VulnerableRisk {
    /// Pregnancy risk level.
    pub embarazo: String,
    /// Immunocompromised risk level.
    pub inmunodeprimidos: String,
    /// Children risk level.
    pub ninos: String,
    /// Older adults risk level.
    pub adultos_mayores: String,
}

impl Default for VulnerableRisk {
    fn default() -> Self {
        Self {
            embarazo: "no_determinado".into(),
            inmunodeprimidos: "no_determinado".into(),
            ninos: "no_determinado".into(),
            adultos_mayores: "no_determinado".into(),
        }
    }
}

/// Risk vectors of the 12-item checklist (contract §17.2).
#[allow(clippy::struct_excessive_bools)] // The contract defines 12 independent boolean vectors; an enum would desync from it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiskVectors {
    /// Raw egg.
    pub huevo_crudo: bool,
    /// Raw flour/dough.
    pub harina_cruda: bool,
    /// Raw fish.
    pub pescado_crudo: bool,
    /// Unpasteurized cheese.
    pub queso_no_pasteurizado: bool,
    /// Raw sprouts.
    pub brotes_crudos: bool,
    /// Cooked rice kept warm (Bacillus).
    pub arroz_cocido_riesgo_bacillus: bool,
    /// Garlic/herb oil (botulism).
    pub aceite_infusionado_riesgo_botulismo: bool,
    /// Home canning (botulism).
    pub conservas_caseras_riesgo_botulismo: bool,
    /// Undercooked minced meat.
    pub carne_picada_mal_donada: bool,
    /// Honey for children under 12 months.
    pub miel_menores_12_meses: bool,
    /// Mercury in large fish.
    pub mercurio_pescado_grandes: bool,
    /// Alcohol in children's preparations.
    pub alcohol_en_preparaciones_infantiles: bool,
}

/// Safety facts attached to a recipe (feeds `SafetyEvaluation`, kind 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SafetyFact {
    /// Recipe id (same as [`NormalizedRecipe::id`]).
    pub recipe_id: String,
    /// Reference hash of the recipe.
    pub recipe_ref_sha256: String,
    /// Allergen bitfield (big-14 layout).
    pub allergen_flags_bitfield: u32,
    /// Minimum internal temperature, Celsius.
    pub temp_interna_min_c: i32,
    /// Minimum internal temperature, milli-Celsius.
    pub temp_interna_min_millic: i64,
    /// CCP bitfield.
    pub ccp_results_bitfield: u32,
    /// Vulnerable-group bitfield.
    pub vulnerable_group_flags_bitfield: u32,
    /// Conservative verdict.
    pub verdict: SafetyVerdict,
    /// Risk flags (literal).
    #[serde(default)]
    pub risk_flags: Vec<String>,
    /// Normative authority used.
    pub authority: String,
    /// Rules version.
    pub version_reglas: String,
    /// `contains` allergens.
    #[serde(default)]
    pub alergenos_contains: Vec<String>,
    /// `may_contain` allergens.
    #[serde(default)]
    pub alergenos_may_contain: Vec<String>,
    /// Per-group risk.
    pub riesgo_vulnerable: VulnerableRisk,
    /// Risk vectors.
    pub vectores_riesgo: RiskVectors,
}

/// Attestation seed produced by F5 (session facts are merged in F8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageSeed {
    /// Reference hash of the recipe.
    pub recipe_ref_sha256: String,
    /// Minimum internal temperature, Celsius.
    pub temp_interna_min_c: i32,
    /// CCP bitfield.
    #[serde(default)]
    pub ccp_results_bitfield: u32,
    /// Allergen bitfield.
    #[serde(default)]
    pub allergen_flags_bitfield: u32,
    /// Vulnerable-group bitfield.
    #[serde(default)]
    pub vulnerable_group_flags_bitfield: u32,
    /// Conservative verdict.
    #[serde(default)]
    pub verdict: SafetyVerdict,
}

/// Facts that only `sazn-server` can provide for a cook session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionFacts {
    /// Reference hash of the recipe.
    pub recipe_ref_sha256: String,
    /// Persisted cook session id (anti-replay key).
    pub cook_session_id: String,
    /// Household id.
    pub household_id: String,
    /// Evaluation epoch seconds.
    pub evaluated_at_epoch_s: i64,
    /// Completion epoch seconds.
    #[serde(default)]
    pub completed_at_epoch_s: Option<i64>,
    /// Feedback rating in centi-stars.
    #[serde(default)]
    pub feedback_rating_centistars: Option<i32>,
    /// Hash of the fresh constraints.
    #[serde(default)]
    pub constraints_fresh_hash: String,
    /// Fact origin (`sazn-server-db-export` is mandatory for `VerifiedCook`).
    #[serde(default)]
    pub fact_source: String,
}

/// Merged input ready for staging.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageInput {
    /// Reference hash of the recipe.
    pub recipe_ref_sha256: String,
    /// Cook session id.
    pub cook_session_id: String,
    /// Household id (`SafetyEvaluation` only).
    #[serde(default)]
    pub household_id: Option<String>,
    /// Minimum internal temperature, Celsius.
    #[serde(default)]
    pub temp_interna_min_c: Option<i32>,
    /// CCP bitfield.
    #[serde(default)]
    pub ccp_results_bitfield: u32,
    /// Allergen bitfield.
    #[serde(default)]
    pub allergen_flags_bitfield: u32,
    /// Vulnerable-group bitfield.
    #[serde(default)]
    pub vulnerable_group_flags_bitfield: u32,
    /// Conservative verdict.
    #[serde(default)]
    pub verdict: SafetyVerdict,
    /// Evaluation epoch seconds.
    #[serde(default)]
    pub evaluated_at_epoch_s: Option<i64>,
    /// Completion epoch seconds.
    #[serde(default)]
    pub completed_at_epoch_s: Option<i64>,
    /// Payload hashes of prior sealed evaluations.
    #[serde(default)]
    pub safety_eval_refs_sha256: Vec<String>,
    /// Feedback rating in centi-stars.
    #[serde(default)]
    pub feedback_rating_centistars: Option<i32>,
    /// Membership freshness.
    #[serde(default)]
    pub membership_fresh: bool,
    /// Fresh constraints hash.
    #[serde(default)]
    pub constraints_fresh_hash: String,
    /// Fact origin.
    #[serde(default)]
    pub fact_source: String,
}

/// Continent code (AF, AS, EU, NA, SA, OC) of a country.
///
/// Unknown countries return `"??"` and are reported, never guessed.
#[must_use]
pub fn continent_of(iso2: &str) -> &'static str {
    match iso2.to_ascii_uppercase().as_str() {
        "MX" | "GT" | "HN" | "SV" | "NI" | "CR" | "PA" | "CU" | "DO" | "PR" | "HT" | "JM"
        | "US" | "CA" => "NA",
        "AR" | "BO" | "BR" | "CL" | "CO" | "EC" | "PE" | "PY" | "UY" | "VE" => "SA",
        "ES" | "PT" | "FR" | "IT" | "DE" | "GB" | "GR" | "PL" | "NL" | "BE" | "AT" | "SE"
        | "NO" | "DK" | "FI" | "IE" | "CZ" | "HU" | "RO" | "BG" | "HR" | "RS" | "BA" | "SI"
        | "SK" | "EE" | "LV" | "LT" | "IS" | "MT" | "LU" | "CH" | "UA" => "EU",
        "MA" | "DZ" | "TN" | "EG" | "TR" | "IR" | "SA" | "AE" | "LB" | "IQ" | "JO" | "SY"
        | "KW" | "QA" | "BH" | "OM" | "YE" | "PS" | "IL" | "LY" | "SD" | "CN" | "JP" | "KR"
        | "TW" | "HK" | "MO" | "MN" | "IN" | "PK" | "BD" | "LK" | "NP" | "TH" | "VN" | "ID"
        | "PH" | "MY" | "SG" | "KH" | "LA" | "MM" | "BN" | "RU" => "AS",
        "NG" | "GH" | "SN" | "ET" | "KE" | "ZA" | "CM" | "TZ" | "UG" | "RW" | "ML" | "CI"
        | "CD" | "MZ" | "AO" | "ZW" | "NA" | "BW" => "AF",
        "AU" | "NZ" | "TL" => "OC",
        _ => "??",
    }
}

#[cfg(test)]
mod tests {
    use super::{continent_of, SafetyVerdict, SCHEMA_VERSION};

    #[test]
    fn verdict_codes_are_the_payload_contract() {
        assert_eq!(SafetyVerdict::NoDisponible.code(), 0);
        assert_eq!(SafetyVerdict::Safe.code(), 1);
        assert_eq!(SafetyVerdict::Caution.code(), 2);
        assert_eq!(SafetyVerdict::Unsafe.code(), 3);
        assert_eq!(SafetyVerdict::default(), SafetyVerdict::NoDisponible);
    }

    #[test]
    fn continents_are_known_for_documented_countries() {
        assert_eq!(continent_of("MX"), "NA");
        assert_eq!(continent_of("pe"), "SA");
        assert_eq!(continent_of("NG"), "AF");
        assert_eq!(continent_of("ES"), "EU");
        assert_eq!(continent_of("JP"), "AS");
        assert_eq!(continent_of("ZZ"), "??");
    }

    #[test]
    fn schema_version_is_pinned() {
        assert_eq!(SCHEMA_VERSION, "3.0.0");
    }
}
