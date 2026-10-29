# Storage Browser observation core (WP2)

This is native-only, unwired implementation under accepted ADR-0235. It does
not install Tauri commands, change RootSource, acquire a source-read grant, or
qualify a real Driver. `contract.rs` and `wire.rs` remain frozen. All APIs are
crate-visible so WP1's sibling test harness and WP7's native coordinator can
use them without making the native contract public outside prisena-core.

## Driving the core from WP1

1. Implement `policy::Clock::now() -> contract::Tick` on an adapter over the
   harness clock. No production clock, wall-clock timestamp or Tokio timer is
   read by the core. Supply a fully `Decided` `BrowserPolicy`; `pending_d8`
   deliberately fails admission. The numbers in `core_tests::fixture_policy`
   are small test capacities, not D8 defaults or measured production limits.
2. Construct `browser::StorageBrowser::new(Arc<D>, Arc<dyn Clock>, policy)` with
   a fake implementing the frozen `NamespaceDriver`. Native callers install
   `NativeOwner` using `register_owner`, then `RootRegistration` using
   `register_root`. Owner/window/document information never comes from a wire
   request. An inactive Root stays inactive until `ActivateForBrowsing`.
3. Call `command(&owner, Command::{Observe,Advance,Release,Ack,Reset})` with the
   corresponding frozen request. `Observe` boxes its request to keep the
   command enum small. Sequence all command kinds through the same owner
   ledger. Save `Observed.view`; a query change or reset can return a new epoch.
   Repeat a command to test replay; reuse its sequence with a different payload
   to test conflict. Retire a document by installing a newer native epoch.
4. Inside a Tokio test runtime, call `poll()`, yield the executor, release a
   chosen fake await point, advance the injected clock, then call `poll()`
   again. `poll` never waits for I/O. It launches owned prepare/next/finish
   tasks, processes bounded handoffs and collects actually released resources.
   Never abort these tasks or drop an unfinished Driver future in the harness.
   `release`, `retire_owner`, `remove_root`, `rebind_root`, and `revoke` signal
   the already-created StopHandle; still pump until actual settlement. A
   blocked preparation is also stopped at its reservation deadline.
5. Pull events with `next_event(&owner, &view)` only when the test consumer can
   accept them. This is the native send boundary. ACK only an applied atomic
   Snapshot/End/Patch/Status boundary. Begin/Chunk are not ACK boundaries, even
   after End has been sent. `ResetRequired` latches once; echo its reset ID in
   Reset. An incomplete snapshot is aborted before a reset control message.
   UI reset keeps the same valid EnumerationPass and pending `next` future.
6. Read `view()` for the resident evidence, coverage, Pass and independent
   native/source/delivery watermarks; read `stats()` and `scheduler.usage()`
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
Access and cleanup ticket ledgers are separate and consume registered exact
facts once. Work is charged even if publication is refused.

`projection.rs` holds full raw keys and opaque IDs only while resident/pinned.
Implicit child interests and explicit focus/selection share the pin cap. Larger
metadata rechecks pinned bytes without evicting focus. Names are copied into
bounded allocations because the frozen RawName API exposes length, not backing
capacity. Negatives have count/byte/TTL bounds; retirement raises a constant
conservative interval floor, so old positive replies cannot resurrect evicted
negative history. Overlapping observations stay uncertain.

`reconcile.rs` freezes only the resident baseline. Known omissions, failure and
partial results cannot produce missing candidates. Qualified range evidence
and completed server-reported projection withdrawals retain different reasons;
neither means physical deletion. Exact-name probes are bounded across the queue
and each operation. Hints coarsen to bounded directory invalidation before
copying any arbitrary name-list scope. No watcher barrier implies caught-up.

`delivery.rs` keeps one outstanding view transaction, an ACK baseline and one
latest target. It recomputes removals from the actual ACK baseline after late
ACKs, retaining semantic reasons separately. Segmented snapshot planning checks
encoded chunk totals and transaction limits before Begin. Replacement capacity
is reserved before changing the old delivered projection; capacity Status and
reset controls use reserved control space. Event transfer does not authorize
an unbounded queue in WP7's transport.

`scheduler.rs` reserves the separate policy envelopes for projection, baselines,
serialization, snapshots, pins, controls and requests. Operation resources use
the policy per-Pass FD/socket/task ceiling and the Slice byte envelope. Every
returned owner is checked against the reservation; a Driver reporting excess
live resources is refused and the actual excess remains charged/quarantined.
An unjoined task keeps its original payment even after document/root release.
Retained owners live in the shared scheduler until `live_resources()` is zero;
resource queries and payment Drop happen outside the scheduler lock. Endpoint
quarantine blocks that Connection/endpoint before the process backstop.

CoverageLimited is not cleared by ordinary timers or network recovery. A
completed traversal, verified narrowing, or explicit native scope/capability
requalification is required. Requalification attempts and repeated fixed-prefix
restarts remain bounded by policy. Source-specific HDFS ceilings clamp the
policy Slice; these are not additional HDFS credits or RPC admission.

## Native integration seams and evidence limits

The frozen Driver has no generic child-locator resolver. WP7 must resolve a
retained raw child using the source's native descriptor/locator rules, then
call `bind_child` with the exact owner/Root/mount/child epoch. The core never
concatenates a display path. Parent replacement stops bounded existing
descendant interests, including already-running child operations.

D8 values, WP1's full five-driver property matrix, native Driver qualification,
watcher startup/flush integration, frontend acceptance and performance measures
remain their respective work packages. The private fixture tests here are
**design-correctness evidence only**: B01/B02/B04/B05/B07, B09–B13 and related
capacity, authority, query/reset and D4 regressions. They are not protocol
library proof, native application acceptance or performance measurements.
