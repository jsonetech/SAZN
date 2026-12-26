# Security Policy

## Reporting a Vulnerability

Please **do not** open public GitHub issues for security vulnerabilities.

Report vulnerabilities privately using [GitHub Security Advisories](https://github.com/jsonetech/SAZN/security/advisories/new). Include:

- Affected crate, route, or commit SHA
- Minimal reproduction steps or proof of concept
- Potential security impact (allergen-safety bypass, signature bypass, SSRF, secret leakage, or privilege escalation)

## Security Architecture & Known Risks

The full STRIDE overview, SSRF guardrails, prompt-injection defenses, key custody rules, and documented accepted risks live in [docs/SECURITY.md](docs/SECURITY.md).

Key hard rules enforced by CI/architecture gates (`cargo run -p xtask -- arch`):

- Secret crates (`sazn-kkg`, `sazn-safety`) are never linked into `sazn-client`, `sazn-web`, or `sazn-mcp`.
- `SAZN` integrates with `NexusZT` strictly over HTTP (`POST /v1/acp/receipt`) — never by linking `nexus-gateway`.
- Zero ad or tracking SDKs; no secrets committed to Git or logged in plaintext.
- When the `NexusZT` sidecar is unavailable, verdicts degrade honestly (`Unknown` / `SEAL_FAILED`), never to `Safe`.
