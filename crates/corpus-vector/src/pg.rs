//! PostgreSQL 16 adapter: schema, upsert and hybrid retrieval
//! (lexical `ts_rank_cd` + dense cosine fused with RRF, k = 60).
//!
//! pgvector is used when the server has the `vector` extension installed;
//! otherwise the same schema is created with `double precision[]` embeddings
//! and a SQL cosine function. Both modes expose identical behavior and the
//! active mode is reported, never hidden.

use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{Context, Result};
use serde_json::Value;
use sqlx::{PgPool, Row};
use std::fmt::Write as _;

use crate::embed::{BoxFuture, Embedder};

/// Reciprocal rank fusion constant (contract §18.3).
pub const RRF_K: f64 = 60.0;

/// One retrieval hit.
#[derive(Debug, Clone)]
pub struct Hit {
    /// Parent recipe id.
    pub recipe_id: String,
    /// Chunk id.
    pub chunk_id: Option<String>,
    /// Recipe title (from chunk metadata).
    pub title: String,
    /// Country ISO2.
    pub iso2: String,
    /// Chunk text.
    pub text: String,
    /// Full chunk metadata.
    pub meta: BTreeMap<String, Value>,
    /// RRF score.
    pub score: f32,
}

/// Per-query retrieval filters.
#[derive(Debug, Clone, Default)]
pub struct QueryCtx {
    /// Country filter.
    pub iso2: Option<String>,
    /// Maximum total time, minutes.
    pub tiempo_max: Option<i64>,
    /// Allergen bitmask: a hit must have `(flags & mask) == 0`.
    pub allergen_mask: Option<i64>,
    /// Include `uso_restringido` chunks (R&D mode).
    pub include_restricted: bool,
}

/// Static retrieval filters of a retriever instance.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    /// Country filter.
    pub iso2: Option<String>,
    /// Dish type filter.
    pub tipo_plato: Option<String>,
    /// Maximum total time, minutes.
    pub tiempo_max: Option<i32>,
    /// Allergen bitmask.
    pub allergen_mask: Option<i64>,
    /// Include restricted chunks.
    pub include_restricted: bool,
}

/// Object-safe asynchronous retriever used by the evaluator.
pub trait AsyncRetriever: Send + Sync {
    /// Retrieves the top `k` hits for a query.
    fn retrieve<'a>(&'a self, query: &'a str, k: usize) -> BoxFuture<'a, Result<Vec<Hit>>>;

    /// Retrieves with per-query filters (default: ignore them).
    fn retrieve_ctx<'a>(
        &'a self,
        query: &'a str,
        k: usize,
        ctx: QueryCtx,
    ) -> BoxFuture<'a, Result<Vec<Hit>>> {
        let _ = ctx;
        self.retrieve(query, k)
    }
}

/// Active storage mode of the embedding column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum SchemaMode {
    /// pgvector extension installed: `vector(dim)` + HNSW.
    Vector,
    /// No pgvector: `double precision[]` + SQL cosine.
    ArrayFallback,
}

impl SchemaMode {
    /// Literal used in reports.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Vector => "pgvector",
            Self::ArrayFallback => "array-fallback",
        }
    }
}

/// Connects a pool.
///
/// # Errors
///
/// Fails when the database is unreachable.
pub async fn connect(url: &str) -> Result<PgPool> {
    Ok(sqlx::postgres::PgPoolOptions::new()
        .max_connections(8)
        .connect(url)
        .await?)
}

/// Creates the corpus schema and returns the active embedding mode.
///
/// # Errors
///
/// Fails when the DDL cannot be applied (permissions, existing incompatible
/// column type).
pub async fn ensure_schema(pool: &PgPool, dim: usize) -> Result<SchemaMode> {
    let vector_ok = sqlx::query("CREATE EXTENSION IF NOT EXISTS vector")
        .execute(pool)
        .await
        .is_ok();
    let mode = if vector_ok {
        SchemaMode::Vector
    } else {
        SchemaMode::ArrayFallback
    };

    let base = r"
CREATE TABLE IF NOT EXISTS corpus_recipes (
  id                    text PRIMARY KEY,
  recipe_ref_sha256     text NOT NULL,
  iso2                  char(2),
  variant               text,
  pais                  text,
  region                text,
  continente            char(2),
  tipo_plato            text,
  categoria_postre      text,
  momento_comida        text,
  perfil_conocimiento   text,
  idioma                text,
  licencia_spdx         text,
  uso_restringido       boolean NOT NULL DEFAULT true,
  estado_verificacion   text,
  puntuacion_confianza  int,
  tiempo_total_min      int,
  dificultad            text,
  allergen_flags        bigint NOT NULL DEFAULT 0,
  doc                   jsonb NOT NULL,
  updated_at            timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE IF NOT EXISTS corpus_chunks (
  id             text PRIMARY KEY,
  recipe_id      text NOT NULL REFERENCES corpus_recipes(id) ON DELETE CASCADE,
  chunk_kind     text NOT NULL,
  ord            int NOT NULL,
  text           text NOT NULL,
  tokens         int NOT NULL,
  text_sha256    text NOT NULL,
  metadata       jsonb NOT NULL,
  embedding_model text,
  tsv            tsvector GENERATED ALWAYS AS (to_tsvector('simple', coalesce(text,''))) STORED
);
CREATE INDEX IF NOT EXISTS corpus_recipes_iso2_idx ON corpus_recipes (iso2);
CREATE INDEX IF NOT EXISTS corpus_chunks_recipe_idx ON corpus_chunks (recipe_id);
CREATE INDEX IF NOT EXISTS corpus_chunks_meta_idx ON corpus_chunks USING gin (metadata jsonb_path_ops);
CREATE INDEX IF NOT EXISTS corpus_chunks_tsv_idx ON corpus_chunks USING gin (tsv);
";
    sqlx::raw_sql(base)
        .execute(pool)
        .await
        .context("DDL base")?;

    match mode {
        SchemaMode::Vector => {
            let ddl = format!(
                "ALTER TABLE corpus_chunks ADD COLUMN IF NOT EXISTS embedding vector({dim});
                 CREATE INDEX IF NOT EXISTS corpus_chunks_hnsw ON corpus_chunks
                   USING hnsw (embedding vector_cosine_ops) WITH (m = 16, ef_construction = 64);"
            );
            // Fixed DDL fragments; the only interpolation is the embedding
            // dimension, a `usize` CLI argument (never user text).
            sqlx::raw_sql(sqlx::AssertSqlSafe(ddl))
                .execute(pool)
                .await
                .context("DDL pgvector")?;
        }
        SchemaMode::ArrayFallback => {
            let ddl = r"
ALTER TABLE corpus_chunks ADD COLUMN IF NOT EXISTS embedding double precision[];
CREATE OR REPLACE FUNCTION corpus_cosine(a double precision[], b double precision[])
RETURNS double precision AS $$
  SELECT CASE
    WHEN a IS NULL OR b IS NULL OR array_length(a,1) IS DISTINCT FROM array_length(b,1) THEN 0
    ELSE COALESCE((SELECT sum(x * y) FROM unnest(a, b) AS t(x, y)), 0)
  END;
$$ LANGUAGE sql IMMUTABLE;
";
            sqlx::raw_sql(ddl)
                .execute(pool)
                .await
                .context("DDL fallback")?;
        }
    }
    verify_embedding_type(pool, mode).await?;
    Ok(mode)
}

/// Verifies that an existing embedding column matches the active mode.
async fn verify_embedding_type(pool: &PgPool, mode: SchemaMode) -> Result<()> {
    let row = sqlx::query(
        "SELECT udt_name FROM information_schema.columns
         WHERE table_name = 'corpus_chunks' AND column_name = 'embedding'",
    )
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        return Ok(());
    };
    let udt: String = row.try_get("udt_name")?;
    let compatible = match mode {
        SchemaMode::Vector => udt == "vector",
        SchemaMode::ArrayFallback => udt == "_float8",
    };
    anyhow::ensure!(
        compatible,
        "columna embedding existente de tipo `{udt}` incompatible con el modo `{}`; borra el esquema o usa el modo correcto",
        mode.as_str()
    );
    Ok(())
}

/// pgvector literal: `[0.1,0.2]`.
#[must_use]
pub fn vector_literal(values: &[f32]) -> String {
    let mut out = String::with_capacity(values.len() * 10 + 2);
    out.push('[');
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        let _ = write!(out, "{value:.6}");
    }
    out.push(']');
    out
}

/// PostgreSQL array literal: `{0.1,0.2}`.
#[must_use]
pub fn array_literal(values: &[f32]) -> String {
    let mut out = String::with_capacity(values.len() * 10 + 2);
    out.push('{');
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        let _ = write!(out, "{value:.6}");
    }
    out.push('}');
    out
}

/// Inserts or updates the recipe row.
///
/// # Errors
///
/// Propagates database and serialization errors.
pub async fn upsert_recipe(
    pool: &PgPool,
    recipe: &corpus_extract::types::NormalizedRecipe,
    variant: Option<&str>,
) -> Result<()> {
    let doc = serde_json::to_value(recipe)?;
    let allergen_flags = corpus_chunk::flags_from_names(&recipe.alergenos_big14);
    sqlx::query(
        r"
        INSERT INTO corpus_recipes
          (id, recipe_ref_sha256, iso2, variant, pais, region, continente, tipo_plato, categoria_postre,
           momento_comida, perfil_conocimiento, idioma, licencia_spdx, uso_restringido, estado_verificacion,
           puntuacion_confianza, tiempo_total_min, dificultad, allergen_flags, doc, updated_at)
        VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20, now())
        ON CONFLICT (id) DO UPDATE SET
          estado_verificacion = EXCLUDED.estado_verificacion,
          puntuacion_confianza = EXCLUDED.puntuacion_confianza,
          uso_restringido = EXCLUDED.uso_restringido,
          doc = EXCLUDED.doc, updated_at = now()
        ",
    )
    .bind(&recipe.id)
    .bind(&recipe.hash_contenido)
    .bind(recipe.iso2.as_deref())
    .bind(variant)
    .bind(recipe.iso2.as_deref())
    .bind::<Option<&str>>(None)
    .bind(recipe.iso2.as_deref().map(corpus_extract::types::continent_of))
    .bind(&recipe.tipo_plato)
    .bind(recipe.categoria_postre.as_deref())
    .bind(&recipe.momento_comida)
    .bind(&recipe.perfil_conocimiento)
    .bind(recipe.idioma_original.as_deref())
    .bind(recipe.licencia_spdx.as_deref())
    .bind(recipe.uso_restringido)
    .bind(&recipe.estado_verificacion)
    .bind(recipe.puntuacion_confianza)
    .bind(recipe.tiempos.total_min.and_then(|value| i32::try_from(value).ok()))
    .bind(&recipe.dificultad)
    .bind(allergen_flags)
    .bind(&doc)
    .execute(pool)
    .await?;
    Ok(())
}

/// Inserts or updates a batch of chunks in one transaction.
///
/// # Errors
///
/// Propagates database errors; the transaction rolls back on failure.
pub async fn upsert_chunks(
    pool: &PgPool,
    mode: SchemaMode,
    rows: &[(corpus_chunk::Chunk, Vec<f32>)],
    model: &str,
) -> Result<u64> {
    let cast = match mode {
        SchemaMode::Vector => "CAST($9 AS vector)",
        SchemaMode::ArrayFallback => "CAST($9 AS double precision[])",
    };
    let sql = format!(
        "INSERT INTO corpus_chunks
           (id, recipe_id, chunk_kind, ord, text, tokens, text_sha256, metadata, embedding, embedding_model)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,{cast},$10)
         ON CONFLICT (id) DO UPDATE SET
           text = EXCLUDED.text, metadata = EXCLUDED.metadata,
           embedding = EXCLUDED.embedding, embedding_model = EXCLUDED.embedding_model"
    );
    let mut transaction = pool.begin().await?;
    let mut count = 0_u64;
    for (chunk, embedding) in rows {
        let literal = match mode {
            SchemaMode::Vector => vector_literal(embedding),
            SchemaMode::ArrayFallback => array_literal(embedding),
        };
        // Fixed SQL with one mode-selected cast; all values are bound.
        sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(&chunk.id)
            .bind(&chunk.recipe_id)
            .bind(&chunk.kind)
            .bind(i32::try_from(chunk.ord).unwrap_or(i32::MAX))
            .bind(&chunk.text)
            .bind(i32::try_from(chunk.tokens).unwrap_or(i32::MAX))
            .bind(&chunk.text_sha256)
            .bind(&chunk.metadata)
            .bind(literal)
            .bind(model)
            .execute(&mut *transaction)
            .await?;
        count += 1;
    }
    transaction.commit().await?;
    Ok(count)
}

/// Hybrid SQL of the pgvector mode.
const HYBRID_SQL_VECTOR: &str = r"
WITH q AS (SELECT plainto_tsquery('simple', $1) AS tsq),
dense AS (
  SELECT id, row_number() OVER (ORDER BY dist DESC) AS rank FROM (
    SELECT c.id, (1 - (c.embedding <=> CAST($2 AS vector)))::float8 AS dist
    FROM corpus_chunks c JOIN corpus_recipes r ON r.id = c.recipe_id
    WHERE c.embedding IS NOT NULL
      AND ($3::text IS NULL OR r.iso2 = $3)
      AND ($4::text IS NULL OR r.tipo_plato = $4)
      AND ($5::int IS NULL OR (r.tiempo_total_min IS NOT NULL AND r.tiempo_total_min <= $5))
      AND ($6::bigint IS NULL OR (c.metadata->>'allergen_flags') IS NULL
           OR ((c.metadata->>'allergen_flags')::bigint & $6) = 0)
      AND ($7::boolean OR r.uso_restringido = false)
    ORDER BY dist DESC
    LIMIT $8
  ) s
),
lex AS (
  SELECT c.id, row_number() OVER (ORDER BY ts_rank_cd(c.tsv, q.tsq) DESC) AS rank
  FROM corpus_chunks c JOIN corpus_recipes r ON r.id = c.recipe_id, q
  WHERE c.tsv @@ q.tsq
    AND ($3::text IS NULL OR r.iso2 = $3)
    AND ($4::text IS NULL OR r.tipo_plato = $4)
    AND ($5::int IS NULL OR (r.tiempo_total_min IS NOT NULL AND r.tiempo_total_min <= $5))
    AND ($6::bigint IS NULL OR (c.metadata->>'allergen_flags') IS NULL
         OR ((c.metadata->>'allergen_flags')::bigint & $6) = 0)
    AND ($7::boolean OR r.uso_restringido = false)
  ORDER BY ts_rank_cd(c.tsv, q.tsq) DESC
  LIMIT $8
)
SELECT c.id, c.recipe_id, c.chunk_kind, c.text, c.metadata,
       (COALESCE(1.0 / (60.0 + d.rank), 0.0) + COALESCE(1.0 / (60.0 + l.rank), 0.0))::float8 AS rrf
FROM corpus_chunks c
LEFT JOIN dense d ON d.id = c.id
LEFT JOIN lex   l ON l.id = c.id
WHERE d.id IS NOT NULL OR l.id IS NOT NULL
ORDER BY rrf DESC
LIMIT $8
";

/// Hybrid SQL of the array fallback (same plan, SQL cosine instead of `<=>`).
const HYBRID_SQL_ARRAY: &str = r"
WITH q AS (SELECT plainto_tsquery('simple', $1) AS tsq),
dense AS (
  SELECT id, row_number() OVER (ORDER BY dist DESC) AS rank FROM (
    SELECT c.id, corpus_cosine(c.embedding, CAST($2 AS double precision[]))::float8 AS dist
    FROM corpus_chunks c JOIN corpus_recipes r ON r.id = c.recipe_id
    WHERE c.embedding IS NOT NULL
      AND ($3::text IS NULL OR r.iso2 = $3)
      AND ($4::text IS NULL OR r.tipo_plato = $4)
      AND ($5::int IS NULL OR (r.tiempo_total_min IS NOT NULL AND r.tiempo_total_min <= $5))
      AND ($6::bigint IS NULL OR (c.metadata->>'allergen_flags') IS NULL
           OR ((c.metadata->>'allergen_flags')::bigint & $6) = 0)
      AND ($7::boolean OR r.uso_restringido = false)
    ORDER BY dist DESC
    LIMIT $8
  ) s
),
lex AS (
  SELECT c.id, row_number() OVER (ORDER BY ts_rank_cd(c.tsv, q.tsq) DESC) AS rank
  FROM corpus_chunks c JOIN corpus_recipes r ON r.id = c.recipe_id, q
  WHERE c.tsv @@ q.tsq
    AND ($3::text IS NULL OR r.iso2 = $3)
    AND ($4::text IS NULL OR r.tipo_plato = $4)
    AND ($5::int IS NULL OR (r.tiempo_total_min IS NOT NULL AND r.tiempo_total_min <= $5))
    AND ($6::bigint IS NULL OR (c.metadata->>'allergen_flags') IS NULL
         OR ((c.metadata->>'allergen_flags')::bigint & $6) = 0)
    AND ($7::boolean OR r.uso_restringido = false)
  ORDER BY ts_rank_cd(c.tsv, q.tsq) DESC
  LIMIT $8
)
SELECT c.id, c.recipe_id, c.chunk_kind, c.text, c.metadata,
       (COALESCE(1.0 / (60.0 + d.rank), 0.0) + COALESCE(1.0 / (60.0 + l.rank), 0.0))::float8 AS rrf
FROM corpus_chunks c
LEFT JOIN dense d ON d.id = c.id
LEFT JOIN lex   l ON l.id = c.id
WHERE d.id IS NOT NULL OR l.id IS NOT NULL
ORDER BY rrf DESC
LIMIT $8
";

/// Hybrid search with RRF fusion.
///
/// # Errors
///
/// Propagates database errors.
pub async fn hybrid_search(
    pool: &PgPool,
    mode: SchemaMode,
    query_text: &str,
    query_vec: &[f32],
    k: usize,
    filter: &Filter,
) -> Result<Vec<Hit>> {
    let literal = match mode {
        SchemaMode::Vector => vector_literal(query_vec),
        SchemaMode::ArrayFallback => array_literal(query_vec),
    };
    let sql = match mode {
        SchemaMode::Vector => HYBRID_SQL_VECTOR,
        SchemaMode::ArrayFallback => HYBRID_SQL_ARRAY,
    };
    let rows = sqlx::query(sql)
        .bind(query_text)
        .bind(&literal)
        .bind(filter.iso2.as_deref())
        .bind(filter.tipo_plato.as_deref())
        .bind(filter.tiempo_max)
        .bind(filter.allergen_mask)
        .bind(filter.include_restricted)
        .bind(i64::try_from(k).unwrap_or(i64::MAX))
        .fetch_all(pool)
        .await
        .context("hybrid_search")?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let id: String = row.try_get("id")?;
        let recipe_id: String = row.try_get("recipe_id")?;
        let text: String = row.try_get("text")?;
        let meta_val: Value = row.try_get("metadata")?;
        let score: f64 = row.try_get("rrf")?;
        let meta: BTreeMap<String, Value> = serde_json::from_value(meta_val).unwrap_or_default();
        let title = meta
            .get("titulo")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let iso2 = meta
            .get("iso2")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        #[allow(clippy::cast_possible_truncation)]
        // RRF scores are in (0, 1/30]; f32 is the Hit contract.
        let score32 = score as f32;
        out.push(Hit {
            recipe_id,
            chunk_id: Some(id),
            title,
            iso2,
            text,
            meta,
            score: score32,
        });
    }
    Ok(out)
}

/// Retriever over the PostgreSQL hybrid index.
pub struct PgHybridRetriever {
    /// Pool.
    pub pool: PgPool,
    /// Embedder.
    pub embedder: Arc<dyn Embedder>,
    /// Static filters.
    pub filter: Filter,
    /// Active schema mode.
    pub mode: SchemaMode,
}

impl PgHybridRetriever {
    /// Effective filter of one query.
    fn effective(&self, ctx: QueryCtx) -> Filter {
        Filter {
            iso2: ctx.iso2.or_else(|| self.filter.iso2.clone()),
            tipo_plato: self.filter.tipo_plato.clone(),
            tiempo_max: ctx
                .tiempo_max
                .and_then(|value| i32::try_from(value).ok())
                .or(self.filter.tiempo_max),
            allergen_mask: ctx.allergen_mask.or(self.filter.allergen_mask),
            include_restricted: ctx.include_restricted || self.filter.include_restricted,
        }
    }
}

impl AsyncRetriever for PgHybridRetriever {
    fn retrieve<'a>(&'a self, query: &'a str, k: usize) -> BoxFuture<'a, Result<Vec<Hit>>> {
        self.retrieve_ctx(query, k, QueryCtx::default())
    }

    fn retrieve_ctx<'a>(
        &'a self,
        query: &'a str,
        k: usize,
        ctx: QueryCtx,
    ) -> BoxFuture<'a, Result<Vec<Hit>>> {
        Box::pin(async move {
            let filter = self.effective(ctx);
            let vectors = self.embedder.embed(&[query.to_string()]).await?;
            let vector = vectors.first().context("embedding vacío")?;
            hybrid_search(&self.pool, self.mode, query, vector, k, &filter).await
        })
    }
}

/// Index statistics.
#[derive(Debug, Clone, serde::Serialize)]
pub struct IndexStats {
    /// Total chunks.
    pub total_chunks: i64,
    /// Chunks with an embedding.
    pub chunks_with_embedding: i64,
    /// Total recipes.
    pub total_recipes: i64,
    /// Embedding dimension.
    pub embedding_dim: usize,
    /// Active mode.
    pub mode: &'static str,
}

/// Reads index statistics.
///
/// # Errors
///
/// Propagates database errors.
pub async fn index_stats(pool: &PgPool, mode: SchemaMode, dim: usize) -> Result<IndexStats> {
    let total_chunks: i64 = sqlx::query_scalar("SELECT count(*) FROM corpus_chunks")
        .fetch_one(pool)
        .await?;
    let chunks_with_embedding: i64 =
        sqlx::query_scalar("SELECT count(*) FROM corpus_chunks WHERE embedding IS NOT NULL")
            .fetch_one(pool)
            .await?;
    let total_recipes: i64 = sqlx::query_scalar("SELECT count(*) FROM corpus_recipes")
        .fetch_one(pool)
        .await?;
    Ok(IndexStats {
        total_chunks,
        chunks_with_embedding,
        total_recipes,
        embedding_dim: dim,
        mode: mode.as_str(),
    })
}

#[cfg(test)]
mod tests {
    use super::{array_literal, vector_literal};

    #[test]
    fn literals_have_the_expected_shape() {
        let values = [0.5_f32, -1.0, 0.0];
        assert_eq!(vector_literal(&values), "[0.500000,-1.000000,0.000000]");
        assert_eq!(array_literal(&values), "{0.500000,-1.000000,0.000000}");
    }
}
