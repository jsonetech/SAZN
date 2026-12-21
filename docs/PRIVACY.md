# PRIVACY

## Marco
- RGPD / LOPDGDD. Base legal por tratamiento: contrato (cuenta), interés legítimo
  (seguridad), consentimiento (IA opcional, marketing).
- DPIA requerida antes de R9 (IA) y R29 (social): datos de salud indirectos
  (alergias declaradas) son categoría especial.

## Minimización
- No se piden datos que no cambien el producto. Alergias del hogar: opcionales,
  cifradas en reposo, nunca al KKG más allá de lo necesario para el veredicto.
- Sin SDKs de ads/tracking. Sin fingerprinting.

## Inventario de proveedores (a completar por fase)
| Proveedor | Datos | Propósito | Región |
|---|---|---|---|
| Postgres propio | cuenta, recetas, recibos | servicio | a definir |
| NexusZT sidecar | hash de veredicto, recibo | atestación | a definir |
| Modelo IA (R9) | texto de receta | parseo asistido | a definir |
| Stripe (billing, R16) | pago | suscripción Plus | global |

## Retención
- Papelera: 30 días (`TRASH_RETENTION_DAYS=30`), luego borrado definitivo.
- Veredictos cacheados: válidos 7 días (`MAX_VERDICT_AGE_DAYS=7`); después se
  re-verifican o se muestran `Unknown`.
- Logs de servidor: sin contenido de recetas; solo métricas.

## Derechos
- Export completo y borrado de cuenta desde la app (R13).
- Los datos guardados por el usuario nunca se bloquean (RS-10), aunque no pague.

## k-anonimato
- Ningún agregado se publica con menos de 50 hogares (RS-30). Tampoco se
  muestran conteos que permitan restarlos.

## Cookies / almacenamiento
- Solo cookies de sesión OIDC (httpOnly, secure) e IndexedDB local para recetas y
  veredictos. Sin cookies de terceros.
