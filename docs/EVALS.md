# EVALS

Cómo se mide la calidad de la IA (fase R9). La IA es opcional: la app funciona sin ella.

## Principio
El modelo nunca decide su propia confianza. El servidor verifica por código que
la evidencia citada exista en la fuente. Una salida sin evidencia no es una salida.

## Conjunto dorado
- Recetas reales etiquetadas a mano (ingredientes, cantidades, alérgenos declarados),
  en es/ca/en, con casos difíciles: abreviaturas, fracciones, “al gusto”, “pizca”,
  marcas, enlaces JSON-LD rotos, HTML de blogs.
- Mínimo 200 recetas evaluadas por versión de modelo/prompt.

## Métricas
| Métrica | Umbral |
|---|---|
| Precisión de extracción de ingredientes | ≥ 0.95 |
| Recall de alérgenos declarados | 1.00 (crítico: ninguno se pierde) |
| Tasa de evidencia fabricada (fragmento citado ausente) | 0 |
| Tasa de respuestas válidas contra esquema estricto | ≥ 0.99 |
| Coste medio por receta | dentro del presupuesto de METRICS |
| Latencia p95 parseo | ≤ 20 s (fast), ≤ 60 s (reasoning) |

## Regresión
- Toda eval corre en CI sobre el conjunto dorado; bajar un umbral crítico bloquea
  la fase. Un cambio de prompt o modelo se compara contra la línea base.
- Los resultados se guardan por versión (`prompt-registry`, `models-registry`).

## Regla de oro de seguridad
Si la IA duda, devuelve `Unknown` con confianza baja. Nunca `Safe` por defecto.
