//! `corpus-vector` CLI: embed chunks into PostgreSQL and query the hybrid index.

#![allow(clippy::print_stdout, clippy::needless_pass_by_value)]

use std::path::PathBuf;
use std::sync::Arc;

use clap::{Args, Parser, Subcommand};
use corpus_vector::pg::{
    connect, ensure_schema, hybrid_search, index_stats, upsert_chunks, upsert_recipe, Filter,
    SchemaMode,
};
use corpus_vector::{Embedder, HashEmbedder, HttpEmbedder};

#[derive(Parser)]
#[command(
    name = "corpus-vector",
    version,
    about = "SAZN corpus F7/F8: pgvector hybrid index"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Embed chunks and load them into PostgreSQL.
    Index(IndexArgs),
    /// Query the hybrid index.
    Search(SearchArgs),
}

#[derive(Args)]
struct IndexArgs {
    /// Chunks JSONL (`chunks_rag.jsonl`).
    #[arg(long)]
    chunks: PathBuf,
    /// Normalized recipes JSONL (parent rows).
    #[arg(long)]
    recipes: PathBuf,
    /// PostgreSQL URL.
    #[arg(long, env = "DATABASE_URL")]
    database_url: String,
    /// Embedder: hash | http.
    #[arg(long, default_value = "hash")]
    embed: String,
    /// Embedding dimension.
    #[arg(long, default_value_t = 1024)]
    dim: usize,
}

#[derive(Args)]
struct SearchArgs {
    /// Query text.
    #[arg(long)]
    query: String,
    /// PostgreSQL URL.
    #[arg(long, env = "DATABASE_URL")]
    database_url: String,
    /// Embedder: hash | http.
    #[arg(long, default_value = "hash")]
    embed: String,
    /// Embedding dimension.
    #[arg(long, default_value_t = 1024)]
    dim: usize,
    /// Top-k.
    #[arg(long, default_value_t = 10)]
    k: usize,
    /// Country filter.
    #[arg(long)]
    iso2: Option<String>,
    /// Include restricted chunks (R&D).
    #[arg(long)]
    include_restricted: bool,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Index(args) => index(args).await,
        Command::Search(args) => search(args).await,
    }
}

/// Builds the embedder from its literal.
fn embedder(spec: &str, dim: usize) -> anyhow::Result<Arc<dyn Embedder>> {
    Ok(match spec {
        "http" => Arc::new(HttpEmbedder::from_env(dim)?),
        "hash" => Arc::new(HashEmbedder { dim }),
        other => anyhow::bail!("embedder desconocido: {other}"),
    })
}

async fn index(args: IndexArgs) -> anyhow::Result<()> {
    let recipes: Vec<corpus_extract::types::NormalizedRecipe> =
        corpus_extract::reader::read_jsonl(&args.recipes)?;
    let chunks: Vec<corpus_chunk::Chunk> = corpus_extract::reader::read_jsonl(&args.chunks)?;
    let pool = connect(&args.database_url).await?;
    let mode: SchemaMode = ensure_schema(&pool, args.dim).await?;
    for recipe in &recipes {
        upsert_recipe(&pool, recipe, None).await?;
    }
    let embedder = embedder(&args.embed, args.dim)?;
    let texts: Vec<String> = chunks.iter().map(|chunk| chunk.text.clone()).collect();
    let mut embeddings: Vec<Vec<f32>> = Vec::with_capacity(texts.len());
    for batch in texts.chunks(64) {
        let mut vectors = embedder.embed(batch).await?;
        embeddings.append(&mut vectors);
    }
    let rows: Vec<(corpus_chunk::Chunk, Vec<f32>)> = chunks.into_iter().zip(embeddings).collect();
    let mut indexed = 0_u64;
    for batch in rows.chunks(256) {
        indexed += upsert_chunks(&pool, mode, batch, embedder.model()).await?;
    }
    let stats = index_stats(&pool, mode, args.dim).await?;
    println!(
        "{}",
        serde_json::json!({
            "mode": mode.as_str(),
            "indexed": indexed,
            "stats": stats,
            "embedder": embedder.model()
        })
    );
    Ok(())
}

async fn search(args: SearchArgs) -> anyhow::Result<()> {
    let pool = connect(&args.database_url).await?;
    let mode = ensure_schema(&pool, args.dim).await?;
    let embedder = embedder(&args.embed, args.dim)?;
    let vectors = embedder.embed(std::slice::from_ref(&args.query)).await?;
    let vector = vectors.first().cloned().unwrap_or_default();
    let filter = Filter {
        iso2: args.iso2,
        include_restricted: args.include_restricted,
        ..Filter::default()
    };
    let hits = hybrid_search(&pool, mode, &args.query, &vector, args.k, &filter).await?;
    let rows: Vec<serde_json::Value> = hits
        .iter()
        .map(|hit| {
            serde_json::json!({
                "chunk_id": hit.chunk_id,
                "recipe_id": hit.recipe_id,
                "title": hit.title,
                "iso2": hit.iso2,
                "score_rrf": hit.score,
                "text": hit.text.chars().take(160).collect::<String>()
            })
        })
        .collect();
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({"hits": rows}))?
    );
    Ok(())
}
