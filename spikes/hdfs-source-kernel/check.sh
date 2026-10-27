#!/bin/sh
set -eu
cd "$(dirname "$0")"
: "${CARGO_TARGET_DIR:?Set CARGO_TARGET_DIR to a separate disposable target directory}"
cargo fmt --manifest-path Cargo.toml -- --check
cargo test --manifest-path Cargo.toml --locked --offline
cargo clippy --manifest-path Cargo.toml --all-targets --locked --offline -- -D warnings
