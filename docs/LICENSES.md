# LICENSES

Inventario de licencias de datos y dependencias.

## Código del proyecto
| Archivo | Licencia | Estado |
|---|---|---|
| `LICENSE` (original del repo) | Apache-2.0 | conservado |
| `LICENSE-APACHE` | Apache-2.0 | copia del original |
| `LICENSE-MIT` | MIT (© 2026 jsonetech) | creado |
| `Cargo.toml` `license` | `MIT` | según template |

🔴 **Conflicto pendiente:** declarar MIT mientras el LICENSE original es
Apache-2.0 requiere decisión humana (ver `DECISIONS.md` ADR-0003). No publicar
ni distribuir hasta resolverlo.

## Dependencias
- Toda dependencia debe pasar `cargo deny check bans sources licenses` antes de
  escribir código (regla de autonomía 3). Allowlist en `deny.toml` (ADR-0011),
  con las licencias adicionales registradas en ADR-0013 y ADR-0014.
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
