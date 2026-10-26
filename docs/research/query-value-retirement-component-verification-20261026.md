# Query value retirement: component verification — 2026-10-26

This records the neutral optional SDK/Worker lifecycle candidate under
[Proposed ADR-0220](../decisions/0220-retire-query-values-after-owned-consumers.md).
It implements no reader, Arrow control profile or production row capability.
Every existing native caller retains the hook's absent default. Synthetic
opt-in values test the lifecycle with a real original Query pool reservation;
their 4 KiB fixture payment is not a production W declaration or allocator bound.

## Source and execution cohort

The isolated `codex/duckdb-value-retirement` worktree starts at
`800ff94dc312d339bc627c375fbeded57798dd49`. The executed candidate is uncommitted
source with these SHA-256 identities; documentation-only reconciliation followed
without further Rust changes:

| File | SHA-256 |
| --- | --- |
| `crates/prisena-plugin-sdk/src/adapter.rs` | `8e4dbb35ef37d456fc586ca53e14db775fc2b8a43bfdea5b49483eaa67de307f` |
| `crates/prisena-default-worker/src/lib.rs` | `e59e19e2ab04abc289408ee7bf6bbc154ed6d0d10cb3b5e8d5f98a3c65281679` |
| `crates/prisena-default-worker/src/query_engine.rs` | `8e62f3be51dce7f54622ede72de15a62df6e8ae13bfbd0506ccf3fc135e2deab` |
| `crates/prisena-default-worker/src/query_values.rs` | `97bc0c6010b366e24578927661016afb1c586cb8ee5d61b54b57aac2b7ad2544` |
| `crates/prisena-default-worker/src/query_values_tests.rs` | `1bb8cce053aea21e48e736de2a8f828ee1260e9ddd4cf712f6b5a9cdaaff2be1` |

The native macOS ARM host used pinned Rust 1.98.1, one Cargo job, incremental
off and dev/test debug information off. It reused the task-owned cached target
and private Cargo home naturally. No manifests, lockfile, generated wire or
DuckDB/native features changed; no bundled DuckDB core build was invoked.

## Focused automated results

```sh
cargo test --locked --offline -j1 -p prisena-plugin-sdk --all-features adapter::tests
cargo test --locked --offline -j1 -p prisena-default-worker --no-default-features \
  --features plugin-parquet,query,generate query_values::
cargo clippy --locked --offline -j1 -p prisena-plugin-sdk --all-features --all-targets -- -D warnings
cargo clippy --locked --offline -j1 -p prisena-default-worker --no-default-features \
  --features plugin-parquet,query,generate --all-targets -- -D warnings
```

SDK adapter tests pass **3**, with 134 other unit tests filtered out and the
separate remote test filtered. Worker retirement tests pass **8**, with 124
other tests filtered. Both affected all-target strict checks pass. These are
focused component results, not full SDK/Worker test totals or a selection matrix.
The unchanged external Delta dependency emits its existing eight warnings;
tests retain the Apple linker `__eh_frame` advisory, and the existing
`proc-macro-error2` future-incompatibility note remains. No workspace Clippy
warning or warning-suppression workaround was introduced.

The first attempt stopped during dependency compilation when free disk crossed
the agreed 4 GiB guard. It ran no tests and is not counted as a pass or a test
failure. After authorized cleanup and exclusive cache handoff, the same commands
resumed with preserved partial artifacts and all four stages completed. The
native-core invocation guard remained unchanged. Raw logs and command/environment
status are retained under `.scratch/p5a-*.log` and
`.scratch/p5a-focused-gate-status.json`; the disk-stop files carry `first-stop`.

## What the tests establish

A synthetic Arrow Buffer owner and actual QueryMemoryPool reservation remain
paid while a retained RecordBatch or extracted raw Buffer alias exists. The
closed continuation returns encoded bytes only, and its original consumers
drop before the retirement callback. Exact native allocation/Layout proof is
outside these fixtures.

Tests cover successful retirement, encoding failure and cancellation preserving
their original causes, original work panic resumed after cleanup, callback
refusal/panic, layout rejection before execution, and a real Tokio runtime's
blocking-work cleanup after source stop. A residual raw alias causes retirement
refusal; poisoning the original ledger precedes owner Drop, preserves the last
trustworthy charge and prevents a later healthy account on that epoch. There is
no new allowance, source capability, replacement runtime or detached reaper.

An independent read-only audit reports zero concrete ownership/unwind/account
findings at these source hashes. The reviewer ran no builds and made no edits.

## Remaining gates

The broad workspace/selection/native existing-caller gates remain separate after
integration. Production Some adoption, finite original-W/control Layout proofs,
raw-buffer/Array weak-alias retirement, actual native cursors, selected-table
Preview and multi-table Query require their own P5 implementation and artifact
cohorts. P4 metadata and P3 catalog evidence do not qualify those row paths.
