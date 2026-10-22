# Delta provider read-context source

This is an inventoried copy of the complete published deltalake-core 1.1.2
archive. Only the independent checks/ workspace selects its read-context patch.
[ADR-0194](../../docs/decisions/0194-inventory-delta-provider-read-context-source.md)
records its source policy. It is excluded from the application workspace and changes neither the root
Cargo.toml/Cargo.lock nor Delta's current metadata-only plugin capabilities.

## Source identity

- Published archive SHA-256: dbbe04f5de2041c60621db9c6ea1d12dcfe836f61d4c23c19c8dffc9e1d34d5c.
- Archive: 5,412,309 bytes; 4,036 regular files containing 18,019,405 bytes.
- The published .cargo_vcs_info.json identifies upstream commit
  9308b125a5451c8ba425b3c536284bc530128e6c with dirty: true. The Git commit
  alone therefore does not identify the selected published bytes.
- Cargo.toml, Cargo.toml.orig, Cargo.lock, LICENSE.txt and every unmodified
  published file retain their original bytes. The complete archive includes
  its own checkpoint fixtures, 1,557 Parquet files and a ZIP; these are
  upstream source inventory, not new application fixtures or build assets.
- source-inventory.json records every original/current file hash and the one
  added API module. read-context.patch is the exact seven-file modification
  plus that new module. verify-source.py checks the archive, full regular
  file set, fixed patch surface, manifests and exact diff without network
  access, extraction, source changes or compilation.

The snapshot retains the upstream Apache-2.0 license. Independent checks reuse
the separately inventoried P1 fixture subset through its public test helper.
No application input is passed through the stock handlers in this workspace.

## Read-context seam

The actual DeltaScanNext accepts one non-serializable DeltaReadContext.
Its actual scan Session reaches fresh metadata-engine and Parquet-factory
hooks. The separate DV physical-footer load also has an explicit hook;
a factory alone would miss that load. Exact inline/external DV descriptors
reach admission before kernel conversion. Full selected Add URLs and declared
sizes reach admission before query/fragment information is projected away,
including explicit selection and runtime pruning. Checked admission/cancel
errors propagate; default callers retain their existing optimization fallback.

Actual DeltaScanExec, streams, metadata engine facades, DV closures, factories
and readers retain the context. Handler/iterator-derived work must itself
retain its covering account and drain. No facade Arc or store read counter
proves an internal background runtime is quiescent. Default handler delegation
in trusted routing tests is not production source, parser or memory admission.

Checked scans disable the metadata-only DeltaScanMetaExec COUNT shortcut and
downgrade row/column statistics to inexact, so Add.numRecords cannot become an
exact answer. The actual source-backed DeltaScanExec remains the row provider.
A serialized checked provider retains its required-context flag and refuses
until explicitly rebound. The checked route refuses mutation entry points and
the bare-vector deletion_vectors export because that API cannot carry ownership
of its returned mask buffers. Default providers retain those upstream APIs.

## Independent checks and remaining authority

checks/Cargo.toml selects this core only through its local source patch. Its
lock preserves the P1 graph: 433 other registry package identities remain
unchanged; one local harness package is added. DataFusion stays 55.1.0,
Arrow/Parquet 59.3.0 and object_store 0.13.2. The kernel 0.28.1 and default
engine 0.28.0 remain the exact published registry packages. The excluded
workspace requires Rust 1.95; it does not change Prisena's application floor.

Run from the repository root:

    python3 third_party/deltalake-core/verify-source.py
    python3 third_party/deltalake-core/checks/verify-cohort.py
    cargo test --manifest-path third_party/deltalake-core/checks/Cargo.toml --lib --locked --offline -j 2
    cargo fmt --manifest-path third_party/deltalake-core/checks/Cargo.toml -- --check
    cargo clippy --manifest-path third_party/deltalake-core/checks/Cargo.toml --all-targets --locked --offline -j 2 -- -D warnings


Check the eight changed/new source files without reformatting immutable
upstream children:

    rustfmt --edition 2024 --check --config skip_children=true \
      third_party/deltalake-core/src/delta_datafusion/mod.rs \
      third_party/deltalake-core/src/delta_datafusion/read_context.rs \
      third_party/deltalake-core/src/delta_datafusion/table_provider.rs \
      third_party/deltalake-core/src/delta_datafusion/table_provider/next/mod.rs \
      third_party/deltalake-core/src/delta_datafusion/table_provider/next/scan/exec.rs \
      third_party/deltalake-core/src/delta_datafusion/table_provider/next/scan/mod.rs \
      third_party/deltalake-core/src/delta_datafusion/table_provider/next/scan/replay.rs \
      third_party/deltalake-core/src/delta_datafusion/table_provider/next/scan/runtime_filter.rs

The independent manifest uses ordinary Cargo profiles and its own target/.
Its source and cohort verifiers are separate gates. At clean implementation
2d9026e7, all 31 tests, strict harness Clippy, harness/source format and the
source/cohort gates pass. The [source-bound proof](../../docs/research/delta-provider-read-context-proof-20261022.md)
records actual producers, limits and corrected test assumptions. The path dependency
retains eight compiler warnings in untouched upstream code; the macOS test
linker also reports its large __eh_frame warning, and proc-macro-error2 2.0.1
has a future-incompatibility notice. These are disclosed separately from the
strict Clippy gate for the harness; no global lint suppression is selected.

This seam supplies no production checked JSON/checkpoint handler, streaming
Page/Arrow reader, DV framing/Roaring/mask preflight, finite descriptor-backed
input closure, frozen Query account or complete producer-drain proof.
Those are later P4 admission and native Preview/SQL gates. The current app
continues to expose Delta metadata only; Iceberg and P4–P8 remain required.
