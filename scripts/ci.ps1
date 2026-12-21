# Local CI for SAZN. Mirrors docs/BLUEPRINT.md §3.4 (Definition of Done).
# Usage: pwsh -File scripts/ci.ps1
$ErrorActionPreference = "Stop"

cargo fmt -p sazn-core -p sazn-kkg -p sazn-safety -p sazn-proto -p sazn-receipt -p sazn-server -p sazn-client -p sazn-web -p sazn-nexus -p sazn-mcp -p corpus-extract -p corpus-dedupe -p corpus-chunk -p corpus-vector -p corpus-attest -p corpus-gapscan -p demo-runner -p sazn-rag-eval -p xtask -- --check
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

cargo clippy --workspace --all-targets --locked -- -D warnings
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

cargo test --workspace --locked
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

cargo run -p xtask -- arch
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

cargo deny check bans sources licenses
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

cargo build -p sazn-core --target wasm32-unknown-unknown
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "ci: OK"
