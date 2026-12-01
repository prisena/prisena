# Iceberg plugin reintroduction dependency and semantic probe

This excluded Cargo workspace tests the official Iceberg provider against the
application's exact DataFusion 56.0.0 / Arrow and Parquet 60.2.0 cohort. Its own
`Cargo.lock` and `target/` never replace the application lockfile or artifacts.
It is a dependency/semantic proof, not an admitted plugin or native acceptance.

## Immutable official sources

| Package | Official source | Exact revision |
| --- | --- | --- |
| `iceberg-datafusion` 0.12.0 | `https://github.com/apache/datafusion-iceberg` | `ef8b51f958f66cd62ca939cb9fe4328e6abdbfac` |
| `iceberg` 0.10.1 | `https://github.com/apache/iceberg-rust` | `90e454aa51863afd0ad70dd92cf0a2aed1995e07` |

The provider was moved out of `iceberg-rust` in
[upstream #3228](https://github.com/apache/iceberg-rust/pull/3228). Its selected
[workspace manifest](https://github.com/apache/datafusion-iceberg/blob/ef8b51f958f66cd62ca939cb9fe4328e6abdbfac/Cargo.toml)
requires DataFusion 56 and pins the second revision above. The exact same Git
URL and revision are used for this spike's direct Iceberg dependency. The core
requires Rust 1.95; the repository's pinned tested toolchain is 1.98.1.

At this revision the official core also depends on the published `arrow-avro`
60.2.0 (crates.io, checksum
`ee843c3d6581309f43323ddb6a6e4a3a5e03b7318874128e3ab6eb6fda631ea3`, features
`deflate`, `snappy` and `zstd`). The application replaces that crate with its
inventoried checked reader of the same version
([ADR-0187](../../docs/decisions/0187-adopt-an-inventoried-checked-avro-reader.md)),
so `check_cohort.py` pins the published identity instead of matching it
against the application lock. This probe exercises the published reader only.

These are official upstream Git revisions, not published crate releases.
Application adoption requires a dependency-policy ADR, review of the resolved
lockfile, and a replacement policy. This probe does not approve a production
dependency or change the application's Rust floor. Do not float either Git
source to `main`, restore the archived DF54 pin, or bridge two `TableProvider`
trait families.

## Local verification on 2026-12-01

This run moved the probe to the DataFusion 56.0.0 / Arrow and Parquet 60.2.0
cohort and the revisions above. The sources changed only where the APIs did:
the provider constructors are now synchronous, so the five Query tests and
the `src/lib.rs` helper no longer await them. Every assertion is unchanged.
Test and helper names keep their original `df55` wording.

The lockfile was seeded from the checked-source harness lock
(`third_party/iceberg-rust/checks/Cargo.lock`), whose engine records equal
the application's. Cargo then restored the official Git sources and the
published `arrow-avro` and dropped the harness-only records. An offline
re-resolution from the same seed produced identical bytes. The lock has 442
packages. It shares 437 records with the harness lock, with the same
versions, sources, checksums and dependency edges. The remaining five records
are the three official Git packages, the published `arrow-avro` and this
probe's root package.

With Rust 1.98.1 (`rustc 1.98.1 (48a229cea 2026-09-01)`), a private target
and `--locked` on every Cargo command, the commands under [Run](#run) gave:

- `check_cohort.py` passed for all 47 engine packages; the official Git
  sources and the published `arrow-avro` matched exactly. The new engine
  package is `arrow-cmp`.
- rustfmt passed.
- All seven tests passed: two unit tests and five Snapshot/Query tests.
- All-target Clippy passed with `-D warnings`.
- `cargo tree -d` showed one version of every DataFusion, Arrow and Parquet
  package; only lower-level utilities are duplicated.
- With this lock as its baseline, `third_party/iceberg-rust/checks/verify-cohort.py`
  passed against the harness and application locks for all 47 engine
  packages. The harness's checked reader patch replaces the published
  `arrow-avro` record of this lock.

macOS `ld` again emitted the `__eh_frame` compact-unwind warning for the Query
test binary. It was not suppressed; this probe makes no performance claim.

## Local verification on 2026-10-22

This record is history: it covered the DataFusion 55.1.0 / Arrow and Parquet
59.3.0 cohort with `iceberg` at `5b82ab99aeaf50bf4f5b3b776ac9cd6380a5f3e3` and
`iceberg-datafusion` at `b641e5ebe9e92967499ae7e440ba10d7797712df`.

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

`src/lib.rs` accepts the exact official static provider as DataFusion 56.0.0's
`TableProvider`, and its helper calls the snapshot-specific constructor.
The lockfile must contain one DataFusion 56.0.0 and one Arrow/Parquet 60.2.0
family. Lower-level unrelated duplicate utility versions do not demonstrate
provider compatibility or incompatibility.

The independent lockfile is seeded from a lock that already carries the
application's resolved engine records, then resolved with only this spike's
manifest; the application lock is never written. This preserves exact
transitive engine versions too: a fresh Cargo resolution could select newer
compatible `datafusion-*` or `arrow-buffer` patches despite the top-level
pins. `check_cohort.py` rejects that drift and checks the two complete
official Git identities and the published `arrow-avro` identity. Profiles omit
debug info and incremental artifacts to keep this disposable proof's build
footprint bounded.

## Fixture provenance and assertions

`tests/exact_snapshot_query.rs` adapts the five deterministic tests from
`../iceberg-df54-route/tests/exact_snapshot_query.rs`, preserved on
`archive/v1-formats-20260926` at commit
`ba586c9175ae472aae8860a2ce224dc9df6dca9b`, source blob
`5f1f5b5e5cf9f1eba7f94bff3c59c72db50d8cf0` (SHA-256
`81a30b4247aadef48eb574ea134b987d5129debaff09575a94c627296d823118`).
It regenerates temporary fixtures using the
selected official Iceberg Manifest/Manifest List writer and Arrow 60.2 Parquet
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
