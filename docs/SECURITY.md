# SECURITY

## STRIDE (breve)

| Amenaza | Vector | Mitigación |
|---|---|---|
| **S**poofing | Suplantar al usuario o al servidor | OIDC para identidad; firmas ed25519 de veredictos |
| **T**ampering | Alterar veredicto o receta en tránsito | Firma del servidor + verificación del cliente; TLS |
| **R**epudiation | Negar una operación | Recibos auditables con Merkle proof vía NexusZT |
| **I**nformation disclosure | Fuga del KKG o del motor | Crates secretos fuera del cliente (gate arch); auditoría de strings del WASM |
| **D**enial of service | Inflar coste de IA o Requests | Rate limit (`governor`), créditos, límites de tamaño |
| **E**levation of privilege | Escalar de usuario a admin | PolicyEngine; sin rutas de admin en el cliente |

## SSRF (import de recetas)
- Lista permitida de esquemas (solo `https`), resolución DNS validada
  (`hickory-resolver`) y bloqueo de rangos internos (`ipnet`: loopback, link-local,
  metadata de cloud, RFC 1918) con re-validación de IP tras la conexión.
- Allowlist de MIME + extensión + tamaño máximo. Nunca rutas arbitrarias.

## Prompt injection (IA)
- El modelo nunca decide su propia confianza: el servidor verifica por código
  que la evidencia citada exista en la fuente; si no, degrada a ≤4000 bp.
- La IA solo en servidor; jamás en el cliente ni en Cook Mode.
- Salida del modelo siempre validada contra esquema estricto antes de usarse.

## Abuso de presupuesto
- Cuotas por usuario y por capacidad, contador de créditos en Postgres,
  timeouts por llamada (fast 20 s / reasoning 60 s), 1 reintento.
- Todo gasto de IA es observable y atribuible por usuario.

## Custodia de claves
- Clave privada de firma solo en el servidor (KMS/env segura). La pública va
  embebida en el cliente.
- Rotación documentada; `pubkey_id` viaja en el recibo.
- Secretos nunca en git ni en logs.

## Reglas duras
- Ningún SDK de ads/tracking.
- Nunca desactivar una validación de seguridad para "hacer pasar" algo.

## Riesgos aceptados
- **`rsa` < 0.10.0 (`GHSA-c38w-74pg-36hr`, "Marvin Attack", alerta Dependabot 5, medium)** - aceptado 2026-12-21. Entra solo por `openidconnect` 4.1.0 (última publicada), que exige `rsa = "^0.9.2"`: no es corregible desde el lockfile. En el servidor, `openidconnect` usa RSA para verificar tokens OIDC con claves públicas, no para operaciones de clave privada expuestas a un canal temporal, así que la exposición práctica se considera mínima. Decisión humana; se revisa cuando `openidconnect` publique una versión con `rsa >= 0.10`.
