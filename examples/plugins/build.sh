#!/bin/sh
# Builds the example plugins into qr.wasm and chart.wasm next to this script.
# Needs the wasm32-unknown-unknown target, lld and wasm-tools: `nix develop`
# in the mekuru repository has them.
set -eu
cd "$(dirname "$0")"
cargo build --release --target wasm32-unknown-unknown
for p in qr chart; do
    wasm-tools component new "target/wasm32-unknown-unknown/release/$p.wasm" -o "$p.wasm"
    wasm-tools validate "$p.wasm"
done
ls -l qr.wasm chart.wasm
