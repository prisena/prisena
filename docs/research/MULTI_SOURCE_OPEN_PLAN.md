# Multiple source Opens: two readers and a bounded queue

> Archived 2026-09-27 under ADR-0155; historical input, not current instructions.

**Status:** Implemented 2026-09-08 after the owner selected two concurrent
loads with additional files queued. The existing loading presentation is
ADR-0116; ADR-0117 records native/frontend concurrency ownership. Local debug
WKWebView and required-size light/dark Browser Mock checks pass. Existing
remote/distribution gates remain separate.

## Outcome

Every accepted Open immediately has an Opening Tab. Two sources can actually
load at once; further requests remain visible and cancelable in a bounded
queue. Opening, finishing, failing or canceling one source affects that
source's Tab. Existing files remain navigable, movable and closeable.

The scope of **two** is the whole application process, shared across
native Windows. Each Window still owns its sources, request records, Sessions
and Tabs. A Window can use both free slots; other Windows do not multiply the
number of active readers. This scope and the queue bounds below are
implementation details of the owner's chosen two-reader behavior.

## Historical reproduction before implementation

The minimal reproduction invokes the actual Workspace reducer twice with
`workspace/open-started`, using request ids `design-open-a` and
`design-open-b`. It produced:

```json
{"requested":["design-open-a","design-open-b"],"accepted":["design-open-a"],"secondRequestDiscarded":true}
```

The assertion “both requests should own an Opening Tab” fails with `1 !== 2`.
This recorded the original limitation. Current reducer tests accept all three requests and verify reverse-order completion.

The implementation replaces these three former restrictions:

1. [workspaceReducer.ts](../../src/workbench/workspaceReducer.ts),
   `workspace/open-started`, rejects any request while `state.opening` is true.
2. [useWorkspaceSources.ts](../../src/workbench/useWorkspaceSources.ts) and
   [workspaceState.ts](../../src/workbench/workspaceState.ts) retain one monitor,
   one cancellation handoff and one `openAttempt`. A second request cannot
   independently own progress or cancellation. Terminal transitions also
   clear the one shared slot.
3. [prisena-core/src/lib.rs](../../crates/prisena-core/src/lib.rs),
   `begin_open_attempt_with_runtime`, retains a single
   `Mutex<Option<OpenAttemptRecord>>` and explicitly rejects another active
   Open. Removing the frontend guard alone would expose that native rejection.

The same global flag also prevents navigation in `App.tsx` and Session close
in the reducer/source adapter. Those checks must become operation-specific.
Tab placement alone, including ADR-0116's loading Tab, does not change these
admission rules.

## Interaction contract

| User action or state | Tab and page behavior |
| --- | --- |
| Open A, then B | Both Tabs appear immediately. Both show rotating loading icons once their readers start. |
| Open C while both slots are occupied | C appears and becomes active immediately. Its static waiting indicator and page say `Waiting to open`, with the current queue position. |
| A finishes | A becomes a File Tab in its current position. C starts automatically. Focus stays wherever the user put it. |
| Switch to an already-open file | Its retained structure, navigation and SQL draft remain usable. The Open queue is unaffected. |
| Move or reorder a Tab | Only its presentation moves. It keeps its request, progress and cancellation. Moving Tabs does not reprioritize the queue. |
| Close a queued Tab | Remove that exact request and Tab; no source reader is started for it. |
| Close or cancel a running Open | That request becomes `Canceling`; its slot remains occupied until readers, decoders and transport work drain. Other requests continue. |
| One Open fails | Its Tab keeps the error and the existing Retry affordance when the origin is replayable. Its released slot admits the next request. |
| Retry | Reuse the failed Tab's current position with a new request id and an empty progress snapshot. Put the new request at the queue tail. |
| Ordinary activation of an already pending source | Focus that request's Tab. Explicit Fresh/Open Latest and picker selections still request independent Opens. |
| Queue full | Show a visible `Too many pending opens` outcome. Preserve every accepted request; do not silently discard the click or pretend it is queued. |

Queue position means the native scheduler's current order, not an ETA. Only
the owning Window's source names are exposed; cross-Window busy information
can be aggregate counts. Existing cards, typography, format marks and colors
remain the presentation grammar. The queue introduces no global blocking
overlay and no second task-management sidebar.

Native arbitrates removal against dispatch atomically. If a Tab still looks
queued but dispatch has already won, closing it follows the running
cancellation/drain path; the renderer must not remove it optimistically and
lose ownership of a reader that has just started.

```mermaid
stateDiagram-v2
    [*] --> Selecting: Native picker, when needed
    [*] --> Queued: Existing authorized source
    Selecting --> Queued: Selection accepted
    Selecting --> Canceled: Picker dismissed or request canceled
    Queued --> Running: One of two slots granted
    Queued --> Canceled: Cancel or close
    Queued --> Failed: Authority or admission rejected
    Running --> Ready: Complete Session published
    Running --> Failed: Open fails and work drains
    Running --> Canceling: Cancellation accepted
    Canceling --> Canceled: All work drains
    Failed --> Queued: Retry with a new request id
```

`Ready` is a File Tab backed by a complete Session. Selecting/Queued requests
are not CaptureRuntime instances, partially opened Sessions or new format
routes. An Open Attempt starts only when the request is dispatched.

## Ownership and interface

| Module | Responsibility |
| --- | --- |
| Frontend Workspace reducer | Own Tab position/focus and a request-id-indexed projection. Route every progress, cancel, failure and success to its request. |
| Frontend Open controller | Submit typed source intents, coalesce polling, and retain independent pre-registration cancellation intents. It does not decide when native I/O starts. |
| Window-owned native Open coordinator in `prisena-core` | Own bounded request records and authorized source bindings; resolve, execute and settle the existing static format adapters. |
| Process Open scheduler in `ProcessWorkbenchRuntime` | Own two permits and ordered opaque scheduling tickets. It learns no source path, format arena, credential, Session registry or frontend Pane id. |
| `prisena-capture` | Own the existing per-attempt budget, progress, cancellation/drain and sealing. Queued requests do not allocate a capture runtime or reserve decoder work. |
| Tauri adapter | Own native selection and trusted invoking-Window resolution. It never supplies an arbitrary path read command to the WebView. |

Suggested private implementation files are `open_requests.rs` and
`open_scheduler.rs` under `prisena-core`, with a focused frontend controller
under `src/workbench/`. Keep static format dispatch where it already belongs;
this is an Open lifecycle seam, not a format registry or universal evidence DTO.

One member-Open pipeline, not two. `member_open.rs` owns it end to end; the
earlier `open_table_member_as_target` pair is removed rather than retained for
tests, because a retained pipeline is one a later Open origin copies, and this
one pins the parent revision arena across the queue wait. Its replacement's
remote branch is covered by the same tests, through a `cfg(test)` transport
registry: a member binds its own dispatch-time lease below the caller, so
nothing else could hand it a fixture's HTTP service.

Replace singular frontend ownership with:

```ts
openRequests: Record<OpenRequestId, OpenRequestState>;
// Each Opening Tab references exactly one current openRequestId.
// busy presentation is derived; it is not admission authority.
```

Every terminal reducer action must carry `openRequestId`, including successful
Session attachment. A completion must match both the request and the Tab's
current request binding. Finishing A removes only A's request. It must not
clear B's monitor, reset B's cancellation, take B's Tab slot or clear a Root
picker's state. Root selection gets separate discovery/selection state.

Separate names, too. `openRequestId` is required on `workspace/open-started`,
`workspace/open-cancelled` and `workspace/open-failed`; Root discovery owns
`workspace-root/selection-{started,cancelled,failed}` and the state slot
`rootSelectionInFlight`. Sharing the three source-Open actions and discriminating
on a missing id made `{ type: "workspace/open-started", target, placement }` a
well-typed way to start a Root pick that silently dropped both fields, and filed
a folder that could not be read as a failed source Open. The bound is refused by
the reducer and reported by the Open controller, which is the layer that can
translate a sentence; `src/shared/openPolicy.ts` holds the one frontend copy of
the limits, with `prisena_model` still authoritative.

Keep existing typed Open command entry points and terminal results. Register
their request **before** native selection, activation probes, remote HEAD,
credential resolution or structure I/O. After native selection/authorization,
the command waits asynchronously for scheduler admission, then runs the
existing adapter. An awaiting command must hold no registry mutex, worker
permit or published-Session lock.

Add one bounded batch snapshot interface, such as `get_open_requests(ids)`.
Poll once per Window at no more than 4 Hz, including queued and inactive Tabs;
do not create a timer per Tab. Return typed Selecting/Queued/Running/Canceling
states, queue position/reason and optional real capture progress. Unknown
request ids are omitted from the batch rather than failing its registered peers;
pre-registration cancellation stays pending for those exact ids.

Typed states cross the seam as enums, not strings: `OpenAttemptStatus`,
`OpenCancelOutcome` and `OpenWaitReason` are all `Serialize` enums, so adding a
wait reason is a compile error at its mapping site rather than a silent widening
that the frontend's strict decoder rejects — and a rejected batch stalls every
Opening Tab in that Window, because the monitor swallows the rejection.

`cancel_open_attempt(requestId)` becomes a request-scoped cancellation
interface with explicit outcomes: accepted, already requested, too late, or
not registered. All four are asserted, and so is the batch omission rule. Preserve and resend a pre-registration cancellation for its
exact request; never interpret “not registered” as a refusal or cancel the
currently focused Tab as a substitute. The native facade may keep its existing
name, but the payload/decoder changes must ship together.

## Scheduling and resources

The implemented limits are 2 running-or-draining Opens process-wide, 32
pending requests per Window and 64 process-wide. Pending includes Selecting,
Queued, Running and Canceling; terminal records are separately bounded.
The native owner enforces these limits even if the frontend submits more.
Queue metadata must have bounded strings and owned binding sizes. It may not
retain whole Session arenas, open file readers or secret credential generations
just to keep a queued request addressable.

Scheduling is FIFO by admission to the source-ready queue, across eligible
Window tickets. A picker that has not returned is not at the head of that
queue. A Window temporarily ineligible because of its Query does not block
other Windows' eligible requests. Do not preempt active reads, automatically
retry failures, or change priority when the user activates a Tab.

The existing Open Budget and published-Session admission remain authoritative.
Current code defaults are 512 MiB accounted high-water, 4 blocking tasks and
4 open subjects per attempt; published Sessions separately share 1 GiB retained
bytes and 32 Session slots. Two default attempts therefore admit at most a
combined 1 GiB of **accounted capture work**, 8 blocking tasks and 8 subjects.
These are accounting envelopes, not observed usage, a process-RSS ceiling, or
a claim to cover DataFusion/allocator memory. Custom policy values change
those derived envelopes; the scheduler still admits at most two attempts.

Preserve the existing process-wide S3 transport and range-cache limits; do not
create a new transport/cache budget for each Tab. Child readers belong to their
own table's CaptureRuntime and are not independent Open queue entries.

Keep the existing non-reserving process-headroom check and final atomic
publication semantics. Two candidates can still compete for the last retained
bytes or Session slot: one may succeed and the other receive its own typed
admission failure. Neither publishes a partial Session or silently borrows a
larger budget. The winning Session and every unrelated existing Session survive.
Users can close existing files to free capacity and retry the failed Tab.

A permit is released exactly once, only after cancellation, failure cleanup or
successful publication has left no in-flight work. Publication locks protect
the short atomic insertion; no format read holds them. A worker panic, lost
caller or Window closure follows the same settlement and drain path.

## Selection, source lifetime and revision time

Separate accepting an intent from binding the content it will inspect:

- A native picker may open while two reads run. Keep at most one picker per
  Window; it consumes no read slot. Selecting a path returns a native-owned
  authorized target to the coordinator. Return its safe display label before
  capture completes, so its queued Tab can identify the chosen source.
- Resolve opaque Explorer, Session, generated-output and member references
  into small native-owned source bindings at acceptance. Do not defer a raw
  `entryId` or frontend `sourceTabId` lookup until after its owner can disappear.
  Never turn the existing frontend Retry hints into native read authority.
- Root refresh/removal affects subsequent discovery. A request already accepted
  with an independent native source grant can continue. Closing the source
  Session likewise must not invalidate a prepared Open Latest request or keep
  the entire source Session pinned merely for an opener.
- Fresh/Open Latest chooses the source's revision when actual reading starts.
  A member or exact-revision intent retains its original witness constraints;
  changed witnesses fail through the existing typed validation. Queueing never
  authorizes adopting a different member or silently rebinding an exact revision.
- Remote requests retain the authorized Connection Revision and Mount binding,
  not current mutable Connection settings. Resolve a fresh Credential Generation
  only on dispatch. Explicit revocation/deletion stops affected queued requests
  and rejects active or late completions through the existing authority checks.
- Coalesce ordinary pending activations by native source authority plus intent,
  never by display name. Two `part-00000.parquet` files in different locations
  are different requests. At dispatch, `focusOrOpen` still checks the real source
  Revision before focusing an existing Session.

When an ordinary request resolves to an existing Session, remove its temporary
Tab and focus that Session only if the temporary Tab still owned the user's
active selection. A late result must not steal focus.

## Time and progress

Native records distinguish submitted time, queued time and capture start.
Freeze the actual Open/remote policy at dispatch and return its revision and
deadline in the snapshot. This replaces the renderer's cached deadline as the
authority for queued requests: a settings edit while a request waits cannot
leave the UI displaying a deadline different from the one native uses.

Queue wait and picker time do not consume the capture deadline. While queued,
show queue position, waiting duration and a specific waiting reason; omit the
read counters and speed. Start capture elapsed/deadline and source readings
only on dispatch. Native phase counts keep their format-specific meaning;
requested metadata bytes remain distinct from delivered remote bytes. No
percentage, fake source total, throughput during waiting, or ETA is introduced.

Pending requests may wait until capacity is available or the user cancels;
there is no silent queue timeout. Their count and retained bindings are bounded.

## Existing files, Query and closing

Remove application-wide `opening` checks from retained navigation, draft
editing, Tab movement and closing unrelated Sessions. Check the target Session's
own pending operation or close state instead. Capture progress must not cause
every unrelated Pane to rerender.

Keep one executing Query process-wide. This proposal does not introduce Query
cancellation or unrestricted concurrent Query execution. Because it introduces
no Query queue either, the Window gate is asymmetric on purpose: an Open waits
behind a Query and says so, while a Query started against a Window that is
reading is refused outright. The renderer names that refusal on the control it
disables — nothing arrives later to explain it, unlike a queued Open's Tab. Preserve the current
same-Window exclusion between an executing Query and actual source capture:
Open requests submitted during a Query still create Tabs and wait with a Query
reason. Merely queued requests do not prevent draft editing or starting an
otherwise-admissible Query. Native Window admission must arbitrate Query start
against Open dispatch atomically; the renderer's button state cannot enforce
that race. Other Windows retain their existing Query/Open relationship.
Preview/Introspect keep their existing live-read authority and budgets.

If a close intent races successful publication, reconcile the exact result.
Cancellation can lose after the publication claim. A close-requested Tab must
then release its newly created, otherwise-unreferenced Session through normal
Session close before disappearing. If the result merely focuses an existing
Session, close only the temporary request Tab, never that existing Session.

Window close cancels every queued request, stops its pickers, requests
cancellation of its active readers and rejects late registration under the
closed Window epoch. Process slots are released after drain so other Windows
can continue. App quit drains all active work. No queue or Session persistence
is introduced.

Active request records cannot be evicted. Retain bounded terminal summaries
long enough for command settlement and frontend reconciliation, then release
them; completed records never hold permits. Never reuse a request id for Retry,
and reject stale results after a Tab closes, retries or its Window epoch ends.

## Implementation and acceptance

Implement the native coordinator/scheduler and request-scoped frontend model
together before enabling concurrent submission. Suggested order:

1. Introduce Window request registration/settlement, process permits and typed
   queued states; replace current-record lookups in cancellation/publication.
2. Move every Open origin through early registration and prepared authority,
   including native pickers and remote pre-capture probes. Add batch snapshots.
3. Replace single frontend monitors/cancellation storage and terminal actions;
   connect queue UI, exact-request actions, existing-file navigation and close.
4. Validate native races, resource accounting and the actual WKWebView workflow.
   A Browser Mock queue is presentation evidence only.

Required scenarios:

- Block A's reader; B must begin before A is released. C must have a Tab and
  zero source I/O until one slot becomes free. Instrument peak active Opens
  across multiple Windows and prove it never exceeds two, including draining.
- Finish B before A; their data, metrics, Tabs and cancellation remain correctly
  attached. A completion must not stop B's monitor or choose the active Pane.
- Cancel C in the queue/dispatch race; if cancellation wins, no reader starts.
  Cancel A while B continues; A's slot cannot be reused before drain.
- Cancel before native registration or selection completes; the exact intent
  survives. Publication winning cancellation must not create an orphan Session.
- Move, reorder or close another Tab while A/B load. Navigate retained evidence
  and edit SQL. Close the final unrelated Session and verify only its permit
  is released. Close an origin Session after accepting an Open Latest/member.
- Duplicate ordinary activation focuses the pending/open exact source; explicit
  Fresh remains distinct. Retry gets a new id and never adopts old progress.
- Refresh/remove a Root, change/revoke a Connection, or replace source bytes
  while queued. Preserve the declared source authority and revision rules.
- Reach queue limits, worker failure, capture deadline and final publication
  capacity races. No silent drop, partial Session, leaked permit or unrelated
  cancellation is acceptable.
- Exercise all eight static formats and every Open origin. Test local and
  injected remote adapters, batch-poll bounds, reduced motion, and 1440×920 /
  1080×700 light/dark presentation. Verify native selection, concurrent capture,
  cancellation and Window shutdown in WKWebView before claiming completion.

The historical reproduction is now covered by passing request-ownership tests.
Native core tests verify two process readers, no queued capture, cancellation
drain, Query eligibility, dispatch-time policy, Window isolation and prepared
source lifetime. Local debug WKWebView acceptance observed three real
400,000-page Parquet Opens: two active, one queued, followed by automatic
advancement; queued cancellation left the two other results intact. Picker
dismissal, unrelated close and Window close during capture also passed.
Browser Mock passed 1440×920 and 1080×700 in light and dark with no overflow
or console errors. These checks do not close remote signing/distribution gates.
