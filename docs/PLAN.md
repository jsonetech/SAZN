# PLAN

Fases R0–R13 en orden estricto (BLUEPRINT §7). No se avanza de fase sin sus criterios de aceptación cumplidos.

| Fase | Trabajo | Aceptación |
|---|---|---|
| **R0** | Licencias, `/docs` completo, esqueleto del workspace, CI local | `cargo check` pasa |
| **R1** | `xtask` con las 7 reglas de arquitectura + `sazn-core` vacío `no_std` | `cargo run -p xtask -- arch` y build wasm32 pasan |
| **R2** | Tipos de cuantización (`ConfidenceBp`, `MicroUsd`, `CentiStars`, `Quantity`, ...) | ≥40 fixtures; `canonical_strict` acepta el payload |
| **R3** | Core: normalización, escalado, unidades y detectores | ≥30 fixtures realistas es/ca/en + proptests |
| **R4** | KKG: ≥600 ingredientes y los 14 alérgenos UE | Datos validados por tests de integridad |
| **R5** | Motor de seguridad en servidor + Sanity + HCS diagnóstico + RTS | Gambas → `Warning`, desconocido → `Unknown`; ≥90% cobertura de líneas críticas |
| **R6** | Servidor: Axum + OIDC + sqlx/Postgres + rate limit + SSRF + PolicyEngine + créditos | Batería de seguridad + Testcontainers |
| **R7** | Import estructurado JSON-LD / microdatos sin IA | Fixtures de recetas reales parseadas |
| **R8** | `POST /v1/acp/receipt` en NexusZT + `sazn-nexus` + `sazn-receipt` | `verify-bundle.sh` verifica un bundle completo |
| **R9** | Capacidades IA + registro de modelos + guards + evals | `EVALS.md` con umbrales superados |
| **R10** | Web: design system, shell, i18n, biblioteca, detalle, revisión | Playwright + axe |
| **R11** | Cook Mode web | 3 timers funcionando en modo avión |
| **R12** | Verificación offline del cliente + bundle de terceros | Recibo verificable sin red |
| **R13** | Endurecimiento: export, borrado de cuenta, rendimiento, a11y, auditoría WASM | Checklist completo |

Después de R13 aceptado: R14–R20 (voz, TTS, Stripe+Plus), R21–R28 (media, sustituciones, nutrición), R29–R40 (plan semanal, despensa, compras compartidas, social), R41+ (embeddings, creadores, marketplace, B2B). No se construyen hasta R13.

## Definition of Done (cada tarea)

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo run -p xtask -- arch
cargo deny check bans sources licenses
cargo build -p sazn-core --target wasm32-unknown-unknown
```

Más: accesibilidad (ARIA + teclado), i18n en es/ca/en, seis estados de UI cubiertos, `TODO.md` actualizado.
