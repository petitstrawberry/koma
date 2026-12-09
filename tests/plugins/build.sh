#!/bin/sh
# Builds probe.wasm, the WASI test plugin. It needs the wasm32-wasip2 target,
# which nixpkgs' Rust lacks: with rustup, `rustup target add wasm32-wasip2`.
set -eu
cd "$(dirname "$0")/probe"
cargo build --release --target wasm32-wasip2
cp target/wasm32-wasip2/release/probe.wasm ../probe.wasm
ls -l ../probe.wasm
