# Local CI for SAZN. Mirrors docs/BLUEPRINT.md §3.4 (Definition of Done).
# Usage: pwsh -File scripts/ci.ps1
$ErrorActionPreference = "Stop"

cargo fmt --all -- --check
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
