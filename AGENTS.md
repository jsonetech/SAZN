# AGENTS.md

SAZN (`jsonetech/SAZN`): Rust rewrite of the SAZÓN cooking app. Web-first: Leptos SSR/hydrate client, Axum + Postgres server. Food-safety verdicts are computed server-side and cryptographically attested through NexusZT.

## Current repo state
- Full workspace at the repo root: 10 crates under `crates/` plus `xtask/` and the Node `e2e/` harness. The R0-R13 plan plus later slices (R14-R37: voice, TTS, Stripe + Plus, client wiring, MCP server, trust-hardening fixes, safety-evaluate writer, seal degradation, idempotent sealing, browser E2E harness, testing/tooling batch) are implemented, verified and merged to `main` through PRs #1-#19. `main` is the delivered state; work happens on short-lived branches delivered by PR + merge.
- `docs/` holds the contract (Spanish): `BLUEPRINT.md` (master), `SAFETY.md`, `DESIGN.md`, plus process docs - live state in `STATE.md`, decisions in `DECISIONS.md` (ADR-0001..0034), and `ARCHITECTURE.md`, `SECURITY.md`, `PRIVACY.md`, `EVALS.md`, `PLAN.md`, `TODO.md`, `RUNBOOK.md`, `METRICS.md`, `LICENSES.md`, `TRUST.md`, `SOCIAL.md`.
- Do not invent code that contradicts the docs; when code and docs disagree, code wins and the doc gets a `docs/DECISIONS.md` entry.

## Read the contract before changing anything
- `docs/BLUEPRINT.md` - master build contract: crate graph, root `Cargo.toml` template, workspace lints, rules RS-01..RS-30, phases R0-R13 (strict order).
- `docs/SAFETY.md` - food-safety engine contract (`TRUST.md` section covers the NexusZT integration).
- `docs/DESIGN.md` - visual system (`SOCIAL.md` and `ANEXO-A` cover social layer and server/web engineering).
- `docs/SAZN-ORCHESTRATOR.md` - corpus-building pipeline contract (orchestrator F0-F9, regional crawler variants); user-authored, never edited by agents - the repo wins on discrepancy (see ADR-0034).
- Precedence: safety & privacy > SAFETY.md > TRUST.md > BLUEPRINT.md > agent preference.
- Docs are written in Spanish; keep them in Spanish. Code, identifiers and code comments stay English and ASCII (crate name `sazn`, never `sazón` or tildes).
- The git remote is `jsonetech/SAZN` (the repository URL inside the BLUEPRINT Cargo template still says `SAZ-N`, and its pinned dependency versions are stale too; the real root `Cargo.toml` is authoritative).
- `docs/BLUEPRINT.md`, `docs/SAFETY.md` and `docs/DESIGN.md` are the user-authored contract: do not edit them on your own initiative; fix the process docs and report contradictions instead.

## Hard invariants (never violate even when it seems simpler)
- Rust only; workspace `edition = "2021"` + `resolver = "2"`; `rust-version = "1.94"` (raised from 1.90 because sqlx 0.9.1 requires it - ADR-0031; the installed toolchain is 1.100.1). The root `Cargo.toml` is the only version arbiter.
- Edition-2021 trap: Cargo ignores `default-features = false` on inherited deps. The `no_std` crates (`sazn-core`, `sazn-kkg`, `sazn-safety`) declare dependencies directly, never via `dep.workspace = true`.
- Every number is an integer (`ConfidenceBp`, `CentiStars`, `MicroUsd`, `Quantity{num,den}`, `DeciCelsius`, `MilliUnit`, `Seconds`): no floats in the verdict/wire path (NexusZT rejects floats).
- Zero `unwrap`/`expect`/`panic!`/`todo!`/`unimplemented!`; zero `unsafe` except the WASM C-ABI adapter; locks use `unwrap_or_else(|e| e.into_inner())`.
- `sazn-kkg` and `sazn-safety` are server-only secrets: `sazn-web`/`sazn-client` must never reach them (xtask gate `assert_no_secret_in_client`). The offline client verifies signed verdicts with an embedded pubkey; it never evaluates safety.
- Golden safety rule: never `Safe` if any ingredient has `canonical_id == None` or `confidence_bp < 7000`; absent proof means `Unknown`, never `Safe` by default.
- Never disable tests, validations, security rules or the arch gate to make something pass.
- Licensing: workspace `BUSL-1.1` (Licensor `jsonetech`; non-production/non-commercial use granted, commercial use needs a license; Change Date 2030-12-21, Change License Apache-2.0) EXCEPT `sazn-receipt`, `sazn-client` and `sazn-mcp`, which are explicitly Apache-2.0 (public verification surface). Do not change license fields or drop the per-crate overrides (ADR-0003).

## Commands
- Full gate: `powershell -File scripts/ci.ps1` - the six DoD commands, exits on first failure, prints `ci: OK`.
- Format gate is SCOPED: `cargo fmt --all` can walk external sources (the NexusZT checkout, CRLF) and fail (ADR-0015). Use the `cargo fmt -p <packages> -- --check` list from `scripts/ci.ps1`; add new packages to it.
- Single package: `cargo test -p sazn-core`, `cargo clippy -p sazn-safety --all-targets --locked -- -D warnings`.
- DB integration tests: `crates/sazn-server/tests/postgres.rs` skip without `DATABASE_URL`; with a Postgres 16 instance they apply the sqlx migrations and run. `cargo test -p sazn-server --test postgres`.
- sqlx 0.9 rejects dynamic SQL strings: `format!`-built SQL made only of fixed fragments (never user input) must be wrapped in `sqlx::AssertSqlSafe`, in the server AND its tests, or the build fails with E0277 "dynamic SQL strings should be audited".
- nextest (optional, NOT in the DoD): `cargo nextest run --workspace` with `nextest.toml` profiles; `ci.ps1` keeps `cargo test` because nextest is slower warm on Windows and skips doctests.
- Developer tools (not gates): `cargo mutants -p sazn-safety` (mutation testing), `pwsh scripts/geiger.ps1` (unsafe baseline check) or `-Update`, `cargo machete` (unused deps).
- Browser E2E: `cd e2e; npm ci; npx playwright test` - Playwright starts the Rust `ssr_preview` example itself. Not in `ci.ps1` (needs Node + browsers).
- Wire snapshots: `cargo test -p sazn-server --test wire_snapshots`; pending snapshots fail by default - accept intentionally with `INSTA_UPDATE=always` and review the diff.
- WASM audit (RS-12): `bash scripts/audit-wasm.sh` rebuilds the hydrate wasm-release artifact and asserts no KKG/safety markers leak.
- Bundle verification: `bash scripts/verify-bundle.sh <bundle-dir>` or the `sazn-verify` CLI in `sazn-receipt`.
- The rest of the suite is hermetic (fake providers/transports for AI, TTS, voice and Stripe).

## Architecture essentials
- Dep graph: `sazn-core` (public, no_std) -> {`sazn-kkg`, `sazn-safety` (server-only secrets), `sazn-proto` (public DTOs)}; `sazn-server` also depends on kkg + safety; `sazn-proto` -> `sazn-client` (wasm) -> `sazn-web` (Leptos); `sazn-server` -> `sazn-nexus` -> `nexus-acp` types (compile time) -> HTTP sidecar to NexusZT (separate repo/process).
- `cargo run -p xtask -- arch` enforces 7 rules: acyclic graph, no secret in client, no gateway linkage, core is `no_std`, client has no server deps, receipt is minimal, `no_std` crates declare deps directly.
- `nexus-acp` comes from a git pin in the root `Cargo.toml` (`git = "https://github.com/jsonetech/NexusZT", rev = "9708373"`, ADR-0006); it is not published on crates.io. Check the actual `rev` in `Cargo.toml` before assuming it - the pin moves as NexusZT lands changes.
- Receipt kind codes must match the upstream `nexus-acp` registry: `VerifiedCook` is 6, `SafetyEvaluation` is 1; SAZN-only kinds live in the private range 100-106 because 2 and 3 are upstream `Observation`/`AuditGap` (ADR-0027). Never renumber a shipped code.
- `sazn-mcp` is a stdio MCP server exposing only public-crate tools. A tool that would need KKG/safety knowledge must call the `sazn-server` HTTP API - never link the secret crates. It is covered by both client gate rules in `xtask/src/arch.rs` (ADR-0028).
- `sazn-client` also compiles for mobile targets (`cargo check -p sazn-client --target aarch64-linux-android` / `aarch64-apple-ios`); the FFI adapter and native UI are not in this repo.
- `/api/safety/evaluate` is implemented (`sazn-server::safety_evaluation`): it evaluates over stored constraints, persists in a transaction (`record_evaluation_snapshot` has a production caller there) and seals through the NexusZT sidecar (ADR-0029; sealing is idempotent per recipe/snapshot/checksum, ADR-0030). If sealing fails, the verdict is stored UNSEALED with `receipt_absent_reason: "SEAL_FAILED"` and HTTP 200 - never presented as verified - and `POST /api/verified-cooks` refuses an unsealed recipe with 403 `ATTESTATION_NOT_POSSIBLE`. Do not treat an unsealed evaluation as attested.

## Working conventions
- Phases build in strict order, one milestone per iteration. Record assumptions/conflicts in `docs/DECISIONS.md` and live state in `docs/STATE.md`.
- Report honestly: implemented-and-verified vs implemented-without-verifying vs not-implemented.
- Stop rule: never infer behavior from a file or API name; read the code first.
- Product defaults: locales `es` (default), `ca`, `en`; metric units; no ads/tracking; OIDC auth; Postgres `LISTEN/NOTIFY` for realtime; Stripe for payments.
- Open product decisions (prices, grace period, redirect URLs, final license) are tracked in `docs/STATE.md` and the ADRs - do not invent them.
- `.atl/` holds committed skill-registry agent config; leave it alone unless asked.
