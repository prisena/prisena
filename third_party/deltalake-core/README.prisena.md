# Delta provider read-context source

This is an inventoried copy of the complete published deltalake-core 1.1.2
archive. Only the independent checks/ workspace selects its read-context patch.
[ADR-0194](../../docs/decisions/0194-inventory-delta-provider-read-context-source.md)
records its original source policy;
[ADR-0195](../../docs/decisions/0195-admit-owned-checked-data-handoff.md)
adds the excluded custom FileSource and owned-buffer handoff. It is excluded from the application workspace and changes neither the root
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

## Custom FileSource and finite owned proof

The explicit DeltaFileSource choice keeps the old Parquet factory path and adds
an optional caller-owned FileSource. Delta validates complete TableSchema
roles/order, no initial projection/filter and no byte-range repartitioning.
Custom failures never construct a stock factory. Residual predicates precede
safe limits; DV input keeps every selected file's physical positions until its
mask is applied. The exact official whole-file file-ID predicate may still
keep/drop a file, without claiming avoided reads.

The checked-data feature uses actual checked Page/RowGroups batches and SDK
blocking_batch_source beneath the real DeltaScanExec. Its current-Query owner
retains explicit batch leases and the same prior 96 MiB pool reservation after
producer/stream EOF. The helper's 64 MiB joint ledger includes live retained
batches. Caller containers and physical-to-Delta adaptation are separately
prepaid within that prior allowance. A naked Arrow clone does not carry a lease;
the finite proof retains its Query owner until every derived buffer is dead.

FileSource cannot obtain an execution TaskContext from its opener API. The
adapter binds its captured Session/runtime/pool/frozen options and validates
the actual execution context at the outer DeltaScanExec before child work.
Executing a separately extracted child, legacy provider or CDF route is outside
this complete-plan proof. It creates no replacement runtime or Session.

This is a finite whole-input proof: 64 files/8 MiB aggregate source, 64 file
executions, 256 retained batches per file, existing 16,384-row physical profile.
The test-only physical-position trace caps cumulative observed source rows at
16,384 across this Query scope. The [P4b proof record](../../docs/research/delta-owned-checked-data-proof-20261023.md)
records source-bound gates and separates affected existing-caller native regression from Delta row adoption.
The adapter currently admits Boolean/Int32/Int64/Utf8/Binary, exact file-ID
partitions and physical RowNumber, with explicit nullable-evolution rules.
Its current-Query registration mutex atomically closes all future source
registration before draining the captured SDK producers. A complete plan
already past execution validation still cannot register later work. Cancellation
keeps its original error. Empty active inventories bind at the actual metadata
engine hook and return COUNT 0 without a data reader or source reservation.
Unsupported casts/views/nesting refuse. Metadata replay and DV conversion still
delegate trusted fixture handlers, not production admission.

## Explicit checked-range caller

The same checked-data proof can select an explicit Ranges mode beside Captured.
Its finite immutable fixture source implements the shared helper's
`ExactRangeSource`: real bounded copies distinguish framing/footer from column
requests and retain the original working permit in returned Bytes. Prepared
sources share their cumulative IO account across fresh scans; source owners
contain no Query scope or lease-registry back-reference. Both modes use one
physical-to-Delta adaptation loop under the real official DeltaScanExec, the
same current-pool prepayment and retained-output lease registry.

[ADR-0197](../../docs/decisions/0197-admit-explicit-checked-column-range-source-profile.md)
selects the helper's narrow source profile without changing any decoder ceiling.
Actual range-mode regressions cover plans/metrics, rows/global positions/DVs,
filter-before-limit, COUNT/self-join, pool/context refusal, registration closure,
retained array aliases and delivered callback bytes. This source remains finite
and preallocated; it grants no descriptor, current-Query production funding,
checked metadata/DV constructor or native Delta row authority. No vendor core
patch or root dependency policy changes in this slice.

## Independent checks and remaining authority

checks/Cargo.toml selects this core only through its local source patch. Its
lock preserves 433 other P1 registry identities, adds one local harness and
26 exact package identities already in the application lock. Three enumerated
feature-edge additions come from the optional SDK dependency; verify-cohort.py
checks the complete allowlist, sources/checksums and baseline dependency edges. DataFusion stays 55.1.0,
Arrow/Parquet 59.3.0 and object_store 0.13.2. The kernel 0.28.1 and default
engine 0.28.0 remain the exact published registry packages. The excluded
workspace requires Rust 1.95; it does not change Prisena's application floor.

Run from the repository root:

    python3 third_party/deltalake-core/verify-source.py
    python3 third_party/deltalake-core/checks/verify-cohort.py
    cargo test --manifest-path third_party/deltalake-core/checks/Cargo.toml --lib --locked --offline -j 2
    cargo test --manifest-path third_party/deltalake-core/checks/Cargo.toml --features checked-data --lib --locked --offline -j 2
    cargo fmt --manifest-path third_party/deltalake-core/checks/Cargo.toml -- --check
    cargo clippy --manifest-path third_party/deltalake-core/checks/Cargo.toml --all-targets --locked --offline -j 2 -- -D warnings
    cargo clippy --manifest-path third_party/deltalake-core/checks/Cargo.toml --features checked-data --all-targets --locked --offline -j 2 -- -D warnings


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

The captured/range proofs do not supply the production descriptor-backed profile,
complete checked JSON/checkpoint engine, DV framing/Roaring/mask preflight,
finite descriptor-backed closure or whole-Query producer-drain proof.
Those are later P4 admission and native Preview/SQL gates. The current app
continues to expose Delta metadata only; Iceberg and P4–P8 remain required.
