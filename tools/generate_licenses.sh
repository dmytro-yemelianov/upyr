#!/bin/sh
# Write THIRD_PARTY_LICENSES.md from Cargo.lock. With --check, only compare.
# Needs cargo-about 0.8.4; another version may order or word the list differently.
set -eu

cd "$(dirname "$0")/.."
OUT=THIRD_PARTY_LICENSES.md
if [ "${1:-}" = "--check" ]; then
    OUT=$(mktemp)
    trap 'rm -f "$OUT"' EXIT
fi
cargo about generate --locked --workspace about.hbs -o "$OUT"
if [ "${1:-}" = "--check" ]; then
    diff -u THIRD_PARTY_LICENSES.md "$OUT" ||
        { echo "run tools/generate_licenses.sh and commit the result" >&2; exit 1; }
fi
