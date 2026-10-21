# Iceberg plugin reintroduction dependency and semantic probe

This excluded Cargo workspace tests the official Iceberg provider against the
application's exact DataFusion 55.1.0 / Arrow and Parquet 59.3.0 cohort. Its own
`Cargo.lock` and `target/` never replace the application lockfile or artifacts.
It is a dependency/semantic proof, not an admitted plugin or native acceptance.

## Immutable official sources

| Package | Official source | Exact revision |
| --- | --- | --- |
| `iceberg-datafusion` 0.12.0 | `https://github.com/apache/datafusion-iceberg` | `b641e5ebe9e92967499ae7e440ba10d7797712df` |
| `iceberg` 0.10.1 | `https://github.com/apache/iceberg-rust` | `5b82ab99aeaf50bf4f5b3b776ac9cd6380a5f3e3` |

The provider was moved out of `iceberg-rust` in
[upstream #3228](https://github.com/apache/iceberg-rust/pull/3228). Its selected
[workspace manifest](https://github.com/apache/datafusion-iceberg/blob/b641e5ebe9e92967499ae7e440ba10d7797712df/Cargo.toml)
requires DataFusion 55 and pins the second revision above. The exact same Git
URL and revision are used for this spike's direct Iceberg dependency. The core
requires Rust 1.95; the repository's pinned tested toolchain is 1.98.1.

These are official upstream Git revisions, not published crate releases.
Application adoption requires a dependency-policy ADR, review of the resolved
lockfile, and a replacement policy. This probe does not approve a production
dependency or change the application's Rust floor. Do not float either Git
source to `main`, restore the archived DF54 pin, or bridge two `TableProvider`
trait families.

## Local verification on 2026-10-22

With the repository's Rust 1.98.1 toolchain, the cohort checker passed for all
46 engine packages, rustfmt passed, all seven tests passed (two unit and five
Snapshot/Query tests), and all-target Clippy passed with `-D warnings`.
macOS `ld` emitted a linker warning for the large unoptimized Query test
binary: its `__eh_frame` section exceeds the 16 MiB compact-unwind offset
limit, which may affect exception-unwinding performance. Tests still passed;
the warning was not suppressed. This probe makes no performance claim.

## Run

Run from the repository root with the pinned toolchain. Keep this target
private to this probe; do not set it to another checkout's Cargo target.
The lockfile-cohort checker requires Python 3.11 or newer (`tomllib`).

```sh
python3 spikes/iceberg-plugin-reintroduction/check_cohort.py
cargo fmt --manifest-path spikes/iceberg-plugin-reintroduction/Cargo.toml --all -- --check
cargo test --manifest-path spikes/iceberg-plugin-reintroduction/Cargo.toml --locked --jobs 2
cargo clippy --manifest-path spikes/iceberg-plugin-reintroduction/Cargo.toml --all-targets --locked --jobs 2 -- -D warnings
cargo tree --manifest-path spikes/iceberg-plugin-reintroduction/Cargo.toml --locked -d
```

`src/lib.rs` accepts the exact official static provider as DataFusion 55.1.0's
`TableProvider`, and its helper calls the snapshot-specific constructor.
The lockfile must contain one DataFusion 55.1.0 and one Arrow/Parquet 59.3.0
family. Lower-level unrelated duplicate utility versions do not demonstrate
provider compatibility or incompatibility.

The independent lockfile was seeded from the application's resolved lock,
then resolved with only this spike's manifest; the application lock was never
written. This preserves exact transitive engine versions too: a fresh Cargo
resolution could select newer compatible `datafusion-*` or `arrow-buffer`
patches despite the top-level pins. `check_cohort.py` rejects that drift and
checks the two complete official Git identities. Profiles omit debug info and
incremental artifacts to keep this disposable proof's build footprint bounded.

## Fixture provenance and assertions

`tests/exact_snapshot_query.rs` adapts the five deterministic tests from
`../iceberg-df54-route/tests/exact_snapshot_query.rs`, preserved on
`archive/v1-formats-20260926` at commit
`ba586c9175ae472aae8860a2ce224dc9df6dca9b`, source blob
`5f1f5b5e5cf9f1eba7f94bff3c59c72db50d8cf0` (SHA-256
`81a30b4247aadef48eb574ea134b987d5129debaff09575a94c627296d823118`).
It regenerates temporary fixtures using the
selected official Iceberg Manifest/Manifest List writer and Arrow59.3 Parquet
writer interfaces. No tracked binary fixture or historical source is changed.
Each query now uses the probe's caller-filled `FrozenInventory`, rather than
the filesystem storage used by the older probe.

The matrix asserts:

- v1 and v2 read the explicitly selected historical Snapshot while metadata's
  current Snapshot and `main` point at a newer empty Snapshot;
- explicitly selecting that empty Snapshot yields zero rows;
- the v2 position and equality delete files remove the fixed literal rows
  `2/east` and `3/west`, leaving exactly `1/east` and `4/west`;
- field IDs preserve a renamed Parquet column, and projection, filter, order
  and limit return the exact surviving value through the executed physical
  plan;
- identity-to-truncate partition evolution prunes the two deliberately absent
  west data files and preserves strict equality-delete / inclusive
  position-delete sequence association and partition scoping.

The static tables disable the upstream metadata cache as the historical
DF54 route did. The query sees exact retained structural bytes and a fixed
member inventory, so a cache refresh is unnecessary. The tests keep the
historical v1 case whose Snapshot has no schema ID.

The frozen store has no source-open, network, catalog, credential, or default
backend. Unknown paths fail, every `Storage` mutation method fails, and
deserialization restores an empty inventory rather than usable authority.
Tests exercise all mutation methods and unknown read methods plus range
bounds. Fixture copying is limited to 128 files and 16 MiB; this small probe
copies complete disposable files and makes no product retention/memory claim.

## Historical local feature inventory

The archived leaf `crates/prisena-iceberg` implemented bounded v1/v2 metadata
and complete selected-Snapshot Manifest capture, selected schema/field IDs,
Partition Specs, Sort Orders, Manifest occurrences and shared artifacts,
entries, active data/delete identities, retained raw windows, and exact static
Snapshot Query with a frozen read inventory and post-query revision guard.
Its tests included bound overflows, conflicting identities/metrics, malformed
split offsets/equality IDs, symlink escape, source drift, empty Snapshots, and
v3/encryption/Puffin rejection. Those behaviors remain migration requirements
or explicit scope choices; this smaller dependency probe does not re-prove
the full leaf, captured-account, or application lifecycle.

## Remaining gates

The matrix uses one writer/reader family and fixed literal expected rows.
The independent Java observer under `../iceberg-independent-observer/` still
targets the old removed application leaf and DF54. It must be adapted and run
against the new leaf before claiming independent result acceptance.

No source descriptor transfer, confined Worker member reads, metadata picker,
recognition, generic Inspection Document, Session admission, cancellation,
revision-validation implementation, bounded provider allocations, shared
Query accounting, framed Run Evidence delivery, native UI, or packaging is
proved here. In particular, caller-owned storage is a necessary injection
seam; it does not itself prove the admitted native process can read directory
members under the current Seatbelt profile. Remote access, catalogs,
generation, v3/deletion vectors, encryption, Puffin, and ORC/Avro member Query
remain outside this local read-only probe.
