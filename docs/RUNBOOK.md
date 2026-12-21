# RUNBOOK

## Clave de firma comprometida
1. Rotar clave en el servidor; publicar nuevo `pubkey_id`.
2. Revocar el viejo; re-firmar veredictos vigentes.
3. El cliente con pubkey vieja muestra `Unknown` tras 7 días o cambio de versión.
4. Reporte post-incidente en `DECISIONS.md`.

## Fuga de prompt / registro de modelos
1. Desactivar la capacidad afectada.
2. Rotar los secretos del proveedor.
3. Revisar logs sin contenido de usuario.
4. Actualizar guardas en `sazn-server` antes de reactivar.

## Sobrecoste de IA
1. Bajar cuotas por usuario; si persiste, desactivar capacidades caras.
2. Revisar el contador de créditos y los timeouts por llamada.
3. Investigar abuso (rate limit, anomalías por cuenta).

## Incidente de seguridad alimentaria
1. Detener: el motor degrada a `Unknown` (nunca `Safe` por defecto).
2. Identificar entradas/ingredientes implicados y versiones del motor.
3. Corregir datos o lógica con test de regresión del caso exacto.
4. Documentar causa raíz y comunicación a usuarios si hubo veredictos erróneos.

## NexusZT caído
1. El servidor responde 200 con `receipt_absent_reason: "SEAL_FAILED"` (la evaluación
   se persiste sin sello, nunca como verificada); el recibo de Verified Cook queda
   fail-closed (403 `ATTESTATION_NOT_POSSIBLE`). El cliente muestra `Unknown` si no
   puede verificar.
2. Reintentar con backoff; alertar. Un reintento reusa el recibo ya sellado si la
   evaluación no cambió (idempotencia, ADR-0030).
3. Nunca emitir un veredicto sin firma como si estuviera verificado.

## DB caída
1. Modo lectura desde caché del cliente si existe.
2. Nunca perder datos guardados del usuario (RS-10).
