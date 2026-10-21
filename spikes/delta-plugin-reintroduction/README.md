# Published Delta route for the current plugin architecture

> **EXCLUDED PROBE — NO APPLICATION SUPPORT OR SOURCE AUTHORITY**

This independent workspace evaluates the published Delta query reader against
Prisena's current engine. It never enters the application workspace, changes its
lockfile, or supplies a plugin, native capture implementation or frontend route.
The caller store is an in-memory test double seeded with bounded fixtures; its
audit is test evidence, not a production resource limit, descriptor/revision
guard, cancellation mechanism or Seatbelt acceptance.

## Dependency identity

- Published `deltalake = 1.1.2`, `deltalake-core = 1.1.2`, default features off,
  `datafusion` and `rustls` on. No cloud/catalog/ambient-credential feature is
  selected. Their source tag is `rust-v1.1.2`, immutable commit
  `9308b125a5451c8ba425b3c536284bc530128e6c`.
- DataFusion and its complete resolved family are `55.1.0`; Arrow/Parquet and
  their family are `59.3.0`; `object_store` is `0.13.2`. The separate lock was
  seeded from the application lock to retain its existing cohort, then resolved
  and pruned for this workspace. Direct protobuf-helper pins prevent the newly
  introduced helpers from selecting compatible-but-different `55.2.0` packages.
- Published `buoyant_kernel = 0.28.1`, `buoyant_kernel_engine = 0.28.0`; the
  lockfile fixes the entire registry graph. No Git dependency or source patch.
- The candidate requires Rust 1.95; Prisena's pinned 1.98.1 toolchain satisfies
  it. This probe does not change the application's documented toolchain floor.

In contrast, the archived implementation used a DF54 Git revision and a kernel
compatibility patch. Those identities are historical evidence, not a new pin.
The immutable official [workspace manifest](https://github.com/delta-io/delta-rs/blob/9308b125a5451c8ba425b3c536284bc530128e6c/Cargo.toml),
[core manifest](https://github.com/delta-io/delta-rs/blob/9308b125a5451c8ba425b3c536284bc530128e6c/crates/core/Cargo.toml)
and [facade manifest](https://github.com/delta-io/delta-rs/blob/9308b125a5451c8ba425b3c536284bc530128e6c/crates/deltalake/Cargo.toml)
record the source cohort. The core package's `.cargo_vcs_info.json` reports this
commit with `dirty: true`, so the Git tag alone is not claimed to identify all
published source bytes; the registry source/checksum entries in this workspace's
lock record the exact packages actually resolved and tested.

## API differences

The snapshot-aware implementation is internally named `DeltaScan`, but the
public re-export remains `delta_datafusion::DeltaScanNext`. The compile probe
uses that public name, not the unrelated private legacy `DeltaScan` type.
`DeltaTable::table_provider()` now returns a builder which implements
`IntoFuture`, preserving `.table_provider().await`; explicit `.build().await`
also works. `DeltaTableBuilder::with_storage_backend` and `.with_version`
retain caller-owned store injection and exact-version selection. Tests register
the real provider directly in the exact DF55 runtime. A Parquet `ListingTable`
would discard log reconciliation, deletion vectors and logical column mapping
and is never used here.

## Matrix

On 2026-10-22 the locked, offline matrix passed all 13 tests (2 interface/store,
7 official-fixture correctness, 2 generated schema and 2 provenance/cohort).
Rustfmt and all-targets Clippy with `-D warnings` also passed.
The standalone cohort checker confirmed 47 shared packages retain the
application's source and checksum, with exactly three new `55.1.0` protobuf
helpers. Each gate below is independent; these results do not establish
production bounds or native plugin acceptance.

| Gate | Assertion |
| --- | --- |
| Provider trait | `DeltaScanNext` implements the exact DataFusion `TableProvider` |
| Exact versions / Remove+Add / DV | V0 physical sum 45; V1 logical sum 36 and keep mask excluding physical rows 0 and 9; the real external DV bytes are read |
| DV aggregate statistics | V1 `COUNT(*)` is 8, never physical count 10 |
| Name mapping / partition / stats | Logical names query five rows; partition and mapped-statistics predicates read the expected Parquet file; fully pruned query reads none |
| ID and nested mapping | Deterministic Arrow field-ID fixture returns logical `(1, Ada), (2, Lin)` |
| Schema evolution | Three exact versions keep prior rows and fill the added column with null |
| V1 checkpoint | Version 10 reconstructs eleven rows and sums the payload column `version` to 45 through the checkpoint |
| V2 JSON checkpoint + sidecar | Version 9 loads the real JSON/sidecar and returns ID sum 990 |
| Protocol rejection | Unknown reader feature fails before data reads |
| Path authority | External DV fails without a foreign-path read; catalog-managed path-only Open fails |
| Mutations | All five ObjectStore mutation surfaces fail and preserve the seed; successful reader paths have zero attempted writes |
| Fixture provenance | Complete regular-file set equals the 66-entry inventory; no duplicate paths or symlinks; every length and SHA-256 matches |

The immutable fixture subset is 133,757 bytes, copied unchanged from the
repository archive commit `ba586c9175ae472aae8860a2ce224dc9df6dca9b`. Its original
upstream source is Apache-2.0 `delta-io/delta-rs` commit
`20bdf3c2c62416923fe327bd0e41976627f143ec`, under
`crates/test/tests/data/`. `fixtures/inventory.json` records each archive path,
length and SHA-256; `fixtures/LICENSE.txt` retains its upstream license. Tests
seed private stores and never mutate the fixture files. The V1 fixture physically contains payload values `[0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9]`: a direct Arrow/Parquet read establishes those values independently of Delta replay, and the checkpoint query must return the same eleven rows and sum 45. The generated schema
fixtures mirror the archived semantic tests through the current Arrow writer;
they are not independent reference-engine results.

## Historical feature inventory and remaining admission work

| Historical feature | New-route status / required follow-up |
| --- | --- |
| Local exact-Version table inspection | Dependency semantics only; bounded capture and generic Document remain implementation work |
| Logical Preview / SQL | Real provider tested here; SDK rows encoding and QueryTableGuard lifecycle remain work |
| JSON/V1/V2 checkpoint, DV and mapping | Individual matrix above; malformed DV/storage modes, decompression/allocation and adversarial limits still need production admission |
| Multipart V1 checkpoints and checkpoint action occurrences | Not exercised by P1; production tests must distinguish reconstructed snapshot rows from unavailable decoded action-occurrence evidence |
| CDF | Not tested by this dependency probe; historical CDF and local-detail inventory must be reconciled in P4/P7 before completion; no current CDF Function exists |
| Parquet child structure/detail | Reuse current Parquet leaf semantics without restoring old per-format Workbench routes; not implemented here |
| Log/tombstone/provider-inventory pages | Historical arena and coverage rules are references; no zero-I/O new Document projection exists yet |
| Remote S3 and credentials | Deferred by the owner's scope; no remote authority or credential resolution is tested |
| Generate | Deferred; mutation-denying reader cannot publish a table |

Production admission must cap directory traversal, source bytes, JSON/action
depth and counts, checkpoint decompression, active-file inventory and retained
evidence before allocation, with cancellation checkpoints. The old leaf's
post-collection bounds and path reopening do not satisfy current contracts.
All member I/O must originate from the Host-delivered directory descriptor,
retain per-file observations, and validate the frozen provider-input closure
after a complete Query drain. The generic directory recognition/listing work,
native integration, unsupported-feature presentation and source-change tests
are separate gates. Passing this probe alone adopts no dependency.

## Re-run

Run from the repository root. The first run needs registry downloads; later
runs can append `--offline`. The cohort checker needs Python 3.11 or later
for its standard-library `tomllib`; no Python package installation is needed.

```sh
python3 spikes/delta-plugin-reintroduction/check_cohort.py
cargo test --manifest-path spikes/delta-plugin-reintroduction/Cargo.toml --locked -j 2
cargo fmt --manifest-path spikes/delta-plugin-reintroduction/Cargo.toml -- --check
cargo clippy --manifest-path spikes/delta-plugin-reintroduction/Cargo.toml --all-targets --locked -j 2 -- -D warnings
cargo tree --manifest-path spikes/delta-plugin-reintroduction/Cargo.toml --locked --prefix none
```

Each probe owns its disposable `target/`. Do not share a target between
worktrees or replace the application's release/sidecar artifacts.

The macOS unoptimized test linker emitted its large `__eh_frame` compact-unwind
warning; all test binaries linked and executed. Cargo also reports a future
incompatibility in transitive `proc-macro-error2 2.0.1`. Neither warning changes
the tested row results, and neither is silently presented as native acceptance.
