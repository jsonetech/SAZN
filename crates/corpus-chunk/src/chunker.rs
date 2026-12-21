//! Chunk generation with mandatory metadata and provenance.

// Text chunks are assembled by appending formatted blocks; readability wins over
// the allocation saved by write!().
#![allow(clippy::format_push_string)]

use corpus_extract::canonical::sha256_hex;
use corpus_extract::types::{continent_of, NormalizedRecipe, SafetyFact};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Mandatory metadata keys of every chunk (contract §18.2 + staging needs).
pub const MANDATORY: &[&str] = &[
    "recipe_id",
    "chunk_kind",
    "chunk_ord",
    "pais",
    "iso2",
    "region",
    "continente",
    "idioma",
    "tipo_plato",
    "categoria_postre",
    "momento_comida",
    "perfil_conocimiento",
    "alergenos",
    "etiquetas_dieteticas",
    "tiempo_total_min",
    "dificultad",
    "licencia_spdx",
    "uso_restringido",
    "estado_verificacion",
    "puntuacion_confianza",
    "safety_veredicto",
    "allergen_flags",
    "provenance",
];

/// Mandatory fields of the provenance block (contract extension E2).
pub const PROVENANCE_FIELDS: &[&str] = &[
    "source_url",
    "fetched_at_epoch_s",
    "content_sha256",
    "extractor_version",
    "dedupe_cluster_id",
];

/// Token budget of a step block.
const STEP_BUDGET: usize = 400;
/// Token overlap between step blocks.
const STEP_OVERLAP: usize = 64;

/// Chunk kinds of the contract (§18.1), all nine kept in the closed enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChunkKind {
    /// Title, country, type, yield and times.
    Resumen,
    /// Normalized and original ingredient list.
    Ingredientes,
    /// Step block with CCP and temperatures.
    Pasos,
    /// Food-safety block.
    Seguridad,
    /// Nutrition per serving.
    Nutricion,
    /// History, culture, service etiquette.
    Contexto,
    /// Variants and international equivalences.
    Variaciones,
    /// Validated substitutions.
    Sustituciones,
    /// Derived questions, only with a source.
    Faq,
}

impl ChunkKind {
    /// Literal used in metadata.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Resumen => "resumen",
            Self::Ingredientes => "ingredientes",
            Self::Pasos => "pasos",
            Self::Seguridad => "seguridad",
            Self::Nutricion => "nutricion",
            Self::Contexto => "contexto",
            Self::Variaciones => "variaciones",
            Self::Sustituciones => "sustituciones",
            Self::Faq => "faq",
        }
    }
}

/// One RAG chunk ready for embedding and indexing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chunk {
    /// Content-addressed chunk id.
    pub id: String,
    /// Parent recipe id.
    pub recipe_id: String,
    /// Chunk kind literal.
    pub kind: String,
    /// Order inside the kind.
    pub ord: usize,
    /// Chunk text (untrusted data).
    pub text: String,
    /// Estimated tokens.
    pub tokens: usize,
    /// SHA-256 of `text`.
    pub text_sha256: String,
    /// Hard-filter metadata.
    pub metadata: Value,
}

/// Estimated tokens: roughly four characters per token.
#[must_use]
pub fn est_tokens(text: &str) -> usize {
    (text.chars().count() + 3).checked_div(4).unwrap_or(0)
}

/// Allergen bitmask from canonical names (same layout as the payload).
#[must_use]
pub fn flags_from_names(names: &[String]) -> i64 {
    let mut bits: u32 = 0;
    for name in names {
        if let Some(bit) = corpus_extract::safety::allergen_bit(name) {
            bits |= bit;
        }
    }
    i64::from(bits)
}

/// Missing mandatory metadata keys.
#[must_use]
pub fn mandatory_missing(metadata: &Value) -> Vec<&'static str> {
    let Some(object) = metadata.as_object() else {
        return MANDATORY.to_vec();
    };
    MANDATORY
        .iter()
        .copied()
        .filter(|key| !object.contains_key(*key))
        .collect()
}

/// Missing provenance fields.
#[must_use]
pub fn provenance_missing(metadata: &Value) -> Vec<&'static str> {
    let Some(provenance) = metadata.get("provenance").and_then(Value::as_object) else {
        return PROVENANCE_FIELDS.to_vec();
    };
    PROVENANCE_FIELDS
        .iter()
        .copied()
        .filter(|field| provenance.get(*field).is_none_or(Value::is_null))
        .collect()
}

/// Base metadata shared by every chunk of a recipe.
fn base_metadata(
    recipe: &NormalizedRecipe,
    safety: Option<&SafetyFact>,
    cluster_id: &str,
) -> Value {
    let allergens = recipe.alergenos_big14.clone();
    json!({
        "recipe_id": recipe.id,
        "titulo": recipe.titulo_normalizado,
        "pais": recipe.iso2,
        "iso2": recipe.iso2,
        "region": Value::Null,
        "continente": recipe.iso2.as_deref().map_or("??", continent_of),
        "idioma": recipe.idioma_original,
        "tipo_plato": recipe.tipo_plato,
        "categoria_postre": recipe.categoria_postre,
        "momento_comida": recipe.momento_comida,
        "perfil_conocimiento": recipe.perfil_conocimiento,
        "alergenos": allergens,
        "allergen_flags": flags_from_names(&allergens),
        "etiquetas_dieteticas": recipe.etiquetas_dieteticas,
        "tiempo_total_min": recipe.tiempos.total_min,
        "dificultad": recipe.dificultad,
        "licencia_spdx": recipe.licencia_spdx,
        "uso_restringido": recipe.uso_restringido,
        "estado_verificacion": recipe.estado_verificacion,
        "puntuacion_confianza": recipe.puntuacion_confianza,
        "safety_veredicto": safety.map_or(recipe.seguridad_alimentaria.veredicto_safety_preeliminar.as_str(), |fact| fact.verdict.as_str()),
        "has_validated_substitutes": false,
        "has_contexto_cultural": recipe.contexto_cultural.is_some(),
        "provenance": {
            "source_url": recipe.fuente.url,
            "fetched_at_epoch_s": recipe.fuente.fetched_at_epoch_s,
            "content_sha256": recipe.fuente.content_sha256,
            "extractor_version": format!("corpus-extract/{}", corpus_extract::types::PIPELINE_VERSION),
            "dedupe_cluster_id": cluster_id,
        }
    })
}

/// Generates every chunk of a recipe.
#[must_use]
pub fn chunk_recipe(
    recipe: &NormalizedRecipe,
    safety: Option<&SafetyFact>,
    cluster_id: &str,
) -> Vec<Chunk> {
    let base = base_metadata(recipe, safety, cluster_id);
    let mut out: Vec<Chunk> = Vec::new();

    push(
        &mut out,
        recipe,
        ChunkKind::Resumen,
        0,
        resumen_text(recipe),
        base.clone(),
    );
    push(
        &mut out,
        recipe,
        ChunkKind::Ingredientes,
        0,
        ingredientes_text(recipe),
        base.clone(),
    );

    for (ord, block) in step_blocks(recipe).into_iter().enumerate() {
        push(&mut out, recipe, ChunkKind::Pasos, ord, block, base.clone());
    }

    if let Some(fact) = safety {
        push(
            &mut out,
            recipe,
            ChunkKind::Seguridad,
            0,
            seguridad_text(recipe, fact),
            base.clone(),
        );
    }
    if recipe.nutricion_por_racion.fuente_calculo != "no_disponible" {
        push(
            &mut out,
            recipe,
            ChunkKind::Nutricion,
            0,
            nutricion_text(recipe),
            base.clone(),
        );
    }
    if let Some(context) = &recipe.contexto_cultural {
        if !context.trim().is_empty() {
            push(
                &mut out,
                recipe,
                ChunkKind::Contexto,
                0,
                context.clone(),
                base,
            );
        }
    }
    out
}

/// Builds and appends one chunk.
fn push(
    out: &mut Vec<Chunk>,
    recipe: &NormalizedRecipe,
    kind: ChunkKind,
    ord: usize,
    text: String,
    base: Value,
) {
    if text.trim().is_empty() {
        return;
    }
    let mut metadata = base;
    if let Some(object) = metadata.as_object_mut() {
        object.insert("chunk_kind".to_string(), json!(kind.as_str()));
        object.insert("chunk_ord".to_string(), json!(ord));
    }

    let id = id_from(&format!("{}|{}|{}|{}", recipe.id, kind.as_str(), ord, text));
    out.push(Chunk {
        id,
        recipe_id: recipe.id.clone(),
        kind: kind.as_str().to_string(),
        ord,
        text_sha256: sha256_hex(text.as_bytes()),
        tokens: est_tokens(&text),
        text,
        metadata,
    });
}

/// Content-addressed chunk id shaped as a UUID string.
fn id_from(seed: &str) -> String {
    let hash = sha256_hex(seed.as_bytes());
    let part = |start: usize, end: usize| hash.get(start..end).unwrap_or("0").to_string();
    format!(
        "{}-{}-{}-{}-{}",
        part(0, 8),
        part(8, 12),
        part(12, 16),
        part(16, 20),
        part(20, 32)
    )
}

/// Summary chunk text.
fn resumen_text(recipe: &NormalizedRecipe) -> String {
    let mut text = String::new();
    text.push_str(&format!("{}\n", recipe.titulo_normalizado));
    if let Some(iso2) = &recipe.iso2 {
        text.push_str(&format!("País: {iso2} ({})\n", continent_of(iso2)));
    }
    text.push_str(&format!(
        "Tipo: {} · Momento: {} · Perfil: {}\n",
        recipe.tipo_plato, recipe.momento_comida, recipe.perfil_conocimiento
    ));
    if let Some(unit) = &recipe.rendimiento.unidad {
        text.push_str(&format!(
            "Rendimiento: {} {unit}\n",
            recipe.rendimiento.cantidad.unwrap_or(0)
        ));
    }
    if let Some(total) = recipe.tiempos.total_min {
        text.push_str(&format!("Tiempo total: {total} min\n"));
    }
    text
}

/// Ingredients chunk text.
fn ingredientes_text(recipe: &NormalizedRecipe) -> String {
    let mut text = format!("Ingredientes de {}:\n", recipe.titulo_normalizado);
    for ingredient in &recipe.ingredientes {
        let amount = match (ingredient.cantidad_num, ingredient.cantidad_den) {
            (Some(num), Some(1)) => num.to_string(),
            (Some(num), Some(den)) => format!("{num}/{den}"),
            _ => "(sin cantidad)".to_string(),
        };
        text.push_str(&format!(
            "{}. {} {} {}{}\n",
            ingredient.orden,
            amount,
            ingredient.unidad.clone().unwrap_or_default(),
            ingredient.nombre_canonico,
            if ingredient.es_opcional {
                " (opcional)"
            } else {
                ""
            }
        ));
    }
    text
}

/// Step blocks of at most [`STEP_BUDGET`] tokens with [`STEP_OVERLAP`] overlap.
fn step_blocks(recipe: &NormalizedRecipe) -> Vec<String> {
    let texts: Vec<String> = recipe
        .pasos
        .iter()
        .map(|step| {
            let temperature = step
                .temperatura
                .as_ref()
                .map(|temp| format!(" [{} °C]", temp.millic.checked_div(1_000).unwrap_or(0)))
                .unwrap_or_default();
            let time = step
                .tiempo_min
                .map(|minutes| format!(" ({minutes} min)"))
                .unwrap_or_default();
            format!("{}. {}{temperature}{time}", step.orden, step.texto)
        })
        .collect();

    let mut blocks = Vec::new();
    let mut start = 0_usize;
    while start < texts.len() {
        let mut end = start;
        let mut tokens = 0_usize;
        while end < texts.len() {
            let current = est_tokens(texts.get(end).map_or("", String::as_str));
            if tokens + current > STEP_BUDGET && end > start {
                break;
            }
            tokens += current;
            end += 1;
        }
        blocks.push(texts.get(start..end).unwrap_or_default().join("\n"));
        if end >= texts.len() {
            break;
        }
        // Back off for the overlap, but always advance.
        let mut back = end;
        let mut overlap = 0_usize;
        while back > start + 1 {
            let current = est_tokens(texts.get(back - 1).map_or("", String::as_str));
            if overlap + current > STEP_OVERLAP {
                break;
            }
            overlap += current;
            back -= 1;
        }
        start = back.max(start + 1);
    }
    blocks
}

/// Food-safety chunk text.
fn seguridad_text(recipe: &NormalizedRecipe, fact: &SafetyFact) -> String {
    let mut text = format!("Seguridad de {}:\n", recipe.titulo_normalizado);
    text.push_str(&format!(
        "- Temperatura interna mínima: {} °C\n",
        fact.temp_interna_min_c
    ));
    text.push_str(&format!(
        "- Alérgenos: {}\n",
        fact.alergenos_contains.join(", ")
    ));
    text.push_str(&format!(
        "- Veredicto preliminar: {}\n",
        fact.verdict.as_str()
    ));
    text.push_str(&format!(
        "- Riesgo embarazo: {}\n",
        fact.riesgo_vulnerable.embarazo
    ));
    text.push_str(&format!(
        "- Riesgo inmunodeprimidos: {}\n",
        fact.riesgo_vulnerable.inmunodeprimidos
    ));
    text.push_str(&format!("- Autoridad: {}\n", fact.authority));
    if !fact.risk_flags.is_empty() {
        text.push_str(&format!(
            "- Vectores de riesgo: {}\n",
            fact.risk_flags.join(", ")
        ));
    }
    text
}

/// Nutrition chunk text.
fn nutricion_text(recipe: &NormalizedRecipe) -> String {
    let nutrition = &recipe.nutricion_por_racion;
    let mut text = format!("Nutrición por ración de {}:\n", recipe.titulo_normalizado);
    if let Some(kcal) = nutrition.kcal {
        text.push_str(&format!("- kcal: {kcal}\n"));
    }
    if let Some(protein) = nutrition.proteinas_g {
        text.push_str(&format!("- proteínas: {protein} g\n"));
    }
    if let Some(carbs) = nutrition.carbohidratos_g {
        text.push_str(&format!("- carbohidratos: {carbs} g\n"));
    }
    if let Some(fat) = nutrition.grasas_g {
        text.push_str(&format!("- grasas: {fat} g\n"));
    }
    text.push_str(&format!(
        "- Fuente del cálculo: {}\n",
        nutrition.fuente_calculo
    ));
    text
}

#[cfg(test)]
mod tests {
    use corpus_extract::types::{
        NormalizedIngredient, NormalizedRecipe, NormalizedStep, NormalizedTimes, NormalizedYield,
        NutritionFacts, Provenance, QaBlock, SafetySummary, SourceRef,
    };

    use super::{
        chunk_recipe, est_tokens, flags_from_names, mandatory_missing, provenance_missing,
    };

    fn ingredient(name: &str) -> NormalizedIngredient {
        NormalizedIngredient {
            orden: 1,
            nombre_original: name.into(),
            nombre_canonico: name.into(),
            cantidad_num: Some(100),
            cantidad_den: Some(1),
            cantidad_mg: Some(100_000),
            unidad: Some("g".into()),
            cantidad_original: "100 g".into(),
            unidad_original: "g".into(),
            sistema_original: "metrico".into(),
            fuente_conversion: "sazn-core".into(),
            confianza_mapeo_bp: 9_000,
            alergenos: Vec::new(),
            grupo: "principal".into(),
            es_opcional: false,
        }
    }

    fn step(order: usize, text: &str) -> NormalizedStep {
        NormalizedStep {
            orden: order,
            step_index: order - 1,
            es_obligatorio: true,
            texto: text.into(),
            tecnica: "otro".into(),
            tiempo_min: Some(5),
            temperatura: None,
            senales_sensoriales: Vec::new(),
            punto_critico_seguridad: None,
            confianza_bp: 8_000,
        }
    }

    fn recipe() -> NormalizedRecipe {
        NormalizedRecipe {
            id: "abc".into(),
            hash_contenido: "a".repeat(64),
            schema_version: "3.0.0".into(),
            titulo_original: "Mole poblano".into(),
            titulo_normalizado: "mole poblano".into(),
            idioma_original: Some("es".into()),
            pais_hint: Some("MX".into()),
            iso2: Some("MX".into()),
            tipo_plato: "plato_tipico_emblematico".into(),
            categoria_postre: None,
            momento_comida: "comida".into(),
            perfil_conocimiento: "emblema_nacional".into(),
            ingredientes: vec![ingredient("chile mulato")],
            pasos: vec![
                step(1, "asar los chiles"),
                step(2, "moler con especias"),
                step(3, "cocer con caldo"),
            ],
            declared_steps: 3,
            tiempos: NormalizedTimes {
                total_min: Some(45),
                ..NormalizedTimes::default()
            },
            rendimiento: NormalizedYield {
                cantidad: Some(4),
                unidad: Some("raciones".into()),
                ..NormalizedYield::default()
            },
            nutricion_por_racion: NutritionFacts::default(),
            etiquetas_dieteticas: vec!["sin_lactosa".into()],
            alergenos_big14: vec!["cacahuetes".into(), "sesamo".into()],
            seguridad_alimentaria: SafetySummary {
                temp_interna_min_millic: Some(74_000),
                veredicto_safety_preeliminar: "CAUTION".into(),
                autoridad_referencia: "USDA FSIS".into(),
                no_disponible: vec!["conservacion".into()],
                version_reglas: "safety-rules-3.0.0".into(),
            },
            dificultad: "media".into(),
            contexto_cultural: Some("Plato conventual del siglo XVII".into()),
            fuente: SourceRef {
                tipo: "libro".into(),
                nombre: "gutenberg-24407".into(),
                url: Some("https://www.gutenberg.org/ebooks/24407".into()),
                pagina_o_id_externo: Some("gutenberg-24407:1".into()),
                fecha_acceso: "2026-12-21".into(),
                hash_archivo_sha256: "b".repeat(64),
                content_sha256: "c".repeat(64),
                fetched_at_epoch_s: 1_766_188_800,
                parser: "corpus-extract/3.0.0".into(),
                tier: "B".into(),
                confianza_fuente: "alta".into(),
            },
            procedencia: Provenance {
                agente_ingesta: "test".into(),
                pipeline_version: "3.0.0".into(),
                run_id: "run".into(),
                derivation_chain: Vec::new(),
                dedupe_cluster_id: None,
            },
            licencia_spdx: Some("CC-BY-SA-4.0".into()),
            uso_restringido: false,
            estado_verificacion: "verificada".into(),
            puntuacion_confianza: 84,
            qa: QaBlock::default(),
            record_hash: "d".repeat(64),
            prev_record_hash: None,
        }
    }

    #[test]
    fn chunks_have_mandatory_metadata_and_provenance() {
        let chunks = chunk_recipe(&recipe(), None, "c-12345678");
        assert!(chunks.len() >= 3);
        for chunk in &chunks {
            assert!(
                mandatory_missing(&chunk.metadata).is_empty(),
                "{:?}",
                mandatory_missing(&chunk.metadata)
            );
            assert!(
                provenance_missing(&chunk.metadata).is_empty(),
                "{:?}",
                provenance_missing(&chunk.metadata)
            );
        }
    }

    #[test]
    fn allergen_bitmask_matches_names() {
        let mask = flags_from_names(&["cacahuetes".to_string(), "sesamo".to_string()]);
        assert_eq!(mask, (1 << 4) | (1 << 10));
    }

    #[test]
    fn missing_provenance_is_detected() {
        let mut chunks = chunk_recipe(&recipe(), None, "c-12345678");
        if let Some(chunk) = chunks.first_mut() {
            if let Some(provenance) = chunk
                .metadata
                .get_mut("provenance")
                .and_then(|v| v.as_object_mut())
            {
                provenance.insert("source_url".to_string(), serde_json::Value::Null);
            }
        }
        let first = chunks.first();
        assert_eq!(
            first.map(|c| provenance_missing(&c.metadata)),
            Some(vec!["source_url"])
        );
    }

    #[test]
    fn token_estimate_is_positive_and_stable() {
        assert_eq!(est_tokens("abcd"), 1);
        assert_eq!(est_tokens(""), 0);
    }
}
