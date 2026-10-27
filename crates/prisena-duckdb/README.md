# DuckDB native storage leaf

[ADR-0218](../../docs/decisions/0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md)
accepts the exact local-development native C++ funding exception after final
`cf2f1997b94702d893e80ba73150305c37620d65` gates. Open/catalog, selected-table Preview and schema-qualified
shared DataFusion Query retain actual managed P/W and source/Job/alias fences.
[The verification record](../../docs/research/duckdb-local-readonly-development-verification-20261027.md) binds native ARM rows to `5f7b5c47`
and integrated automation to `cf2f1997`, without relabelling either artifact as
built from a later docs commit. Heap/RSS/read volume and hard native-call
latency remain unmeasured. Intel is compile/link-only; broader release/product
promotion is separate. Default Parquet and the absence of DuckDB writes,
Generate, remote sources and arbitrary native SQL are unchanged.

The component and metadata checkpoints below remain historical at their named
sources; pending statements inside those checkpoints describe that stage.

The default feature is empty. Pure limits, identifiers and managed-capacity
tests compile no C++. Explicit `native` selects exact `libduckdb-sys 1.20000.0`,
defaults disabled, `bundled,capi-v1`, with Arrow 59.3.0. The application lock
remains authoritative. Native runtime witnesses must be exactly
`v2.0.0-dev88614` and `d54cbbe3df`; this published artifact is not relabelled.

## Interface and ownership

`Database::open` consumes a strong original read-only `Arc<File>`, frozen
`OpenLimits` and a cooperative cancellation/deadline control. The optional
borrowed Job checkpoint runs at the same call/loop fences, without a polling
task; the caller can preserve its exact source/admission failure. It accepts no
source path or user SQL. A fresh `duckdb_open_ext` receives only a stack-built
`/dev/fd/<actual-held-fd>` path. Required configuration is set before Open,
verified, and locked. The native engine's 64 MiB memory setting is only a
buffer-manager setting. Source size and revision observations are not read-byte
counters or content hashes.

The caller must obtain the original descriptor through the declared Host
read-lease policy. This leaf's regular-file/RO/size checks do not manufacture
the Host's shared OFD lease, exact selected-namespace sidecar observations or
source-authority proof. There is no whole-file copy, display-path fallback,
parent-directory grant or sandbox exception.

The application still requires established Worker confinement. FD identity
also needs a closed native locator: Darwin `realpath("/dev/fd/N")` can rewrite
the last component to the original basename, including another live numeric
FD. Scratch or unrelated directory grants can change that behavior. The owned
`fd_locator.cpp` injects a `VirtualFileSystem` with a closed local default before
Open, preserves the exact numeric locator without `realpath`, and delegates
only that original RO descriptor's native handle I/O. Every mutation, mmap,
directory/glob access and other named source path is refused. Its three fixed
WAL probes rely on the separately required Host admission, not a synthesized
claim from an arbitrary `File`. An independent post-Open path check is an
additional fence, not the pre-Open source-identity mechanism.

The fallible intrusive native owner debits its exact allocation layout and
retains the original FD. Its raw database is accessed only under exclusive
initial construction or the native call mutex. Last owner Drop closes native
state before releasing the original FD and owner quota. Shared `Database`
handles retain one original allowance. Returned catalog views borrow immutable
admitted metadata. Opaque `TableId` values include a checked monotonic database
identity; a different or later database cannot reuse an old ID by reusing an
allocator address.

The native content revision matches the SDK file witness: held device/inode,
size and mtime. A rename or rename-over can change ctime/link count without
changing that opened object or its bytes, so it does not invalidate the held
Session. Native opens continue through the exact original FD. Host namespace
admission (including its original no-follow/nlink/sidecar checks) is separate;
this revision rule changes none of those admission requirements.

Catalog SQL is fixed and uses fully qualified `system.main` builtins. Views are
listed without binding them. The leaf never calls global `duckdb_columns()`.
The pinned legacy VARCHAR API loses embedded NUL bytes. Every source catalog,
schema, table and view name therefore carries an original byte-length witness
from qualified `octet_length(encode(name))`; a mismatch refuses before identifier
admission or copying. The bridge rejects NUL in original column names before
the v1 C-string column getter can lose spelling. Unicode and quotes remain raw
identifier evidence rather than escaped display names.
Hierarchical schemas are refused explicitly; their short names cannot be
represented as another top-level literal schema. A top-level name containing
a literal dot is preserved as one component.
Base-column names/types come from targeted C API v1 descriptions. A private
targeted C++ bridge reads authoritative generated/default flags with typed
base-table lookup, exact names/OIDs/count, at most 64 caller-owned flag pairs,
and fixed caught errors. No C++ object crosses that ABI. `native/catalog_flags.cpp`,
`native/constraints.cpp`, `native/fd_locator.cpp` and `build.rs` are separate source/build inventory entries. Header/static-core,
compiler/stdlib, target and DEBUG alignment require an actual build/link gate.

Declared constraints use the same typed table/OID/count/context fences. A
two-pass native call first reports bounded exact output sizes, then writes
caller-owned integer records and a length-bearing UTF-8 arena allocated only
after managed admission. Retained metadata owns separate real debits; every
offset, length, association, kind and count is checked before publication.
No native object crosses the ABI. NOT NULL retains its logical column;
UNIQUE/PRIMARY KEY retain a complete grouped association; FOREIGN KEY retains
its normalized source/target groups and omits primary-side derived backreferences.
CHECK text is parsed-AST serialization without binding/evaluation, and its
column dependencies remain explicitly uncollected. Foreign references are
normalized native metadata, not evidence that the original DDL spelled them
explicitly. Text is a normalized declaration, not raw DDL or observed data
validity. Views report constraints uncollected rather than an empty declaration.

Whole-table eligibility requires an actual base table, no generated column,
and supported types for every column. Eligible tables expose their full native-
ordinal Arrow schema; unsupported tables and views remain explicit metadata.
`RowAvailability::Available` describes this candidate reader's closed policy,
not completed native acceptance. The candidate adapter publishes bounded
eligible-relation hints and providers only after its own complete preflight;
that callable path passes real in-process Hosted Jobs at `fe0bce50`, while
paired native application acceptance remains pending. Macros are never invoked
or treated as base-table providers.

The actual conversion maps Null, Boolean, signed and unsigned 8/16/32/64-bit
integers, Float32/64, Utf8, Binary and Date32 to their Arrow 59.3 equivalents.
Native timestamps map to second/millisecond/microsecond/nanosecond units;
timezone-aware timestamps map to microseconds with `UTC`. Date/timestamp
infinities refuse; floating-point NaN, infinities and negative zero retain their
bits. Whole-table eligibility applies before projection, including COUNT.

`Database::scan` accepts only a live opaque `TableId` and admitted original
column ordinals. Its quoted fixed base-column SQL accepts no native filter,
user SQL, function or LIMIT. Reordered/repeated projections are supported;
an empty projection uses literal `SELECT 1` and actual native row counts in
zero-column batches. Ordinary defaults remain stored declarations rather than
projected expressions. UTF-8 values preserve embedded NUL; BLOB values copy
their original byte lengths. Native date/timestamp infinities refuse explicitly.
There is no full-result materialization or MemTable.

Each cursor owns a fresh connection, with at most eight active cursors per
database. Excess admission refuses instead of waiting for a slot. Construction
submits a streaming pending result without executing tasks/fetching; the caller
can register the weak stop handle before the first `next_batch`. Individual
ordinary database/connection calls serialize under the per-database native
mutex. Copying an exclusively held fetched chunk, returned batches and bounded
consumer waits do not hold it. Stop upgrades the complete owner and uses the
connection slot's generation gate; its interrupt can run without the database
mutex to stop a busy call. Chunk/result/pending/prepared/
connection teardown precedes original database/FD release, including failures.
EOF, explicit close and Drop are idempotent.

## Managed capacity and explicit limits

One cumulative `ManagedBudget` admits actual raw allocation layouts before
allocation. Metadata uses fixed-capacity vectors and immutable intrusive byte
owners; there is no implicit growth. Last alias deallocates data and its owner
before reusable debit returns. Copies and overlapping buffers share the same
account, not cloned allowances. Returning errors uses fixed inline storage.

`ManagedBytes::into_arrow_buffer` uses Arrow 59.3 custom allocation ownership.
Every raw Buffer clone/slice retains the original data lease. The two opaque
Arc control allocations use a conservative source-qualified retained capacity
quote for the selected **no-pool** Arrow cohort. Their reservation is never
recycled at an earlier payload Drop and accumulates for the account lifetime.
It is reported separately, may exhaust the account, and does not claim account
zero. Feature adoption must reject Arrow `pool` until its control shape is
separately reviewed. This is not a guessed `blocking_source` working allowance;
the SDK's funding and drain contracts remain unchanged.

The candidate scan account consumes one actual prior working payment as an
opaque keeper and enforces one cumulative `ScanLimits::working_bytes()` cap.
Fixed registries strongly anchor original Array and Buffer nodes. Unique nodes
can be physically freed before reusable control tickets return; a weak Array
alias prevents that retirement. Raw Buffer slices preserve their data payment.
UTC datatype strings have separate strong anchors and paid controls: cloning a
datatype or retaining a weak timezone alias cannot release that debit merely
because the outer Array becomes unique. Schema-side timezone ownership needs
the caller's corresponding original planning owner.
Stop-control weak nodes retain their debit through last-strong payload Drop
until last-weak physical deallocation. The keeper allocation and paid native
Mutex storage also retire before releasing the original external payment.

`ScanValueRetirement` contains only values/account state, never source,
Database, Job or runtime. Source quiescence does not establish value retirement.
The candidate adapter retains this state through actual consumer destruction
using the single canonical `RetainedValueOwner` handoff in
[ADR-0222](../../docs/decisions/0222-retain-original-query-value-owners-through-result-encoding.md).
Retirement refusal conservatively retains the entire original value/payment
state; the existing Job account-zero fence must then fault rather than reuse
that payment. This adds no public poison API, second callback or extra credit.
Actual in-process Hosted tests at `fe0bce50` verify the original native Buffer
alias, retained real payment, runtime account fault and source FD/OFD retirement.
They do not qualify a confined OS process reap, GUI ownership or native heap.

All opaque Schema/Fields/RecordBatch container storage remains an explicit
bounded framework boundary. Constructor/overlap footprint is withheld before
construction for the account lifetime; Field payload uniqueness does not prove
private Fields Arc-slice destruction. This exception contains no source row
buffers or Array/Buffer controls and supplies no complete opaque-container
allocator/account-zero proof. Administrative registry storage remains paid
until the last retirement handle Drop.

Defaults are hard ceilings that a caller may narrow: original file 16 GiB;
64 schemas; 256 retained tables/views combined; 4,096 base columns total and
64 per base table; 4,096 retained constraints total and at most 64 native parsed
constraints per base table before filtering derived backreferences; identifier
1,024 UTF-8 bytes; other fields at most 4,096 bytes; copied metadata 8 MiB; managed
Open/catalog capacity 64 MiB. A count/length overflow refuses the entire
catalog. The candidate decoder enforces at most 8,192 rows, 1 MiB combined
data/offset/validity buffers, 4,096 bytes per selected variable cell, 4,096 live
Buffer slots, 4,096 live Array slots and 16 MiB cumulative managed capacity per
scan. Limits may narrow. Partial native-chunk windows fit the combined buffer
cap. Unselected columns are not projected into native chunks or copied into
Arrow; a selected oversized cell refuses. Registry/decoder overlap uses the
same original working payment, not an additional allowance.

C++ catalog/expression/storage allocations, decompression, native error
construction, allocator overhead, total RSS and actual physical reads remain
unqualified. Native OOM/crash/resource pressure remain development risks.
Open checks the stricter caller deadline and a ten-second cooperative cap.
The adapter's Preview and each Query scan use thirty-second controls, and the
final native source witness uses ten seconds, subject to stricter actual Job
checks. Native calls and blocking mutex waits may overrun these checkpoints.
The locked five-second native statement setting is also cooperative; it is no
hard Open/syscall timeout or full native allocator bound. Four native database
owners per process and eight scan connections per database are distinct caps.
The adapter narrows managed Open/catalog capacity to at most 32 MiB and current
Session headroom; separate caller/Document/hint construction quotes are not a
claim that all Open or process allocation fits one leaf ceiling.

## Verification commands and pending gates

From the repository root:

```sh
python3 crates/prisena-duckdb/native/check_source.py
cargo test --locked -p prisena-duckdb --no-default-features
cargo clippy --locked -p prisena-duckdb --no-default-features --all-targets -- -D warnings
cargo test --locked -p prisena-duckdb --features native
cargo clippy --locked -p prisena-duckdb --features native --all-targets -- -D warnings
```

Independent native fixtures share a test-only admission mutex so the default
parallel harness does not consume the four-database process limit across
unrelated cases. Each test keeps its original internal scan/interrupt
concurrency, cap refusals and cleanup assertions.

Use one isolated target and the exact compiler/build environment when running
the expensive native build. `build.rs` records target/profile/DEBUG/header and
compiler arguments in its `OUT_DIR/native-cohort.txt`. Native fixture tests
cover a shadowing macro, invalid persisted view, generated versus defaulted
columns, read-only/source bounds, renamed original FD, final-owner release and
foreign table IDs. They launch one-shot subprocesses using the actual production
`sandbox.rs` and real contract, deliver the original RO FD by `SCM_RIGHTS` only
after confinement, close the sender and check real writer exclusion/recovery.
Additional cases cover a source within allowed scratch, a rename into scratch
after delivery, a real unrelated read-directory extension, and a numeric
basename matching another live decoy FD. The locator must preserve the original
source under all of them.
The contract dependency is test-only; normal native leaf builds acquire no
Worker/runtime or protocol dependency. These are implementation tests, not
paired Worker bootstrap or GUI acceptance. Current local results and remaining
source/build/native gates must be recorded before changing this candidate's
proposed status.

On 2026-10-26 the isolated ARM candidate passed eight default-mode tests and
strict Clippy, and 26 native tests with one intentionally ignored subprocess
entrypoint plus native all-target strict Clippy. The parent tests actually
launch that entrypoint for each confined scenario. Complete source checks
matched 29 sys crate entries and 4,120 extracted core entries; the feature
graph selected v1/bundled and no Arrow pool. This is an unoptimized,
NDEBUG/libc++ `aarch64-apple-darwin` cohort. Intel compilation, application
feature/artifact cohorts, Host admission binding, providers/scans, paired
Worker and GUI acceptance remain separate pending gates. ADR-0218 remains
Proposed.

That preceding record covers the committed P2c metadata/locator candidate.
The P4 leaf extension then passed 31 native-feature unit tests (one private
subprocess helper ignored as a direct test) and strict all-target Clippy in the
same unoptimized NDEBUG/libc++ ARM cohort. It naturally reused the unchanged
bundled core and rebuilt the changed owned bridge. This includes declared
constraints and their bounds, the borrowed Job checkpoint, and held-original
revision checks after native Open followed by rename or rename-over. The
subprocess cases retain the production sandbox and receive the FD after
confinement. These leaf results do not verify the plugin adapter, actual Worker
bootstrap, GUI, rows, or Intel cohort.

### P4 application metadata follow-up

A later signed ARM application/Worker pair at clean `b99d1001` completes the
[scoped native metadata workflow](../../docs/research/duckdb-metadata-native-verification-20261027.md):
actual declared Host lease/bootstrap, catalog/constraints, refusal/recovery,
held-original/Open Latest, native minimum-window/appearances and source/lock/
loss/Retry/normal-Quit retirement. The native core and three owned bridge
members, as well as both final executables, report minimum macOS 26.0; GUI
execution is on 27.0.1 ARM. The record binds its exact archive hashes separately
from the older component archive and any architecture-only compile checks.
It introduces no new leaf unit/strict result or Intel/native-26 GUI execution.
ADR-0218 stays Proposed; row scans, complete native resource accounting and
release adoption remain separate gates.


### P5 pre-activation component checkpoint

Clean `005e7bb8` passed 57 leaf tests/one ignored, 32 plugin tests/one ignored,
139 SDK tests and 75 Query tests/two ignored: 303 passed/four ignored in its
natural unified test cohort. All five package test executables linked, but the
selected Worker executable was not run. Its frontend build also passed before
activation. The [source record](../../docs/research/duckdb-row-source-candidate-20261027.md)
preserves the earlier nonpasses and precise artifact scope. These results do
not qualify the newly declared Open/hints/Preview/Query or real Hosted Jobs,
strict/full-selection gates, matching confined application rows or release.


### P5 scoped automated checkpoint

Clean `fe0bce50` freshly passes this native-feature leaf's 57 tests/one ignored,
plugin33/one ignored, SDK139 and Query75/two ignored, followed by selected
Worker Hosted10 and neutral7: 321 passed/four ignored. Five-package all-target
strict also passes in the exact natural ARM/MAC26 test cohort. This is a fresh
component execution, separate from earlier reused hashes and nonpasses; the
[source record](../../docs/research/duckdb-row-source-candidate-20261027.md#scoped-automated-completion-at-fe0bce50)
binds artifacts, features and logs. Full feature/workspace matrices, current
Intel/release, recordings and a matching confined native application row
workflow remain pending. ADR-0218 and its native resource boundary are unaccepted.


### Final local-development scope

The source-bound final record linked above owns current qualification and
remaining limits. The original `fe0bce50` scoped automation and `b99d1001`
metadata App records remain separate; neither is promoted to a new source or
full native memory proof. Recording/consumer publication is independent.
