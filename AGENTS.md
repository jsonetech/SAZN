# AGENTS.md

SAZN (`jsonetech/SAZN`): Rust rewrite of the SAZÓN cooking app. Web-first: Leptos SSR/hydrate client, Axum + Postgres server. Food-safety verdicts are computed server-side and cryptographically attested through NexusZT.

## Current repo state
Documentation-only for now: `LICENSE` + `docs/`. No workspace, code, or CI exists yet. Do not invent code that contradicts the docs; when code and docs disagree, code wins and the doc gets a `docs/DECISIONS.md` entry.

## Read the contract before changing anything
- `docs/BLUEPRINT.md` — master build contract: crate graph, root `Cargo.toml` template, workspace lints, rules RS-01..RS-30, phases R0–R13 (strict order).
- `docs/SAFETY.md` — food-safety engine contract (`TRUST.md` section covers the NexusZT integration).
- `docs/DESIGN.md` — visual system (`SOCIAL.md` and `ANEXO-A` cover social layer and server/web engineering).
- Precedence: safety & privacy > SAFETY.md > TRUST.md > BLUEPRINT.md > agent preference.
- Docs are written in Spanish; keep them in Spanish. Code, identifiers and code comments stay English and ASCII (crate name `sazn`, never `sazón` or tildes).
- The git remote is `jsonetech/SAZN`; the `repository` URL inside the Cargo template (`SAZ-N`) is stale.

## Hard invariants (never violate even when it seems simpler)
- Rust only; workspace `edition = "2021"` + `resolver = "2"`; `rust-version = "1.90"`. The root `Cargo.toml` is the only version arbiter.
- Edition-2021 trap: Cargo ignores `default-features = false` on inherited deps. The `no_std` crates (`sazn-core`, `sazn-kkg`, `sazn-safety`) declare dependencies directly, never via `dep.workspace = true`.
- Every number is an integer (`ConfidenceBp`, `CentiStars`, `MicroUsd`, `Quantity{num,den}`, `DeciCelsius`, `MilliUnit`, `Seconds`): no floats in the verdict/wire path (NexusZT rejects floats).
- Zero `unwrap`/`expect`/`panic!`/`todo!`/`unimplemented!`; zero `unsafe` except the WASM C-ABI adapter; locks use `unwrap_or_else(|e| e.into_inner())`.
- `sazn-kkg` and `sazn-safety` are server-only secrets: `sazn-web`/`sazn-client` must never reach them (xtask gate `assert_no_secret_in_client`). The offline client verifies signed verdicts with an embedded pubkey; it never evaluates safety.
- Golden safety rule: never `Safe` if any ingredient has `canonical_id == None` or `confidence_bp < 7000`; absent proof means `Unknown`, never `Safe` by default.
- Never disable tests, validations, security rules or the arch gate to make something pass.

## Definition of Done (BLUEPRINT §3.4, once the workspace exists)
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo run -p xtask -- arch
cargo deny check bans sources licenses
cargo build -p sazn-core --target wasm32-unknown-unknown
```

## Working conventions
- Build phases R0–R13 in order; one milestone per iteration. Record assumptions/conflicts in `docs/DECISIONS.md` and live state in `docs/STATE.md`.
- Report honestly: implemented-and-verified vs implemented-without-verifying vs not-implemented.
- Stop rule: never infer behavior from a file or API name; read the code first.
- Product defaults: locales `es` (default), `ca`, `en`; metric units; no ads/tracking; OIDC auth; Postgres `LISTEN/NOTIFY` for realtime; Stripe for payments.
- NexusZT integrates only as an HTTP sidecar plus `nexus-acp` types at compile time (gate `assert_no_gateway_linkage`). Whether `nexus-acp` is published or path-only is still unresolved in the docs.
