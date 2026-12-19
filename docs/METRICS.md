# METRICS

KPIs de negocio y de coste. Todo número es entero; nada de floats en el dominio.

## Producto
| KPI | Objetivo |
|---|---|
| Time to first value | < 30 s (abrir receta → ver veredicto) |
| Retención D7 / D30 | creciente |
| Recetas guardadas por usuario activo | creciente |
| Cook Mode completado (receta cocinada) | creciente |
| Conversión a Plus | medir, sin oscurecer el flujo gratis |

## Seguridad y confianza
| KPI | Objetivo |
|---|---|
| Veredictos `Unknown` por falto de datos | bajar sin volver `Safe` inseguro |
| Veredictos con recibo verificado offline | 100% de los mostrados |
| Incidentes de falsa seguridad | 0 |

## Coste
| KPI | Objetivo |
|---|---|
| Coste IA por receta parseada | dentro del presupuesto (`MicroUsd`) |
| Coste infra por usuario activo | decreciente |
| Créditos IA consumidos por usuario | visible y acotado |

## Guardrails
- Sin ads/tracking.
- La comida segura es gratis para siempre (RS-09).
- Los agregados solo con ≥50 hogares (RS-30).
