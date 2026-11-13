> **Persistent-control refinement (2026-11-06):** [ADR-0266](0266-own-persistent-native-controls-on-the-connection.md)
> selects one typed connection/epoch base in the existing ledgers for actual
> persistent structural controls. Per-call data, IPC and temporary owners stay
> on their original current. The earlier accepted body below remains verbatim.

> **Protocol refinement (2026-11-06):** [ADR-0262](0262-bind-retained-current-before-http2-header-allocation.md)
> selects explicit version 2 with the actual reserved HTTP/2 stream ID before
> header allocation. The accepted original body below is preserved verbatim.

# Prepay the same source-free current before control decoding

**Status:** Accepted design, 2026-11-06, by the coordinator under the owner's
standing HDFS delegation and instruction to finish Stage F. This records a new
caller binding for an existing accounting constructor. It is not an implemented
Host payment path, a qualified source/profile, native acceptance or a new pool.
ADR-0259's 136-byte Open metadata frame and all older accepted bodies stay intact.

Retained projections read a Session's existing evidence without source IO. The
Worker already creates one current `RetainedProjectionContext` from its shared
`PayloadMemoryLedger` for each such call, but currently does so after control
and request decoding. The actual Core/Host retained-projection path currently
clones routes and Session IDs and constructs transfer IDs, protobuf fields and
output buffers without an original per-call Host payment. Browser discovery
projection payments and the expired Open account cannot fill this gap.

Bind ONE existing source-free Host `OperationAccount`, created through
`HdfsAggregate::begin_host_operation` with `root=None`, to this existing current
call. Its original absolute deadline is at most the existing 15 seconds and may
only become earlier through handoff. Before any route/Session clone, native
copy, control/frame/controller constructor or IO, the real caller prepays the
complete Host and delegated Worker portions as disjoint `Live { bytes, ipc }`
subdivisions of that SAME current. Move the Worker's existing
`PayloadMemoryLedger::open` before native control decoding and reuse its exact
one current issuer through actual dispatch, callback, owned outcome, headers,
Session/transfer IDs, failure/status/diagnostics, encoder/decoder and output
aliases. The Worker share is an authenticated import of that same current, not
a parallel current or an amount-created allowance. Amounts, peer echoes,
matching layouts, callbacks or body ownership alone cannot issue money or
qualify the caller. The actual native producer/order supplies each codec scope.

Keep the generic Host operation's 128 MiB live and 128 MiB IPC ceilings and the
256 MiB aggregate ceilings unchanged. Select a **64 MiB simultaneous IPC ceiling
for this same current caller** as finite admission policy, not a measured price
or a replacement ledger. It is independent of the Reader's cumulative 64 MiB
range stream assignment. The existing Worker shared 64 MiB
`owned_payload_memory_bytes` ledger and existing retained-projection concurrency
(default four) continue to constrain all their operations simultaneously. Host
and delegated Worker shares partition actual original payment; they do not add
budgets together. The tighter original, shared, concurrency or deadline check
refuses first, before mutation, allocation or IO. Original control/mutex/permit
bookkeeping remains a real obligation under those same caps.

The actual Tauri entry must admit this current before its first native JSON
encoding and blocking-closure construction. Consuming current custody continues
through Core/Host result collection and the final raw-response encoder's new
backing; converting to plain bytes must not drop its original owner. Already
decoded generic Tauri Map/String/Vec/node backing is a separate source/caller
obligation. Serialized length or a guessed node count is not its layout price,
and the closed ADR-0257 allowlist does not silently cover arbitrary input objects.
An actual before-ownership hook or separately qualified exact adoption/copy
boundary is required; there is no framework, route or response-buffer exemption.

Use an independently versioned source-free fixed prelude on the SAME existing
native descriptor lane, with **zero rights for every kind**, no new descriptor,
lane, task, endpoint or hidden RPC. `PRCPRE01` version 1 is exactly 1,024 bytes:
`length1020:u32 | magic8 | version1:u16 | kind:u8 | ordinal:u8 | BUILD_ID:16 |
 five IDs:(length:u8 + 128 zero-padded bytes) | currentNonce:32 |
 currentProfileDigest:32 | absoluteDeadlineNs:u64 | encodedRequestExtent:u64 |
 encodedRequestSHA256:32 | delegatedLiveDescriptor:u64 |
 delegatedIPCDescriptor:u64 | actualConnectionEpoch:u64 | zero:211`.
Integers are big-endian. The five IDs are actual Worker epoch, Window, operation,
retained Session and transfer, in that order. The meaningful prefix is 813 bytes.
The ordinary request's full encoded extent stays inside the existing 64 KiB
control bound. Native Stage F uses the qualified inline request path; staged
input needs separate actual qualification and is not inferred supported.

Kinds are Prepare (1), Ready (2), Rejected (3), ValuesRetired (4) and ControlRetired
(5). Prepare/Ready/Rejected have ordinal zero, ValuesRetired ordinal one and
ControlRetired ordinal two. Unknown kinds, nonzero padding, wrong build/version,
invalid IDs, rights/ancillary data, extent/digest/profile mismatches, expired or
refreshed deadlines, stale/replayed nonces and out-of-order use refuse and close
any delivered rights. The connected peer and independently retained actual
connection, epoch, Window, operation, Session, transfer, nonce, deadline, profile,
request extent/digest and original Host permit bind the full tuple once. No
received ID establishes its own expected native producer or source authority.

The real predecode caller claims the existing retained-projection concurrency
slot before constructing its one current issuer. The matching ordinary call
consumes and reuses that same slot/issuer exactly once, rather than opening or
incrementing another one. It must refer to a real currently retained HDFS
Session and an independently selected static retained-operation profile; it
creates no Source, reading Job, Reader or credential acquisition. Ordinary
Local/S3/captured-copy protocols and coexistence remain unchanged. Ready must
precede payload submission. The existing task must have a real same-task wake
and pre-read hook; the already-running-read race cannot be repaired by charging
after a read or assuming the metadata lane will be drained later. A fixed
bootstrap wake is permitted only with named SAME-current original payment for
its actual request, queue, controller and write/read storage before construction
and IO. Selected ordinary backing follows ADR-0257's narrow checked adoption
rule; subsequent allocations still require prior payment.

At actual callback/producer ownership end, close/seal new current reservations.
Late header, status and transport constructors may use only the already reserved
bounded same-current future escrow. They cannot revive `checkpoint`, reopen the
issuer, borrow Open/bootstrap, remint a Source or create another current.
Concurrency/admission and physical backing retirement remain separate facts.
ValuesRetired requires the real current producer end and destruction of every
actual value/backing and owning alias covered by that fact. ControlRetired follows
only after actual scope/controller Arc/Box and pending node backing is physically
free. Native wrappers retain independent concrete keepers; ordinary value `Drop`
inside a still-live surrounding Arc or Box is insufficient. Host local payment
waits for actual Host physical retirement. Only the genuine sole Format Worker
reap may replace Worker-owned physical retirement, never Host retirement.
Ready, Rejected, RPC ACK, flush, EOF, stream end, equal amounts or layout counts
supply no credit or join proof. Unknowns, panic and poison retain original debt.
Known unpublished cleanup has its own consumed physical proof and is never a
fabricated accepted/rejected Job or callback-join receipt.

Required gates cover the real Core before-copy/IO entry, one original Host
permit and one moved/reused Worker current issuer; the full tuple and actual
ordered producer; exact requested layouts and live/IPC overlap; complete
header/ID/error/Prost/Tonic/h2 ownership; sealed future use after callback end;
wrong/stale/replayed/out-of-order/partial/rights cases; refusal before mutation
and constructors; actual backing and Arc/Box destruction before credit; actual
callback cancellation and concurrent Session/Window close; independent Host and
Worker retirement; unaffected ordinary protocols; complete source/artifact/
feature/caller mutation gates; and fresh paired native acceptance. This includes
all Stage F retained metadata, not only Open or its result body. No Source or
Some profile opens until that complete cohort passes.
