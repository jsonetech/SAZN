#!/usr/bin/env bash
# Reused from NexusZT scripts/anchor/verify-bundle.sh (Apache-2.0), as
# docs/SAFETY.md (TRUST.md §5) requires: SAZN does not fork the bundle format.
#
# Verify a Merkle anchor evidence bundle without the NexusZT repository.
#
# Needs only openssl, sha256sum and xxd. Checks, in order:
#   1. the receipt hashes to the leaf and the inclusion proof rebuilds the
#      checkpoint root at the checkpoint tree size (no other receipt needed);
#   2. root.bin carries that checkpoint root;
#   3. the TSA token covers root.bin and verifies against roots.pem.
#
# Usage: verify-bundle.sh <bundle-dir>
set -euo pipefail

bundle="${1:?usage: verify-bundle.sh <bundle-dir>}"
cd "$bundle"

hash_node() { # left_hex right_hex -> hex
    { printf '\x01'; printf '%s%s' "$1" "$2" | xxd -r -p; } | sha256sum | cut -d' ' -f1
}

root=$(sed -n 's/.*"root":"\([0-9a-f]*\)".*/\1/p' checkpoint.json)
tree_size=$(sed -n 's/.*"tree_size":\([0-9]*\).*/\1/p' checkpoint.json)
index=$(sed -n 's/.*"leaf_index":\([0-9]*\).*/\1/p' checkpoint.json)
if [ -z "$root" ] || [ -z "$tree_size" ] || [ -z "$index" ]; then
    echo "FAIL: checkpoint.json is incomplete" >&2
    exit 1
fi
[ "$tree_size" -ge 1 ] || { echo "FAIL: tree_size must be at least 1" >&2; exit 1; }

# RFC 9162 §2.1.3 inclusion verification, from the leaf and proof alone.
leaf=$({ printf '\x00'; cat receipt.canonical.json; } | sha256sum | cut -d' ' -f1)
current="$leaf"
fn="$index"
sn=$((tree_size - 1))
while read -r sibling; do
    [ -n "$sibling" ] || continue
    [ "$sn" -ne 0 ] || { echo "FAIL: the proof is longer than the tree" >&2; exit 1; }
    if [ $((fn % 2)) -eq 1 ] || [ "$fn" -eq "$sn" ]; then
        current=$(hash_node "$sibling" "$current")
        if [ $((fn % 2)) -eq 0 ]; then
            while [ $((fn % 2)) -eq 0 ] && [ "$fn" -ne 0 ]; do
                fn=$((fn / 2))
                sn=$((sn / 2))
            done
        fi
    else
        current=$(hash_node "$current" "$sibling")
    fi
    fn=$((fn / 2))
    sn=$((sn / 2))
done < inclusion-proof.txt

[ "$sn" -eq 0 ] || { echo "FAIL: the proof does not reach the tree size" >&2; exit 1; }
if [ "$current" != "$root" ]; then
    echo "FAIL: the receipt and proof rebuild $current, not the checkpoint root $root" >&2
    exit 1
fi
echo "OK: receipt $index is a leaf of a tree of $tree_size leaves with root $root"

printf '%s' "$root" | xxd -r -p > root.check.bin
cmp -s root.check.bin root.bin || { echo "FAIL: root.bin does not carry the checkpoint root" >&2; exit 1; }

tokens=0
for token in token-*.tsr; do
    [ -f "$token" ] || continue
    tokens=$((tokens + 1))
    openssl ts -verify -data root.bin -in "$token" -CAfile roots.pem -untrusted signer.pem >/dev/null 2>&1 \
        || { echo "FAIL: $token does not cover the root or does not verify against roots.pem" >&2; exit 1; }
    echo "OK: $token covers the root and verifies against roots.pem"
done
[ "$tokens" -ge 1 ] || { echo "FAIL: the bundle has no token" >&2; exit 1; }

echo "VERIFIED: the receipt is included in the anchored checkpoint"
