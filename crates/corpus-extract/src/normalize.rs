//! F5 normalization pipeline: raw recipe -> normalized record -> safety fact
//! -> attestation seed.
//!
//! Quantities go through the real `sazn-core` bridge (exact rationals, no
//! floats); the chained `record_hash` makes the batch verifiable (K18).

use chrono::Utc;
use serde_json::json;

use crate::canonical::{canonical_sha256_hex, sha256_hex};
use crate::core_bridge::{
    convert_to_base, detect_temperature, detect_time_minutes, normalize_text, parse_ingredient_line,
};
use crate::error::CorpusResult;
use crate::safety::{
    allergen_mask, allergens_from, ccp_bitfield, preliminary_verdict, protein_temp, risk_flags,
    risk_vectors, vulnerable_bitfield, vulnerable_risk,
};
use crate::types::{
    NormalizedIngredient, NormalizedRecipe, NormalizedStep, NormalizedTemperature, NormalizedTimes,
    NormalizedYield, NutritionFacts, Provenance, QaBlock, SafetyFact, SafetySummary, SafetyVerdict,
    SourceRef, StageSeed, PIPELINE_VERSION, SAFETY_RULES_VERSION, SCHEMA_VERSION,
};

/// Per-run context of the extraction.
#[derive(Debug, Clone)]
pub struct ExtractContext {
    /// Orchestrator run id.
    pub run_id: String,
    /// Optional regional variant (`latam`, `eu`, ...).
    pub region: Option<String>,
    /// SPDX license of the source.
    pub licencia_spdx: Option<String>,
    /// Whether the source is restricted.
    pub uso_restringido: bool,
    /// Canonical source URL.
    pub source_url: Option<String>,
    /// Epoch seconds of the fetch.
    pub fetched_at_epoch_s: i64,
    /// SHA-256 of the source artifact.
    pub content_sha256: String,
    /// Source tier (A-E).
    pub tier: String,
}

/// Normalizes one raw recipe.
#[must_use]
#[allow(clippy::too_many_lines)] // One assembly of the schema-mandated record; splitting it would hide field provenance.
pub fn normalize_one(
    raw: &crate::types::RawRecipe,
    ctx: &ExtractContext,
    prev_hash: Option<&str>,
) -> NormalizedRecipe {
    let titulo_normalizado = normalize_text(&raw.titulo);

    let ingredientes: Vec<NormalizedIngredient> = raw
        .ingredientes
        .iter()
        .enumerate()
        .map(|(index, line)| normalize_ingredient(index + 1, line))
        .collect();

    let pasos: Vec<NormalizedStep> = raw
        .pasos
        .iter()
        .enumerate()
        .map(|(index, text)| normalize_step(index, text, raw.confianza_bp))
        .collect();

    let mut alergenos: Vec<String> = ingredientes
        .iter()
        .flat_map(|ing| ing.alergenos.clone())
        .collect();
    alergenos.sort();
    alergenos.dedup();

    let all_lines: Vec<String> = raw.ingredientes.clone();
    let temp = protein_temp(&all_lines);
    let temp_c = temp.map_or(74, |(value, _)| value);
    let authority = temp.map_or("USDA FSIS (heredado)", |(_, source)| source);
    let total_min = pasos
        .iter()
        .filter_map(|step| step.tiempo_min)
        .try_fold(0_u32, u32::checked_add);

    let mut recipe = NormalizedRecipe {
        id: String::new(),
        hash_contenido: String::new(),
        schema_version: SCHEMA_VERSION.to_string(),
        titulo_original: raw.titulo.clone(),
        titulo_normalizado,
        idioma_original: raw.lang.clone(),
        pais_hint: raw.iso2.clone(),
        iso2: raw.iso2.clone(),
        tipo_plato: "comida_casera_diaria".to_string(),
        categoria_postre: None,
        momento_comida: "comida".to_string(),
        perfil_conocimiento: "regional_conocido".to_string(),
        ingredientes,
        pasos,
        declared_steps: raw.pasos.len(),
        tiempos: NormalizedTimes {
            prep_min: None,
            coccion_min: None,
            reposo_min: None,
            total_min,
            literal: String::new(),
        },
        rendimiento: NormalizedYield::default(),
        nutricion_por_racion: NutritionFacts::default(),
        etiquetas_dieteticas: Vec::new(),
        alergenos_big14: alergenos,
        seguridad_alimentaria: SafetySummary {
            temp_interna_min_millic: Some(i64::from(temp_c) * 1_000),
            veredicto_safety_preeliminar: preliminary_verdict().as_str().to_string(),
            autoridad_referencia: authority.to_string(),
            no_disponible: vec![
                "conservacion".to_string(),
                "recalentamiento".to_string(),
                "nutricion".to_string(),
            ],
            version_reglas: SAFETY_RULES_VERSION.to_string(),
        },
        dificultad: "media".to_string(),
        contexto_cultural: None,
        fuente: SourceRef {
            tipo: "dataset".to_string(),
            nombre: raw.source_id.clone(),
            url: raw.link.clone().or_else(|| ctx.source_url.clone()),
            pagina_o_id_externo: Some(raw.external_id.clone()),
            fecha_acceso: Utc::now().format("%Y-%m-%d").to_string(),
            hash_archivo_sha256: ctx.content_sha256.clone(),
            content_sha256: ctx.content_sha256.clone(),
            fetched_at_epoch_s: ctx.fetched_at_epoch_s,
            parser: format!("corpus-extract/{PIPELINE_VERSION}"),
            tier: ctx.tier.clone(),
            confianza_fuente: "media".to_string(),
        },
        procedencia: Provenance {
            agente_ingesta: "SAZN-CORPUS-CRAWLER/3.0".to_string(),
            pipeline_version: PIPELINE_VERSION.to_string(),
            run_id: ctx.run_id.clone(),
            derivation_chain: vec![
                "fuente_original".to_string(),
                "extraccion".to_string(),
                "normalizacion".to_string(),
            ],
            dedupe_cluster_id: None,
        },
        licencia_spdx: ctx.licencia_spdx.clone(),
        uso_restringido: ctx.uso_restringido,
        estado_verificacion: "cruda".to_string(),
        puntuacion_confianza: i32::from(raw.confianza_bp.checked_div(100).unwrap_or(0)),
        qa: QaBlock {
            score: None,
            dimensiones: None,
            flags: raw.flags.clone(),
            confianza_parseo_bp: raw.confianza_bp,
        },
        record_hash: String::new(),
        prev_record_hash: prev_hash.map(str::to_string),
    };
    recipe.id = deterministic_id(&recipe);
    recipe.hash_contenido = content_hash(&recipe).unwrap_or_default();
    recipe.record_hash = record_hash_of(&recipe).unwrap_or_default();
    recipe
}

/// Normalizes a whole batch, chaining record hashes.
#[must_use]
pub fn normalize_batch(
    raw: &[crate::types::RawRecipe],
    ctx: &ExtractContext,
) -> Vec<NormalizedRecipe> {
    let mut out = Vec::with_capacity(raw.len());
    let mut previous: Option<String> = None;
    for item in raw {
        let recipe = normalize_one(item, ctx, previous.as_deref());
        previous = Some(recipe.record_hash.clone());
        out.push(recipe);
    }
    out
}

/// One ingredient line.
fn normalize_ingredient(order: usize, line: &str) -> NormalizedIngredient {
    let parsed = parse_ingredient_line(line);
    let (amount, base) = match (parsed.cantidad, parsed.unidad) {
        (Some(value), Some(unit)) => match convert_to_base(value, unit) {
            Some((converted, label)) => (Some(converted), Some(label)),
            None => (Some(value), None),
        },
        (Some(value), None) => (Some(value), None),
        (None, _) => (None, None),
    };
    let allergens = allergens_from(&[line.to_string()]);
    let system = parsed
        .unidad
        .map_or_else(|| "desconocido".to_string(), |_| "imperial".to_string());
    NormalizedIngredient {
        orden: order,
        nombre_original: line.to_string(),
        nombre_canonico: parsed.nombre.clone(),
        cantidad_num: amount.map(sazn_core::quantity::Quantity::num),
        cantidad_den: amount.map(sazn_core::quantity::Quantity::den),
        cantidad_mg: amount.map(sazn_core::quantity::Quantity::milli),
        unidad: base.map(str::to_string),
        cantidad_original: parsed.cantidad_original,
        unidad_original: parsed.unidad_original,
        sistema_original: system,
        fuente_conversion: "sazn-core::units::Unit::convert".to_string(),
        confianza_mapeo_bp: if amount.is_some() { 9_000 } else { 5_000 },
        alergenos: allergens,
        grupo: classify_group(line),
        es_opcional: {
            let lower = line.to_lowercase();
            lower.contains("opcional") || lower.contains("optional")
        },
    }
}

/// One step.
fn normalize_step(index: usize, text: &str, confidence_bp: u16) -> NormalizedStep {
    let temperatura = detect_temperature(text).map(|(decic, literal)| NormalizedTemperature {
        valor_decic: decic,
        unidad: "C".to_string(),
        tipo: classify_temperature_kind(&literal),
        millic: i64::from(decic) * 100,
        literal,
    });
    NormalizedStep {
        orden: index + 1,
        step_index: index,
        es_obligatorio: true,
        texto: text.to_string(),
        tecnica: classify_technique(text).to_string(),
        tiempo_min: detect_time_minutes(text),
        temperatura,
        senales_sensoriales: sensory_signals(text),
        punto_critico_seguridad: None,
        confianza_bp: confidence_bp,
    }
}

/// Functional group of an ingredient.
fn classify_group(line: &str) -> String {
    let lower = line.to_lowercase();
    if lower.contains("aceite")
        || lower.contains("oil")
        || lower.contains("manteca")
        || lower.contains("butter")
    {
        return "base".to_string();
    }
    if lower.contains("sal")
        || lower.contains("pimienta")
        || lower.contains("azucar")
        || lower.contains("azúcar")
        || lower.contains("sugar")
    {
        return "aderezo".to_string();
    }
    if lower.contains("harina")
        || lower.contains("flour")
        || lower.contains("almidon")
        || lower.contains("almidón")
        || lower.contains("starch")
    {
        return "masa".to_string();
    }
    "principal".to_string()
}

/// Closed technique enum literal, `otro` when unknown.
fn classify_technique(step: &str) -> &'static str {
    let lower = step.to_lowercase();
    let table: &[(&str, &str)] = &[
        ("sofreir", "sofreir"),
        ("sofreír", "sofreir"),
        ("sauté", "saltear"),
        ("saltear", "saltear"),
        ("hervir", "hervir"),
        ("boil", "hervir"),
        ("hornear", "hornear"),
        ("horno", "hornear"),
        ("asar", "asar"),
        ("grill", "asar"),
        ("freír", "fritura_profunda"),
        ("freir", "fritura_profunda"),
        ("fry", "fritura_profunda"),
        ("fermentar", "fermentar"),
        ("marinar", "marinar"),
        ("vapor", "vapor"),
        ("steam", "vapor"),
        ("estofar", "estofar"),
        ("guiso", "estofar"),
        ("envolver", "envolver"),
        ("batir", "batir"),
        ("amasar", "amasar"),
    ];
    for (key, value) in table {
        if lower.contains(key) {
            return value;
        }
    }
    "otro"
}

/// Temperature kind heuristic.
fn classify_temperature_kind(literal: &str) -> String {
    let lower = literal.to_lowercase();
    if lower.contains("horno") || lower.contains("oven") {
        "horno".to_string()
    } else if lower.contains("freid") || lower.contains("oil") {
        "fritura".to_string()
    } else if lower.contains("interno") || lower.contains("interna") {
        "internacarne".to_string()
    } else {
        "ambiente".to_string()
    }
}

/// Sensorial doneness signals in a step.
fn sensory_signals(step: &str) -> Vec<String> {
    let lower = step.to_lowercase();
    let table: &[(&str, &str)] = &[
        ("dorad", "dorado"),
        ("golden", "dorado"),
        ("brown", "dorado"),
        ("crujiente", "crujiente"),
        ("crispy", "crujiente"),
        ("tierno", "suave"),
        ("tender", "suave"),
        ("aroma", "aroma"),
        ("fragrant", "aroma"),
        ("espes", "espeso"),
        ("thick", "espeso"),
    ];
    let mut out: Vec<String> = table
        .iter()
        .filter(|(key, _)| lower.contains(key))
        .map(|(_, value)| (*value).to_string())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Deterministic id of a recipe: sha256 of its identity fields, 32 hex chars.
fn deterministic_id(recipe: &NormalizedRecipe) -> String {
    let identity = json!({
        "titulo": recipe.titulo_normalizado,
        "fuente": recipe.fuente.nombre,
        "id_externo": recipe.fuente.pagina_o_id_externo,
    });
    canonical_sha256_hex(&identity)
        .unwrap_or_default()
        .chars()
        .take(32)
        .collect()
}

/// Content hash: canonical recipe without RAG/attestation fields.
fn content_hash(recipe: &NormalizedRecipe) -> CorpusResult<String> {
    let value = json!({
        "titulo": recipe.titulo_normalizado,
        "ingredientes": recipe.ingredientes,
        "pasos": recipe.pasos,
        "seguridad_alimentaria": recipe.seguridad_alimentaria,
        "alergenos_big14": recipe.alergenos_big14,
    });
    canonical_sha256_hex(&value)
}

/// Chained record hash (K18): canonical hash of the documented hashable view.
///
/// # Errors
///
/// Propagates canonicalization errors.
pub fn record_hash_of(recipe: &NormalizedRecipe) -> CorpusResult<String> {
    canonical_sha256_hex(&hashable(recipe))
}

/// The exact view covered by [`NormalizedRecipe::record_hash`].
fn hashable(recipe: &NormalizedRecipe) -> serde_json::Value {
    json!({
        "id": recipe.id,
        "hash_contenido": recipe.hash_contenido,
        "titulo_normalizado": recipe.titulo_normalizado,
        "ingredientes": recipe.ingredientes,
        "pasos": recipe.pasos,
        "seguridad_alimentaria": recipe.seguridad_alimentaria,
        "fuente": recipe.fuente,
        "licencia_spdx": recipe.licencia_spdx,
        "uso_restringido": recipe.uso_restringido,
    })
}

/// Verifies the chained record hashes of a batch (K18).
#[must_use]
pub fn verify_chain(recipes: &[NormalizedRecipe]) -> bool {
    let mut previous: Option<String> = None;
    for recipe in recipes {
        let Ok(expected) = record_hash_of(recipe) else {
            return false;
        };
        if recipe.record_hash != expected {
            return false;
        }
        if recipe.prev_record_hash != previous {
            return false;
        }
        previous = Some(recipe.record_hash.clone());
    }
    true
}

/// Builds the safety fact of a normalized recipe.
#[must_use]
pub fn safety_fact(recipe: &NormalizedRecipe) -> SafetyFact {
    let lines: Vec<String> = recipe
        .ingredientes
        .iter()
        .map(|ing| ing.nombre_original.clone())
        .collect();
    let steps_text = recipe
        .pasos
        .iter()
        .map(|step| step.texto.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let vectors = risk_vectors(&lines, &steps_text);
    let temp = protein_temp(&lines);
    let temp_c = temp.map_or(74, |(value, _)| value);
    let authority = temp.map_or("USDA FSIS (heredado)", |(_, source)| source);
    let alergenos = recipe.alergenos_big14.clone();
    SafetyFact {
        recipe_id: recipe.id.clone(),
        recipe_ref_sha256: recipe.hash_contenido.clone(),
        allergen_flags_bitfield: allergen_mask(&alergenos),
        temp_interna_min_c: temp_c,
        temp_interna_min_millic: i64::from(temp_c) * 1_000,
        ccp_results_bitfield: ccp_bitfield(recipe),
        vulnerable_group_flags_bitfield: vulnerable_bitfield(&vectors),
        verdict: preliminary_verdict(),
        risk_flags: risk_flags(&vectors),
        authority: authority.to_string(),
        version_reglas: SAFETY_RULES_VERSION.to_string(),
        alergenos_contains: alergenos,
        alergenos_may_contain: Vec::new(),
        riesgo_vulnerable: vulnerable_risk(&vectors),
        vectores_riesgo: vectors,
    }
}

/// Attestation seed of a normalized recipe.
#[must_use]
pub fn stage_seed(recipe: &NormalizedRecipe, fact: &SafetyFact) -> StageSeed {
    StageSeed {
        recipe_ref_sha256: recipe.hash_contenido.clone(),
        temp_interna_min_c: fact.temp_interna_min_c,
        ccp_results_bitfield: fact.ccp_results_bitfield,
        allergen_flags_bitfield: fact.allergen_flags_bitfield,
        vulnerable_group_flags_bitfield: fact.vulnerable_group_flags_bitfield,
        verdict: SafetyVerdict::from_str_lossy(fact.verdict.as_str()),
    }
}

/// SHA-256 of a text, for provenance.
#[must_use]
pub fn text_sha256(text: &str) -> String {
    sha256_hex(text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::{normalize_batch, safety_fact, stage_seed, verify_chain, ExtractContext};
    use crate::types::RawRecipe;

    fn ctx() -> ExtractContext {
        ExtractContext {
            run_id: "run-test".into(),
            region: Some("latam".into()),
            licencia_spdx: Some("CC-BY-SA-4.0".into()),
            uso_restringido: false,
            source_url: Some("https://www.gutenberg.org/ebooks/24407".into()),
            fetched_at_epoch_s: 1_766_188_800,
            content_sha256: "e".repeat(64),
            tier: "B".into(),
        }
    }

    fn raw(id: &str, title: &str) -> RawRecipe {
        RawRecipe {
            source_id: "gutenberg-24407".into(),
            external_id: id.into(),
            titulo: title.into(),
            iso2: Some("IT".into()),
            lang: Some("en".into()),
            ingredientes: vec!["2 tazas de harina".into(), "3 huevos".into()],
            pasos: vec![
                "Mezclar la harina con los huevos durante 5 minutos.".into(),
                "Hornear a 180 °C unos 25 minutos.".into(),
            ],
            link: Some("https://www.gutenberg.org/ebooks/24407".into()),
            confianza_bp: 8_000,
            flags: Vec::new(),
        }
    }

    #[test]
    fn batch_is_chained_and_verifiable() {
        let batch = normalize_batch(&[raw("a", "Torta"), raw("b", "Otra torta")], &ctx());
        assert_eq!(batch.len(), 2);
        assert!(verify_chain(&batch));
        assert_eq!(batch.first().and_then(|r| r.prev_record_hash.clone()), None);
        assert!(batch
            .get(1)
            .and_then(|r| r.prev_record_hash.clone())
            .is_some());
    }

    #[test]
    fn quantities_are_integers() {
        let batch = normalize_batch(&[raw("a", "Torta")], &ctx());
        let first = batch.first().unwrap_or_else(|| unreachable!());
        let ing = first.ingredientes.first().unwrap_or_else(|| unreachable!());
        assert_eq!(ing.unidad.as_deref(), Some("ml"));
        assert_eq!(ing.cantidad_mg, Some(480_000));
        assert!(ing.cantidad_num.is_some());
    }

    #[test]
    fn safety_facts_are_conservative() {
        let batch = normalize_batch(&[raw("a", "Torta")], &ctx());
        let fact = safety_fact(batch.first().unwrap_or_else(|| unreachable!()));
        assert_eq!(fact.verdict.as_str(), "CAUTION");
        assert_ne!(fact.allergen_flags_bitfield & 1, 0); // gluten
        let seed = stage_seed(batch.first().unwrap_or_else(|| unreachable!()), &fact);
        assert_eq!(seed.recipe_ref_sha256, fact.recipe_ref_sha256);
    }
}
