#!/bin/sh
# Builds rules.wasm, the company's rules (crates/omsi-company-wasm). Needs the target wasm32-unknown-unknown.
set -e
cd "$(dirname "$0")/../.."
export CARGO_PROFILE_RELEASE_OPT_LEVEL=s CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
export CARGO_PROFILE_RELEASE_PANIC=abort CARGO_PROFILE_RELEASE_STRIP=symbols CARGO_PROFILE_RELEASE_DEBUG=0
cargo build --locked --release --target wasm32-unknown-unknown -p omsi-company-wasm
cp "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/release/omsi_company_wasm.wasm" services/companies/rules.wasm
