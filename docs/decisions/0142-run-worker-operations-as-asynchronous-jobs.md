# ADR-0142: Run Worker operations as asynchronous jobs

> [!NOTE]
> **Job transport superseded by
> [ADR-0168](0168-carry-each-connections-jobs-on-one-ordered-channel.md).**
> Each connection's Jobs are submitted, steered and reported on one ordered
> Job channel. The unary SubmitJob, LookupSubmission, retirement, PollJobs,
> SupplyCredentials, CancelJob and AcknowledgeResult/DiscardResult calls are
> gone, and with them the submission identities, deduplication, retirement
> watermark, sequence fences and receipt reconciliation described below. Job
> states, scheduling, cancellation and drain, results and receipts, and the
> other calls remain.

> **Generation follow-up accepted in
> [ADR-0146](0146-own-generation-publication-and-helpers-in-the-worker.md).**
> Generate uses this Job state, queue, cancel/drain and result receipt contract;
> its Worker-local publication claim and user-owned output disposition remain
> separate. `HelperPort` leaves the protocol. Generic Job rules below remain.

> **Query follow-up accepted in
> [ADR-0143](0143-route-query-by-target-kind-and-capability.md).**
> Query declarations now distinguish Inspection ownership, qualified
> implementations and execution engines; Run evidence records engine binding
> independently, and engine-owned settings/editor profiles use the existing
> frozen Job policy seam. Job states, limits and receipt/drain semantics below
> remain unchanged. The production redirect landed with the
> [Application Worker Cutover](https://github.com/prisena/prisena/pull/344).

- **Status:** Accepted on 2026-09-15. The owner accepted the transport, Job
  behavior and numeric defaults below, and required those defaults to be
  configurable in Settings. [Replace PFO1 with the exact gRPC Format Worker
  contract](https://github.com/prisena/prisena/issues/303) implements the exact
  Protobuf identity and bounded inherited control/bulk lanes. [Implement
  bounded asynchronous Worker Jobs and generic host dispatch](https://github.com/prisena/prisena/issues/304)
  implements the common Job state, scheduling, cancellation, result and owner
  lifecycle through the non-shipping adapter. [Persist and apply configurable
  Worker Job policies](https://github.com/prisena/prisena/issues/306) implements
  schema-v3 persistence, all 20 controls, class/constraint-bound catalog
  identity, connection-independent Job snapshots, explicit call snapshots and
  saved-pending/applied policy projection across the three effect boundaries.
  The production-format cutover merged on 2026-09-20 as
  [#344](https://github.com/prisena/prisena/pull/344). Its locked Rust workspace
  test gate reported 760 passed, 0 failed and 4 ignored, and its frontend gate
  reported 1,849 passed; those automated results and its required-size Browser
  Mock matrix do not substitute for the unrun native WKWebView Job/cancel/quit
  matrix. The default and reduced build receipts in
  [#355](https://github.com/prisena/prisena/pull/355) prove build selection, not
  signed or notarized delivery.
- **Decision ticket:** [Decide the asynchronous Worker Job model and operation
  catalog](https://github.com/prisena/prisena/issues/293)
- **Map:** [Chart the redirect to a request-and-display host and fully executing
  Format Workers](https://github.com/prisena/prisena/issues/288)
- **Uses:** [ADR-0139](0139-track-format-worker-availability-independently.md),
  [ADR-0140](0140-delegate-session-source-authority-to-format-workers.md) and
  [ADR-0141](0141-own-inspection-sessions-in-format-workers.md).
- **Supersedes in part:** ADR-0117's process-wide scheduler and policy-at-dispatch
  timing; ADR-0133's long-running call, host-port/accounting and candidate
  protocol; the PFO1 transport assumption retained by ADR-0139/0140; and
  ADR-0102's closed timing vocabulary and fixed-only treatment of the result
  limits explicitly made adjustable here. Their other decisions remain.

## Context

At baseline `3ef5c9e`, PFO1 uses two sockets with a 40-byte frame header.
Start/request chunks lead to pushed Progress/Result/Failure plus Drained.
There is no independent Job identity, submit acknowledgement, poll, fetch or
result-discard protocol. The current contract bounds control frames at 64 KiB,
data chunks at 256 KiB, private requests/responses at 8 MiB and aggregate
in-flight data at 16 MiB. Its 4,096 terminal identities are permanent epoch
records; exhausting them refuses further operations.

Every selected-worker call has a 30-second ceiling including queue wait, with
five seconds for drain. Actual Open/source budgets have different scopes:
Open defaults to 60 seconds, some remote table budgets are 300 seconds, and no
universal local Query/Generate execution deadline is declared. Selected
scheduling still has two process-wide Opens, one Query/logical-Preview permit,
one Generation permit and per-Window Open/execution exclusion.

The redirect puts Sessions, engines and source execution inside Workers.
Host-owned Windows, Tabs, Connections, Keychain, discovery and bounded
presentation remain. An RPC lifetime can no longer stand for the lifetime or
ownership of a Worker Job.

## Accepted transport and payload direction

Use **tonic/prost gRPC over private inherited connected Unix streams** for
native host/Worker traffic. Common messages are Protobuf; format-private
requests and results are bounded JSON with format-owned strict decoders.
Tauri/WebView IPC stays in place. Do not introduce Arrow IPC in this slice,
wrap unchanged PFO1 frames inside gRPC, or provide a PFO1 fallback.

Give control and bulk transfer independent connections, admission and buffer
capacity. Neither connection opens a TCP port or discovers a filesystem
listener. Both handshakes bind the same expected artifact, operation contract,
catalog, Worker Epoch and bootstrap correlation, with distinct lane identities.
Each connector supplies its inherited stream only once. Loss of either required
connection fences that epoch and retires both channels; reconnect attempts
cannot attach another process to it. A method timeout alone is not evidence
that a connection or Worker has failed.

Explicitly configure client and server message limits before decoding. Retain
64 KiB control-message and 256 KiB encoded bulk-message safety ceilings, and
bounded concurrent streams and aggregate buffers on each side. Larger private
objects use sequenced bounded gRPC chunks with an exact declared total; the
receiver checks both the per-object policy and aggregate buffering before
allocation. Raising a configurable result limit must not encounter an
undocumented fixed 8 MiB decoder ceiling. Chunking is object transfer, with no
PFO1 frame/header tunnel. Compression cannot bypass decoded-size limits.

Protobuf's ordinary unknown wire fields may be ignored. This deliberately does
not preserve Serde's lexical unknown-field rejection for common messages.
Required presence, oneof selection, known enum variants, identifiers, ownership,
lengths and semantic revisions still receive explicit validation; missing or
unsupported authority-bearing values never default into permission. Private
JSON retains strict schema decoding. An artifact/epoch/contract violation
fences the connection; a valid request with invalid parameters receives a
typed operation rejection. Source paths and secrets remain native-only.

## Job identity, states and ownership

A host **request** exists before a ready Worker accepts a **Worker Job**.
Acceptance in the native host freezes the authorized source/owner, operation,
parameters and Job Policy Snapshot. Lazy startup may delay submission, but
neither refresh of the originating Root nor a settings edit rewrites that
accepted request. Owner closure or cancellation prevents later submission.
Credentials are deliberately absent from this snapshot.

Worker acceptance returns an epoch-scoped Job ID for the stable host submission
identity. It binds one Window owner, operation declaration, settings revision
and, where applicable, one Worker Session. A successful Query additionally
mints a distinct Run identity. Open publishes a Session inside the Worker
before returning its result; no host receipt authorizes that publication.

| State | Meaning and allowed next states |
| --- | --- |
| `queued` | Accepted with bounded parameters and terminal/result reservations; no source/adapter work or credentials. Becomes `awaitingCredentials`, `running`, `canceling` or `failed`. |
| `awaitingCredentials` | An execution slot is reserved; a fresh host credential response is outstanding. Becomes `running`, `canceling` or `failed`. |
| `running` | Execution/source budgets have started. Becomes `succeeded`, `failed` or `canceling`. |
| `canceling` | Cancellation is installed and work is draining. Capacity remains occupied; becomes `canceled` only after drain. |
| `succeeded`, `failed`, `canceled` | Immutable terminal execution outcome; adapter work and associated request activity have drained. Result availability changes separately. |

A failed adapter must also finish cleanup before terminal failure releases its
slot. Worker loss fences handles and gives the host a typed unavailable
outcome; the host must not fabricate a Worker-confirmed `canceled` state.

At most **one unfinished Query per Session** includes queued, credential-wait,
running and canceling Queries. Different Sessions may submit concurrently,
including during an Open in the same Window. Only success updates that
Session's Latest Run and creates its immutable Run evidence; failure or cancel
preserves the prior successful Run. Preview and Introspect do not create Runs.

## Operation modes and common RPCs

| Operation mode | Operations | Source access and lifetime |
| --- | --- | --- |
| Asynchronous Job | Open, Query, Generate, Preview, Introspect | Submit/poll/fetch/cancel; a declaration identifies its read/output needs, even if a particular execution is a cache hit. |
| Retained projection | Overview, structure/Outline pages and other declared retained evidence | One bounded zero-source-I/O request; owns no Job or new credential Generation. |
| Host operation | Explorer recognition and native authorization/settings/Connection management | Remains in the host; recognition does not start a Worker. |

Use the following semantic interface; generated method names are implementation
spellings. Every call carries the expected epoch and the relevant owner,
submission, Job, Session, policy or Connection Revision identity. Bulk transfer
never carries the only path to cancellation or revocation.

| Call / exchange | Lane | Contract |
| --- | --- | --- |
| Hello | Both | Exact artifact/catalog/contract/epoch and lane admission before operations. |
| SubmitJob | Control plus bounded staged bulk input when needed | Accept exactly one Job or typed rejection; input-transfer completion alone does not submit. |
| LookupSubmission / retire submissions | Control | Resolve uncertain acceptance and safely retire the bounded deduplication window. |
| PollJobs | Control | Bounded requested-ID page of current states, coalesced progress, credential requests and result availability; no event history. |
| SupplyCredentials / credential unavailable | Control | One readiness-correlated response with the exact Job, source binding and fresh Generation; native only. |
| CancelJob / cancel submission | Control | Install explicit cancellation, including an uncertain or queued submission, and acknowledge the fence. |
| FetchResult | Bulk | Repeatably read one immutable bounded result or its retained slices; transfer failure does not re-execute the Job. |
| AcknowledgeResult / DiscardResult | Control | Atomically claim receipt/cleanup responsibility or discard an unclaimed outcome. |
| ProjectRetained | Bulk, with its own bounded admission | Zero-source-I/O projection through a live owned Session; cannot wait behind a long-running Job's execution slot. |
| ReleaseSession / ReleaseOwner | Control | Idempotently remove the relevant host claim and start background cleanup. |
| RevokeConnectionRevision | Control | Install the exact revision's read and late-result fences; acknowledgement means installed, not drained. |
| ApplyAdmissionPolicy / resource report | Control | Apply a versioned future-admission policy and report scope-labelled use; no host reservation/settlement ledger. |
| Shutdown / stopped | Control | Stop admission, drain/reap under the separate process lifecycle policy. |

Progress is one constant-size latest snapshot per active Job, with native
polling/coalescing no faster than the existing 250 ms interval. Terminal
transitions and urgent control requests need not wait for a progress tick.
Do not accumulate progress histories or use a completed-counter shortcut for
an unbounded stream. Credential readiness is observable independently of an
open frontend; native host orchestration owns it.

Small inputs can be inline. Larger inputs are staged under the same submission
identity with exact byte bounds, bounded transfer expiry and queue accounting.
Abandoned uploads are reclaimed; staging a payload starts no source work.

## Worker scheduling and configurable defaults

The following are **registered defaults in Settings**, not fixed policy
constants. Catalogs declare supported settings ranges and class support; the
Worker enforces the selected policy locally and reports it to the host.

| Setting within `workerJobs` | Default | Meaning |
| --- | --- | --- |
| `openConcurrency` | 2 | Active Open slots per Worker. |
| `queryConcurrency` | 1 | Active Query slots per Worker, still at most one unfinished Query per Session. |
| `generateConcurrency` | 1 | Active Generate slots per Worker. |
| `liveReadConcurrency` | 2 | Shared Preview/Introspect slots per Worker. |
| `queuedJobs` | 64 | Queued Jobs per Worker. |
| `queuedJobsPerWindow` | 32 | One Window's share of that Worker's queue. |
| `queuedParametersMib` | 64 | Aggregate encoded queued/staged input bytes per Worker. |
| `controlTimeoutSeconds` | 5 | Control RPC and explicit cancel/revoke acknowledgement deadline. |
| `transferTimeoutSeconds` | 30 | One bulk transfer RPC, not whole Job execution. |
| `credentialWaitSeconds` | 15 | Wait for the host's credential-readiness response. |
| `cancelDrainSeconds` | 30 | Drain following accepted explicit cancellation. |
| `queryExecutionSeconds` | null | Optional whole-Query execution timeout; source/read budgets still apply. |
| `generateExecutionSeconds` | null | Optional whole-Generate execution timeout. |
| `resultRows` | 500 | Retained Query rows. |
| `resultBatchSummaries` | 64 | Retained Arrow batch summaries. |
| `resultCellCharacters` | 4,096 | Maximum Unicode scalar values in one displayed cell; truncation is explicit. |
| `resultPayloadMib` | 8 | Complete retained encoded Run result, including plans, summaries and metadata. |
| `unclaimedResultSeconds` | 600 | Unclaimed terminal-result lifetime, starting at terminal completion. |
| `unclaimedResults` | 64 | Unclaimed outcomes plus accepted terminal-record reservations per Worker. |
| `unclaimedResultMib` | 64 | Encoded retained outcomes plus reserved result-payload capacity per Worker. |

Select the **oldest eligible Job** under class, Session and resource capacity,
so a blocked class does not stop unrelated work. Preserve FIFO among jobs
competing for the same available capacity. Credential-wait and canceling/drain
occupy their reserved execution slots. Control and retained projections have
separate finite catalog-declared capacity; they never consume those class slots.

Every accepted Job reserves a terminal record and its declaration's bounded
result-payload allowance without allocating the whole payload. These
reservations count against the configured result pool. Thus some requests may be held or
rejected before a nominal queue maximum is reached, but terminal completion,
queued cancellation and typed failure never need an unbounded result store.
A later pool reduction does not withdraw these reservations: already-queued
Jobs can still dispatch using them, even when one old allowance exceeds the
new pool limit. This prevents a reduction from stranding accepted work; new
reservations wait for drain-down. Queued inputs, encoded results, retained
Session accounts, execution memory and transport buffers are distinct scopes,
not interchangeable memory totals.

The host bounds requests waiting for readiness using the same per-target-Worker
queue count, per-Window share and encoded-input defaults. That is a pending
request/transport bound, not a host structure-resource ledger. On readiness,
transfer their ownership into accepted Worker Jobs and release host staging;
a ready Worker's rejection must not create another hidden host execution
queue. An excess request receives a typed queue/capacity failure. Source grants
remain tied to accepted requests, and closed owners cannot be revived by startup.
A host-only waiting request has no Worker result reservation yet. If its frozen
policy no longer fits at submission, return a typed admission failure; do not
silently resize it or leave it in an impossible hidden queue. The guarantee
that a reduction preserves an accepted Job begins at Worker acceptance.

## Credentials, time and failure scope

With result capacity already reserved at Job acceptance, acquire an execution
slot before asking the host for a fresh credential Generation. Correlate the request and response with epoch, Job, immutable source
binding, Connection Revision and readiness nonce. Bound the complete Protobuf
control envelope at 64 KiB, with existing credential-part ceilings of 8 KiB
access-key ID, 16 KiB secret and 32 KiB token. Location authority is sent
separately; it cannot crowd out envelope validation. Workers use no ambient
credential resolver. Late, duplicated or reordered responses cannot authorize
a canceled, revoked, replaced or already-running Job.

The credential wait deadline begins with the readiness request. The execution
clock and fresh source/read budgets begin only after readiness is satisfied;
queue/startup/credential wait do not spend execution time. Open/source/decoder
budgets continue to apply to their actual scopes. Query and Generate default
to **no whole-job execution timeout**; a supported nullable execution setting
or a declared operation deadline can supply one. Catalogs expose any enforced
execution deadline instead of hiding a shorter common call ceiling.

| Event | Required outcome |
| --- | --- |
| Credential response unavailable or wait expired | Fail only that Job, release its reservation, reject late credentials. |
| Source/decoder/optional execution budget exhausted | Stop the Job and drain before terminal typed failure; enforce bounded cancellation if active work must be stopped. |
| Submit or fetch RPC times out | Outcome is uncertain or transfer incomplete; reconcile/fetch by the same identity. Do not infer Job cancellation. |
| Explicit Cancel accepted | Enter `canceling`; acknowledge within the control deadline, then drain within the Job's cancel-drain deadline. |
| Explicit cancel/revoke acknowledgement missing, or enforced cancellation cannot drain in time | Fail the Worker epoch, affecting its other Sessions, and perform supervised cleanup. |
| Cancel races with already-terminal success | Keep success unchanged; unwanted result disposal is separate. |
| Session/Tab/Window owner closes | Remove host authority immediately and request background release. Slow ordinary release alone does not kill a shared Worker. |
| Required connection/process lost or common identity protocol violated | Fence the epoch and all dependent handles; preserve already-delivered immutable host Run evidence. |

Revoke acknowledgement confirms that new reads and late reading-job results
are denied for the exact Connection Revision. It does not wait for network
drain or imply copied credentials were recalled. Retained zero-I/O projections
remain usable in an acknowledging Worker. Owner release retains occupied
capacity until real cleanup completes; it cannot fake a free slot or inherit
explicit Cancel's kill deadline merely because a Tab closed. ReleaseOwner also
fences delayed submissions from that owner using bounded retirement; an
ordinary close keeps its background-release failure scope even when a Submit
reply is still outstanding.

## Result coverage, receipt and expiry

Query runs to completion and drains all rows for real totals and terminal
metrics. Retain only the configured row/batch/cell/aggregate result window;
count discarded rows without staging the complete result. Paging addresses
only retained data. Report truncation, unavailable and not-retained explicitly.
If mandatory evidence cannot fit, return a typed `resultTooLarge` failure;
do not silently omit mandatory evidence or exceed the configured bytes.

The result store is separate from Session arenas. The host receives and stores
the complete bounded Run snapshot before acknowledging it; the WebView receives
only its bounded presentation pages. Later host paging uses that snapshot.
After acknowledgement the Worker need not retain another copy of the Run
payload. No later fetch can recover unretained rows, and Worker loss does not
invalidate the already-delivered snapshot. Session structure pages instead
remain zero-I/O projections of the live Worker's retained Session.

Execution terminal state never changes when delivery changes between
`available`, `claimed`, `discarded` and `expired`:

1. Fetch is non-destructive and repeatable for the same immutable result while
   available. A lost reply or abandoned stream does not lose the outcome.
2. The host decodes/stores the bounded result and records cleanup responsibility
   for any new Session handle before acknowledging receipt. A closed opening
   slot or a private Open-result decoding failure discards/releases only that
   new Session under ADR-0141.
3. Receipt and expiry/discard are atomic at the Worker. Receipt winning adopts
   the Session claim and permits releasing the result copy. Expiry/discard
   winning releases an unclaimed Open's orphan Session and rejects attachment;
   a previously received handle cannot resurrect it. The host exposes a new
   File binding only after it has a confirmed live receipt/claim outcome.
   This receipt concerns an already-published Session, not permission to
   create or validate one, and introduces no candidate-commit phase.
4. Receipt is idempotent. If its reply is lost, reconcile claimed/expired state
   or the live Session claim using the same identity; never create another
   Session. Once claimed, normal host Tab references own Session lifetime.
5. Expiry starts at terminal completion and does not renew on poll/fetch.
   After expiry no new fetch starts. A transfer already in progress may finish
   and acknowledge within its bounded transfer-plus-control allowance, at most
   35 additional seconds with defaults; repeated calls cannot extend that
   absolute deadline. The original pool reservation stays charged until the
   receipt/expiry race and any in-progress transfer finish.

Acknowledgement copies no new result into an old Run and does not alter Latest
Run ordering. `DiscardResult` after a claim cannot revoke a live Tab's Session;
normal `ReleaseSession`/`ReleaseOwner` handles that lifetime. Host process loss
makes all owner claims unreachable, so Worker shutdown/owner-loss cleanup must
release them even when receipt previously succeeded.

## Submission idempotency and bounded retirement

Use a monotonically sequenced host submission identity within each Worker
Epoch, distinct from Job and Run IDs, with a digest of its immutable envelope.
A repeated identity with the same envelope returns the same accepted Job or
known disposition; a changed envelope is a protocol violation. A timed-out
Submit may already have executed. Reconcile or retry that exact identity,
never send a fresh execution identity automatically.

A lookup reporting unseen is only an observation: an older in-flight Submit
may still arrive. Canceling an uncertain submission must install a rejection
fence even if no Job exists yet. Out-of-order messages cannot defeat that fence.

Keep a bounded unretired submission window plus mappings for live Jobs/results.
The host advances a contiguous retirement watermark only after every earlier
submission is acknowledged/reconciled or explicitly fenced. Retiring a known
submission never cancels its live Job. Once its live record is gone, a sequence
at or below the watermark returns expired/stale and can never execute again.
In-flight older messages therefore cannot recreate a retired Job; records
above the watermark are never silently evicted. A full window backpressures
new submissions until retirement. IDs do not wrap, and the protocol has no
permanent 4,096-completion exhaustion rule or unbounded tombstone history.

## Settings snapshots and effect timing

Expose **every numeric default in the table** through typed Settings controls
under **Opening & Resources**, in a new optional `workerJobs` document section.
Keep existing Appearance, Query Engine, Opening & Resources and Evidence
settings where they are; do not move Connections or introduce per-Session
configuration. The domain may contain several typed sections and timing classes.
Use the existing durable/OCC mutation, application-wide broadcast, search,
Modified, reset, import/export and write-default-unsets behavior. Persist only
non-secret configuration. Implementation bumps the strict settings document
from schema v2 to v3 and adds a lossless v2→v3 migration; a v1 document chains
through the existing v1→v2 step. Do not introduce a parallel store.

ADR-0102's timing vocabulary gains these explicit classes, with no restart:

| Class | Settings and effect |
| --- | --- |
| `nextJob` | Execution/read policy, credential wait, cancellation drain, retained window and per-outcome TTL freeze when the native host accepts the request. Later queued or running Jobs and their eventual results keep that snapshot. Existing `nextOpen`/`nextRun` settings enter the corresponding Job snapshot at that acceptance boundary. |
| `nextAdmission` | Shared concurrency, queue and result-pool limits replace the Worker's versioned admission policy after acknowledgement. Future queue admission and dispatch use it; existing accepted work/results are not canceled, evicted or resized. A reduction drains down by withholding new capacity until actual use fits. |
| `nextCall` | Control and transfer RPC deadlines freeze when each exchange starts. Later changes cannot shorten an outstanding acknowledgement or finishing/receipt allowance. |

The Job Policy Snapshot contains its Settings Document Revision, typed common
Job/result policies, relevant Open/read limits, and only the owning operation's
private engine/generator settings. It carries no credential, mutable Connection
lookup or whole application settings dump. Worker reports name the applied Job
snapshot and current shared admission-policy revision separately. A Job retains
its original execution/result limits while waiting under a newer scheduler.

Application settings commit remains authoritative in the host. Sending a policy
to a ready Worker is an idempotent versioned control exchange; reject stale
updates and hold new admissions while the newest committed policy is awaiting
acknowledgement. Existing Jobs continue. Lazy Workers receive that policy at
readiness; editing settings does not itself start them. The host checks schema,
identity and supported values, while the Worker owns usage and capacity decisions.

All numeric policies are finite and typed except the expressly nullable
whole-Job execution deadlines. Supported intervals and cross-field constraints
are advertised by the verified catalog, visible in Settings and checked without
clamping. Counts/durations are positive; a Window queue cannot exceed its
Worker queue; an operation's selected result maximum must fit the result pool;
checked MiB conversion and aggregate limits must fit the supported transfer
profile. Catalogs must offer adjustable values, including increases above these
defaults, rather than relabeling the defaults as immutable maxima. The exact
supported maxima are verified implementation capabilities, not permission for
unbounded allocation; boundary validation is an implementation gate.

Use verified package declarations for validation even when their process is
stopped. A missing/unverified declaration cannot promise support: retain the
setting, show its support as unresolved and reject dependent dispatch until
validation succeeds. Never silently reduce a saved value on startup or restart.
Settings expose applied/pending state and the constraint behind a rejection.
Fixed wire/parser safety, read-only SQL and mandatory format evidence rules
remain fixed. ADR-0139's startup verification/Hello/shutdown policy is outside
this Job-default change.

## Catalog, identity and removed protocol

Each immutable artifact-bound operation declaration states its Function ID,
operation key and mode; Job class or zero-I/O projection; Session/owner needs;
private request/result schema identities and maxima; source/output authority;
credential requirement; cancellation/terminal semantics; execution/deadline
support; and applicable typed settings with defaults, finite supported ranges
and cross-field constraints. Common worker policy declarations cover shared
class capacities, queues, result pools, control/projection/transfer admission
and the bounded submission-retirement window. Observed applied values and
scope-labelled resource reports are separate mutable data.

Regenerate Operation Contract Identity from the versioned common Protobuf
**descriptor set and RPC methods/streaming modes**, canonical validation and
semantic revisions, lane/bootstrap/epoch rules, fixed wire/buffer policies,
state/receipt/retirement rules, settings schema and target platform/SDK identity.
The sorted private catalog and schema identities remain separately exact and
artifact-bound. Package hashes alone do not prove protocol compatibility, and
the old PFO1 digest cannot be reused. Runtime setting values are policy snapshots,
not new artifact or contract identities.

Remove DescriptorGrant/source descriptor transfer, source read/list ports,
PortRequest/PortResponse, Reserve/Settle and host execution/accounting grants,
PreparedCandidate/CommitCandidate/CommitAcknowledged/AbortCandidate, the old
Start/pushed-result/Drained call lifetime, and generic ReleaseSubject.
Use delegated source authority, explicit Jobs/results and owner-correlated
Session release instead. `HelperPort` also leaves the contract; the details of
worker output publication and helper launch/reap belong to
[Decide worker-owned generation and helper processes](https://github.com/prisena/prisena/issues/298).
Generic result expiry/discard does not itself authorize deleting published
filesystem output. Engine routing consumes this envelope through
[Decide engine-neutral query routing by target kind](https://github.com/prisena/prisena/issues/294);
this ADR introduces neither another engine nor universal Structure/Plan DTOs.

## Evidence, consequences and required gates

Local research branches `research/worker-rpc-transport` and
`research/worker-grpc-spike` retain the comparison and disposable native harness
at `docs/research/worker-rpc-transport.md` and `spikes/worker-grpc/README.md`.
Their patches/worktree pointers are on the decision ticket; neither is merged
or a production dependency change. Tarpc was the Rust-only alternative.

The isolated macOS arm64 harness passed with Rust/Cargo 1.94.0, protoc 33.4,
tonic 0.14.6 and prost 0.14.4: two inherited socketpairs without listeners,
bounded messages, control responsiveness under stalled bulk transfer, an
accepted background Job surviving a Submit RPC deadline, explicit cancellation,
shutdown/reap and unexpected child loss. Each connector supplied one stream
and refused replacement attempts. Locked offline Clippy, rustfmt and the final
harness passed. Local timings are observations, not latency guarantees or a
comparative benchmark. These results prove no production admission, credential
safety, Session lifecycle, total memory, build savings or distribution gate.

Implementation must prove, at the real host/Worker seam:

- Every operation mode, exact catalog/descriptor identity and dual-lane startup;
  oversized/invalid Protobuf and JSON, stalled bulk, bounded buffers and epoch
  loss with no connection fallback.
- Cross-Window capacity/FIFO eligibility, one unfinished Query per Session,
  readiness cancellation, result reservations, bounded progress, fresh
  credentials after admission and late/stale grant rejection.
- Submit acknowledgement loss/reordering, cancellation before acceptance,
  duplicate/envelope mismatch, watermark retirement under a long-lived Job,
  and sustained operation beyond 4,096 completions without duplicate execution.
- Explicit cancel/revoke acknowledgement and drain failure scope; credential
  timeout isolated to its Job; ordinary close with slow cleanup; expiry versus
  receipt, dropped transfers and orphan Open cleanup with no candidate commit.
- Full Query totals/metrics with bounded rows, cells, plans and bytes, retained
  paging, result-too-large, immutable delivered Runs and failed-worker evidence.
- Every Settings control/default/reset and schema migration, supported range
  boundaries and cross-field rejection, two-Window propagation, policy
  acknowledgement ordering, drain-down after decreases, frozen queued/running
  Job snapshots, old-result TTL and transfer allowances across edits.

[Archive superseded decisions and revise the glossary](https://github.com/prisena/prisena/issues/299)
owns the coordinated historical-document rewrite.
[Hand off the implementation chain that replaces #269 and #273 to #283](https://github.com/prisena/prisena/issues/300)
must include the native and frontend Settings work above in the implementation
chain. This decision does not implement the new runtime or Settings surface.
Revisit the payload encoding only with an end-to-end Arrow requirement;
revisit capacities through the supported settings policy and measured evidence,
without weakening source authority, bounded host payloads or read-only SQL.
