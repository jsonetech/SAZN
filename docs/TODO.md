# TODO

Todo lo no construido, priorizado. Se actualiza en cada hito.

## Ahora (fase actual)
- [ ] R35: commit y entrega de `feat/sealing-idempotency` (implementada y verificada: `ci: OK`, suite Postgres 45/45)

## Próximo
- [ ] Sidecar NexusZT vivo: sellado real contra el gateway (hoy los tests usan fakes)
- [ ] `rexie`/IndexedDB en el cliente (bloqueado por red/crate)
- [ ] E2E de navegador (Playwright/axe, modo avión) y pasada manual de lector de pantalla
- [ ] Decisiones de producto: precios/price IDs de Stripe, período de gracia, URLs de redirect, ruta `/login`

## Roadmap restante (grupos de `PLAN.md` aún no construidos)
- [ ] Media foto/audio/video, sustituciones, nutrición
- [ ] Plan semanal, despensa, compras compartidas, social
- [ ] Embeddings, creadores, marketplace, B2B
Nota: las etiquetas R21-R35 ya se consumieron en slices de confianza y servidor (ver `STATE.md`); la numeración de `PLAN.md` para el roadmap restante es indicativa.

## Decisiones humanas pendientes
- [ ] Licencia final del proyecto (ver DECISIONS ADR-0003)
