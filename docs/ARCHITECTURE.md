# ARCHITECTURE

## Grafo de crates

```
sazn-core (público, no_std + alloc)
├── sazn-kkg      (SECRETO, no_std + alloc)
├── sazn-safety   (SECRETO, no_std + alloc)
└── sazn-proto    (público, no_std + alloc)
        │
        ├── sazn-client (wasm, público) ── sazn-web (Leptos SSR + hydrate)
        │
        └── sazn-server (SECRETO, Axum)
                └── sazn-nexus ── nexus-acp ──HTTP──▶ NexusZT (sidecar)

sazn-mcp (público, std) ── sazn-core + sazn-receipt   (nunca kkg/safety)
sazn-receipt ── nexus-acp + sazn-core
```

`sazn-receipt` (tipos de recibo + verificación) depende solo de `nexus-acp`,
`sazn-core`, `serde`, `serde_json`, `sha2` y `thiserror` (`ed25519-dalek` solo
como dev-dependency).
Debe poder compilar a WASM para que el cliente verifique offline.

## Frontera cliente / servidor

| Dónde | Qué |
|---|---|
| Ambos | Parseo de cantidades, escalado, unidades, detectores, normalización NFKC |
| Solo servidor | Ontología KKG, tabla de alérgenos, motor de seguridad, HCS, Sanity, RTS |
| Ambos | Verificación de firmas y de pruebas de Merkle |
| Solo cliente | Render, navegación, UI, Cook Mode |

El cliente nunca evalúa seguridad: recibe un veredicto firmado y lo verifica
con la pubkey embebida. Sin red muestra lo cacheado o `Unknown`, nunca `Safe`.

## Flujo de un veredicto

1. Cliente pide la evaluación de una receta almacenada (`POST /api/safety/evaluate`, OIDC).
2. Servidor resuelve ingredientes contra el KKG y evalúa con el motor determinista.
3. El veredicto se sella como recibo (`SafetyEvaluation`) vía NexusZT, que lo
   encadena y ancla; el sellado es idempotente por receta, snapshot de
   restricciones y checksum (ADR-0030), así que un reintento reusa el recibo.
4. El cliente cachea `{verdict, receipt, pubkey_id}` en IndexedDB y lo verifica
   offline. Si tiene >7 días o cambió `engine_version`, muestra `Unknown`.

## Presupuesto

- Core WASM: mínimo; `sazn-web` compila a wasm32 sin runtime.
- Dependencias mínimas: cada crate nuevo se justifica en `DECISIONS.md` y pasa
  `cargo deny check bans sources licenses` antes de escribir código.
- Interfaz: feedback <100 ms percibido, sin bloquear Cook Mode jamás.

## Principio estructural

`xtask arch` es la ley ejecutable: aciclicidad, secreto fuera del cliente, sin
`nexus-gateway`, core `no_std`, cliente sin stack de servidor, `sazn-receipt`
mínimo, y deps directas en crates `no_std`. Cualquier cambio de arquitectura
pasa por esas siete reglas o no pasa.
