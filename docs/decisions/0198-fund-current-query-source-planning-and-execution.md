> **Proposed partial exception — 2026-11-21.** [ADR-0296](0296-pilot-a-development-worker-memory-ceiling.md)
> would allow an M4 profile to omit original P/W quotes and leases for
> enumerated operation-local adapter scratch. Original pools, shared controls
> and paid source/value/error aliases stay within this record. The full
> accepted contract applies through M3.

> **Partial exception on 2026-10-28:** [ADR-0218](0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md)
> permits only the qualified local `duckdb-development` native C++ decoder/source-
> payload boundary to remain outside original P/W. Every managed Rust/Arrow/
> control/alias/error payment, actual TaskContext, source/drain and Job account-zero
> obligation remains. No other reader receives this exception. The accepted body
> below is preserved verbatim.

# ADR-0198: Fund current Query source planning and execution separately

- **Date:** 2026-10-23
- **Status:** Accepted; scoped source/native evidence is recorded in
  [the acceptance report](../research/query-source-funding-acceptance-20261023.md).
- **Scope:** Optional SDK funding owners and the existing synchronous source driver.
  Application table providers, source authority and production ceilings remain later work.
- **Related:** ADR-0195 and ADR-0197 retain their accepted bodies.

## Context

A data factory's working owner exists only after execution reserves memory.
Metadata replay, Snapshot/DV construction and planning caches run earlier. They
cannot spend a future execution allowance. Independently recreating a full-sized
logical ledger from each cloned owner would also multiply capacity without
paying the actual Query pool. Producer EOF does not release buffers or errors
that consumers still retain.

## Decision

Add opaque `QueryPlanningOwner`, `QueryWorkingOwner` and non-cloneable
`PlanningLease`/`WorkingLease` in SDK `query_funding`. A caller admits planning P
from the actual scan Session's TaskContext before its metadata/source/decoder
constructors, and shares that one owner across its current Query's scans. Each
explicit admission is a real pool charge; there is no global Query registry.
No numerical production P ceiling is selected by this mechanism.

Add opt-in `funded_blocking_batch_source`. Its declaration prepays factory,
partition and drain controls from P before their constructors. Only the existing
execution path mints W, after validating resource context and growing the
actual execution TaskContext's pool. The real local/cohort pool sees P plus
all live W charges. No replacement Session, runtime, reader, queue or executor
is introduced; old Fn2/Fn3 helpers and `SourceWorkingOwner` keep their existing
interfaces and reservation semantics, including zero/tiny legacy allowances.

Every original P/W constructs one fixed atomic logical subdivision. Its fixed
controls participate from initialization; checked CAS grants only remaining
credit. All clones share that same ledger and original MemoryReservation.
Logical reservations do not grow the pool again. Leases are move-only; cloning
an outer Bytes/array/error owner extends its one original lease. Each W owns P,
so a surviving WorkingLease preserves both real charges. Source buffers,
metadata/schema aliases, caller adapters and dynamic error payloads must keep
their covering leases through actual last-alias Drop. A bare RecordBatch clone
does not automatically carry a separate lease.

## Resource binding and source authority

The funding binding uses Weak identities for the actual RuntimeEnv, MemoryPool
and exact immutable ConfigOptions allocation. Copy-on-write/reconstructed
options fail that identity check. Funding owners retain no TaskContext, store,
cache, output registry or strong RuntimeEnv. W/P references are one-way and
must not form Query/cache/store cycles.

`validate_resource_context` deliberately checks resource identity only.
Different Session IDs sharing all those exact resources are not distinguished.
This does not replace ADR-0195's complete official Delta plan validation of
Session/runtime/pool/settings before child work. Native adoption must retain
that separate contract; the application uses its actual per-Query pool wrapper,
without assuming DataFusion always creates a separate runtime for each Query.
No unbounded TaskContext session-id String is cloned merely for this resource
primitive. Funding grants no source membership, descriptor, revision, read
classification, decoder admission or source/task quiescence authority.

## Owned controls, payloads and runtime boundary

Derive SDK control costs from the selected source and actual public/private type
layouts before construction. The checked funded driver targets the pinned
macOS64/Rust1.98.1/Tokio1.53.1 cohort and refuses unsupported layout witnesses.
P covers source declaration storage and three eagerly initialized native Mutex
boxes in SourceDrain. Its drain lease survives the last SourceDrain/producer
permit alias, independently of the declaration factory's lifetime.

W withholds its owner/registration controls and SDK-owned channel/checkpoint/
outer-stream/producer storage from usable credit. The capacity-one channel
still allocates 32 inline message slots per block. A source-derived two-block
bound depends on the sole serial actual sender; checkpoint clones only inspect
liveness. Channel native locks initialize serially under their prior allowance
before publication. Preserve the source-derived field/layout profile and rerun
its gates when changing target/toolchain/driver dependencies or sender behavior.

The existing single producer loop drops its reader, callback/channel/factory
and working controls before reporting producer drain. The stream keeps its
owner until inner source/queue storage drops. Funded SDK errors keep the same
W and original error source chain after extraction from the stream; repeated
checkpoint failures clone prepaid shared errors. Dynamic format-owned payloads
still need their own original logical leases. Holding a pool owner cannot
retroactively admit an unreserved payload.

Ordinary DataFusion/Tokio task cells, opaque engine stream/type-erasure/JoinSet
wrappers, custom tracing and global scheduler/thread bookkeeping remain owned
by the existing engine/runtime. They are outside this source subdivision, not
purchased by a guessed byte margin. The public DataFusion pool-registration
bootstrap and admission-error machinery can allocate before first try_grow;
refused admission is not claimed to allocate zero framework storage. The
actual Query runtime retains its shutdown/join obligations. SourceDrain proves
source-producer cleanup, not final TaskCell deallocation or consumer death.
Source, queued Arrow and dynamic error payloads are never hidden in that
framework exclusion. These are requested source-storage allowances, not RSS,
allocator usable-size or process memory/thread caps.

## Consequences and acceptance

The SDK provides an actual pool-to-source subdivision mechanism without
changing existing native readers. It does not yet select planning policy,
wire it to held table-member reads, add Metadata/Data I/O transactions, admit
Snapshot/DV constructors, or enable Delta/Iceberg rows. Those remain required.
No dependency/source pin, root lock, wire, format capability, default selection
or native permission changes are selected here.

Require real exact/one-less P and P+sum(W) pool admission, actual Worker local+
cohort composition, shared-clone/concurrent logical limits, independent control
allocation checks, exact declaration/driver prepayment and native lock
initialization, channel block-boundary/close behavior, source/Bytes/array/error/
checkpoint aliases after producer drain, original error causes, cancellation/
blocked-send/late-registration cleanup and weak-runtime cycle tests. Preserve
all legacy factory/zero/tiny cases. Run strict format/Clippy, SDK/workspace and
actual excluded-provider regressions; verify affected existing native callers
separately. Record source identities, interrupted/failed attempts and exclusions.
Production integration or widening this resource/authority boundary requires
its own acceptance and, where policy changes, a new decision.
