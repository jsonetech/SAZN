#!/usr/bin/env bash
# RS-12 gate: the client WASM must not carry KKG or safety knowledge.
#
# Builds the hydrate client artifact and audits its bytes. The marker list and
# the audit itself live in crates/sazn-web/tests/wasm_audit.rs, so the gate and
# the test suite can never disagree about what counts as a leak.
#
# Usage: scripts/audit-wasm.sh
#   SAZN_WASM_PROFILE  cargo profile to build (default wasm-release)
#   SAZN_SKIP_BUILD=1  audit an already built artifact
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

profile="${SAZN_WASM_PROFILE:-wasm-release}"
wasm="target/wasm32-unknown-unknown/$profile/sazn_web.wasm"

if [ "${SAZN_SKIP_BUILD:-0}" != "1" ]; then
    cargo rustc -p sazn-web --no-default-features --features hydrate \
        --target wasm32-unknown-unknown --profile "$profile" --crate-type cdylib
fi

[ -f "$wasm" ] || {
    echo "FAIL: $wasm not found; build it first or unset SAZN_SKIP_BUILD" >&2
    exit 1
}

bytes=$(wc -c < "$wasm")
gzip_bytes=$(gzip -9 -c "$wasm" | wc -c)
echo "wasm: $wasm ($bytes bytes, $gzip_bytes bytes gzipped)"

SAZN_WASM_PATH="$wasm" cargo test -p sazn-web --test wasm_audit --locked
echo "OK: $wasm carries none of the KKG/safety markers"
