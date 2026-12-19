//! RS-12 audit: the hydrate WASM must never carry KKG or safety knowledge.
//!
//! The architecture gate proves that `sazn-web` cannot *link* `sazn-kkg` or
//! `sazn-safety`; this audit proves the shipped artifact really is free of
//! their content. The marker list is deliberately data-shaped: distinctive
//! ontology slugs (one per ingredient category), the knowledge version and
//! both secret crate names. A clean WASM contains none of them.
//!
//! The documented gate is `scripts/audit-wasm.sh`, which builds the artifact
//! and points [`SAZN_WASM_PATH`] at it. Running the test alone skips (with a
//! note) when no artifact exists, so the suite stays green without a build.

use std::path::PathBuf;

/// Environment variable naming the artifact to audit.
pub const SAZN_WASM_PATH: &str = "SAZN_WASM_PATH";

/// Distinctive strings that exist only in the secret server crates.
///
/// - crate names: appear in symbols, panic paths and debug info if linked;
/// - `kkg-1.0.0`: [`sazn_kkg::KNOWLEDGE_VERSION`]'s value;
/// - one distinctive slug per ingredient category of the ontology table.
///
/// None of them appears in `sazn-web`, `sazn-client`, `sazn-core`, `sazn-proto`
/// or the i18n catalogs, so a match is always a leak.
pub const SECRET_MARKERS: &[&str] = &[
    "sazn_kkg",
    "sazn-kkg",
    "sazn_safety",
    "sazn-safety",
    "kkg-1.0.0",
    // data::vegetables, dairy_eggs, fish_seafood, fruits, grains,
    // legumes_nuts, meat, pantry
    "cebolla-morada",
    "huevo-pasteurizado",
    "bacalao",
    "manzana-verde",
    "harina-trigo",
    "lenteja-pardina",
    "pechuga-pollo",
    "aceite-oliva-virgen-extra",
];

/// Candidate artifacts, most authoritative first.
fn candidates() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(explicit) = std::env::var(SAZN_WASM_PATH) {
        if !explicit.is_empty() {
            paths.push(PathBuf::from(explicit));
        }
    }
    let target = std::env::var("CARGO_TARGET_DIR").map_or_else(
        |_| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("..")
                .join("target")
        },
        PathBuf::from,
    );
    for profile in ["wasm-release", "release", "debug"] {
        paths.push(
            target
                .join("wasm32-unknown-unknown")
                .join(profile)
                .join("sazn_web.wasm"),
        );
    }
    paths
}

/// The first candidate that exists on disk.
fn wasm_path() -> Option<PathBuf> {
    candidates().into_iter().find(|path| path.is_file())
}

/// Whether `haystack` contains `needle` as an exact byte sequence.
fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

/// Every marker present in the artifact, in marker order.
fn find_markers(artifact: &[u8], markers: &[&str]) -> Vec<String> {
    markers
        .iter()
        .filter(|marker| contains(artifact, marker.as_bytes()))
        .map(|marker| (*marker).to_owned())
        .collect()
}

#[test]
fn detector_finds_markers_in_synthetic_artifacts() {
    // Negative control: an unrelated byte string matches nothing.
    assert_eq!(
        find_markers(b"\0asm\x01\0\0\0clean", SECRET_MARKERS),
        Vec::<String>::new()
    );
    // Positive control: the detector really can fail on a leak.
    let leaked = b"\0asm\x01\0\0\0...cebolla-morada...kkg-1.0.0...";
    assert_eq!(
        find_markers(leaked, SECRET_MARKERS),
        vec!["kkg-1.0.0".to_owned(), "cebolla-morada".to_owned()]
    );
}

#[test]
fn hydrate_wasm_carries_no_secret_knowledge() {
    let Some(path) = wasm_path() else {
        // No artifact: the documented gate `scripts/audit-wasm.sh` builds it.
        return;
    };
    let artifact = std::fs::read(&path).unwrap_or_default();
    assert_ne!(artifact.len(), 0, "could not read {}", path.display());
    let found = find_markers(&artifact, SECRET_MARKERS);
    assert!(
        found.is_empty(),
        "{} ({} bytes) leaks secret knowledge: {found:?}",
        path.display(),
        artifact.len()
    );
}
