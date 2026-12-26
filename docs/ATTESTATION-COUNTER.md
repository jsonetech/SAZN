# Connecting SAZN to the Global Attestation Counter

SAZN (`sazn-server`, `sazn-client`, `sazn-web`, `sazn-mcp`) sends **zero telemetry** and never contacts the counter service directly.

All reporting happens **opt-in** inside SAZN's production `NexusZT` sidecar whenever a real receipt is sealed via `POST /v1/acp/receipt`.

## Official Counter Endpoints

- Base URL: `https://nexus-zt-attestation-counter.sonet-bcn.workers.dev`
- Public aggregate JSON: `GET /v1/counter` (or `?app=sazn`)
- Live SSE stream: `GET /v1/counter/stream`
- Live WebSocket stream: `wss://nexus-zt-attestation-counter.sonet-bcn.workers.dev/v1/counter/ws`
- Public README badge: `GET /v1/counter/badge.svg`

Full wire contract and server docs live in `NexusZT/docs/attestation-counter.md`.

## Onboarding Steps

### 1. Derive `pubkey_b64` and `log_id_hash`

On the host running SAZN's production `NexusZT` sidecar, generate a random opaque salt (store it as a secret `NEXUS_ZT_COUNTER_SALT`) and compute:

- `pubkey_b64`: strict Base64 of the raw 32-byte Ed25519 public key used by the sidecar log (`acp-signing-key.hex` public key).
- `log_id_hash`: lowercase 64-char hex of `SHA-256(salt || 0x0A || pubkey_bytes)`.

### 2. Register the SAZN production instance on the counter

```sh
curl -X POST "https://nexus-zt-attestation-counter.sonet-bcn.workers.dev/v1/admin/instances" \
  -H "Authorization: Bearer $ADMIN_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{
    "log_id_hash": "<64_hex_chars>",
    "pubkey_b64": "<base64_32_bytes>",
    "app_tag": "sazn",
    "env": "production"
  }'
```

### 3. Enable opt-in reporting on SAZN's `NexusZT` sidecar

In the sidecar's `nexus-zt.toml`:

```toml
[telemetry]
counter_url = "https://nexus-zt-attestation-counter.sonet-bcn.workers.dev"
counter_env = "production"
counter_app_tag = "sazn"
counter_salt = "${NEXUS_ZT_COUNTER_SALT}"
counter_debounce_secs = 5
```

Leave `counter_env = "development"` (or omit `[telemetry]`) in local dev, staging, and CI so test receipts never pollute the production count.

### 4. Verify live updates

After sealing the first real production receipt through `POST /v1/acp/receipt`, check:

```sh
curl -sS "https://nexus-zt-attestation-counter.sonet-bcn.workers.dev/v1/counter?app=sazn"
```

The counter is monotonic and idempotent (`sum(max(tree_size))`), so retries and restarts never double-count.
