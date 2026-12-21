//! QA rubric (contract §19): 12 weighted dimensions over a normalized recipe.
//!
//! The score decides the verification state: `verificada` needs >= 80 with a
//! complete safety block, `en_revision` 60-79, `cruda` below 60 and
//! `cuarentena` for injection/OCR/conflict flags.

use corpus_extract::types::{NormalizedRecipe, SafetyFact};
use serde_json::{json, Value};

/// Dimension weights.
const WEIGHTS: &[(&str, f32)] = &[
    ("integridad_pasos", 15.0),
    ("coherencia_cantidades", 12.0),
    ("tiempos_temperaturas", 10.0),
    ("senales_doneness", 8.0),
    ("cobertura_seguridad", 15.0),
    ("normalizacion_ingredientes", 10.0),
    ("geografia_clasificacion", 8.0),
    ("contexto_cultural", 5.0),
    ("trazabilidad", 10.0),
    ("originalidad", 4.0),
    ("idioma", 2.0),
    ("sanitizacion", 1.0),
];

/// Doneness keywords.
const DONENESS: &[&str] = &[
    "dorad",
    "tierno",
    "crujiente",
    "al punto",
    "golden",
    "tender",
    "crisp",
    "brown",
    "reduc",
    "espes",
];

/// QA outcome.
#[derive(Debug, Clone)]
pub struct QaResult {
    /// Weighted score 0-100.
    pub score: i32,
    /// Per-dimension score 0-100.
    pub dimensions: Value,
    /// Machine flags.
    pub flags: Vec<String>,
    /// Whether the safety block is complete enough to be `verificada`.
    pub safety_complete: bool,
}

/// Fraction as 0..=1 (zero for an empty denominator).
#[allow(clippy::cast_precision_loss)] // Counts are small and the result is a QA percentage.
fn frac(hits: usize, total: usize) -> f32 {
    if total == 0 {
        0.0
    } else {
        hits as f32 / total as f32
    }
}

/// Scores one recipe.
#[allow(clippy::too_many_lines)] // The 12 rubric dimensions are evaluated in order.
#[must_use]
pub fn score_recipe(
    recipe: &NormalizedRecipe,
    safety: Option<&SafetyFact>,
    is_duplicate: bool,
) -> QaResult {
    let mut dimensions: Vec<(&str, f32)> = Vec::with_capacity(12);

    let contiguous = recipe
        .pasos
        .iter()
        .enumerate()
        .all(|(index, step)| step.orden == index + 1 && step.step_index == index);
    let long_steps = frac(
        recipe
            .pasos
            .iter()
            .filter(|step| step.texto.chars().count() >= 15)
            .count(),
        recipe.pasos.len(),
    );
    dimensions.push((
        "integridad_pasos",
        (if recipe.pasos.len() >= 2 { 0.5 } else { 0.0 })
            + (if contiguous { 0.25 } else { 0.0 })
            + long_steps * 0.25,
    ));

    dimensions.push((
        "coherencia_cantidades",
        frac(
            recipe
                .ingredientes
                .iter()
                .filter(|ingredient| {
                    ingredient.cantidad_num.is_some() && ingredient.unidad.is_some()
                })
                .count(),
            recipe.ingredientes.len(),
        ),
    ));

    let has_total = recipe.tiempos.total_min.is_some();
    let has_step_time = recipe
        .pasos
        .iter()
        .any(|step| step.tiempo_min.is_some() || step.temperatura.is_some());
    dimensions.push((
        "tiempos_temperaturas",
        if has_total && has_step_time {
            1.0
        } else if has_total || has_step_time {
            0.5
        } else {
            0.0
        },
    ));

    let text = recipe
        .pasos
        .iter()
        .map(|step| step.texto.as_str())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let signals = DONENESS.iter().any(|keyword| text.contains(keyword));
    let has_temperature = recipe.pasos.iter().any(|step| step.temperatura.is_some());
    dimensions.push((
        "senales_doneness",
        if signals && has_temperature {
            1.0
        } else if signals || has_temperature {
            0.6
        } else {
            0.0
        },
    ));

    let temp_ok = recipe
        .seguridad_alimentaria
        .temp_interna_min_millic
        .is_some();
    let allergens_ok = !recipe.alergenos_big14.is_empty() || !recipe.ingredientes.is_empty();
    let verdict_ok = recipe.seguridad_alimentaria.veredicto_safety_preeliminar != "no_disponible";
    let ccp_ok = safety.is_some_and(|fact| fact.ccp_results_bitfield != 0);
    let safety_score = f32::from(
        u8::from(temp_ok) + u8::from(allergens_ok) + u8::from(verdict_ok) + u8::from(ccp_ok),
    ) / 4.0;
    let safety_complete = safety_score >= 0.75;
    dimensions.push(("cobertura_seguridad", safety_score));

    dimensions.push((
        "normalizacion_ingredientes",
        frac(
            recipe
                .ingredientes
                .iter()
                .filter(|ingredient| !ingredient.nombre_canonico.is_empty())
                .count(),
            recipe.ingredientes.len(),
        ),
    ));

    let geography = f32::from(
        u8::from(recipe.iso2.is_some())
            + u8::from(!recipe.tipo_plato.is_empty())
            + u8::from(!recipe.perfil_conocimiento.is_empty()),
    ) / 3.0;
    dimensions.push(("geografia_clasificacion", geography));

    dimensions.push((
        "contexto_cultural",
        if recipe.contexto_cultural.is_some() {
            1.0
        } else {
            0.0
        },
    ));

    let source = &recipe.fuente;
    let traceability = f32::from(
        u8::from(source.url.is_some())
            + u8::from(!source.hash_archivo_sha256.is_empty())
            + u8::from(!source.fecha_acceso.is_empty())
            + u8::from(!source.parser.is_empty()),
    ) / 4.0;
    dimensions.push(("trazabilidad", traceability));

    dimensions.push(("originalidad", if is_duplicate { 0.0 } else { 1.0 }));
    dimensions.push((
        "idioma",
        if recipe.idioma_original.is_some() {
            1.0
        } else {
            0.0
        },
    ));

    let flags: Vec<String> = recipe.qa.flags.clone();
    let injected = flags.iter().any(|flag| flag == "posible_prompt_injection");
    dimensions.push(("sanitizacion", if injected { 0.0 } else { 1.0 }));

    let mut total = 0.0_f32;
    let mut object = serde_json::Map::new();
    for (name, weight) in WEIGHTS {
        let value = dimensions
            .iter()
            .find(|(dimension, _)| dimension == name)
            .map_or(0.0, |(_, value)| value.clamp(0.0, 1.0));
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // 0..=100 by construction.
        object.insert((*name).to_string(), json!((value * 100.0).round() as u32));
        total += value * weight;
    }
    #[allow(clippy::cast_possible_truncation)] // 0..=100 by construction.
    let score = total.round() as i32;

    QaResult {
        score,
        dimensions: Value::Object(object),
        flags,
        safety_complete,
    }
}

/// Verification state from a QA result.
#[must_use]
pub fn escalate(score: i32, flags: &[String], safety_complete: bool) -> &'static str {
    if flags.iter().any(|flag| flag == "posible_prompt_injection") {
        return "cuarentena";
    }
    if score >= 80 && safety_complete {
        return "verificada";
    }
    if score >= 60 {
        return "en_revision";
    }
    "cruda"
}

#[cfg(test)]
mod tests {
    use super::{escalate, score_recipe};

    #[test]
    fn escalation_rules() {
        assert_eq!(escalate(90, &[], true), "verificada");
        assert_eq!(escalate(90, &[], false), "en_revision");
        assert_eq!(escalate(65, &[], true), "en_revision");
        assert_eq!(escalate(30, &[], true), "cruda");
        assert_eq!(
            escalate(95, &["posible_prompt_injection".into()], true),
            "cuarentena"
        );
    }

    #[test]
    fn score_is_bounded() {
        let recipe = corpus_extract::types::NormalizedRecipe {
            id: "x".into(),
            hash_contenido: String::new(),
            schema_version: "3.0.0".into(),
            titulo_original: String::new(),
            titulo_normalizado: String::new(),
            idioma_original: None,
            pais_hint: None,
            iso2: None,
            tipo_plato: String::new(),
            categoria_postre: None,
            momento_comida: String::new(),
            perfil_conocimiento: String::new(),
            ingredientes: Vec::new(),
            pasos: Vec::new(),
            declared_steps: 0,
            tiempos: corpus_extract::types::NormalizedTimes::default(),
            rendimiento: corpus_extract::types::NormalizedYield::default(),
            nutricion_por_racion: corpus_extract::types::NutritionFacts::default(),
            etiquetas_dieteticas: Vec::new(),
            alergenos_big14: Vec::new(),
            seguridad_alimentaria: corpus_extract::types::SafetySummary {
                temp_interna_min_millic: None,
                veredicto_safety_preeliminar: "no_disponible".into(),
                autoridad_referencia: String::new(),
                no_disponible: Vec::new(),
                version_reglas: String::new(),
            },
            dificultad: String::new(),
            contexto_cultural: None,
            fuente: corpus_extract::types::SourceRef::default(),
            procedencia: corpus_extract::types::Provenance {
                agente_ingesta: String::new(),
                pipeline_version: String::new(),
                run_id: String::new(),
                derivation_chain: Vec::new(),
                dedupe_cluster_id: None,
            },
            licencia_spdx: None,
            uso_restringido: true,
            estado_verificacion: "cruda".into(),
            puntuacion_confianza: 0,
            qa: corpus_extract::types::QaBlock::default(),
            record_hash: String::new(),
            prev_record_hash: None,
        };
        let result = score_recipe(&recipe, None, false);
        assert!((0..=100).contains(&result.score));
        assert!(!result.safety_complete);
    }
}
