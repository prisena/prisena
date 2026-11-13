# Tokio implementation PRIMARY harness (uncompiled)

Install this directory as checks-primary under the actual frozen TokioR3 source
copy. This independent package uses lib.name=tokio and ../src/lib.rs as its
PRIMARY target. It preserves Tokio's production edition2021, Rust1.71 MSRV,
complete production feature/dependency/target/lint tables. It has no dev/test/
bench/example target or development dependency. The original published manifest
and archive are unchanged. No application pin or feature promotion is made.

Cargo.lock is only the actual Root-normalized R3 checks seed. Root must minimally
normalize the new synthetic package/path records offline, preserve every exact
registry version/source/checksum and the immutable SQLCipher Git pin, and verify
against the application's frozen lock. The existing complete inactive app graph
constraints and four selected source patches are preserved. The inactive Tokio
patch retains the same candidate source identity rather than adding a registry
Tokio version. No child metadata/build/check/clippy was executed.

Root should check and Clippy THIS PRIMARY library, not merely the dependent
five-test wrapper. Suggested separate modes (Root chooses actual selected full
feature closure from metadata): default-empty; ordinary macros,net,rt-multi-thread,
sync,time,io-util; native-current-funding plus that same ordinary feature closure.
Run cargo check --lib and cargo clippy --lib -- -D warnings for each; no --tests,
--all-targets or --all-features is implied. The original lints allow exactly the
upstream cfg names; do not silence implementation lints to pass this gate.

Package name includes the complete source-Rust fingerprint. For source mutation
proof, Root must also use a fresh case+whole-source+run identity primary target,
verify fresh:false for the exact source artifact, preserve source/dep-info/binary
hashes and run that exact binary if behavioral tests are later added. A passing
wrapper that never recompiles/lints this primary implementation is insufficient.
