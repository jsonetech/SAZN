# SAZN — Verifiable Culinary Safety & Cooking Assistant

[![NexusZT production attestations](https://nexus-zt-attestation-counter.sonet-bcn.workers.dev/v1/counter/badge.svg)](docs/ATTESTATION-COUNTER.md)

**SAZN** is a Rust + WebAssembly cooking and allergen-safety application that acts as an independent **real-world client of [NexusZT](https://github.com/jsonetech/NexusZT)**. Deterministic safety verdicts and Verified Cook attestations are evaluated server-side, signed, and chained through a separate `NexusZT` HTTP sidecar so users and third parties can verify receipts offline without trusting SAZN's database.

> **Honest status:** The badge above starts at **`0`** and only counts real, Ed25519-signed production attestations reported by opted-in `NexusZT` gateways. No test receipts or seeded numbers are ever counted.

## Why SAZN Exists

- **Deterministic allergen & safety checks (`no_std`):** core units, scaling, ontology (`sazn-kkg`), and safety rules (`sazn-safety`) run deterministically server-side in integer basis points — never letting an LLM invent its own confidence score.
- **Zero-linkage cryptographic trust:** `SAZN` talks to `NexusZT` strictly over HTTP (`POST /v1/acp/receipt`) and compiles only the dependency-free `nexus-acp` types (`assert_no_gateway_linkage` enforced by `xtask arch`).
- **Offline verification:** `sazn-receipt` and `sazn-client` verify signed receipts and Merkle bundles offline in Rust/WASM.
- **No ads, no tracking SDKs:** `sazn-server` emits zero third-party telemetry.

## Workspace Architecture (19 Members)

| Layer | Crates | Role |
|---|---|---|
| Core (`no_std`) | `sazn-core`, `sazn-kkg`, `sazn-safety` | Exact units/scaling, allergen ontology (14 EU allergens, es/ca/en), deterministic safety engine |
| Protocol & Trust | `sazn-proto`, `sazn-receipt`, `sazn-nexus`, `sazn-mcp` | Wire DTOs, receipt types/offline verifier, HTTP client for `NexusZT`, public stdio MCP server |
| Server & Web | `sazn-server`, `sazn-client`, `sazn-web` | Axum 0.8 + sqlx/PostgreSQL backend, WASM offline state/verifier, Leptos 0.8 SSR/hydrate UI |
| Corpus Pipeline (F0–F9) | `corpus-extract`, `corpus-dedupe`, `corpus-chunk`, `corpus-vector`, `corpus-attest`, `corpus-gapscan`, `demo-runner`, `sazn-rag-eval` | Ingestion, dedupe, chunking, retrieval, `NexusZT` staging/sealing, gap scanning, evals |
| Gates | `xtask` | Workspace acyclicity, no-gateway linkage, `no_std`, and client isolation checks |

## What's Done vs. What's Not

| Area | Status | Notes |
|---|---|---|
| Deterministic `no_std` core, KKG ontology & safety engine | ✅ Done | Integer basis points, es/ca/en fixtures, proptests |
| Server-side `safety_evaluate`, Verified Cook, households & constraints | ✅ Done | PostgreSQL migrations `0001..0009`, idempotent `pending_receipts` |
| `NexusZT` HTTP sidecar sealing (`POST /v1/acp/receipt`) | ✅ Done | Degrades honestly to `Unknown` / `SEAL_FAILED` on outage; fail-closed on Verified Cook |
| Offline WASM client verification & Leptos Cook Mode | ✅ Done | No KKG/safety secrets in WASM (`xtask arch` enforced) |
| Corpus pipeline crates (F0–F9) | ⚠️ Partial | Code complete; release gate fails locally without full licensed corpus + creds |
| Live production `SAZN` → `NexusZT` → global counter deployment | ⏳ Next | See [docs/ATTESTATION-COUNTER.md](docs/ATTESTATION-COUNTER.md) |
| Independent external security audit / mobile native apps | ❌ Not yet | Android/iOS checks only (`sazn-client`); no native UI yet |

## Quickstart & Checks

```sh
git clone https://github.com/jsonetech/SAZN.git
cd SAZN

cargo run -p xtask -- arch
cargo deny check bans sources licenses
cargo test --workspace --locked
```

On Windows, `scripts/ci.ps1` runs the local verification suite. Note that `sazn-corpus` data is not committed to Git.

## Connecting to the Global Attestation Counter

SAZN's backend (`sazn-server`) sends **zero telemetry**. When operating a production `NexusZT` sidecar for SAZN, follow [docs/ATTESTATION-COUNTER.md](docs/ATTESTATION-COUNTER.md) to register the instance and opt into anonymous, Ed25519-signed `tree_size` reporting (`app_tag = "sazn"`).

## Security

See [SECURITY.md](SECURITY.md) for vulnerability reporting and [docs/SECURITY.md](docs/SECURITY.md) for the STRIDE threat model, SSRF defenses, and accepted risks.

## License

Licensed under the **Apache License, Version 2.0** — see [LICENSE](LICENSE), [LICENSE-APACHE](LICENSE-APACHE), [NOTICE](NOTICE), and [docs/LICENSES.md](docs/LICENSES.md).
