> **Proposed partial exception — 2026-11-21.** [ADR-0296](0296-pilot-a-development-worker-memory-ceiling.md)
> would allow an M4 profile to omit quotes for enumerated caller temporaries
> around the read. The shared read loop, tickets, read errors and original
> buffer and alias payments stay within this record. The full accepted
> contract applies through M3.

# ADR-0200: Fund classified held-member reads from original Query owners

- **Date:** 2026-10-23
- **Status:** Accepted; scoped source/native evidence is recorded in
  [the acceptance report](../research/funded-table-member-reads-acceptance-20261023.md).
- **Scope:** Optional SDK table-member reads. Production table providers, planning
  policy and source/activity publication fences remain separate required work.
- **Related:** ADR-0189, ADR-0195 and ADR-0198 retain their accepted bodies.

## Context

The existing held-member reader already owns input-bound descriptors, positional
reads and witness/authority checks. Its Open metadata route uses CaptureRuntime
accounting. Creating another full-sized CaptureRuntime for each Query reader
would not subdivide the actual current Query payment. Source byte delivery and
live buffer memory are also different dimensions; neither can pay for the other.

A naked FrozenTableInput contains no original Open/Session retained-admission
owner. Making a new Query scope strongly own that input alone could extend its
metadata/FD lifetime after the original covering owner disappears. Reopening a
path would additionally replace the source authority rather than preserve it.

## Decision

Expose opt-in `local_table::query_reads` with opaque QueryTableReads, planning
and execution views, caller-frozen Metadata/Data/total byte limits and typed
read failures. It uses the original P/W logical ledgers of ADR-0198, with no new
pool grow, full-sized child ledger, CaptureRuntime, runtime, store or descriptor.
One current Query transaction must share the same scope across its selected
members, repeated scans, self-joins and metadata/data tasks. View clones reset
neither memory credit nor I/O limits. There is no global per-Job registry; a
trusted adapter must not construct new transactions to reset its current limits.
No production numerical P, W or read-byte ceiling is selected here.

The constructor validates P against the actual TaskContext's resource identity.
It borrows the original input and stores only its identity. Each read borrows
that input again and refuses a different identity before gates, allocation or
I/O. The real caller must retain its original covered NativeCapture/Session
through every scheduled read; scope, Bytes and errors do not strongly retain a
naked input. Existing Session retention/FD policy stays unchanged.

Planning views accept Metadata only. Execution views take W from an actual
funded source execution, which has already validated its real execution
resources, and require that W belongs to this exact original P. No additional
TaskContext/runtime capture or public W constructor is introduced. Resource/P
identity is not full Session/current Job/source binding; ADR-0195's separate
outer execution contract remains necessary.

Each public read borrows the current JobExecutionContext and calls its actual
attempt/completion gates. It stores no Open Job or inherited Open deadline.
Class is chosen by the trusted semantic call site, not a filename or offset.
Native mapping from decoder purpose/member role remains an adapter obligation;
Data bytes must not be relabeled Metadata to evade a budget.

## One held-descriptor loop

Extract only a private accounting/gate policy around the existing input-ID,
range, positional Read+Seek, 64 KiB quantum, held-witness and source-authority
algorithm. Preserve the legacy CaptureRuntime metadata wrapper's reservation,
requested/delivered protocol, checks and error precedence. The same generic
ReadBuffer drops its Vec before its original permit. No second read loop or
path-opening fallback is introduced.

One short shared mutex makes Metadata/Data/total delivered+in-flight+request
admission atomic before each syscall. A non-clone ticket settles successful
returned n exactly once, before post-read cancellation/witness checks. Earlier
partial delivery survives a later failure. An Err contributes zero for that
syscall; a denied next request contributes zero. An abandoned or impossible
ticket conservatively keeps unknown in-flight credit, faults accounting and
prevents further successful reads. Successful callback-return lengths can be
less than underlying syscall delivery after a late failure; label them separately.
Metrics-off cannot disable these checks.

Query completion preserves the first actual I/O error even when a subsequent
completion cancellation/revocation also fails. It still runs the later gate,
without allocating a second owning error. Legacy completion order remains
unchanged. Keep genuine combined-failure regressions rather than testing only
each isolated failure.

## Prior storage and owners

The selected macOS64/Rust 1.98.1 profile prepays the exact Shared Arc layout plus
one 64-byte native Mutex Box from P, then initializes it serially before
publication. It has no activity registry or Notify. Existing engine/pool
bootstrap exclusions of ADR-0198 do not cover source/error payloads.

Every concurrent read separately prepays its closed source/Job error owner and
two bounded 96-byte Strings before those gates can construct them. Only the
actual SDK/Job subset with diagnostic=None is admitted; no arbitrary external
error callback, diagnostic or unbounded payload gets free storage. Move the
original cause into an immutable owning Arc with its original lease; first-error
and returned aliases clone that owner, not its Strings. Preserve typed DTO
borrowing and the original OS error chain. Caller formatting/conversion requires
its own admission and must release the original before account-zero checks.

The buffer separately reserves requested extent plus the exact selected
bytes 1.12.1 Owned<T> layout: one AtomicUsize followed by ReadBuffer<Lease>, with
checked padding/arithmetic. Validate actual Vec capacity before resize/Bytes
publication. The callback scratch ceiling covers buffer/error overlap; it is
not another prepaid allowance. The same original ledger must also cover overlapping
leaf capture, decoder/Page/Arrow and caller outputs. Source memory is not
charged again to an independent CaptureRuntime.

Bytes clones/slices retain the original buffer lease through last Drop; a W
lease preserves both real P and W payments. Safe Arrow owners must actually
embed that original Bytes/lease, not retain an unrelated owner beside a batch.
No returned buffer/error owns a read-capable scope/runtime/cache, so safe value
aliases and source-I/O quiescence can later be separated. A source ticket's
settlement does not release those memory owners.

## Consequences and acceptance

Require exact/one-less control/buffer/scratch admission before constructors or
I/O; actual original pool/shared-clone composition; original-P/resource/input
identity refusal; class/total byte limits, repeated/concurrent requests and
overflow; partial/error/cancel/expiry ordering; conservative abandoned tickets;
held replacement/release without reopening; no naked-input retention; and actual
funded execute/EOF/drain followed by real Bytes/Arrow/error last-alias release.
Independent requested-Layout probes check selected owner/native-lock/error
terms; they do not establish RSS or whole-runtime memory.

Job/partial-read unit hooks remain private and explicitly scripted. Production
code must call actual current Job gates; valid Job/source/expiry end-to-end
acceptance is a later native-provider gate. Preserve existing legacy assertions,
run SDK/workspace/strict/affected native checks, and record exact source/build
identities and failed RED attempts separately. Source tests do not grant native
funded table-row acceptance.

This slice supplies no Query-funded Required namespace verification, temporary
listing-FD concurrency policy, planning/DV task registration or queued-task drain,
final-success revision fence, native single-Session timing refactor, source
closure, metadata/DV constructor admission or row capability. Those are still
required before table provider adoption. No dependency/lock, wire, permission,
remote/catalog, default-product or Generate scope change follows.
