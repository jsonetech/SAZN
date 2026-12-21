//! F4: external enrichment (APIs and government data).
//!
//! Each adapter is independent: a missing credential or an unreachable
//! endpoint is recorded with its exact error, never replaced by invented
//! data. Nutrition is only ever copied from a provider with its source.

use std::path::PathBuf;

use anyhow::Result;
use serde_json::{json, Value};

/// Arguments of the F4 phase.
#[derive(Debug, Clone, clap::Args)]
pub struct F4Args {
    /// Output directory.
    #[arg(long, default_value = "sazn-corpus/04_enrichment")]
    pub out: PathBuf,
    /// Per-request timeout in seconds.
    #[arg(long, default_value_t = 60)]
    pub timeout_s: u64,
}

/// Runs the enrichment adapters.
///
/// # Errors
///
/// Fails when the output directory cannot be written.
pub async fn run(args: &F4Args) -> Result<Value> {
    std::fs::create_dir_all(&args.out)?;
    let client = reqwest::Client::builder()
        .user_agent(
            "SAZN-Corpus-Crawler/3.0 (+https://github.com/jsonetech/SAZN; corpus@jsonetech)",
        )
        .timeout(std::time::Duration::from_secs(args.timeout_s.max(1)))
        .build()?;
    let mut summary = serde_json::Map::new();

    summary.insert(
        "openfoodfacts".to_string(),
        open_food_facts(&client, &args.out).await,
    );
    summary.insert(
        "usda_fdc".to_string(),
        usda_food_data_central(&client, &args.out).await,
    );
    summary.insert("wikidata".to_string(), wikidata(&client, &args.out).await);
    summary.insert(
        "foodon".to_string(),
        json!({"ok": false, "skipped": true, "reason": "el OWL de FoodOn se descarga en F3 (02_raw/foodon) pero el workspace no tiene parser RDF: mapeo de ingredientes pendiente"}),
    );
    summary.insert(
        "recalls".to_string(),
        json!({"ok": false, "skipped": true, "reason": "el contrato no fija una URL verificada de recalls FDA/FSIS"}),
    );

    let report = json!({
        "generated_at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        "out": args.out.display().to_string(),
        "adapters": summary
    });
    std::fs::write(
        args.out.join("enriquecimiento_summary.json"),
        serde_json::to_string_pretty(&report)?,
    )?;
    Ok(report)
}

/// Open Food Facts smoke call (public API, no credential).
async fn open_food_facts(client: &reqwest::Client, out: &std::path::Path) -> Value {
    let url = "https://world.openfoodfacts.org/api/v2/product/3017620422003.json";
    match client.get(url).send().await {
        Ok(response) => match response.json::<Value>().await {
            Ok(value) => {
                let product = value.get("product").cloned().unwrap_or(Value::Null);
                let record = json!({
                    "fuente": "openfoodfacts",
                    "license": "ODbL-1.0",
                    "product_code": "3017620422003",
                    "product_name": product.get("product_name"),
                    "allergens_tags": product.get("allergens_tags"),
                    "ingredients_text": product.get("ingredients_text"),
                });
                let path = out.join("enriquecimiento_openfoodfacts.jsonl");
                std::fs::write(&path, serde_json::to_string(&record).unwrap_or_default()).ok();
                json!({"ok": true, "path": path.display().to_string(), "note": "smoke test: producto público, no ligado a recetas"})
            }
            Err(error) => json!({"ok": false, "error": format!("JSON Open Food Facts: {error}")}),
        },
        Err(error) => json!({"ok": false, "error": format!("red Open Food Facts: {error}")}),
    }
}

/// `USDA FoodData Central` (requires `FDC_API_KEY`).
async fn usda_food_data_central(client: &reqwest::Client, out: &std::path::Path) -> Value {
    let Ok(key) = std::env::var("FDC_API_KEY") else {
        return json!({"ok": false, "error": "falta FDC_API_KEY"});
    };
    let url = format!("https://api.nal.usda.gov/fdc/v1/food/534358?api_key={key}");
    match client.get(url).send().await {
        Ok(response) => match response.error_for_status() {
            Ok(response) => match response.json::<Value>().await {
                Ok(value) => {
                    let path = out.join("enriquecimiento_usda_fdc.jsonl");
                    std::fs::write(&path, serde_json::to_string(&value).unwrap_or_default()).ok();
                    json!({"ok": true, "path": path.display().to_string()})
                }
                Err(error) => json!({"ok": false, "error": format!("JSON USDA FDC: {error}")}),
            },
            Err(error) => json!({"ok": false, "error": format!("HTTP USDA FDC: {error}")}),
        },
        Err(error) => json!({"ok": false, "error": format!("red USDA FDC: {error}")}),
    }
}

/// Minimal percent-encoding for query strings.
#[allow(clippy::format_push_string)] // One short branch; clarity over the allocation.
fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for byte in input.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(char::from(*byte));
            }
            b' ' => out.push_str("%20"),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// Wikidata (CC0) label lookup via SPARQL.
async fn wikidata(client: &reqwest::Client, out: &std::path::Path) -> Value {
    let query = "SELECT ?item ?itemLabel WHERE { ?item wdt:P31 wd:Q746549 . SERVICE wikibase:label { bd:serviceParam wikibase:language \"es,en\". } } LIMIT 20";
    let url = format!(
        "https://query.wikidata.org/sparql?query={}",
        percent_encode(query)
    );
    let response = client
        .get(url)
        .header("Accept", "application/sparql-results+json")
        .send()
        .await;
    match response {
        Ok(response) => match response.error_for_status() {
            Ok(response) => match response.json::<Value>().await {
                Ok(value) => {
                    let path = out.join("enriquecimiento_wikidata.jsonl");
                    std::fs::write(&path, serde_json::to_string(&value).unwrap_or_default()).ok();
                    json!({"ok": true, "path": path.display().to_string()})
                }
                Err(error) => json!({"ok": false, "error": format!("JSON Wikidata: {error}")}),
            },
            Err(error) => json!({"ok": false, "error": format!("HTTP Wikidata: {error}")}),
        },
        Err(error) => json!({"ok": false, "error": format!("red Wikidata: {error}")}),
    }
}
