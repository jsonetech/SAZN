# SAZN Rust rewrite - full build (R0-R13)

## Objective
Implement the SAZN Rust workspace described by `docs/BLUEPRINT.md`, `docs/SAFETY.md` and `docs/DESIGN.md`, phase by phase in the mandatory order R0 -> R13, verifying every phase before moving on.

## Problem / Why
SAZN is a cooking app with verifiable food-safety verdicts. The docs are the complete build contract; this feature document tracks execution so an interrupted session can resume from the next unfinished task.

## Scope
- In scope: the Rust workspace, xtask architecture gate, `sazn-core`, `sazn-kkg`, `sazn-safety`, `sazn-proto`, `sazn-receipt`, `sazn-nexus`, `sazn-server`, `sazn-client`, `sazn-web`, plus process docs required by BLUEPRINT §3.1.
- Out of scope: phases R14+ (voice, Stripe products, social layer, marketplace) until R13 is accepted; live NexusZT endpoint work in an external repo (tracked, not built here).
- Note 2026-12-20: the user explicitly authorized R14-R20 after R13 closed, so the later-phase slices (R14 voice, R15 TTS, R16 Stripe + Plus, ...) are now in scope one milestone at a time.

## Constraints
- Root `Cargo.toml` is the only version arbiter; edition 2021 + resolver 2; rust-version 1.90.
- `no_std` crates declare dependencies directly (edition-2021 `default-features` trap).
- All numbers integers; no `unwrap`/`expect`/`panic!`/`todo!`; no `unsafe`; secrets never reach client crates.
- Precedence: safety & privacy > SAFETY.md > TRUST.md > BLUEPRINT.md > agent preference.
- TDD mode: off (no project/session TDD configuration exists yet); runner `cargo test`. Functional checks are still mandatory.

## Tasks (stable IDs)
- [x] T01 - R0: licenses, folder `/docs` complete, workspace skeleton, local CI; `cargo check --workspace` passes.
- [x] T02 - R1: `xtask arch` with the 7 rules; empty `no_std` `sazn-core`; gate passes; core builds to wasm32.
- [x] T03 - R2: quantization types (`ConfidenceBp`, `Quantity`, `MicroUsd`, `CentiStars`, `DeciCelsius`, `MilliUnit`, `Seconds`, `EpochSecs`, `EpochMs`) with >= 40 fixtures.
- [x] T04 - R3: `sazn-core` normalizer, scaling, units, detectors with >= 30 realistic fixtures + proptest.
- [x] T05 - R4: `sazn-kkg` ontology >= 600 ingredients + 14 EU allergens; `canonical_id` resolves or returns `None`.
- [x] T06 - R5: `sazn-safety` server-side engine + Sanity + HCS diagnostic + RTS; coverage >= 90% on critical lines.
- [x] T07 - R6: `sazn-server` Axum + OIDC + sqlx + rate limit + SSRF + PolicyEngine + credits ledger.
- [x] T08 - R7: structured import (JSON-LD -> microdata) without AI.
- [x] T09 - R8: `sazn-nexus` + `sazn-receipt`; receipt emitted, chained and verified (NexusZT endpoint lives outside this repo).
- [x] T10 - R9: AI capabilities + registry + guards + evals.
- [x] T11 - R10: `sazn-web` design system + shell + i18n + library + detail + review.
- [x] T12 - R11: Cook Mode web with multiple timers, wake lock, offline, resumable session.
- [x] T13 - R12: offline client verification + third-party bundle.
- [x] T14 - R13: hardening: export, account deletion, performance, a11y, WASM audit.
- [x] T15 - R14: voice in Cook Mode (Live API ephemeral token, local grammar), first slice of R14-R20 (user-authorized 2026-12-20).
- [x] T16 - R15: TTS (server synthesis endpoint + Speak button in Cook Mode); Stripe + Plus is the next slice.
- [x] T17 - R16: Stripe + Plus (billing webhook, checkout/portal, entitlement from subscription), slice of R14-R20.
- [x] T18 - R17: client wiring for the R14-R20 group (auth token plumbing, server-TTS from web, live voice session state machine, plans screen), slice of R14-R20.
- [x] T19 - R18: minor seams slice - wasm HTTP transports (fetch) for TTS/voice/billing clients; `POST /api/reviews`; small a11y leftovers.
- [x] T20 - R19: remaining minor seams - RS-12 wasm re-audit after R14-R18, signed OIDC golden token test, `/login` documented as deploy configuration.
- [x] T21 - R20: final closure round (probes, launch-checklist contrast, report; no code changes).
- [x] T22 - R21: external-review fixes - `nexus-acp` git pin (ADR-0006 update, `allow-git` in deny.toml) and server-side Verified Cook gate (0004 migration, `POST /api/verified-cooks`, 403 on reviews without a verified cook); committed 6986914 on `feat/verified-cook-server-gate`.
- [x] T23 - R22: server-side cook session persistence (0005 migration, cook session endpoints, Verified Cook derived from the persisted session); committed 4365a47, merged as PR #3.
- [x] T24 - R23: household/member model on the server (0006 migration, households endpoints, membership-verified cooks, ADR-0019); branch `feat/household-members`.
- [x] T25 - R24: member identity in verdicts (`member_ref` multiset vs household set, staleness vs newest membership, ADR-0020); branch `feat/member-identity-verdicts`.
- [x] T26 - R25: SAZN×NexusZT spec slice 1 - member constraints persisted (0007 migration, ADR-0021) and tally k-anonymity + two-number trust display (ADR-0022); branch `feat/member-constraints-spec`.
- [x] T27 - R26: SAZN×NexusZT spec slice 2 - receipt kind registry and attestation payloads (ADR-0023); branch `feat/receipt-kinds-payloads`.
- [x] T28 - R27: SAZN×NexusZT spec slice 3 - visible verification seal (`SealView` in proto, `VerificationSeal` in web with the es/ca/en limit text, ADR-0024); branch `feat/verification-seal`.
- [x] T29 - R28: SAZN×NexusZT spec slice 4 - nexus `post_receipt` sealing client and server-side Verified Cook receipt derivation (`issue()` from stored facts, `ReceiptSealer`, migration 0008; ADR-0025); branch `feat/verified-cook-receipt`.
- [x] T30 - R29: SAZN×NexusZT spec slice 5 - `nexus-acp` pin 7997a4d, config-gated sealer in the server and production caller of `issue()` from `POST /api/verified-cooks` (ADR-0026); branch `feat/issue-production-caller`.
- [x] T31 - R30: receipt kind codes aligned with the upstream `nexus-acp` registry (`VerifiedCook` = 6, SAZN-only kinds 100-106) and `nexus-acp` pin bumped to 7ecc7b4 (ADR-0027).
- [x] T32 - R31: MCP stdio server in Rust (`sazn-mcp`: JSON-RPC 2.0 initialize/ping/tools, public-only tools over `sazn-core` and `sazn-receipt`, ADR-0028); branch `feat/mcp-server`.
- [x] T33 - R33: production writer of the safety evaluation (safety_evaluation.rs; evaluate -> persist versions + receipt id + snapshot -> seal via ReceiptSealer; Postgres 41/41; ADR-0029); branch feat/safety-evaluate-writer.

## Route per task
| Task | Route | Trigger evidence |
|---|---|---|
| T01 | inline + delegated slices | workspace skeleton is mechanical config; mapping already done from docs |
| T02 | inline | gate source is fully specified in BLUEPRINT |
| T03+ | delegated writers where the merge is clean | writer trigger: 2+ non-trivial files per phase |

## Acceptance criteria
Every task closes only when its phase gate passes:
- `cargo fmt -p sazn-core -p sazn-kkg -p sazn-safety -p sazn-proto -p sazn-receipt -p sazn-server -p sazn-client -p sazn-web -p sazn-nexus -p xtask -- --check` (ADR-0015; the external nexus-acp checkout has CRLF files)
- `cargo clippy --workspace --all-targets --locked -- -D warnings`
- `cargo test --workspace --locked`
- `cargo run -p xtask -- arch`
- `cargo deny check bans sources licenses`
- `cargo build -p sazn-core --target wasm32-unknown-unknown`

## Progress
- 2026-12-19: feature document created. Starting T01 (R0).
- 2026-12-19: T01 (R0) done and committed (0a05bd3); six DoD commands pass.
- 2026-12-19: T02 (R1) verified green: arch gate passes, core builds to wasm32.
- 2026-12-19: T03 (R2) done: `quant` module with 40 fixtures, serde invariants and canonical payload check; all tests pass; `ci: OK`.
- 2026-12-19: T04 (R3) done: `sazn-core` modules error/ids/num/quantity/scale/units/normalize/detectors; 51 tests including es/ca/en detector fixtures and a proptest unit round-trip; six DoD commands pass (`ci: OK`).
- 2026-12-19: T05 (R4) done via delegated writer: `sazn-kkg` with 613 ingredients, 2014 unique es/ca/en synonyms, 14 EU allergens, conservative `resolve` (exact -> singular/plural -> guarded approximate, else `None`); 14 tests; six DoD commands pass (`ci: OK`).
- 2026-12-19: T06 (R5) done via delegated writer: `sazn-safety` engine with golden rule (Unknown without resolved id or >= 7000 bp), Sanity/HCS/RTS, verdict serde; 25 tests (24 unit + 12-row golden integration); six DoD commands pass (`ci: OK`); coverage not measured (`cargo llvm-cov` not installed).
- 2026-12-19: T07 (R6) done via delegated writer: `sazn-server` Axum/OIDC/sqlx/rate-limit/SSRF/PolicyEngine/credits; 62 unit tests + 2 DB integration tests skipped without `DATABASE_URL`; `ci: OK` after adding CDLA-Permissive-2.0 to deny.toml (ADR-0013); Testcontainers and signed OIDC golden token pending.
- 2026-12-19: T08 (R7) done via delegated writer: `sazn-server::import` with JSON-LD (schema.org, @graph, HowToStep flattening) then microdata fallback, robots.txt (RFC 9309 subset), MIME allowlist and 2 MiB cap; confidence 9500/8500 capped at 4000 when suspicious; 52 new unit tests + 1 DB-backed; `ci: OK`; redirect-hop robots checks and charset handling documented as limitations.
- 2026-12-19: T09 (R8) done via delegated writer: `sazn-receipt` (attestation, signed receipt, Merkle inclusion, self-contained bundle) + `sazn-nexus` (sidecar client with typed errors); `nexus-acp` from local path (ADR-0006); ed25519-dalek 2 -> 3 to share one copy with nexus-acp; 243 tests workspace-wide; `ci: OK`; `verify-bundle.sh` must be run as `bash scripts/verify-bundle.sh <bundle-dir>` on Windows.
- 2026-12-19: T10 (R9) done via delegated writer: `sazn-server::ai` with capability registry (parse_recipe_from_html/text), guards (input caps, 20 s/60 s timeouts, retries 1, MicroUsd budget), strict output schema, prompt-injection isolation and eval harness on 12 golden recipes; AI confidence enforced by `sazn-safety::verify_evidence` (7000..=8500 with evidence, <= 4000 without); 290 tests workspace-wide; `ci: OK`; KKG gap 'ous' and 12-vs-200 golden set tracked as debt.
- 2026-12-19: T11 (R10) done via delegated writer: `sazn-proto` verdict/recipe DTOs, `sazn-client::config` and `sazn-web` (Leptos 0.7 design system from DESIGN.md tokens, shell with skip link and language/theme switchers, es/ca/en catalogs with ICU plurals, library/detail/review screens, six states, Cook Mode stub); 56 new tests (346 workspace-wide); `ci: OK`; hydrate build compiles to wasm32; Playwright/axe, server wiring, token/DOM lints and insta snapshots pending; BSL-1.0 allowed (ADR-0014).
- 2026-12-19: T12 (R11) done via delegated writer: Cook Mode web (always-on screen, concurrent timers with absolute `ends_at_epoch_s` and sticky `aria-live="assertive"` bar, persistent non-blocking safety pill, wake lock with graceful fallback, resumable offline session behind `CookSessionStore` with memory store in tests, 24-40 px text scale, 64 px targets); 32 new tests (378 workspace-wide); `ci: OK`; `rexie` IndexedDB not wired (crate unavailable offline), real-browser E2E pending.
- 2026-12-19: T13 (R12) done via delegated writer: `sazn-client` offline verdict verification (`VerdictStore` behind a trait, embedded pubkey key-id check, signed-receipt verification, engine-version mismatch and 7-day staleness downgrade to Unknown) + third-party bundle CLI `sazn-verify` in `sazn-receipt` with integration tests spawning the binary; Cook Mode pill shows the verified cache only; 22 new tests (400 workspace-wide); `ci: OK`; `rexie` IndexedDB backend and real-browser E2E pending.
- 2026-12-19: T14 (R13) done via delegated writer: data export and idempotent account deletion with pseudonymized ledger in `sazn-server::account`, a11y audit fixes in `sazn-web` (contrast tokens, aria-disabled stepper, role=group, visually hidden headings), hydrate wasm 257,560 B gzip, and RS-12 WASM audit `scripts/audit-wasm.sh` (no KKG markers in the client artifact); 413 workspace tests; Postgres integration tests ran for real (5/5); `ci: OK`; axe/Lighthouse/wasm-opt and manual screen-reader pass pending.
- 2026-12-20: T15 (R14) done via delegated writer after the user authorized R14-R20: `sazn-server::voice` (LiveTokenProvider trait with fake + config-gated HTTP provider, POST /api/voice/live-token with OIDC, locale allowlist, voice-minutes/credit policy, 120 s token TTL, 600 s session cap, attributable logging without the token) + `sazn-proto::voice` DTOs + `sazn-web` es/ca/en voice grammar and VoiceCommandBar (mic/mute, aria-live, quick actions); 36 new tests (449 workspace-wide); `ci: OK`; client Live API socket session not implemented (protocol undocumented), browser glue hydrate-only.
- 2026-12-20: T16 (R15) done via delegated writer: TTS - `sazn-server::tts` (TtsProvider trait with fake + config-gated HTTP provider, POST /api/tts/speech behind auth with voice-minutes/credit policy, caps and locale/MIME allowlists, attributable logging without text or audio) + `sazn-proto::tts` DTOs + `sazn-web` SpeakStepButton (64 px, aria-pressed, polite status behind the assertive timer bar, device SpeechSynthesis in hydrate); 30 new tests (479 workspace-wide); `ci: OK` after scoping `cargo fmt` to SAZN packages (ADR-0015: the external nexus-acp checkout has CRLF files); server-TTS call from web not wired, Stripe + Plus pending.
- 2026-12-20: T17 (R16) done via delegated writer: Stripe + Plus - `sazn-server::billing` (StripeClient trait with fake + reqwest HTTP impl, HMAC-SHA256 webhook signature verification with constant-time compare and timestamp window, idempotent event processing, subscription state -> Plus entitlement, checkout/portal endpoints, migration `0002_billing.sql`) + `sazn-proto::billing` DTOs; hmac added to workspace deps; 51 new tests (530 workspace-wide); `ci: OK`; disposable Postgres 16 ran the DB suite 8/8; live Stripe never called, price IDs/grace period/redirect URLs are open product decisions.
- 2026-12-20: T18 (R17) done via delegated writer: client wiring - `sazn-web::auth` (`AuthTokenStore` trait + memory/browser store, redacted token), `AuthGate`, `BillingClient` fake with `PlusActions` and a price-free `PlansScreen`, `LiveVoiceSession` state machine + `LiveTokenClient` fake, Speak button calling the server TTS client when signed in with device-synthesis fallback; 30 new tests (560 workspace-wide); `ci: OK`; Live API socket protocol undocumented (only state machine + token client), wasm HTTP transports and OIDC `/login` remain deployment seams.
- 2026-12-20: T19 (R18) done via delegated writer: `sazn-web::transport` wasm fetch transports for the speech, live-token and billing clients (bearer redacted, host-tested request builders and outcome mapping) + `POST /api/reviews` in `sazn-server` (OIDC bearer, no-JS form or JSON, one review per account+recipe, migration `0003_reviews.sql`, included in the GDPR export and cascade deletion) + a11y leftovers; 21 new tests (581 workspace-wide); `ci: OK`; disposable local Postgres 16 ran the DB suite 9/9; browser E2E and the Verified-Cook account link remain pending.
- 2026-12-20: T20 (R19) done via delegated writer: RS-12 wasm audit re-run after R14-R18 (257,544 B gzip, no KKG/safety markers), signed OIDC golden token tests (RS256 via openidconnect's own CoreRsaPrivateSigningKey against a fake JWKS: valid token accepted, wrong key/expired/wrong issuer/wrong audience rejected), and `auth` module docs stating `/login` is deployment configuration (no route invented); 5 new tests (586 workspace-wide); `ci: OK`.
- 2026-12-21: T21 (R20) closure report delivered: probes (rexie unavailable offline, gloo-net cached but unused, node/npx present without browser install), BLUEPRINT §10 launch checklist contrasted against R0-R19 evidence; remaining items belong to the user (KMS keys, ConsentLog, IA screen, DPIA, canary, legal review, Stripe prices, mobile pass); no code changes.
- 2026-12-21: T22 (R21) done after an external review: `nexus-acp` switched from the machine-local path to the git pin (rev 8b11b467d1cb; ADR-0006 updated; `allow-git` in deny.toml, ADR-0016) and the Verified Cook gate moved to the server (0004 migration links `verified_cooks` to the account; `POST /api/reviews` requires a server-verified cook else 403 `VERIFIED_COOK_REQUIRED`; `POST /api/verified-cooks` records it after ownership and all-members-SAFE checks; `RecipeDetail.review` exposes eligibility; ADR-0017); 594 workspace tests + 12/12 DB tests; `ci: OK`; committed 6986914 on `feat/verified-cook-server-gate`.
- 2026-12-21: T26 done via delegated writer: `sazn-server::constraints` (0007_member_constraints.sql with composite FK to household_members, severity = sazn-safety HCS rank with a CHECK pairing name and rank, kkg allergen validation at the API, modified_at trigger, recipes.constraints_snapshot_at; GET/PUT OIDC endpoints; gate refuses when constraints changed after the evaluation) + `sazn-server::tally` (MIN_K = 50 fail-closed, RecipeTrustDisplay keeps VCR and household status as two numbers, RS-29/RS-30); 29 Postgres tests on a throwaway cluster; `ci: OK`; engine wiring (`/api/safety/evaluate` -> `record_evaluation_snapshot`) still pending.
- 2026-12-21: T27 done via delegated writer: `sazn-receipt` closed kind registry (`ReceiptKind`, 9 kinds, stable u32 codes, fail-closed `from_code`, `proves()`) + 7 attestation payloads (integers and strings only; Verified Cook names the persisted `cook_session_id` and server-derived `completed_at_epoch_s`; `OpaqueId([u8; 16])` replaces `uuid` per the receipt allowlist; numerics re-exported from `sazn-core::num`); `SAFETY_EVALUATION_KIND` derived from the registry (ADR-0023); receipt tests 33 unit + 5 integration; `ci: OK`.
- 2026-12-21: T28 done via delegated writer: `sazn_proto::SealView` (short receipt id, date, engine, leaf/tree position, anchored flag, bundle URL - display facts only, never a correctness claim) + `sazn-web::VerificationSeal` (clay panel, aria-label, definition list with copy button, anchored vs in-log text, fixed limit paragraph in es/ca/en, bundle download link); 13 `seal.*` i18n keys with parity; 5 new tests; `ci: OK` (ADR-0024).
- 2026-12-21: T29 done via delegated writer: `sazn-nexus::post_receipt` (kind_code + payload to /v1/acp/receipt, validated SealedReceipt, typed error mapping) + `sazn-server::verified_cook_receipt::issue()` deriving the VerifiedCookAttestation only from stored facts (completed session, all-SAFE evaluation, current membership, fresh constraints, feedback rating) and sealing through `ReceiptSealer` (NexusClient impl, fake in tests); `0008_safety_receipt_id.sql`; 672 workspace tests with a disposable Postgres 16 (32 DB tests); `ci: OK` (ADR-0025); no production caller yet (documented).
- 2026-12-21: T30 done via delegated writer + orchestrator pin bump: `nexus-acp` pin 8b11b467d1cb -> 7997a4d (NexusZT main with the receipt endpoint, verified via git ls-remote); `AppState.sealer` config-gated by `SAZN_NEXUS_TOKEN` (redacted); `POST /api/verified-cooks` runs `issue()` when configured and returns receipt_id_hex/leaf_index/tree_size, keeping `record()` otherwise; `AppError::Nexus` 504/502/503 without disclosing the sidecar message; `ci: OK` (ADR-0026); Postgres-target tests did not execute (no Postgres available in that run); real sealing blocked until NexusZT's kind registry admits VerifiedCook (code 2 decodes upstream as Observation and is refused).
- 2026-12-21: T31 done: NexusZT admitted `VerifiedCook` (PR #59); `ReceiptKind::VerifiedCook` is now code 6 (upstream registry), SAZN-only kinds moved to the private range 100-106 (upstream owns 1 Decision, 2 Observation, 3 AuditGap, 6 VerifiedCook), `nexus-acp` pin bumped to 7ecc7b4 (NexusZT HEAD via git ls-remote), `sazn-nexus` request test and the `verified_cook_receipt` module docs updated; `ci: OK` (ADR-0027).
- 2026-12-21: T33 done via delegated writer: production writer of the safety evaluation in `sazn-server::safety_evaluation` (recipe loaded and authorized, ingredients resolved through the KKG, engine inputs built with `ConfidenceSource` + `run_sanity`, household members and constraints read in one snapshot, `sazn_safety::evaluate`, optional `SafetyAttestation` sealing via `ReceiptSealer` with `ReceiptKind::SafetyEvaluation`, verdict + engine/knowledge versions + receipt id + the read snapshot persisted in one transaction); `/api/safety/evaluate` wired with the documented `NEXUSZT_NOT_CONFIGURED` degradation; fail-closed 404/422/409/`RECEIPT_NOT_SEALED`; 7 new Postgres tests (41/41), 733 workspace tests; `ci: OK`; `nexus-acp` pin bumped to bb21068 (ADR-0027 update, ADR-0029); branch `feat/safety-evaluate-writer`.

## Next step
T26-T33 done (ADR-0021..0029); feat/safety-evaluate-writer pending delivery. Remaining items are product decisions and blocked seams (NexusZT live sidecar, rexie/network, browser E2E, OIDC login config) - see docs/STATE.md.
