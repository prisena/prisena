# ADR-0086: Admit a local exact-Instant Hudi module

> [!WARNING]
> **Retired by removal under [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md) on 2026-09-26:** the local exact-Instant Hudi module `prisena-hudi` left the source tree. The source is preserved on the Git branch `archive/v1-formats-20260926`. The body below is preserved verbatim as the historical record and is not a current instruction.

- **Status:** Accepted 2026-08-30; local, deterministic contained-remote, frontend, and compatible Silo gates verified; native release acceptance pending
- **Relates to:** ADR-0003, ADR-0039, ADR-0050 through ADR-0056, ADR-0071,
  ADR-0082, and ADR-0085

## Context

ADR-0082 requires a Hudi target to bind one completed Instant, retain one
format-native immutable arena, expose only proved COW/MOR execution, and keep
all storage authority caller-owned and contained. ADR-0085 prepared an audited
two-crate Hudi Rust snapshot on Prisena's DataFusion 54.1, Arrow/Parquet 58.4,
and object_store 0.13 cohort. That dependency source alone is not an Open or
Query contract.

Hudi has several independent identities that a generic latest-file adapter
would collapse: requested/completion Instant times, Timeline action/state,
File Group and File Slice membership, base/log artifacts, log block framing,
rollback/compaction evidence, and table/schema/key/partition/precombine
configuration. MOR additionally requires native log execution; enumerating a
base file and log path does not prove update, delete, rollback, log-only, or
compacted-block semantics.

Copying every object under a table root at Open would make retained memory and
latency proportional to total table payload. Trusting filenames or a later
mutable listing would instead break exact-Instant binding. The module therefore
needs a separate immutable revision inventory and a narrowly retained evidence
arena, with payload reads deferred to an exactly guarded provider.

## Decision

Create `crates/prisena-hudi` as a root workspace member. Its manifest inherits
DataFusion 54.1.0, Arrow 58.4.0, and object_store 0.13.2, depends only on the
audited Hudi pair, and disables both upstream crates' default features.

The module interface is one deep boundary:

1. `HudiWorkbench::select_current` uses the upstream Timeline's completed-
   Instant semantics and returns one opaque process-local token. It never
   guesses a lexicographic maximum.
2. `HudiWorkbench::open_selected` consumes that token and performs the exact
   second Open. The selected Instant and properties, timeline, log, and whole
   path/revision-inventory fingerprints must agree.
3. `HudiArena` owns the immutable format-native evidence, opaque references,
   bounded pages, active base-member subjects, capabilities, provider
   inventory, and typed resource account. A forged or cross-arena reference is
   terminal.

Only `file://` and `memory://` sources enter this phase. The caller supplies
the sole `Arc<dyn ObjectStore>`. Every listing result, common prefix, and read
must remain under the contained table root; an injected outside-root listing
fails before selection. All writes, deletes, multipart operations, and copies
are denied. No catalog, URI-derived credential chain, or second storage adapter
is constructed.

Core additionally composes a contained remote adapter only from one committed
Mounted Root's `S3ObjectScope`. It recursively lists within the native prefix
under an explicit Hudi-open budget, observes every listed object Revision,
retains required LSM/MDT negative absences, and presents a synthetic
`memory:///table` ObjectStore namespace to the unchanged Hudi module seam. It
never exposes or retains a bucket, key, endpoint, credential, or Generation in
the serializable arena. Open and every fresh provider relist the exact path set;
unknown, late, missing, changed, redirected, outside-prefix, and mutation paths
fail closed.

Remote Query and Open Latest reacquire a fresh credential Generation through
the source Session's exact still-live Connection Revision and Mount binding.
The new scope must match the retained binding, rebuilds one exact-Instant
provider over the frozen closure, and validates positive Revisions, negative
absences, listing equality, revocation, and the read audit before and after
execution. An unrelated or mutable current registry binding cannot be adopted.

The native local adapter opens every positive read descriptor-relatively with
`NOFOLLOW` for every component and emits revisions from the accepted
`FileStamp`. Recursive listing rejects observed symlinks and is entry-bounded,
but a deterministic concurrent directory symlink-swap harness remains an
explicit ignored native acceptance gate. No release containment claim may be
made until listing is descriptor-relative or that race gate passes.

Open freezes a complete sorted path/size/ETag-or-version inventory, not object
payloads. An object without a stable ETag or version is typed unavailable.
Properties and completed-Instant values are read under explicit per-object and
aggregate evidence ceilings. Hudi log summaries use range reads for framing,
header, and footer only; log content is skipped. Entry counts, value lengths,
aggregate metadata bytes, block counts, and compacted-block fanout are bounded
before loops or allocation. Parquet base bytes and embedded log payloads are
not copied into retained Session memory.

The upstream provider retains the same caller store behind an exact inventory
guard. Its listing is the frozen inventory, positive reads use the recorded
version or conditional ETag and validate returned metadata, known absences
remain absent, and mutations fail. A changed active base object makes Query
fail rather than silently reading current state.

The arena records a fixed `HudiNumericResourceVector` with native `u64` axes:
retained bytes, string bytes, collection allocation bytes, raw-value bytes,
witnessed subjects, provider paths, opaque handles, timeline occurrences, File
Slices, log blocks, and active base files. Independent remeasurement uses
arena-owned string capacities, collection capacities, raw prefixes, provider
entries, and references; it does not label JSON serialization length as native
retained memory. Decimal strings are a derived wire projection. Overflow and
recorded-versus-remeasured disagreement fail closed.

## Admitted local matrix

The standalone deterministic fixtures prove:

- V6 COW exact Open and DataFusion snapshot Query;
- V6 MOR real Avro update and delete blocks;
- V6 MOR rollback-command ordering;
- V9 MOR log-only File Slices through reader v2;
- V9 MOR compacted-block source deduplication through reader v2;
- V8/layout-2 and V9/layout-2 COW basic Open;
- projection/filter correctness and independent expected rows;
- properties, timeline, log, closure, and active-member revision drift;
- containment, mutation denial, forged references, page bounds, numeric
  account agreement/overflow, and provider inventory audit;
- pre-allocation rejection of malicious log counts, lengths, truncated values,
  block fanout, and outside-root listing injection.

Only active Parquet base files become walk-minted member subjects for later
core composition. Their identity contains an opaque file reference, artifact
reference, relative path, byte count, and format. Embedded Avro or Parquet log
payloads remain Hudi-native blocks and never become standalone file subjects.

## Fail-closed exclusions

This decision and its current implementation do not admit:

- V8 MOR Query or unproved schema/delete ordering families;
- packaged V2 LSM/archive Timeline history (the audited upstream loader still
  leaves that reader TODO, so Prisena does not invent archived occurrences);
- packaged metadata-table recursion or successful MDT/HFile payload decoding;
- HFile, Lance, ORC base members, CDC, corrupted, partial, or unknown log
  blocks and unknown log/table/layout versions;
- catalogs, writes, historical Instant selection, Timeline browsing, or
  provider refresh;
- remote catalogs, arbitrary remote locations, or non-Mounted-Root authority;
- frontend routes, remote transport, packaging, signing, or any supported
  product claim.
- release containment acceptance while the concurrent recursive-listing
  symlink-swap gate remains ignored.

A V9 table that declares metadata partitions but packages no MDT may use the
upstream contained-listing fallback. That is not evidence for MDT support.
V8/V9 basic Open is not evidence for every V8/V9 Query topology.

## Verification

The root `Cargo.lock` resolves one DataFusion 54.1.0, Arrow/Parquet 58.4.0, and
object_store 0.13.2 cohort. The following Rust gates pass offline:

```text
cargo test -p prisena-hudi --locked --offline    # 13 passed
cargo test -p prisena-core --test hudi_local_contract --locked --offline # 6 passed
cargo test -p prisena-core --lib --locked --offline remote_hudi_ # 4 passed
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo tree -p prisena-hudi --locked --offline --depth 1
```

The eight fixture archives under `test-data/hudi/` are copied from official
`apache/hudi-rs` PR #698
head `c3e4009136443057be564b717c41c99420ae821c`; their identities, SHA-256
digests, independent expected rows, and primary upstream sources are recorded
in `test-data/hudi/README.md` and the leaf-crate README. Passing these local gates does not make Prisena release-ready
or an official Apache project.

The deterministic remote matrix reuses those fixtures through an injected
lease-bound HTTP/ObjectStore adapter. It proves COW; Avro update/delete;
rollback; log-only and compacted-block MOR; V8/V9 gates; opaque Workspace
activation; fresh-generation Query/Open Latest; physical Parquet Preview;
positive/negative closure accounting; mutation denial; wrong binding,
revocation, cancellation/drain, endpoint stop, late/missing/changed objects,
and exact Run binding. The expanded exact-pinned Silo harness now composes Hudi
through the same public AccessLease/Mounted Root/opaque Workspace seam; its v6
COW Query, Open Latest, endpoint-stop, and post-restart rounds pass without a
second credential or service harness.

## Consequences

- Core composes one static Hudi module instead of spreading format branches
  through generic Session arithmetic.
- Open memory is proportional to bounded metadata/evidence and revision paths,
  not total Parquet/log payload bytes.
- Query depends on stable object revisions. A caller store that cannot supply
  an ETag or version must add a separately reviewed revision authority rather
  than weakening the guard.
- CaptureRuntime owns one closed Hudi resource tag and independently seals the
  module's fixed native vector without changing existing Paimon progress wire.
- The audited unreleased Hudi dependency and its admitted matrix remain
  prototype/release blockers under ADR-0085.

## Rejected alternatives

### Copy the entire table into an in-memory ObjectStore at Open

Rejected because retained memory and Open work would scale with data payload,
duplicate Parquet/log bytes, and violate common Session budgets.

### Re-list mutable storage during every Query without a frozen inventory

Rejected because the provider could adopt a later Instant, File Slice, base
file, or log revision than the arena describes.

### Scan active Parquet paths with a generic listing table

Rejected because filesystem presence is not Hudi Timeline/File-Slice
membership and generic Parquet cannot execute MOR updates, deletes, rollback
commands, log-only slices, or compacted-block semantics.

### Treat every opened Hudi topology as queryable

Rejected because basic Open and retained evidence are weaker contracts than
native execution. Unproved combinations remain typed terminals.
