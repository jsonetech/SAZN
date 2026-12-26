# SAZN + NexusZT Production Deployment

Minimal single-host production stack using Docker Compose:

- `postgres`: PostgreSQL 16 (`internal` network only, persistent volume `postgres_data`)
- `nexus-zt`: `NexusZT` HTTP sidecar (`internal` network only, persistent volume `nexus_state`)
- `sazn-server`: Axum API bound to `127.0.0.1:3000` (put TLS termination in front via Caddy, Nginx, or Cloudflare Tunnel)

## 1. Prepare environment

```sh
cp deploy/.env.prod.example deploy/.env.prod
# Fill POSTGRES_PASSWORD, SAZN_NEXUS_TOKEN, NEXUS_ZT_COUNTER_SALT, and OIDC vars.
# Keep NEXUS_ZT_COUNTER_ENV=development until step 3 is complete.
```

## 2. Boot the stack

```sh
docker compose -f deploy/compose.prod.yml --env-file deploy/.env.prod up -d --build
docker compose -f deploy/compose.prod.yml ps
curl -sf http://127.0.0.1:3000/health/ready
```

`sazn-server` runs SQLx migrations (`0001..0009`) automatically on startup.

## 2b. Expose via Cloudflare Tunnel (optional, zero inbound ports)

Instead of opening port 80/443 or running Caddy/Nginx:

1. In **Cloudflare Zero Trust -> Networks -> Tunnels**, create a **Cloudflared** tunnel (remotely managed).
2. Add a Public Hostname (e.g. `api.sazn.example`) pointing to service `http://sazn-server:3000`.
3. Copy the tunnel token into `CLOUDFLARE_TUNNEL_TOKEN` in `deploy/.env.prod` (never commit it).
4. Start the stack with the `tunnel` profile:

```sh
docker compose -f deploy/compose.prod.yml --env-file deploy/.env.prod --profile tunnel up -d --build
```

`postgres` (`5432`) and `nexus-zt` (`3002`) remain completely unreachable from the internet. Optionally wrap the hostname with **Cloudflare Access** (free up to 50 users) for private beta gating before opening public traffic.

## 3. Connect the sidecar to the official global attestation counter (`0` -> `1` for real)

1. Wait until `nexus-zt` has created `/var/lib/nexus-zt/acp-signing-key.hex` (created on the first sealed receipt, or pre-generated as a 64-hex Ed25519 seed inside the volume with owner `nexuszt:nexuszt` and mode `0600`).
2. Compute `pubkey_b64` (strict Base64 of the raw 32-byte Ed25519 public key) and `log_id_hash = lowercase_hex(SHA-256(NEXUS_ZT_COUNTER_SALT || 0x0A || pubkey_bytes))`.
3. Register the **real production** instance (operator only):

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

4. Set `NEXUS_ZT_COUNTER_ENV=production` in `deploy/.env.prod` and restart only the sidecar:

```sh
docker compose -f deploy/compose.prod.yml --env-file deploy/.env.prod up -d nexus-zt
```

5. The first real sealed receipt from `sazn-server` (`POST /v1/acp/receipt`) will push `tree_size = 1` automatically and move the global public counter from `0` to **`1`**.

## Backups

Back up **both** volumes regularly:

- `postgres_data` (`pg_dump`)
- `nexus_state` (`acp-signing-key.hex`, `acp-receipts.jsonl`, and sidecar SQLite files)

Losing `acp-signing-key.hex` prevents reporting further monotonic increments under the registered `log_id_hash`.
