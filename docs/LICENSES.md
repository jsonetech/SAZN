# LICENSES

Inventario de licencias de datos y dependencias.

## Código del proyecto
| Archivo | Licencia | Estado |
|---|---|---|
| `LICENSE` | Apache-2.0 | vigente (todo el workspace) |
| `LICENSE-APACHE` | Apache-2.0 | copia canónica para compatibilidad con herramientas |
| `NOTICE` | Apache-2.0 notice | vigente |
| `Cargo.toml` `license` | `Apache-2.0` | workspace (todos los 19 miembros heredan `license.workspace = true`) |

La decisión está en `DECISIONS.md` **ADR-0036** (que reemplaza la resolución
`BUSL-1.1` de ADR-0003). Al unificar todo el workspace bajo **Apache-2.0**,
desaparece el conflicto legal previo entre crates de verificación (`Apache-2.0`)
y sus dependencias internas (`sazn-core`, `sazn-proto`).

`LICENSE-MIT` fue eliminado para evitar ambigüedad de licencia en GitHub y en
herramientas de auditoría SPDX.

## Dependencias
- Toda dependencia debe pasar `cargo deny check bans sources licenses` antes de
  escribir código (regla de autonomía 3). Allowlist en `deny.toml` (ADR-0011),
  con las licencias adicionales registradas en ADR-0013 y ADR-0014. `BUSL-1.1`
  fue retirado de `deny.toml` en ADR-0036.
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
