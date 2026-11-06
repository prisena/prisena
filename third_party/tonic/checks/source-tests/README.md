# Actual primary Tonic source cohort

This primary library is the actual ../../src/lib.rs named tonic. Package version
0.14.6 deliberately preserves the source env!(CARGO_PKG_VERSION) user-agent;
primary Rust floor 1.88 and clippy floor match the immutable source manifest.
Root executes 1.98.1; no original-toolchain compiler claim is made.

The full selected transport/server/channel/router/codegen default feature cohort
and its original optional/default-feature behavior are retained. Nonselected
TLS/compression feature names are declared only for cfg checking, with empty
lists and no extra dependencies; this harness does NOT qualify or support those
profiles or --all-features. All selected direct and reachable dependency versions
match the application's exact source/checksum cohort. Byte/HTTP/h2/Hyper path
patches select the same coordinated source tree. Root normalizes the independent
Cargo.lock once and records it; child did not create or modify a lock.

Only quickcheck 1.1.0 and quickcheck_macros 1.2.0 are upstream test-only package
additions, pinned to the immutable original Tonic lock. Quickcheck logging is
disabled; property generation/assertions remain. static_assertions 1.1.0 and all
proc-macro/rand/transitive packages already belong to the exact application graph.
The original bench-only bencher and optional logging graph are not selected.
quickcheck_macros checksum is
a9a28b8493dd664c8b171dd944da82d933f7d456b829bfb236738e1fe06c5ba4;
quickcheck checksum is
95c589f335db0f6aaa168a7cd27b1fc6920f5e1470c804f814d9cd6e62a0f70b.

Coordinator commands after lock normalization, from this Tonic directory:

    cargo +1.98.1 test --manifest-path checks/source-tests/Cargo.toml --lib --locked --offline -- --test-threads=1
    cargo +1.98.1 test --manifest-path checks/source-tests/Cargo.toml --doc --locked --offline
    CLIPPY_CONF_DIR=checks/source-tests cargo +1.98.1 clippy --manifest-path checks/source-tests/Cargo.toml --lib --tests --locked --offline -- -D warnings
    python3 checks/verify-source-cohort.py --application-lock <actual-application-lock>

The private native_encoded tests execute from this ACTUAL source primary target,
including raw protobuf identity, paid-prefix/alias retention, allocation-free
input/funding refusal and the exact timeout unit rule. Dependency-only harnesses
do not execute them or lint the production library. Full source/current/base/
caller/native qualification remains separate and no Some profile is opened.
