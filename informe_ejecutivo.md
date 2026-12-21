# Informe ejecutivo — pipeline de corpus SAZN (F0→F9)

- **Fecha:** 2026-12-21
- **Rama:** `feat/corpus-pipeline` (base `main` `e30414d3`)
- **Ámbito:** 8 crates nuevos en el workspace real + `justfile`; ejecución fase por fase con datos realmente disponibles.
- **Regla:** un dato que no está en la fuente se escribe `null` + `no_disponible`. Ninguna métrica de este informe es estimada ni copiada de los ejemplos del contrato.

## Estado por fase

| Fase | Estado | Evidencia | Detalle |
|---|---|---|---|
| **F0** | ✅ PASS | `sazn-corpus/00_repo/SAZN_REPO_FACTS.md`, `facts.json`, `informe_discrepancias.md` | SAZN `e30414d3…` (workspace 0.1.0), NexusZT `1d010839…`; 15 códigos `ReceiptKind` extraídos (9 SAZN + 6 NexusZT), 9 migraciones, 18 crates, 4 discrepancias documentadas |
| **F1** | ✅ PASS con advertencias | `sazn-corpus/01_env/entorno.json` | `git/cargo/rustc/rg/python/node/npm` presentes; faltan `just`, `psql` (en PATH), `tesseract`, `kaggle`, `huggingface-cli`; 0 credenciales definidas; disco `null` (sin `fs2`), 125,7 GiB libres medidos |
| **F2 bulk** | ❌ FAIL (bloqueada) | `sazn-corpus/manifiesto_fuentes.json` | 0 fuentes ingeridas; 3 `error_missing_env` (`KAGGLE_*`), resto `skipped_use_only`/`metadata_only`. Sin credenciales ni CLIs de Kaggle/HF |
| **F3 documental** | ✅ PASS parcial | `sazn-corpus/02_raw/`, manifiesto | 7 fuentes HTTP ingeridas: Gutenberg #24407, #26374, #10520, #78314; Feeding America TXT+XML (MSU, W2); FoodOn OWL; snapshots de licencia; Internet Archive: 1.667 recetarios (solo metadatos) |
| **F4 enriquecimiento** | ⚠️ PARCIAL | `sazn-corpus/04_enrichment/` | Open Food Facts ✅ (producto real ODbL) y Wikidata ✅ (SPARQL CC0) consultados; USDA FDC ❌ `falta FDC_API_KEY`; FoodOn ⏸ sin parser RDF; recalls ⏸ sin URL verificada en el contrato |
| **F5 normalización** | ✅ PASS | `sazn-corpus/03_normalized/` | 221 recetas normalizadas desde el libro real de Gutenberg, 221 `safety_facts`, 221 `stage_inputs`; K18 cadena de `record_hash` verificable = `true` |
| **F6 dedupe** | ✅ PASS | `sazn-corpus/05_dedup/` | 221 entradas → 0 duplicados, 0 variantes, 221 únicas, 221 clústeres; K11 = 0 bp ≤ 800 bp |
| **F7 chunking** | ✅ PASS parcial | `sazn-corpus/08_rag/chunks_rag.jsonl`, Postgres | 907 chunks (221 resumen, 221 ingredientes, 244 pasos, 221 seguridad), 0 con metadatos inválidos, 0 con procedencia inválida; **K10 (4 M parcial) ❌**; 907 chunks indexados en PostgreSQL 16.16 |
| **F8 publicación** | ❌ FAIL de gate | `sazn-corpus/runs/local-003/08_publication/` | 221 publicadas, cobertura de 107 países, 6 golden sets de 500 evaluados; `content_hash` `d6bdf360…` idéntico en 3 runs (E3 ✅); gate de KPIs ❌ |
| **F9 gapscan** | ✅ PASS | `sazn-corpus/09_gapscan/` | 107 países, 106 bajo umbral (IT queda OK con 221), 1.166 consultas de frontier, plan persistente 1.166 pendientes, `loop_required = true` |
| **K14 eval** | ❌ FAIL | `sazn-corpus/eval/results/eu/metrics.json` | recall@10 0,0168 · MRR 0,0147 · precisión país 0,0358 · cumplimiento de filtros 0,343 · abstención negativa 0,0 → `K14_MISS` |
| **Atestación** | ⚠️ PARCIAL | tests del crate + `sazn-corpus/10_attestation_staging/live-seal.json` | Payloads canónicos enteros, anti-replay local y umbrales ✅ (tests); sellado real en el gateway NexusZT ✅ para un payload de ejemplo (leaf 28); el pipeline no sella porque no hay export de sesiones de `sazn-server` |
| **Release** | ⏸ NO EJECUTADO | — | Bloqueado por el gate de KPIs (K1, K10, K14, K-PII) |
| **CI completo** | ✅ PASS | `powershell -File scripts/ci.ps1` → `ci: OK` | fmt acotado (8 crates añadidos a la lista ADR-0015), clippy workspace `-D warnings`, tests workspace, `xtask arch`, `cargo deny`, build wasm de `sazn-core` |
| **WASM hydrate (RS-12)** | ✅ PASS | `target/wasm32-unknown-unknown/wasm-release/sazn_web.wasm` | 1.144.528 bytes; auditoría `wasm_audit` 2/2 (sin marcadores KKG/safety) |

## KPIs del run `local-003` (gate F8)

| KPI | Umbral | Valor | Estado |
|---|---|---|---|
| K1 volumen | ≥ 3.000.000 | 221 | ❌ |
| K10 chunks | ≥ 5.000.000 | 907 | ❌ |
| K11 duplicados | ≤ 0,08 | 0,0 | ✅ |
| K14 recall@10 | ≥ 0,85 | 0,0168 | ❌ |
| K-LIC licencias | = 1,0 | 1,0 | ✅ |
| K-PII entidades | = 0 | 10 (autor 2, teléfono 7, dirección 1; solo conteos) | ❌ |
| K-COST | ≤ 400 USD | 0 | ✅ |

Gate: **FAIL** (4 KPIs `block` incumplidos) → `GATE_FAILED.json` y `informe_excepciones.md` **sin firma** (requiere `AUDITOR_CUMPLIMIENTO`).

El run de fases partió de datos ya normalizados (`--normalized`), de modo que el scrubbing de PII de F5 no se aplicó en esta ruta; la doble pasada de F8 detectó 10 entidades y bloqueó el gate, que es exactamente el comportamiento conservador esperado. Los 7 teléfonos son heurística documentada (falsos positivos a revisión humana).

## Qué se ejecutó de verdad

- **Datos reales descargados:** 4 libros de Gutenberg (dominio público), Feeding America TXT+XML, FoodOn OWL, metadatos de Internet Archive, Open Food Facts y Wikidata.
- **Datos no disponibles:** Kaggle, Hugging Face, USDA FDC, OCR/PDF, embeddings semánticos bge-m3, export de sesiones de `sazn-server`.
- **PostgreSQL:** clúster trust en `127.0.0.1:55432` (PostgreSQL 16.16); `pgvector` no está instalado, así que el índice corrió en modo `array-fallback` (columna `double precision[]` + coseno SQL) con el mismo plan híbrido `ts_rank_cd` + denso + RRF (k = 60).
- **NexusZT:** gateway precompilado ejecutado en `127.0.0.1:3002`; selló de verdad un `SafetyEvaluation` canónico (receiptId `7c467290…`, leaf 28). El segundo POST del mismo payload fue aceptado (leaf 29): el anti-replay es de SAZN, no del gateway.

## Código y pruebas

- 8 crates nuevos con `[lints] workspace = true` (pedantic, sin `unwrap`/`expect`/`panic`/`todo`, sin `unsafe`, solo enteros en rutas firmadas).
- 102 tests unitarios nuevos + 1 test de integración PostgreSQL, además de las suites existentes del workspace (todas verdes).
- `cargo test --workspace --locked`: sin fallos.

## Riesgos y siguientes pasos

1. Cerrar K1/K10/K14 exige ingesta masiva real (credenciales Kaggle/HF), un endpoint de embeddings bge-m3 y golden sets curados contra un corpus grande; sin eso el gate debe seguir fallando.
2. Re-ejecutar el scrubbing de PII de F5 (ruta completa, no `--normalized`) y revisar los 10 hallazgos antes de cualquier release.
3. Instalar `pgvector` en el PostgreSQL local para ejercitar la ruta HNSW/`<=>` (el código ya la selecciona automáticamente).
4. Conectar el export de sesiones de `sazn-server` para habilitar el staging/sellado real de atestación desde el pipeline.
5. `just` no está instalado: el `justfile` es el contrato de comandos, pero se ejecutó cada receta a mano.
