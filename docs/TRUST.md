# TRUST

Índice del contrato con NexusZT. El texto canónico vive en `SAFETY.md`
(sección TRUST, a partir de «# TRUST»); este archivo no lo duplica para no divergir.

## Puntos esenciales
- Integración **solo HTTP sidecar** + tipos `nexus-acp` en compilación. Nunca FFI,
  nunca linkear `nexus-gateway` (gate `assert_no_gateway_linkage`).
- Un veredicto de SAZN se firma en el servidor y NexusZT lo encadena y ancla;
  el recibo permite verificar sin confiar en SAZN.
- `sazn-receipt` debe poder compilar a WASM: el cliente verifica offline.
- Si NexusZT no está disponible, el sistema degrada honestamente (`Unknown`),
  nunca a `Safe`.

## Estado
- `nexus-acp`: resuelto por pin de git (ADR-0006): `git = "https://github.com/jsonetech/NexusZT"`, `rev = "bb21068"`, `version = "0.1"` en el `Cargo.toml` raíz (el pin se movió varias veces: 8b11b467d1cb -> 7997a4d -> 7ecc7b4 -> bb21068; ver ADR-0006/0026/0027).
