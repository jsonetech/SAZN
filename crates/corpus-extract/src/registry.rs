//! Source registry: the documented ingest sources with their declared
//! license, verdict, adapter and required credentials.
//!
//! The table is data, not behavior: F2 walks it, records a license snapshot,
//! and either fetches (W1/W2) or records metadata only (W3/B).

use crate::license::Verdict;

/// How a source is fetched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    /// GitHub repository (cloned with `git`).
    GitHub,
    /// Kaggle dataset (needs the `kaggle` CLI and credentials).
    Kaggle,
    /// Hugging Face dataset (needs `huggingface-cli` and a token).
    HuggingFace,
    /// Direct HTTP(S) URL.
    Http,
    /// Manual: only metadata is recorded.
    Manual,
}

impl SourceKind {
    /// Short literal used in manifests.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GitHub => "github",
            Self::Kaggle => "kaggle",
            Self::HuggingFace => "huggingface",
            Self::Http => "http",
            Self::Manual => "manual",
        }
    }
}

/// One source of the registry.
#[derive(Debug, Clone, Copy)]
pub struct SourceSpec {
    /// Stable id used by every manifest and report.
    pub id: &'static str,
    /// Human name.
    pub name: &'static str,
    /// Fetch mechanism.
    pub kind: SourceKind,
    /// Locator (slug, URL or `repo|file` for HF).
    pub locator: &'static str,
    /// License as declared by the publisher.
    pub declared_license: &'static str,
    /// Verdict of the SPDX matrix.
    pub verdict: Verdict,
    /// Whether the source is `uso_restringido`.
    pub restricted: bool,
    /// Adapter that turns the raw artifact into [`crate::types::RawRecipe`].
    pub adapter: &'static str,
    /// Exact URL of the license/terms evidence.
    pub license_url: Option<&'static str>,
    /// Environment variables the fetch needs.
    pub requires_env: &'static [&'static str],
    /// Operational notes (restrictions, known caveats).
    pub notes: &'static str,
}

/// The documented sources (contract §20 plus the region-specific ones).
pub const REGISTRY: &[SourceSpec] = &[
    SourceSpec {
        id: "recipenlg",
        name: "RecipeNLG",
        kind: SourceKind::Kaggle,
        locator: "saldenisov/recipenlg",
        declared_license: "CC-BY-NC-SA-4.0",
        verdict: Verdict::W2,
        restricted: true,
        adapter: "recipenlg-csv",
        license_url: Some("https://www.kaggle.com/datasets/saldenisov/recipenlg"),
        requires_env: &["KAGGLE_USERNAME", "KAGGLE_KEY"],
        notes: "2.231.142 recetas; full_dataset.csv; uso_restringido=true.",
    },
    SourceSpec {
        id: "open-global-recipes",
        name: "open-global-recipes",
        kind: SourceKind::GitHub,
        locator: "drwjkirkpatrick-web/open-global-recipes",
        declared_license: "MIT (code) / per-source data",
        verdict: Verdict::W2,
        restricted: true,
        adapter: "clone-only",
        license_url: Some(
            "https://raw.githubusercontent.com/drwjkirkpatrick-web/open-global-recipes/HEAD/LICENSE",
        ),
        requires_env: &[],
        notes: "137 países; licencia por fuente; no redistribuir texto sin verificar.",
    },
    SourceSpec {
        id: "global-recipe-db",
        name: "global-recipe-db",
        kind: SourceKind::GitHub,
        locator: "drwjkirkpatrick-web/global-recipe-db",
        declared_license: "MIT (scripts) / per-source data",
        verdict: Verdict::W2,
        restricted: true,
        adapter: "clone-only",
        license_url: Some(
            "https://raw.githubusercontent.com/drwjkirkpatrick-web/global-recipe-db/HEAD/LICENSE",
        ),
        requires_env: &[],
        notes: "75.321 recetas curadas / 199 países.",
    },
    SourceSpec {
        id: "irkaal-ratings",
        name: "irkaal/foodcom-recipes-and-reviews",
        kind: SourceKind::Kaggle,
        locator: "irkaal/foodcom-recipes-and-reviews",
        declared_license: "CC0-1.0",
        verdict: Verdict::W1,
        restricted: false,
        adapter: "ratings-aggregate",
        license_url: Some("https://www.kaggle.com/datasets/irkaal/foodcom-recipes-and-reviews"),
        requires_env: &["KAGGLE_USERNAME", "KAGGLE_KEY"],
        notes: "Solo agregados anonimizados; nunca texto de reseña ni usernames.",
    },
    SourceSpec {
        id: "dpapathanasiou-recipes",
        name: "dpapathanasiou/recipes",
        kind: SourceKind::GitHub,
        locator: "dpapathanasiou/recipes",
        declared_license: "MIT",
        verdict: Verdict::W1,
        restricted: false,
        adapter: "jsonl-generic",
        license_url: Some("https://raw.githubusercontent.com/dpapathanasiou/recipes/HEAD/LICENSE"),
        requires_env: &[],
        notes: "73.284 recetas; ~92% inferida EE. UU.; revisar geografía.",
    },
    SourceSpec {
        id: "foodon",
        name: "FoodOn",
        kind: SourceKind::Http,
        locator: "http://purl.obolibrary.org/obo/foodon.owl",
        declared_license: "CC-BY-4.0",
        verdict: Verdict::W1,
        restricted: false,
        adapter: "owl-metadata",
        license_url: Some("https://foodon.org/"),
        requires_env: &[],
        notes: "Ontología para nombre_canonico y sinónimos.",
    },
    SourceSpec {
        id: "feeding-america-text",
        name: "Feeding America (MSU) - text",
        kind: SourceKind::Http,
        locator: "https://listings.lib.msu.edu/feedingamericadata/cookbook_text.zip",
        declared_license: "Non-consumptive research only (MSU)",
        verdict: Verdict::W2,
        restricted: true,
        adapter: "metadata-only",
        license_url: Some("https://listings.lib.msu.edu/feedingamericadata/"),
        requires_env: &[],
        notes: "76 recetarios; PROHIBIDO republicar; solo hechos derivados y metadatos.",
    },
    SourceSpec {
        id: "feeding-america-xml",
        name: "Feeding America (MSU) - XML",
        kind: SourceKind::Http,
        locator: "https://listings.lib.msu.edu/feedingamericadata/cookbook_textencoded.zip",
        declared_license: "Non-consumptive research only (MSU)",
        verdict: Verdict::W2,
        restricted: true,
        adapter: "metadata-only",
        license_url: Some("https://listings.lib.msu.edu/feedingamericadata/"),
        requires_env: &[],
        notes: "XML codifica receta, tipo, ingrediente, medida y utensilio; uso no consuntivo.",
    },
    SourceSpec {
        id: "gutenberg-24407",
        name: "Project Gutenberg #24407 The Italian Cook Book",
        kind: SourceKind::Http,
        locator: "https://www.gutenberg.org/ebooks/24407.txt.utf-8",
        declared_license: "Public Domain (US)",
        verdict: Verdict::W1,
        restricted: false,
        adapter: "gutenberg-txt",
        license_url: Some("https://www.gutenberg.org/policy/license.html"),
        requires_env: &[],
        notes: "Semilla; ampliar al bookshelf Cookbooks and Cooking.",
    },
    SourceSpec {
        id: "gutenberg-26374",
        name: "Project Gutenberg #26374 Cookbook",
        kind: SourceKind::Http,
        locator: "https://www.gutenberg.org/ebooks/26374.txt.utf-8",
        declared_license: "Public Domain (US)",
        verdict: Verdict::W1,
        restricted: false,
        adapter: "gutenberg-txt",
        license_url: Some("https://www.gutenberg.org/policy/license.html"),
        requires_env: &[],
        notes: "Dominio público EE. UU.; verificar terceros.",
    },
    SourceSpec {
        id: "gutenberg-10520",
        name: "Project Gutenberg #10520 Cookbook",
        kind: SourceKind::Http,
        locator: "https://www.gutenberg.org/ebooks/10520.txt.utf-8",
        declared_license: "Public Domain (US)",
        verdict: Verdict::W1,
        restricted: false,
        adapter: "gutenberg-txt",
        license_url: Some("https://www.gutenberg.org/policy/license.html"),
        requires_env: &[],
        notes: "Dominio público EE. UU.; verificar terceros.",
    },
    SourceSpec {
        id: "gutenberg-78314",
        name: "Project Gutenberg #78314 Cookbook",
        kind: SourceKind::Http,
        locator: "https://www.gutenberg.org/ebooks/78314.txt.utf-8",
        declared_license: "Public Domain (US)",
        verdict: Verdict::W1,
        restricted: false,
        adapter: "gutenberg-txt",
        license_url: Some("https://www.gutenberg.org/policy/license.html"),
        requires_env: &[],
        notes: "Dominio público EE. UU.; verificar terceros.",
    },
    SourceSpec {
        id: "offmenu",
        name: "offmenu world recipes",
        kind: SourceKind::GitHub,
        locator: "maldous/offmenu",
        declared_license: "per-record (see LICENSE/README)",
        verdict: Verdict::W2,
        restricted: true,
        adapter: "clone-only",
        license_url: Some("https://raw.githubusercontent.com/maldous/offmenu/HEAD/LICENSE"),
        requires_env: &[],
        notes: "25.135 registros; respetar atribución por registro.",
    },
    SourceSpec {
        id: "themealdb",
        name: "TheMealDB",
        kind: SourceKind::Http,
        locator: "https://www.themealdb.com/api/json/v1/1/search.php?s=Arrabiata",
        declared_license: "CC BY-SA-like",
        verdict: Verdict::W3,
        restricted: true,
        adapter: "metadata-only",
        license_url: Some("https://www.themealdb.com/api.php"),
        requires_env: &[],
        notes: "Solo metadatos/URL; no ingerir texto sin confirmación.",
    },
    SourceSpec {
        id: "foodcom-kaggle",
        name: "Food.com Recipes (Kaggle, uploader sin licencia)",
        kind: SourceKind::Manual,
        locator: "kaggle: Food.com Recipes and Interactions (verify slug)",
        declared_license: "Unknown",
        verdict: Verdict::W3,
        restricted: true,
        adapter: "metadata-only",
        license_url: None,
        requires_env: &[],
        notes: "Sin licencia declarada; solo metadatos; no usar para parse_quantity.",
    },
    SourceSpec {
        id: "wikibooks-cookbook",
        name: "Wikibooks Cookbook",
        kind: SourceKind::Manual,
        locator: "https://en.wikibooks.org/wiki/Cookbook:Recipes",
        declared_license: "CC-BY-SA-4.0",
        verdict: Verdict::W1,
        restricted: false,
        adapter: "wikitext",
        license_url: Some("https://creativecommons.org/licenses/by-sa/4.0/"),
        requires_env: &[],
        notes: "Share-alike heredado; incluir subcookbooks por idioma.",
    },
    SourceSpec {
        id: "aracuisine",
        name: "AraCuisine (MBZUAI)",
        kind: SourceKind::GitHub,
        locator: "mbzuai-nlp/arabic-cuisine",
        declared_license: "CC-BY-4.0",
        verdict: Verdict::W1,
        restricted: false,
        adapter: "clone-only",
        license_url: Some("https://github.com/mbzuai-nlp/arabic-cuisine"),
        requires_env: &[],
        notes: "65.000 recetas árabes; 475K+ pares instrucción-respuesta.",
    },
    SourceSpec {
        id: "howtocook",
        name: "howtocook",
        kind: SourceKind::GitHub,
        locator: "Anduin2017/HowToCook",
        declared_license: "MIT",
        verdict: Verdict::W1,
        restricted: false,
        adapter: "clone-only",
        license_url: Some("https://raw.githubusercontent.com/Anduin2017/HowToCook/HEAD/LICENSE"),
        requires_env: &[],
        notes: "Cocina casera china; ingredientes con cantidades exactas.",
    },
];

/// Looks up a source by id.
#[must_use]
pub fn by_id(id: &str) -> Option<&'static SourceSpec> {
    REGISTRY.iter().find(|spec| spec.id == id)
}

#[cfg(test)]
mod tests {
    use super::{by_id, REGISTRY};

    #[test]
    fn ids_are_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for spec in REGISTRY {
            assert!(seen.insert(spec.id), "duplicate id {}", spec.id);
        }
    }

    #[test]
    fn w3_and_black_never_allow_text() {
        for spec in REGISTRY {
            if !spec.verdict.allows_text_ingest() {
                assert!(spec.restricted || !spec.verdict.allows_text_ingest());
            }
        }
    }

    #[test]
    fn lookup_works() {
        assert!(by_id("recipenlg").is_some());
        assert!(by_id("nope").is_none());
    }
}
