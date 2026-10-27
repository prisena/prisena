# ADR-0218: Select bundled DuckDB with an explicit native resource boundary

- **Status:** Accepted on 2026-10-28, only for the qualified local
  `duckdb-development` cohort at `cf2f1997b94702d893e80ba73150305c37620d65` after the final gates in the
  [verification record](../research/duckdb-local-readonly-development-verification-20261027.md) are complete. The owner explicitly authorized
  this native C++ coverage exception on 2026-10-27. Product promotion, writes,
  remote sources, release and other readers receive no exception.
- **Scope:** Partially supersedes ADR-0198's complete decoder/source-payload P/W
  obligation only for the exact pinned native C++ boundary described below.
  ADR-0219's catalog, actual TaskContext, source, lifetime and account-close
  requirements remain intact. Earlier accepted bodies remain verbatim.
- **Related:** [DuckDB scope](0210-add-local-readonly-duckdb-plugin.md),
  [descriptor authority](0165-deliver-local-sources-to-workers-as-opened-descriptors.md),
  [Worker confinement](0167-confine-each-worker-process-with-a-seatbelt-profile.md),
  [standalone leases](0217-admit-declared-standalone-file-read-leases.md),
  [execution plan](../DUCKDB_PLUGIN_PLAN.md).

## Context

The accepted DuckDB development scope keeps user SQL in DataFusion 55.1.0 and
Arrow/Parquet at 59.3.0. The [excluded reader experiment](../../spikes/duckdb-readonly/README.md)
demonstrates fallible C API v1 chunk copying without the high-level wrapper's
Arrow 60 dependency. The [descriptor experiment](../research/duckdb-descriptor-path-verification-20261026.md)
demonstrates a source received by `SCM_RIGHTS` after confinement, read through
`/dev/fd/<actual-held-fd>` under the unchanged production local Worker profile.
These experiments establish mechanisms on their recorded macOS cohort, not
application source, resource or row acceptance.

Public C API v1 does not supply a complete native allocation-admission or
physical-read accounting boundary. DuckDB documents that `memory_limit` applies
only to its buffer manager. Catalog loading and decompression of a large
compressed value can allocate native memory before a wrapper sees a length to
reject; native error construction can also precede bounded copying. A finite
file size, returned-row limit or Arrow reservation cannot prove a whole-native-
heap or process-RSS bound. See [DuckDB limits](https://duckdb.org/docs/2.0/operations_manual/limits)
and its [embedding/security guidance](https://duckdb.org/docs/2.0/operations_manual/securing_duckdb/overview).

## Decision

### Exact published source and build

Select `libduckdb-sys = "=1.20000.0"`, `default-features = false`, with only
`bundled,capi-v1`. The transitive `cc` feature builds the unmodified bundled
C++ source. Do not use the high-level `duckdb` crate, C API v2, a system library,
linked-library download, ambient library substitution or optional extension
features. Preserve DataFusion 55.1.0 and the exact Arrow/Parquet 59.3.0 cohort;
the adapter explicitly copies checked native vectors into that Arrow cohort.
The application lock, feature union and actual native build must verify this
selection rather than infer it from one manifest line.

| Source witness | Exact value |
| --- | --- |
| Published sys crate SHA-256 | `ac1dcdcfde48e11bbd46112ed3b0423acd8c644413b3891e7be8104edce7fdda` |
| Bundled `duckdb.tar.gz` SHA-256 | `4f156c0bddcbfc9c35aa423c07f1d770ce20cd90c33fdc5da7f1d1d81a22b3f3` |
| Wrapper source commit | `1b8f7cca6e28c5ea8c4185aaa266424f25c3dfdc` |
| Native release commit in `.duckdb-release` | `d54cbbe3df17e8e5ce68312f483b4155836112aa` |
| Actual bundled runtime version label | `v2.0.0-dev88614` |
| Actual runtime source ID | `d54cbbe3df` |
| Published crate `LICENSE` SHA-256 | `e00a318e49c9ff90254194864b2b695efc04c0384a8682c93ef51518e77ff5ea` |

The native commit matches the official `v2.0.0` tag, but the published bundled
artifact returns the exact development label above. Accepting this proposal
would explicitly select that artifact; it would not relabel it as a stable-
label build. Require both exact runtime witnesses before publishing an opened
reader; mismatches fail closed. Preserve the original manifests, MIT license,
release pin and archive unmodified, and audit applicable bundled-component
attribution before distribution. Source identities and the packaging anomaly
are recorded in the [P1 source record](../../spikes/duckdb-readonly/README.md#source-and-build-identity)
and [upstream sys manifest](https://github.com/duckdb/duckdb-rs/blob/v1.20000.0/crates/libduckdb-sys/Cargo.toml).
Changing this pin, features, source, native label or engine cohort needs a new
reviewed dependency decision and repeated artifact gates.

### Private descriptor locator and targeted column metadata

The candidate adds a private C++ descriptor locator and metadata bridge
alongside the unmodified bundled core. Open, configuration and candidate scans
retain public C API v1; before Open the exact opaque v1 config is borrowed as
the pinned `DBConfig` to install the locator. These are additional reviewed C++
ABI boundaries, not an adoption of C API v2 or a patch/fork of the engine.
Their sources and build recipe are inventoried in the
[leaf](../../crates/prisena-duckdb/README.md). The exact sys dependency publishes
its bundled header directory through `DEP_DUCKDB_INCLUDE`; the bridge uses those
headers, the same static core, compiler/standard library, target, C++17 mode and
DEBUG/NDEBUG cohort. An actual matching compile/link and native fixture are
required; matching source layouts alone do not establish ABI compatibility.

Darwin libc `realpath("/dev/fd/N")` can rewrite the final component to the
original basename. Depending on ambient scratch/directory permissions, a direct
default-filesystem Open can fail or identify another live FD for a numeric
basename. A passed descriptor experiment under one profile is insufficient to
make path normalization a source-identity proof.

Before native Open, inject `VirtualFileSystem` with a closed `LocalFileSystem`
subclass as its default. Preserve the required local-filesystem identity: the
pinned database code casts to `VirtualFileSystem` and otherwise installs an
unrestricted local fallback. The subclass canonicalizes only the exact held
numeric `/dev/fd/N` and its three fixed admitted-absent WAL suffixes, without
`realpath`. It opens only that exact main FD with closed read-only flags through
the unmodified Local implementation's direct `open`; actual handle reads/stats
remain native FD operations. It refuses mmap, every mutation, directory/glob
access and other named paths. WAL null-if-missing probes return absence only
under the separately required Host namespace admission below. This is not a
general filesystem, a source-parent grant or a recovery implementation.

The original Rust FD owner precedes config injection and survives config moves,
all native aliases and native teardown. The bridge rechecks RO/regular kind,
device/inode/size at binding and device/inode on each main open. The opened
database's reported path is independently checked before catalog publication;
that final check supplements the closed locator rather than replacing it.
An ordinary `Arc<File>` does not prove the Host's OFD/negative-sibling admission.
The adapter must bind the trusted declared admission before calling the leaf;
no marker may be manufactured merely from a raw file.

The public v1 table-description API performs a targeted base-table lookup and
provides count/name/type, but has no authoritative generated-column flag.
`has_default` does not distinguish an ordinary column from a generated column.
The global `duckdb_columns()` helper binds view entries before a SQL filter can
exclude them. Neither a qualified call with WHERE nor SQL-text pattern matching
is an acceptable replacement for targeted metadata admission.

The bridge borrows the exact live v1 connection under its native call scope. It
uses a transaction/context lock and typed `TABLE_ENTRY` lookup for only the
admitted catalog/schema/table. It checks exact spelling, all three object OIDs,
read-only/noninternal/nontemporary status and logical column count before copying
generated/default booleans into caller-owned storage for at most 64 columns.
It does not execute SQL, bind a view, reopen a path or return any C++ object.
Every native exception becomes one fixed bounded status/diagnostic. Rust checks
the initialized output layout, status, count and boolean values before retaining
metadata. Native lookup/context allocations remain inside the explicit
unqualified C++ boundary below. Stored expressions are not evaluated.

The pinned legacy v1 VARCHAR getter computes length using `strlen`. The fixed
catalog projections must also return the original byte count from fully
qualified `octet_length(encode(name))`, and Rust must compare it before accepting
or copying a catalog/schema/table/view identifier. The bridge rejects embedded
NUL in the original native column name before the description C-string getter
is used. A malformed name must fail admission rather than silently identify a
different object.

The target-only bounded metadata boundary also admits normalized declared
NOT NULL, grouped UNIQUE/PRIMARY KEY, FOREIGN KEY and CHECK constraints from the
same typed table's parsed `GetConstraints()`. Preserve each constraint and its
column associations; group membership is not per-column uniqueness. Serialize
declarations without binding/evaluating them, admit caller-owned bounded UTF-8
storage, and label it normalized metadata rather than raw source DDL or observed
data. The P4 source candidate now wires this extension through two sizing/copy
passes with caller-managed POD/text buffers, 64 raw native constraints per table
(before derived-backreference filtering), 4,096 retained declarations overall,
4 KiB fields and the existing 8 MiB aggregate copied-metadata ceiling. CHECK
column dependencies remain uncollected. Scoped native leaf and in-process
Host/Worker metadata tests pass separately. The later scoped paired
[metadata application workflow](../research/duckdb-metadata-native-verification-20261027.md)
is complete at `b99d1001`; neither record accepts this resource proposal or
qualifies the new Preview/Query path.

### Source and native ownership

The Worker receives only the selected original read-only descriptor after
confinement. Derive its native path from the descriptor actually held by a
strong native source owner. No original/display-path reopen, source-parent
grant, whole-file staging fallback or Seatbelt widening is permitted by this
proposal. The finite Host lease policy must be selected by the native Open
declaration, not by WebView fields or a format-name switch.

Require the selected no-follow parent/basename, a whole-file shared OFD lease,
`nlink == 1` at admission, source/leaf witness checks and exact `ENOENT` for
`.wal`, `.wal.checkpoint` and `.wal.recovery`. Every present type or other stat
error refuses. The lease coordinates cooperating writers and continues with
the same OFD after delivery. These checks prove absence in that selected
namespace, not object-global WAL absence, historical-alias recovery or a
content hash. Existing-file native opens canonicalize aliases before WAL name
derivation; creating a new database through a dangling alias can leave an
alias-named WAL. See the pinned [attach canonicalization](https://github.com/duckdb/duckdb/blob/d54cbbe3df17e8e5ce68312f483b4155836112aa/src/main/database_manager.cpp)
and [local realpath handling](https://github.com/duckdb/duckdb/blob/d54cbbe3df17e8e5ce68312f483b4155836112aa/src/common/local_file_system.cpp).
Do not label the negative observations as universal recovery or checkpoint
evidence. WAL-dependent sources and recovery operations are not admitted.

Use fresh `duckdb_open_ext`, whose reviewed native path creates a fresh
`DatabaseInstance`; do not use an instance cache keyed by `/dev/fd/N`. Each
database, connection, prepared/pending operation, chunk/result and upgraded
interrupt alias must retain the original read-only FD strongly, directly or
through its owning native state. Close native handles before that state's FD
can reach last Drop. A weak interrupt handle must upgrade this complete owner
for the call. An FD-number string, old path or bare pointer is not ownership.
Continue existing Session Revision checks and final source fences; Open Latest
acquires a fresh recipe/lease instead of reusing an earlier native instance.

### Managed memory and the accepted local development exception

Standalone FILE input does not require Delta/Iceberg Complete admission,
`FrozenTableInput` or Required-namespace machinery. The current adapter uses
`funded_blocking_batch_source` with the actual TaskContext, original P/W,
managed Rust marshalling and copied Arrow/alias/error storage, SDK driver
controls and producer drain. Its descriptor-owned
[leaf scan](../../crates/prisena-duckdb/README.md#interface-and-ownership)
separately owns native C++ execution. `ScanLimits::working_bytes()` describes
only the cumulative managed subdivision; neither that value nor the native
buffer-manager setting admits the C++ decoder heap.

Accept that native execution as an explicit coverage exception only for this
exact local development selection. It includes C++ configuration/catalog,
planning/execution/decompression, native error construction and C API-owned
result/chunk storage, including allocations before Rust can inspect lengths.
It does not include managed Rust or Arrow allocations, logical allowances or
source/FD/Job authority. C++ catalog/execution/decompression
heap, RSS, physical reads and hard native-call deadlines remain unqualified,
including work before Rust can inspect a length. The helper does not thereby
provide complete native-decoder admission. This exception waives that complete decoder/source-payload coverage only for
native C++ work; separate leaf ownership remains a lifetime boundary, not P/W
admission proof. Other readers retain their existing funding obligations; no SDK
API, extra allowance or general native exemption is introduced. A fully admitted
decoder or broader adoption still needs its own proof rather than inheriting
this development risk decision.

Every new managed Rust/Arrow buffer and every surviving array, Bytes or error
alias needs a real finite live-byte lease through its last release. Cloning an
owner extends the lifetime of one fixed allowance; it creates no new credit.
Enforce the cumulative live subdivision across all retained batches/aliases
before admitting another allocation; a cloned fixed token is insufficient.
Logical values/offsets counters alone do not cover capacity, temporary copies,
schema/Arc storage or overlapping batches. See [Query funding and source
ownership](../PLUGINS.md#query-is-a-runtime-service).

For an explicit **development-only** selection, propose separately reported
managed admission and native configuration. Managed Open/catalog storage and
scan/Arrow storage must be admitted before their allocations; native C++ heap,
RSS and physical read volume remain unmeasured. A native `memory_limit` is a
configured buffer-manager allowance, never a debit from P/W or proof of native
account-zero. A source-size witness is not a bytes-read counter. This is the explicit accepted local development risk boundary, not a claim of
a fully bounded native reader or an exception inferred from the earlier plan.

The current source represents the ceilings and closed mapping below. The
older test-only phase at `005e7bb8` passed 303 component tests/four ignored and a
frontend build. The later `fe0bce50` cohort passes 321 scoped tests/four ignored,
including actual Open/hints/Preview/Query Hosted Jobs, plus five-package strict.
Those historical results retain their cohort. The later signed ARM row
workflow binds `5f7b5c47`, and current integrated automation binds `cf2f1997`;
final gates bind `cf2f1997b94702d893e80ba73150305c37620d65` in the
[verification record](../research/duckdb-local-readonly-development-verification-20261027.md).
Freeze them with each operation, apply any stricter existing Job policy and
refuse before exceeding managed bounds; never publish a truncated callable
catalog as complete.

| Dimension | Accepted local development ceiling |
| --- | --- |
| Original source size | 16 GiB; size is admission evidence, not a read-volume budget |
| Catalog | 64 user schemas; 256 persisted base tables/views combined; 4,096 base columns total, 64 per base table; 4,096 retained constraints, at most 64 native parsed constraints per base table before derived-backreference filtering |
| Copied metadata | 8 MiB aggregate; 1,024 UTF-8 bytes per identifier component; 4,096 bytes per other retained catalog field |
| Managed live storage | Leaf Open/catalog ceiling 64 MiB; adapter narrows it to at most 32 MiB and current Session headroom, with separately admitted caller/Document/hint construction; 16 MiB cumulative managed scan state/aliases, 4,096 Buffer and 4,096 Array slots per scan |
| Copied scan output | At most 8,192 rows and 1 MiB of actual admitted Arrow buffers per batch; at most 4,096 bytes per variable cell |
| Current row conversion | Null, Boolean, signed/unsigned 8/16/32/64-bit integers, Float32/64, Utf8, Binary, Date32, timestamps in seconds/milliseconds/microseconds/nanoseconds and timezone-aware microseconds/UTC. Date/timestamp infinities refuse. All columns of a stored base table must be supported and none generated, even before projection; other tables/views remain metadata |
| Concurrency | Four native database owners per process; at most eight scan connections per database, with refusal when full; independent connection/cursor per scan; 128 plan and 128 execution slots per Query; one native engine thread per owner |
| Native configuration | 64 MiB buffer-manager allowance per database; no temporary spill; required security settings verified and configuration locked |
| Time | Cooperative Open/catalog 10 seconds, Preview/each scan 30 seconds and final native source witness 10 seconds; locked native statement setting 5 seconds and stricter actual Job/Query checks; actual stop/interrupt/drain before capacity return |

Ordinary database/connection calls serialize under a per-database mutex.
Exclusive fetched-chunk copying, returned batches and consumer waits do not hold
it; interrupt uses its generation-checked connection slot gate without waiting
for the database mutex. These values do not bound native catalog/decompression
allocations, total Worker memory or hard wall-clock syscall/lock-wait latency.
Native Open can precede an interruptible connection; no hard Open deadline is inferred from the statement
setting. A failed or canceled operation must drain, or reach the existing
Worker fencing/reap outcome, before its capacity is reusable. Native OOM,
crash, excess heap and OS resource pressure remain development risks.

The candidate charges raw Rust allocation layouts before allocation and keeps
the original data debit through every raw Arrow Buffer alias. Controlled source
Buffer/Array/Field/timezone/error payloads and strong/weak controls retain their
original payment through physical retirement. Source-qualified conservative
control reservations may accumulate until their account retires, are reported
separately and can refuse later allocations; a reservation alone does not prove
complete account-zero or create extra reusable P/W credit.

Retain the already documented bounded framework boundary for opaque
Schema/Fields/RecordBatch containers and the canonical erased
`RetainedValueOwner` std Arc shell's allocator epilogue. Their constructor and
overlap footprints are prepaid, but that quote is not proof that their private
container/control allocation has physically freed. The shell has no production
Weak/raw escape; the real Job zero fence runs only after complete owner Drop
returns. These exceptions include no source row buffers or their Array/Buffer/
Field/timezone controls, and permit no early refund of those controlled values.
They supply neither a complete opaque-container allocator proof nor a native
heap/RSS bound. Source drain, value retirement and actual Job account-zero remain
separate barriers under the existing Query ownership contract.

Only fixed internally constructed, catalog-identity-checked SQL may reach
DuckDB. Bind metadata values, quote each admitted identifier component, refuse
views/macros/generated expressions and external dependencies for scans, and
keep all user SQL in the shared DataFusion executor. Set read-only mode before
Open; disable external access, extension auto-install/load, persistent secrets
and configuration mutation. Configuration is defense in depth under the
unchanged closed Worker profile, not a replacement for it.

## Consequences and qualification

The explicit local development selection accepts the exact published artifact
and private bridges despite unproved native heap/RSS, physical-read volume and
hard native-call latency. The managed P/W subdivision, original alias payments,
physical value/control retirement, actual Job zero check, source fences and
Worker stop/drain/reap requirements remain mandatory. On escaped controlled
values the original payment remains nonzero; no test observer manufactures a
poison, clears an account or silently recycles that credit.

The qualified native workflow is macOS 27.0.1 ARM, with artifact minimum 26.0.
Intel evidence is compile/link and strict only, with no Intel execution. Final
matrix, strict, signed-spawned and both Parquet-admission helper modes are
recorded under `cf2f1997b94702d893e80ba73150305c37620d65`; the final status reference is
`0d6404ab8edfe224a3b13f01b48fe5005b91adb5b51bb03535386851d4fc01cb`. Historical nonpasses remain in the
verification record. Native OOM/crash/resource pressure and Host-crash orphan
scratch recovery remain risks; no allocator-wide/RSS or hard syscall bound is
claimed. Other sources/readers and broader deployment require their own policy
and acceptance. Parquet remains the default product.
