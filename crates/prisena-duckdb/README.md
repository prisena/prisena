# DuckDB native storage leaf

This is an **unaccepted implementation candidate** for proposed
[ADR-0218](../../docs/decisions/0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md).
The development Open/MetadataPreview plugin integration is in progress; it has
no completed native application acceptance. No row scan/provider or product
promotion is admitted. User SQL remains owned by the shared DataFusion executor.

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

Every relation currently reports row unavailability: a view, generated column,
unsupported native type, or `ReaderNotImplemented`. Metadata type recognition
includes common integer/float/bool/text/blob/date/timestamp families, but it
does not qualify a conversion or advertise a callable Query relation. Macros
are not invoked or treated as base-table providers. A future provider must
admit each callable relation before advertising it through the SDK catalog.

Future scans need independent connections/cursors and only per-call native
serialization. Never hold the database mutex while a bounded producer waits
or a consumer retains batches. Interrupt aliases must strongly upgrade the
complete FD owner and synchronize the exact connection/operation generation.
The current leaf implements no interrupt handle or scan promise.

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

Defaults are hard ceilings that a caller may narrow: original file 16 GiB;
64 schemas; 256 retained tables/views combined; 4,096 base columns total and
64 per base table; 4,096 retained constraints total and at most 64 native parsed
constraints per base table before filtering derived backreferences; identifier
1,024 UTF-8 bytes; other fields at most 4,096 bytes; copied metadata 8 MiB; managed
Open/catalog capacity 64 MiB. A count/length overflow refuses the entire
catalog. The scan-limit value type describes a future ceiling of 8,192 rows,
1 MiB buffers, 4,096 bytes per variable cell and 16 MiB managed capacity per
scan; no row decoder currently enforces or publishes that path.

C++ catalog/expression/storage allocations, decompression, native error
construction, allocator overhead, total RSS and actual physical reads remain
unqualified. Native OOM/crash/resource pressure remain development risks.
Open checks the stricter caller deadline and a ten-second cooperative cap;
native calls may overrun checkpoints. No hard native Open/syscall timeout or
full native allocator bound is claimed.

## Verification commands and pending gates

From the repository root:

```sh
python3 crates/prisena-duckdb/native/check_source.py
cargo test --locked -p prisena-duckdb --no-default-features
cargo clippy --locked -p prisena-duckdb --no-default-features --all-targets -- -D warnings
cargo test --locked -p prisena-duckdb --features native
cargo clippy --locked -p prisena-duckdb --features native --all-targets -- -D warnings
```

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
