# Informe de discrepancias — pipeline de corpus F0→F9

> Regla aplicada: **si el repositorio contradice el prompt, gana el repositorio.** Este informe registra cada discrepancia y cada sustitución sin editar `docs/BLUEPRINT.md`, `docs/SAFETY.md`, `docs/DESIGN.md` ni `docs/SAZN-ORCHESTRATOR.md`.
>
> Fecha: 2026-12-21 · Rama: `feat/corpus-pipeline` · Base: `main` `e30414d3`

## 1. Estructura de crates

| Contrato | Implementado | Motivo |
|---|---|---|
| Workspace aparte con `corpus-types`, `corpus-license`, `corpus-sanitize`, `corpus-regions`, `corpus-eval`, `corpus-index`, `corpus-orchestrator` | 8 crates pedidos: `corpus-extract`, `corpus-dedupe`, `corpus-chunk`, `corpus-vector`, `corpus-attest`, `corpus-gapscan`, `demo-runner`, `sazn-rag-eval` | La tarea pidió exactamente estos 8 crates como miembros del workspace real. Los tipos compartidos, licencias y sanitización viven en `corpus-extract` (la base que el propio documento hace depender del resto); regiones y evaluación viven en `sazn-rag-eval`; el índice PostgreSQL en `corpus-vector`. |
| Licencia del workspace de corpus: `MIT OR Apache-2.0` | `BUSL-1.1` (heredada del workspace), sin overrides | `AGENTS.md` fija la licencia del workspace salvo `sazn-receipt`, `sazn-client` y `sazn-mcp` (Apache-2.0). No se toca la licencia por iniciativa propia. |
| `rust-version = "1.82"` (workspace de ejemplo) | 1.94 (workspace real) | El `Cargo.toml` raíz es el único árbitro de versiones. |

## 2. Dependencias propuestas no declaradas en el workspace

Regla aplicada: solo se añaden si instalan y compilan aquí. `Cargo.toml` raíz solo incorporó `clap = "4"` (necesario para las CLIs F0-F9). El resto se sustituyó por comportamiento equivalente ya disponible, siempre documentado y probado:

| Propuesta | Sustituto local | Evidencia |
|---|---|---|
| `serde_jcs` 1.0 (RFC 8785) | `corpus_extract::canonical`: JSON canónico propio del dominio de payloads (claves ordenadas, sin espacios, solo enteros y cadenas). El orden por bytes coincide con UTF-16 para claves ASCII. | Tests byte a byte (`sorts_keys_and_drops_whitespace`, `rejects_floats`, `same_content_same_hash_regardless_of_key_order`). |
| `rusqlite` (staging y frontier) | Estado JSONL/JSON con reescritura atómica y las mismas claves únicas: `(cook_session_id, kind_code)` y `payload_sha256` en atestación; `query_id` en frontier. | `corpus_attest::store::tests::second_stage_is_already_attested`, `corpus_gapscan::frontier::tests::plan_respects_the_persistent_state`. |
| `pgvector` 0.8 / `vector` extension | Adaptador con dos modos: `vector(dim)` + HNSW + `<=>` cuando la extensión existe; `double precision[]` + función SQL `corpus_cosine` cuando no. El modo activo se informa en cada ejecución. | La extensión `vector` no está instalada en el PostgreSQL 16.16 local; el test de integración pasó en modo `array-fallback` contra `127.0.0.1:55432`. |
| `fastembed` 7.5 / `candle-*` (bge-m3) | `HttpEmbedder` compatible OpenAI (`POST {base}/embeddings`, valida dimensión) + `HashEmbedder` determinista para cableado. K14 **nunca** se declara con el hash. | `corpus_vector::embed::tests`; la ruta semántica queda pendiente de `SAZN_EMBED_URL`. |
| `backon` (reintentos) | Bucle de reintentos manual con backoff lineal que respeta `Retry-After` (máx. 30 s), clasificando por status HTTP. | `corpus_attest::sealer`. |
| `csv` | Lector/escritor CSV tolerante en `corpus_extract::adapters` (comillas, comas y saltos internos). | `csv_handles_quotes_and_newlines`. |
| `rayon`, `dashmap`, `fixedbitset` | Procesamiento secuencial determinista (el contrato E3 exige reproducibilidad, no velocidad). | Dedupe y chunking producen la misma salida byte a byte en dos ejecuciones. |
| `tokenizers` | Estimación de tokens `(caracteres + 3) / 4`, documentada. | `corpus_chunk::chunker::est_tokens`. |
| `indicatif`, `comfy-table` | Sin barras ni tablas: salida JSONL/JSON y resumen por `tracing`/stdout. | — |
| `unicode-normalization` | `sazn_core::normalize::normalize` para comparación; para almacenamiento se eliminan ancho-cero/bidi/controles sin plegar acentos (plegar acentos destruiría evidencia). NFKC completo no se aplica: deuda declarada. | `corpus_extract::sanitize::tests`. |
| `regex` | Comparaciones de subcadena y escáner de etiquetas propio. | `sanitize.rs`, `pii.rs`. |
| `walkdir`, `which`, `fs2` | Recorrido recursivo propio, búsqueda en `PATH` propia, disco reportado `null` con motivo. | `entorno.json`. |
| `url`, `tar`, `flate2`, `zip` | `git clone --depth 1` para GitHub y descarga HTTP directa (con tope de bytes) para el resto; sin descompresión en la ruta caliente. | `manifiesto_fuentes.json`. |
| `uuid/v7` | Ids deterministas derivados de SHA-256 (32 hex para recetas, formato UUID para chunks). `uuid` del workspace solo declara `v4`. | `corpus_extract::normalize::deterministic_id`, `corpus_chunk::chunker::id_from`. |

## 3. API real de `sazn-core` (el repo gana)

| Contrato | Repo real |
|---|---|
| `sazn_core::parse_quantity` devuelve cantidad + unidad + nombre | `sazn_core::detectors::parse_quantity(&str) -> Option<Quantity>` (solo la cantidad exacta). La separación cantidad/unidad/nombre se hace en `corpus_extract::core_bridge`. |
| `sazn_core::units::Unit::convert(...)` función libre | Es un método: `Unit::convert(self, quantity, dst, density_g_per_ml)`. |
| `sazn_core::normalize::normalize` | Existe tal cual, pero devuelve `String` minúsculas sin acentos. |
| `detect_times`/`detect_temperatures` devuelven valores planos | Devuelven `Vec<Detection<Seconds>>` y `Vec<Detection<DeciCelsius>>` con spans en bytes sobre el texto normalizado. |

## 4. Contratos de atestación

1. **`receiptId` no es el hash del payload enviado.** El gateway NexusZT devuelve `receiptId = signed.payload_sha256`, calculado sobre el recibo ACP v1.2 completo que él construye (`nexus-gateway/src/routes/receipts.rs`: `"receiptId": signed.payload_sha256`; `nexus-acp/src/receipt.rs`: `payload_sha256 = sha256_hex(canonical_strict(&receipt))`). Ese recibo incluye `ts`, `seq`, `kid`, `prev_hash` y `final_outcome`, así que el cliente no puede predecirlo. La afirmación del contrato "`payload_sha256` = `receiptId`" se cumple para el payload del recibo, no para la atestación enviada. `corpus-attest` lo registra (`receipt_id_mismatch`) y ya no lo trata como fallo de sellado.
2. **Anti-replay.** El gateway aceptó dos veces el mismo payload kind 1 (leaf 28 y leaf 29, 21-dic-2026). Es coherente con la arquitectura: el anti-replay vive en SAZN (`verified_cooks(cook_session_id)` único, `23505 → AlreadyAttested`), no en el gateway. Evidencia: `sazn-corpus/10_attestation_staging/live-seal.json`.
3. **Firma no verificable offline.** El gateway firma Ed25519 sobre `dominio_de_versión + canonical(receipt)` y devuelve solo `receiptId` y `signature`, no el recibo. `corpus_attest::verify_ed25519` existe y está probada con un par de claves real, pero el pipeline no declara verificadas firmas del gateway que no puede comprobar.
4. **`VerifiedCook` (kind 6)** sigue exigiendo `fact_source = sazn-server-db-export`; el pipeline no lo emite. Sin export de sesiones de `sazn-server` no hay staging real de atestación.

## 5. Entorno de ejecución

| Recurso | Estado exacto |
|---|---|
| `git`, `cargo`, `rustc`, `rg`, `python`, `node`, `npm` | presentes |
| `just` | ausente: hay `justfile`, pero no se pudo ejecutar; cada receta mapea a un comando cargo que sí se ejecutó a mano |
| `kaggle`, `huggingface-cli` | ausentes: F2 bulk ingirió 0 fuentes y registró `error_missing_env` / `skipped_use_only` |
| `tesseract`, Playwright, `pdfplumber`/PyMuPDF | ausentes: OCR y PDF no ejercitados |
| `psql` en `PATH` | ausente, pero PostgreSQL 16.16 existe en `C:\Program Files\PostgreSQL\16\bin`; clúster trust en `127.0.0.1:55432` |
| Credenciales `KAGGLE_*`, `HF_TOKEN`, `SAZN_NEXUS_TOKEN`, `FDC_API_KEY`, `GITHUB_TOKEN` | no definidas |
| Disco libre | 125,7 GiB (objetivo del contrato ≥ 2 TB); la medición desde el CLI queda `null` porque `fs2` no está declarado |
| `pgvector` | no instalado en el PostgreSQL local (sin `vector*` en `share/extension`) |
| Red | disponible: se descargaron 4 libros de Gutenberg, Feeding America, FoodOn, metadatos de Internet Archive, Open Food Facts y Wikidata |

## 6. Semántica y esquema

1. **Sin flotantes en rutas firmadas.** El esquema del documento usa `cantidad`, `factor_conversion`, `jaccard`, `gap_score`, `confianza_parseo` como números decimales. Se usan enteros: racionales exactos `cantidad_num`/`cantidad_den` con proyección `cantidad_mg` (milésimas de la unidad base: mg para `g`, µl para `ml`, mili-piezas para `ud`), `confianza_*_bp`, `jaccard_bp`, `priority_bp` y `ratio_duplicados_bp`. Las únicas cifras decimales viven en el snapshot de KPIs y en las métricas de evaluación.
2. **`kpis.toml`.** Se parsea con un lector del subconjunto TOML documentado (`[[kpi]]` + pares `clave = "valor"`). `formula` es documental; `metrica` es el enlace ejecutable al snapshot. Un KPI `block` no evaluable cuenta como fallo (`E_KPI_NOT_EVALUABLE`).
3. **Manifiesto del corpus.** `content_hash` cubre `version`, `phase_counts`, `chunk_kind_counts` y `kkg_coverage`, **excluyendo `created_at`**: el criterio E3 (dos ejecuciones → mismo hash) es así verificable. Comprobado: dos runs consecutivos dieron `d6bdf360…` idéntico. `kkg_coverage` usa basis points con sufijo `_bp`, no decimales.
4. **Cobertura por país.** `informe_cobertura_por_pais.csv` lo emite `demo-runner` F8 (el servidor SAZN no conoce el corpus); `corpus-gapscan` lo consume sin transformación.
5. **Veredictos de seguridad.** F5 emite siempre `CAUTION` (`preliminary_verdict`), nunca `SAFE`; el veredicto definitivo es del servidor.
6. **Golden sets.** 500 consultas por variante con las cuotas exactas del contrato (110/75/85/95/40/15/20/12/12/11/25). Los perfiles de platos están curados para países T1; los T2 usan perfil genérico y las consultas cuya lengua no tiene plantilla se marcan `needs_curation` (deuda de localización declarada).
7. **Propiedad de variante.** Solo T1/T2 reclaman un país; T3 es diáspora de consulta. MA/DZ/TN/EG pertenecen a MENA (corrección v3.3), no a AFRICA.
8. **K11 y K14.** K11 se guarda en basis points con `k11_ok = ratio ≤ 800`. K14 en este run se midió con el baseline léxico BM25 y dio `recall@10 = 0,0168`, `MRR = 0,0147`, precisión de país `0,0358`: **no** aprueba. No se declaran métricas de producción.
9. **Fixtures del documento.** El `informe_ejecutivo.md` del contrato con cifras de producción (2.847.293 recetas, recall 0,891, 187.432 recibos) es un *fixture*: no se reprodujo ni se copió. El informe de este run tiene solo cifras medidas.

## 7. ReceiptKind

El registro cerrado coincide: `SafetyEvaluation = 1`, `VerifiedCook = 6`, privados 100-106, y 2/3 ajenos (`Observation`, `AuditGap`). El registro upstream `nexus-acp` nombra el código 1 `Decision`; SAZN lo registra como `SafetyEvaluation` (mismo código, nombre de producto distinto). No se renumera nada.

## 8. Pendiente declarado (sin datos fabricados)

- Ingesta bulk Kaggle/Hugging Face: bloqueada por credenciales y CLIs ausentes.
- OCR/PDF de Tier B: sin Tesseract ni parser de PDF.
- Mapeo FoodOn de ingredientes: el OWL se descargó en F3 pero no hay parser RDF en el workspace.
- Nutrición: USDA FoodData Central requiere `FDC_API_KEY`.
- Embeddings semánticos: requieren `SAZN_EMBED_URL` (bge-m3 servido).
- Sellado real desde el pipeline: requiere export de sesiones de `sazan-server`; el gateway sí selló un payload de ejemplo (ver §4).
