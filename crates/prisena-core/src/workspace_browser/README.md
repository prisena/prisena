# Storage Browser observation core (WP2)

This is native-only, unwired implementation under ADR-0235 as amended by accepted ADR-0238 (CR-1). It does
not install Tauri commands, change RootSource, acquire a source-read grant, or
qualify a real Driver. `contract.rs` and `wire.rs` are frozen at v2; further changes require a CR. All APIs are
crate-visible so WP1's sibling test harness and WP7's native coordinator can
use them without making the native contract public outside prisena-core.

## Driving the core from WP1

WP1's `sim::properties` now runs B01/B02/B04/B05/B07–B13/B21/B22/B25/B30
against the real `StorageBrowser`, using five fake source classes (plus Local
stream behavior), namespace-journal witnesses and independent ownership/ticket
accounts; this is design-correctness evidence only.
Run `cargo test -p prisena-core --locked workspace_browser::sim::properties`,
set `PRISENA_SIM_SEEDS=<count>` for longer exploration, or replay the failing
test with its printed `PRISENA_SIM_SEED=<seed>` command (ordinary runs use 1–4
seeds per property, including 100k/1M bounded-prefix fixtures).

1. Implement `contract::BrowserClock::now() -> contract::Tick` on an adapter over the
   harness clock. Evidence/deadlines use that clock; the runner additionally
   uses a Tokio monotonic idle timer so backpressure stops work without poll.
   Supply a fully `Decided` `BrowserPolicy`; `pending_d8`
   deliberately fails admission; `BrowserPolicy::proposed_v1` runs in the core;
   each Driver derives effective source limits. Values are D8 values adopted under the owner's delegated authorization (2026-10-31), revisable by measurement (WP-P). The numbers in `core_tests::fixture_policy`
   are small test capacities, not D8 defaults or measured production limits.
2. Construct `browser::StorageBrowser::new(Arc<D>, Arc<dyn BrowserClock>, policy)` with
   a fake implementing the frozen `NamespaceDriver`. Native callers install
   `NativeOwner` using `register_owner`, then `RootRegistration` using
   `register_root`. Owner/window/document information never comes from a wire
   request. An inactive Root stays inactive until a ForegroundDirect native
   gesture requests `ActivateForBrowsing`. ManualOnly sources never discover
   from restored Visible/Expanded interests, including ExplicitRetry.
3. Call `command(&owner, Command::{Observe,Advance,Release,Ack,Reset})` with the
   corresponding frozen request. `Observe` boxes its request to keep the
   command enum small. Sequence all command kinds through the same owner
   ledger. Save `Observed.view`; a query change or reset can return a new epoch.
   Repeat a command to test replay; reuse its sequence with a different payload
   to test conflict. Replace a document by installing a newer native epoch;
   `retire_document` can fence its old epoch before replacement. These preserve
   the Window's Root activation. `destroy_window` removes its control/Root
   state and reservations; `retire_owner` is the current-owner compatibility
   entry point for destruction, and ignores a stale document's retirement.
   Native must not reuse a destroyed Window identity. Unjoined work moves to
   an independent bounded retirement collection and is still pumped/paid.
4. Inside a Tokio test runtime, call `poll()`, yield the executor, release a
   chosen fake await point, advance the injected clock, then call `poll()`
   again. `poll` never waits for I/O. It launches owned prepare/next/finish
   tasks, processes bounded handoffs and collects actually released resources.
   Never abort these tasks or drop an unfinished Driver future in the harness.
   `release`, document/window retirement, `remove_root`, `rebind_root`, and `revoke` signal
   the already-created StopHandle; still pump until actual settlement. A
   blocked preparation is also stopped at its reservation deadline.
5. Pull events with `next_event(&owner, &view)` only when the test consumer can
   accept them. This is the native send boundary. ACK only an applied atomic
   Snapshot/End/Patch/Status boundary. Begin/Chunk are not ACK boundaries, even
   after End has been sent. No ACK is required before the first snapshot;
   a Status with no committed view must not gate that snapshot. Reset latches
   once; echo its ID when available, but an ID-less SnapshotAborted/SequenceGap
   reset also satisfies the latch. An aborted snapshot is not retried in its
   old epoch. `lastAppliedSequence` is diagnostic, not an ACK or patch base.
   Every reset/query-update epoch starts with Complete/Begin. UI reset keeps
   the same valid EnumerationPass and pending `next` future.
6. Read `view()` for the resident evidence, coverage, Pass and independent
   native/source/delivery watermarks; read `view_traits()` for that lease's
   adopted full declaration and core epoch, and `stats()` / `scheduler.usage()`
   for bounded retention and live payment. `total_cost` includes failed
   preparation and refused/late completion. Inject Vault Lock through
   `authority.set_vault_locked`; it fences new acquisition only. Advance the
   clock through Generation expiry and revoke separately to exercise B11.

`with_scheduler` permits several independent coordinators to share one process
budget. `next_for` claims only that coordinator's queued operations. There is
no cross-owner request, credential, client or network coalescing. Caller-owned
native Root grants and the HDFS aggregate controller remain separate gates.

## Commit and memory rules

`browser.rs` is the synchronous single writer; async tasks in `settle.rs` only
send owned facts. `authority.rs` keeps the independent revoke/stop fence locked
through the short projection commit, with no I/O in the critical section.
Source-specific ticket deadlines distinguish S3 natural expiry, HDFS clamped
Generation expiry, ordinary attempt timeouts and the finite Slice deadline.
A fully consumed batch at a Slice capacity boundary has no pending next future;
the runner requests `finish(Partial { restart_required: false, .. })` directly.
A core-refused Batch/Probe invalidates the Pass and forbids continuation. The
runner also enforces stream_backpressure without another poll: StopHandle uses
Capacity, finish reports Partial(Backpressure); an undelivered batch requires
restart, and a delivered batch transfers only after the core commits it.
Deadline/Capacity stops that require draining use the same Partial finish once
next has actually ended. A Driver's OperationExpired failure is normalized to
that drained pause without discarding the Pass before settlement; unrelated
protocol/authentication failures stay failures. Cancelled/OwnerReleased/Revoked/
Rebinding are latched and override a pause. A refused late commit or closed
handoff cannot weaken revocation to Capacity or OwnerReleased. Drivers may
still decline an unsafe or unsupported continuation. S3 now accepts the Partial
handoff after Deadline/Capacity, but its independent hard stop and completion
fences still reject transfer. The private fake obeys the same finish protocol.
Access and cleanup ticket ledgers are separate and consume registered exact
facts once. Intermediate stream deliveries fence an existing physical ticket
without consuming it; no window-sized pseudo request is minted. Driver finish
returns facts/owners and the runner carries its actual FinishReason. The core
records only that operation's projection commits, decides continuation
ownership, then calls settle_operation once. Earlier commits survive hard stops
and a late finish after core destruction. Work is charged even if publication
is refused. Closing the core closes and
drains each receiver: a queued finish still settles once and transfers its
remaining owner; later sends use the same reaper path. A begin rejection after
authority registration also settles once with a refused projection.

`projection.rs` holds full raw keys and opaque IDs only while resident/pinned.
Implicit child interests and explicit focus/selection share the pin cap. Larger
metadata rechecks pinned bytes without evicting focus. RawName::capacity() exposes backing capacity, so accounting includes the
actual retained buffer without a redundant copy. Each row separately retains its last known kind and one identity
witness with evidence: Unknown/None updates current attributes without erasing
that witness or proving directory replacement. Witnesses belong to one
incarnation: a confirmed replacement discards the previous incarnation's
witness even if its replacement has not supplied an identity yet. A later
conflicting witness within the same incarnation rebinds the child and retires
descendants. Negatives have count/byte/TTL bounds; retirement raises a constant
conservative interval floor, so old positive replies cannot resurrect evicted
negative history. Overlapping observations stay uncertain.

`reconcile.rs` freezes only the resident baseline. Every committed batch has
its basis/scope validated and qualification downgraded by disclosed omissions
before applying range evidence. Recording a returned full raw key for the
Pass is separate from admitting its attribute update. An old/uncertain positive
cannot be inferred missing by that same Pass, and cannot revive a name held
absent by newer evidence. Truncation/omission knowledge is latched for the
Pass; a later End cannot erase it. A legal Unknown End without omissions is a
completed traversal with unknown completeness: it preserves old content and
creates neither absence nor a capacity/server-truncation claim. Qualified ranges can reconcile independently
of a later traversal failure. Completed server-reported projection withdrawals
retain their weaker reason; neither means physical deletion. Exact-name probes are bounded across the queue
and each operation. Hints coarsen to bounded directory invalidation before
copying any arbitrary name-list scope. No watcher barrier implies caught-up.

The window starts at the first retained row and holds its position while the
Driver scans. Next first pages retained rows, then advances an admitted source
continuation if needed. `navigation.anchor` names an earlier retained window;
AtAnchor only moves backward, never to an arbitrary entry anchor. The
coordinator's revised rule is that anchor means an earlier window is currently
reachable: retained rows suffice even with RetainedOnly. Relocation describes
what happens after reclamation, not whether retained navigation is allowed.
Reclaimed anchors return AnchorEvicted with the applicable relocation.
Unordered sources also support bounded retained-row navigation.

`navigation.rs` attaches registered one-use capabilities to bounded native
window records. Each successful Advance consumes its capability; replay of the
same request sequence uses the receipt, but a new request cannot reuse it.
Returning to a position mints fresh cursor/anchor IDs. IDs are not display IDs.
Sent/ACK records keep their frozen positions while a newer target grows;
future Status/Patch/Snapshot projections filter consumed capabilities. Records
and their bytes are bounded by BrowserPolicy.cursors and released with their
views, without a history map. Reset mints new-epoch capabilities. Shared entry
buffers prevent status filtering from making hidden full-window copies. Current and unread rows are not silently replaced by a scan tail:
capacity refusal preserves the retained prefix and reports partial coverage.

`delivery.rs` keeps one outstanding view transaction, an ACK baseline and one
latest target. It recomputes removals from the actual ACK baseline after late
ACKs, retaining semantic reasons separately. Segmented snapshot planning checks
encoded chunk totals and transaction limits before Begin. Replacement capacity
is reserved before changing the old delivered projection; capacity Status and
reset controls use reserved control space. Event transfer does not authorize
an unbounded queue in WP7's transport.

`scheduler.rs` pays fixed observation state outside Pass accounts and grows
that reservation before retaining projection, baselines, hints/probes and realized
window copies. Shared resource ceilings still apply to the actual reservation.
Operation resources use
the policy per-Pass FD/socket/task ceiling and the Slice byte envelope. Every
returned owner is checked against the reservation; a Driver reporting excess
live resources is refused and the actual excess remains charged/quarantined.
An unjoined task keeps its original payment even after document/root release.
Retained owners live in the shared scheduler until `live_resources()` is zero;
resource queries and payment Drop happen outside the scheduler lock. Endpoint
quarantine blocks that Connection/endpoint before the process backstop.
Normal TransferredToObservation ownership (including S3 checkpoint payment
watchers) stays paid without consuming quarantine allowance. Outstanding access
or cleanup tickets prevent that settlement classification. If a runner was
quarantined while draining, a valid transfer clears that isolation only after
its actual exit and authority retirement. A resource-envelope violation stays
isolated until payment release. `stats().quarantined` excludes ordinary
observation ownership; `stats().resources` continues to include its payment.

CoverageLimited is not cleared by ordinary timers or network recovery. A
completed traversal, verified narrowing, or explicit native scope/capability
requalification is required. Requalification attempts and repeated fixed-prefix
restarts remain bounded by policy. Permission and transient network failures
never consume this fixed-prefix restart budget. Both preparation and running
failures schedule recovery by error category: permission uses
`permission_recheck_interval`, network/throttle errors use capped exponential
backoff, and successful recovery resets the backoff. Dirty/hint priority is
separate from recovery's not-before fence, so ordinary Changed hints cannot
shorten a permission/network cooldown. Source-specific HDFS ceilings clamp the
policy Slice; these are not additional HDFS credits or RPC admission.

## Native integration seams and evidence limits

The Driver's pure `child_locator` constructs a bounded native locator from the
retained raw parent entry. The core supplies its process-global epoch and the
parent-observed expected_identity; no native bind_child injection is needed.

HDFS uses one Driver per Root, routing each operation by its DirectoryBinding
locator within the Root. Bounded directory scheduling state retains original
aggregate payment; owner, mount and Binding fences remain shared. A missing
required fileId fails identity verification before listing.

CapabilityFinding refreshes the complete Driver declaration for the directory,
then applies the finding's enumeration/completion qualifications. A Binding
mismatch is refused; any other field change, ignoring the Driver's epoch,
advances the core epoch and retires Pass/continuation state. This preserves
Local identity/lookup/comparator facts learned on a cross-volume prepare.
Local does not repeat an already delivered finding after releasing its temporary
directory; finish reports only a finding not delivered earlier.

WP7 must deliver the command receipt before the lease's first Channel event,
use one port per document epoch, resolve native refusals as receipts, and derive
ForegroundDirect only from native browsing gestures rather than trusting a
WebView interest as authority. Per-owner/Root directory counts and shared byte budgets also cap
each owner's live leases if a receipt is lost. Chunk ordinals are 0..chunks-1;
`totalEncodedBytes` is the sum of compact serde_json Chunk event bytes. WP7's
Channel serialization must preserve that exact envelope/encoding. These native
transport obligations are not application acceptance supplied by this core.

CR-1 v2 owns the bounded child locator, native expected identity, delivery
fences, shared clock, probe owners, omission totals, core epochs/settlement and
generated TS constants. A missing required identity requires rebinding;
NotObservable never proves continuity. A changed capability retires Pass/probe
state and permits fresh evidence to replace old-epoch rows without relabelling
old evidence. Only current enumeration settlement can update Pass omissions.

Lease payment covers bounded fixed state, then grows before retaining actual
projection/baseline/probe/hint/window state. It has no synthetic Pass account.
D8 baselines/staging follow resident bytes, unacknowledged.count counts rows,
and the adopted 500-row snapshot uses four 128-row chunks with separate
Abort + Reset capacity. Authentication and acquisition share a per-binding
minute window, independent of physical request throttling. D8 values are
adopted under the owner's delegated authorization (2026-10-31), revisable by
measurement; source Drivers own effective-limit conversion.

WP7 still owns native gesture derivation, receipt-before-event delivery,
watcher startup/flush integration, source-specific qualification and native
application acceptance. The private fixture tests here are
**design-correctness evidence only**: B01/B02/B04/B05/B07, B09–B13 and related
capacity, authority, query/reset and D4 regressions. They are not protocol
library proof, native application acceptance or performance measurements.
`s3_settlement_tests.rs` exercises the real S3 next/finish implementation and
core authority with scripted HTTP: idle/in-flight soft stops, checkpoint
position and payment lifetime, hard stops after soft stops, and transfer
refusal without a checkpoint or completion fence. It adds design-correctness
evidence for B11/B12, without qualifying a live S3 endpoint or native app.
