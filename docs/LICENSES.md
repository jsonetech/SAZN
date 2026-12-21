# LICENSES

Inventario de licencias de datos y dependencias.

## Código del proyecto
| Archivo | Licencia | Estado |
|---|---|---|
| `LICENSE` | BUSL-1.1 - Licensor `jsonetech`; Change Date 2030-12-21; Change License Apache-2.0 | vigente (raíz del workspace) |
| `Cargo.toml` `license` | `BUSL-1.1` | workspace |
| `sazn-receipt`, `sazn-client`, `sazn-mcp` | `Apache-2.0` | override explícito (superficie de verificación de terceros, RS-11) |
| `LICENSE-APACHE` | Apache-2.0 | conservado (histórico; es la licencia de los 3 crates de verificación) |
| `LICENSE-MIT` | MIT (© 2026 jsonetech) | conservado (histórico) |

La decisión está en `DECISIONS.md` ADR-0003 (resolución 2026-12-21). BUSL-1.1
no es una licencia open source: el uso no productivo y no comercial está
permitido (self-hosting personal, evaluación, investigación y educación) y el
uso comercial o en producción requiere una licencia comercial del Licensor; a
partir de la Change Date (2030-12-21) aplica el Change License (Apache-2.0).
Punto legal abierto: los crates Apache-2.0 dependen de crates BUSL
(`sazn-core`, `sazn-proto`), así que el alcance exacto de la concesión Apache
sobre el cierre de dependencias necesita revisión legal.

## Dependencias
- Toda dependencia debe pasar `cargo deny check bans sources licenses` antes de
  escribir código (regla de autonomía 3). Allowlist en `deny.toml` (ADR-0011),
  con las licencias adicionales registradas en ADR-0013 y ADR-0014, y
  `BUSL-1.1` para los crates del propio workspace (ADR-0003).
- NexusZT es Apache-2.0; `aws-lc-rs` ya no está declarado en el workspace (dep
  sin uso eliminada, ADR-0010): aparece en `Cargo.lock` solo como transitiva de
  `rustls`, y su licencia se valida con `cargo deny` como el resto del árbol
  (ADR-0031).

## Datos
- Recetas del usuario: propiedad del usuario; exportables y borrables.
- KKG (ontología, alérgenos, sustituciones): datos propios/contratados. Cada
  fuente de datos debe documentarse aquí con su licencia y atribución antes de
  incorporarla.
- Composición nutricional y tablas oficiales: usar solo fuentes con licencia
  compatible y citarlas.
