#!/bin/sh
# Offline unit/fake-server checks of both routes (no containers, no network
# after the first `cargo fetch`). The container matrix is ./run.sh.
set -eu
cd "$(dirname "$0")"
cargo fmt -- --check
cargo test --locked --offline
cargo test --locked --offline --no-default-features
cargo clippy --all-targets --locked --offline -- -D warnings
cargo clippy --all-targets --locked --offline --no-default-features -- -D warnings
