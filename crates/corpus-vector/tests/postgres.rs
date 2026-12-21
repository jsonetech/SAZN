//! PostgreSQL integration test for the hybrid index.
//!
//! Skips silently when `DATABASE_URL` is absent (same pattern as the server
//! tests). Run it against a scratch database, never the phase database:
//!
//! ```powershell
//! $env:DATABASE_URL = "postgres://postgres@127.0.0.1:55432/sazn_corpus_test"
//! cargo test -p corpus-vector --test postgres
//! ```

use serde_json::json;

/// Builds a minimal valid normalized recipe.
fn recipe() -> anyhow::Result<corpus_extract::types::NormalizedRecipe> {
    let value = json!({
        "id": format!("it-recipe-{}", std::process::id()),
        "hash_contenido": "a".repeat(64),
        "schema_version": "3.0.0",
        "titulo_original": "Mole poblano",
        "titulo_normalizado": "mole poblano",
        "idioma_original": "es",
        "pais_hint": "MX",
        "iso2": "MX",
        "tipo_plato": "plato_tipico_emblematico",
        "categoria_postre": null,
        "momento_comida": "comida",
        "perfil_conocimiento": "emblema_nacional",
        "ingredientes": [],
        "pasos": [],
        "declared_steps": 0,
        "tiempos": {"literal": ""},
        "rendimiento": {"literal": ""},
        "nutricion_por_racion": {"fuente_calculo": "no_disponible"},
        "etiquetas_dieteticas": [],
        "alergenos_big14": ["cacahuetes"],
        "seguridad_alimentaria": {
            "temp_interna_min_millic": 74000,
            "veredicto_safety_preeliminar": "CAUTION",
            "autoridad_referencia": "USDA FSIS",
            "no_disponible": [],
            "version_reglas": "safety-rules-3.0.0"
        },
        "dificultad": "media",
        "contexto_cultural": null,
        "fuente": {
            "tipo": "libro", "nombre": "test", "url": "https://example.org",
            "pagina_o_id_externo": "it:1", "fecha_acceso": "2026-12-21",
            "hash_archivo_sha256": "b".repeat(64), "content_sha256": "c".repeat(64),
            "fetched_at_epoch_s": 1_766_188_800, "parser": "test/1", "tier": "B",
            "confianza_fuente": "alta"
        },
        "procedencia": {
            "agente_ingesta": "test", "pipeline_version": "3.0.0", "run_id": "it",
            "derivation_chain": [], "dedupe_cluster_id": null
        },
        "licencia_spdx": "CC-BY-SA-4.0",
        "uso_restringido": false,
        "estado_verificacion": "verificada",
        "puntuacion_confianza": 80,
        "qa": {"score": 80, "flags": [], "confianza_parseo_bp": 8000},
        "record_hash": "d".repeat(64),
        "prev_record_hash": null
    });
    Ok(serde_json::from_value(value)?)
}

/// Builds a minimal valid chunk.
fn chunk(recipe_id: &str) -> corpus_chunk::Chunk {
    let metadata = json!({
        "recipe_id": recipe_id, "chunk_kind": "resumen", "chunk_ord": 0,
        "pais": "MX", "iso2": "MX", "region": null, "continente": "NA",
        "idioma": "es", "tipo_plato": "plato_tipico_emblematico", "categoria_postre": null,
        "momento_comida": "comida", "perfil_conocimiento": "emblema_nacional",
        "alergenos": ["cacahuetes"], "allergen_flags": 16, "etiquetas_dieteticas": [],
        "tiempo_total_min": 45, "dificultad": "media", "licencia_spdx": "CC-BY-SA-4.0",
        "uso_restringido": false, "estado_verificacion": "verificada", "puntuacion_confianza": 80,
        "safety_veredicto": "CAUTION", "titulo": "Mole poblano",
        "has_validated_substitutes": false, "has_contexto_cultural": false,
        "provenance": {
            "source_url": "https://example.org", "fetched_at_epoch_s": 1_766_188_800,
            "content_sha256": "c".repeat(64), "extractor_version": "corpus-extract/3.0.0",
            "dedupe_cluster_id": "c-test"
        }
    });
    corpus_chunk::Chunk {
        id: format!("it-chunk-{}", std::process::id()),
        recipe_id: recipe_id.to_string(),
        kind: "resumen".to_string(),
        ord: 0,
        text: "Mole poblano con chile mulato y chocolate".to_string(),
        tokens: 8,
        text_sha256: "e".repeat(64),
        metadata,
    }
}

#[tokio::test]
async fn hybrid_search_round_trip() -> anyhow::Result<()> {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return Ok(());
    };
    let pool = corpus_vector::connect(&url).await?;
    let mode = corpus_vector::ensure_schema(&pool, 8).await?;
    let recipe = recipe()?;
    corpus_vector::upsert_recipe(&pool, &recipe, Some("LATAM")).await?;
    let chunk = chunk(&recipe.id);
    let embedding = corpus_vector::embed_hash(&chunk.text, 8);
    corpus_vector::upsert_chunks(&pool, mode, &[(chunk, embedding)], "hash-test").await?;

    let query_embedding = corpus_vector::embed_hash("mole poblano", 8);
    let hits = corpus_vector::hybrid_search(
        &pool,
        mode,
        "mole poblano",
        &query_embedding,
        5,
        &corpus_vector::Filter::default(),
    )
    .await?;
    anyhow::ensure!(
        !hits.is_empty(),
        "la búsqueda híbrida no devolvió resultados"
    );
    anyhow::ensure!(
        hits.iter().any(|hit| hit.recipe_id == recipe.id),
        "la receta no aparece"
    );
    let stats = corpus_vector::index_stats(&pool, mode, 8).await?;
    anyhow::ensure!(stats.total_chunks > 0, "sin chunks indexados");
    Ok(())
}
