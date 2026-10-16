# ADR-0145: Derive frontend capability availability from live Worker state

> [!NOTE]
> **Query-loss and Reopen clauses superseded by
> [ADR-0180](0180-give-every-accepted-query-run-its-own-run-tab.md).**
> A queued or running Run fails as `workerLost` on its own Run Tab and there is
> no Latest Run to preserve; Reopen also carries the metrics choice and records
> a successor link. Implementation pending.

> [!NOTE]
> [ADR-0148](0148-select-first-party-format-capabilities-at-build-time.md)
> introduces build-selected frontend composition. The managed catalog remains
> a full contract vocabulary; current Worker Availability still determines
> callability only for Functions compiled into the selected application.

> **Generation presentation follow-up accepted in
> [ADR-0146](0146-own-generation-publication-and-helpers-in-the-worker.md).**
> Generate Function Callability follows this directory, while Job progress and
> output disposition remain on the Window-owned Generation Tab. Worker retry
> never replays a batch; received current output bindings may survive loss.

- **Status:** Accepted on 2026-09-16. The owner directed the map to adopt the
  recommended design without another per-question approval round. The native
  bounded directory, full-read command, revision event and retry command were
  implemented in the native Worker path on 2026-09-17. The generated
  frontend registry, observable store, Status Bar surface, lost-Session/Reopen
  behavior and Browser Mock scenarios were implemented on 2026-09-19; the
  application cutover merged as [#344](https://github.com/prisena/prisena/pull/344)
  on 2026-09-20. Its automated and required-size light/dark/four-Alignment
  Browser Mock gates passed. Real native multi-Window loss/retry/Reopen
  acceptance was not exercised in that PR. Build-selected frontend registration
  and reduced-bundle evidence landed in
  [#355](https://github.com/prisena/prisena/pull/355) and
  [#356](https://github.com/prisena/prisena/pull/356); compiled selection does
  not replace live Worker Availability.
- **Decision ticket:** [Decide frontend availability derived from live worker
  catalogs](https://github.com/prisena/prisena/issues/297)
- **Map:** [Chart the redirect to a request-and-display host and fully executing
  Format Workers](https://github.com/prisena/prisena/issues/288)
- **Uses:** [ADR-0139](0139-track-format-worker-availability-independently.md),
  [ADR-0141](0141-own-inspection-sessions-in-format-workers.md),
  [ADR-0143](0143-route-query-by-target-kind-and-capability.md) and
  [ADR-0144](0144-build-one-default-format-worker-with-the-application.md).
- **Partially supersedes:** ADR-0134's `notSelected` selection outcome,
  ADR-0135's immutable application-lifetime function snapshot and ADR-0136's
  whole-application Ready/Blocked frontend. Static Function identity,
  capability prerequisites, one frontend owner and strict package/catalog
  admission remain.

## Context

At baseline `3ef5c9e`, native startup returns one `Ready { snapshot }` or
`Blocked { diagnostics }` value. Each known Function is `available` or
`notSelected`. Tauri caches that initial presentation even after a Worker dies,
while its invocation gate separately turns any epoch loss into one global
failure. A realm can therefore retain a stale Ready snapshot while every native
format command is rejected.

Each main or Editor realm currently waits for that one value before React
mounts, strictly decodes it and constructs an immutable
`AdmittedFormatFunctions` registry. A blocked result replaces the whole
Workbench, including host-owned Connections and Settings, with a full-screen
failure. There is no Worker availability event, refresh, retry command,
lost-Session frontend state or cross-realm live registry update.

The static frontend registry currently covers only Parquet/Paimon and repeats
Function ownership, prerequisites and Query mapping by hand. It correctly
distinguishes three route/action outcomes:

- `notProvided`: no format-native Function counterpart exists;
- `notApplicable`: the Function category exists but this route has no action;
- `unresolved`: retained child-format context is still needed.

Those are product/route meanings. None describes a declared Function whose
Worker is checking, unstarted, starting, failed or stopping. Reusing
`notSelected` for those states would remove routes and controls, erase why they
are unavailable and contradict the accepted File/Run behavior after epoch loss.

The redirect fixes one complete frontend and one Default Format Worker, while
preserving a future multiple-Worker catalog. Package verification is per Worker,
recognition can survive it being offline, requests may wait for lazy startup,
and every native dispatch remains authoritative. The frontend therefore needs
a live projection without becoming another process supervisor or source gate.

## Decision

### Separate declaration, Worker state and source applicability

Use three layers with one narrow frontend seam:

| Layer | Owner | Meaning |
| --- | --- | --- |
| Frontend Format Registry | Compiled frontend | Semantic Function IDs, unique format/target frontend owners, format modules, route/action mappings, prerequisites and exact result/evidence/editor profile implementations. |
| Format Capability Directory | Native application registry, strictly decoded into every realm | Fixed inventory expectations, verified Worker catalogs/qualified implementations and current per-Worker Availability. |
| Source applicability | One Worker Session's retained evidence/live-read state | Whether the selected Function can honestly operate on this exact Target Revision and route. |

The compiled registry never learns routes or executable code from native
catalog bytes. Native declarations never replace the matching compiled private
decoder or profile. Cross-validate exact identities and fail the implicated
capability closed. This keeps format presentation behind its existing module
interface while one observable capability-directory module hides subscription,
revision, decoding and Worker-state derivation from every caller.

Generate the complete eight-format Function/owner/prerequisite/profile catalog
from one canonical source and cross-check the statically imported modules.
Remove the handwritten prefix owner inference and two-format union. Keep these
startup/build validations:

- every known Function and target kind is exact and appears once in its public
  catalog;
- one frontend module owns each format/target presentation and one semantic
  frontend owner owns each Function ID;
- prerequisites exist, are acyclic and have a complete declared closure;
- every route/action maps only to a Function its module owns;
- Query implementation, operation, request/result/settings, evidence and editor
  profile identities match the compiled registrations accepted by ADR-0143;
- unknown, duplicate, missing, misowned, unsupported-schema or over-bound values
  fail atomically rather than borrowing a bundled default.

Several qualified Query implementations may reference the same semantic
Function without becoming duplicate frontend owners. Current Session routing
still selects its Inspection owner's implementation. The frontend directory
shows that selected route's Worker state and never aggregates providers into
“one of them is ready.”

### Replace `available/notSelected` with Function Callability

Remove `FormatFunctionDecision = available | notSelected` from production.
The fixed build declares every current capability; omission, catalog failure or
identity mismatch is an unavailable declaration/installation outcome, not a
deliberate selection.

A `function` action projection keeps its semantic Function ID, selected
qualified implementation and one derived **Function Callability**. It does not
copy Worker status into every format module. `notProvided`, `notApplicable` and
`unresolved` keep their existing shapes and meanings and carry no fake Worker
failure.

| Directory state | Function presentation and activation |
| --- | --- |
| Initial realm sync | Keep the known route/action visible but unavailable with “Checking format support”; host-only work remains usable. |
| Worker `checking` | Requestable. Activation creates the bounded host request that waits for verification/startup; it does not start duplicate checks. |
| Worker `notStarted` | Requestable and labelled “Starts on use”; activation triggers the accepted lazy start. |
| Worker `starting` | Requestable. Activation joins the one existing startup attempt and retains its own owner/cancel state. |
| Worker `ready` | Requestable; native Job admission and source checks still decide the call. |
| Worker `failed` | Present but unavailable. Activation opens the same safe explanation/recovery surface rather than dispatching. |
| Worker `stopping` | Present but unavailable; no restart or new request during application shutdown. |
| Root inventory/contract unavailable or frontend synchronization fault | Known capabilities remain visible and unavailable under one installation/protocol explanation. Never assume all bundled functions are callable. |

“Requestable” is a presentation fact, not a capacity reservation or native
authorization. Queue fullness, credentials, policy and source drift still
produce their typed native outcomes. A real action requires both Function
Callability and its separate source/route applicability. Preserve both reasons
when they disagree; do not rename a corrupt source as Worker failure or hide a
failed Worker behind `notApplicable`.

Unavailable controls remain keyboard-focusable with `aria-disabled`, explain
the state on activation and issue no operation. Requestable checking/unstarted/
starting actions use the ordinary owner-correlated Opening/Job presentation for
their wait and cancellation. Rendering, hovering, opening the status surface
and Explorer recognition never start a Worker.

Remove production default parameters that silently substitute
`bundledFormatFrontends`. Tests and Browser Mock may pass an explicit fixture;
every native call site reads the observable directory. The native host repeats
all Worker/epoch/catalog/source checks, so a stale renderer can never authorize
an operation.

### Publish one bounded authoritative directory

The process-owned native registry exposes a read-only
`read_format_capability_directory` command. Its exact implementation spelling
may follow project conventions, but the interface returns one strict full
snapshot with:

- a versioned schema, random process-lifetime Availability Stream ID and
  monotonic decimal Availability Revision;
- the root inventory/contract outcome and at most 64 safe diagnostics;
- at most 32 trusted Worker entries, each with opaque Entry Reference, trusted
  display identity, per-entry State Revision, launch policy, exact current
  status, optional current Epoch Reference, recovery/cleanup state and affected
  expected Functions;
- verified catalog/contract identities and at most 512 qualified Function
  declarations/implementation/profile references, without duplicating the
  Worker status into every Function;
- only fixed safe codes and bounded display fields, never paths, raw native
  errors, credentials, endpoints, object locations or process IDs.

The complete UTF-8 JSON projection is capped at 1 MiB. Entry/Function/diagnostic
bounds remain fixed protocol safety rules rather than Settings. A rejected
manifest contributes no untrusted name, catalog, rule or profile; the trusted
inventory Entry and its expected affected Functions can still explain the
failure. Verified recognition rules remain usable while that Worker is
unstarted, checking, starting or failed.

Every status, retry/cleanup eligibility, verified-catalog or root outcome
transition increments the Availability Revision after one atomic native state
change. Job progress does not enter this stream; it remains bounded,
owner-correlated Job polling under ADR-0142. Resource counters likewise do not
turn the directory into telemetry.

### Use revision notifications and authoritative rereads

Emit one application-wide `format-capability-directory-changed` event carrying
only Stream ID and new Revision. It is an invalidation hint, not a mutable patch
or replayed catalog. Every main and Editor realm owns an independent immutable
decoded snapshot inside one observable store:

1. install the event listener;
2. read the complete native snapshot;
3. apply only a valid snapshot from the current Stream whose Revision is newer
   than the realm's value;
4. coalesce concurrent notifications into one in-flight read and reread until
   the authoritative snapshot reaches the highest signalled Revision; and
5. unsubscribe when that realm closes.

Subscribe-before-read plus revision comparison closes the initial race. A full
reread makes missed intermediate events harmless once a later event arrives.
Duplicate/older events and responses are ignored. A revision gap, unexpected
Stream, malformed event or snapshot, missing reference or identity mismatch
triggers one bounded authoritative resync; no incremental state is guessed.
Returning focus/visibility to a realm performs one coalesced reread, and a typed
native rejection carrying a newer Availability Revision triggers the same
invalidation. These are recovery points for a final missed event; do not add a
permanent polling loop.

If resync cannot produce a valid snapshot, retain the last valid declarations
for display, overlay a synchronization failure that makes every Function
unavailable, and expose a status refresh. Never keep the old `ready` callability
or fall back to all bundled Functions. A successful later full snapshot clears
that frontend-local fault. Native events are emitted to every application
Window; do not route them only to the Workspace owner.

Implement the store with `getSnapshot`/`subscribe` and React's observable-store
integration so an atomic replacement rerenders all consumers. Do not mutate the
old Context value in place or let route, Tool, Outline, Query and I/O consumers
install their own listeners. The Format Frontend Provider supplies one current
facade per realm. An Editor realm still receives its Workspace/Tab state from
the owner, while its global capability directory synchronizes directly from
the same native application state.

React mounting no longer waits for every package verification or Worker Hello.
Validate the compiled registry, mount the ordinary Workbench with a syncing
directory and start the subscription. Root inventory/package/contract failures
render through this non-modal model. A local corrupt frontend registry may keep
its dedicated build-defect failure because the application cannot safely map
its own routes; native package failure may not use that full-screen escape.

### Put the summary and recovery in the Status Bar

Add one persistent **Worker Availability Summary** button to the Status Bar in
every Workspace and Editor Window. It is ambient, bounded and non-modal:

- ready reports the admitted Worker count quietly;
- not-started reports that formats start on use;
- checking/starting shows one progress state without inventing percentage/ETA;
- failed reports the number of affected Workers/formats; and
- a root/synchronization failure leads with installation/protocol
  unavailability while the rest of the host remains usable.

Activating it opens an anchored non-modal availability panel. List at most the
32 trusted Worker entries in stable inventory order with status, affected
format/Function count, safe diagnostic, cleanup and recovery state. Function
lists are bounded/collapsed by format instead of flooding the Workbench. The
panel updates in place by Entry Reference and retains focus across revisions.
It contains no executable path, manifest bytes, raw error, source location,
credential, build-cache or Cargo-feature state. Use a polite live announcement
for ordinary transitions and an alert only when a previously requestable Worker
fails.

Offer **Retry Worker** only for `failed` plus `retryable`. During cleanup it is
visible and disabled with the cleanup explanation. Deterministic identity or
installation failure shows repair/restart guidance and no button. Healthy,
checking, starting, not-started or stopping Workers never expose restart.

The native retry command accepts only an opaque Entry Reference and its exact
per-entry State Revision. Native code rechecks failure, cleanup and frozen
artifact eligibility, coalesces duplicate accepted retries and returns the
current projection. A stale state revision refetches rather than applying the
old click. Any realm may invoke the application-wide command; it grants no
source authority and selects no path, package bytes or Worker epoch.

Do not add another Activity, modal, dismissible global error or startup blocked
screen. Contextual unavailable actions and lost File Tabs link/focus the same
Worker row, so one explanation/recovery interface serves every entry point.

### Preserve File Tabs and delivered Runs across epoch loss

Each published frontend Session Presentation Record receives a safe
**Worker Presentation Binding** with opaque Entry and Epoch References. It is
correlation/provenance, not the native Host Session Handle and cannot select a
dispatch target. Native result envelopes and every call remain correlated by
the host-owned handle.

When a valid directory snapshot shows that a Session's exact Worker epoch is no
longer current/ready, the owning Workspace reducer applies one atomic
epoch-loss transition to every matching Session:

- mark the Session `lost`, invalidate its pending metadata/Outline/Preview/
  Introspect/Query completion guards and reject late old-epoch results;
- keep source identity, SQL draft, route intent, bounded current display page,
  Overview/Quick Look evidence and existing Tab placement, clearly labelled as
  last delivered evidence that cannot make the Session callable;
- keep every already-delivered Run Tab fully read-only with its immutable
  Engine/Target Binding, Results, Plans and Arrow summaries;
- make Worker-only/untransferred data explicitly unavailable and disable all
  old node, cursor, File Reference and route actions; and
- convert a current Session resource report to `lastReported`; preserve
  `notReported` as unknown and never fabricate a zero/current measurement.

Opening, Query and Generation Jobs receive their own typed Worker-loss terminal
outcomes; the directory does not synthesize Job progress. An Opening Tab keeps
its existing local failure/Retry model. Query loss remains on the File Tab and
preserves the prior successful Latest Run. Generator terminal/output details
remain with [Decide worker-owned generation and helper
processes](https://github.com/prisena/prisena/issues/298).

The File lost-state page owns **Reopen**. While the Worker is failed it directs
the user to the availability panel; Retry Worker is not duplicated as a hidden
File operation. After an explicit retry has moved the Worker to checking,
not-started, starting or ready, Reopen is requestable and may wait for lazy
startup. It replaces the same File Tab slot exactly as ADR-0141 specifies:
preserve SQL and validated navigation intent, but copy no Latest Run, Preview,
Detail, resource report or old references. New Session publication starts its
report as `notReported`; older Run Tabs remain on their original presentation
record. Restart alone never reopens anything.

### Keep browser behavior honest

The Browser Mock uses the same generated catalog, strict directory/event
decoders, observable store and projections. Its ordinary fixture may start
ready for productive visual development, while deterministic tests can publish
bounded states/revisions. Keep the existing Browser Mock label; these states do
not prove native process or epoch behavior.

Required mock scenarios include checking → not-started → starting → ready,
single-Worker failure beside a usable host/other Worker fixture, cleanup waiting,
retryable versus repair-required, root installation failure, synchronization
fault/recovery, failure and retry with a fresh Epoch Reference, and retained
Run/lost File presentation. Cover duplicate/older/skipped revisions,
listen/read races, realm late join/close and old-epoch completions.

## Consequences, alternatives and implementation gates

One authoritative directory plus a small observable interface prevents every
route/action from reimplementing liveness. Static modules still own format
meaning, native state still owns authority, and a source can remain invalid
even when its Worker is ready. The Status Bar adds a persistent item, but avoids
blocking or multiplying recovery UI across formats.

Rejected alternatives are mutating the existing immutable registry without a
React subscription, one listener per consumer, streaming incremental catalog
patches, polling every Worker, retaining `notSelected` as an error state,
aggregating multiple Query providers, removing failed routes, automatically
retrying/reopening, making the Activity Bar host another management activity,
and trusting the frontend availability value as authorization.

Implementation must prove:

1. Generated all-format static catalog and module/profile closure; unknown,
   duplicate, missing, misowned, cyclic, mismatched and oversized native values
   fail at the correct Worker/root scope with no bundled fallback.
2. All Worker/callability states, offline recognition and requestable lazy-start
   actions; failed/stopping/sync-fault actions explain without native I/O.
3. Subscribe-before-read, single-flight coalescing, duplicate/gap/reordered/
   malformed revisions, full resync, new Editor realm and teardown across real
   app-wide multi-Window emission.
4. Retry eligibility, cleanup wait, stale/duplicate clicks, exact Entry/State
   Revision validation, fresh epoch and no healthy restart or old Job/Session
   replay.
5. Atomic multi-Session epoch loss, stale request rejection, last-delivered File
   labeling, immutable Run navigation, `lastReported`/`notReported`, and Reopen
   in the exact slot with only the accepted state copied.
6. Status summary/panel and contextual links at normal/minimum Window sizes,
   every Panel Alignment and light/dark themes, including keyboard, focus,
   `aria-disabled`, live announcements, no overflow and clean console.
7. Browser Mock state matrices separately from native package failure, real
   process loss/retry, host usability and Window/Editor propagation. Browser
   evidence cannot close the native gates.

[Archive superseded decisions and revise the glossary](https://github.com/prisena/prisena/issues/299)
owns the coordinated rewrite of the frozen startup/frontend documents.
[Hand off the implementation chain that replaces #269 and #273 to #283](https://github.com/prisena/prisena/issues/300)
must include the native directory/event/retry owner, generated registry,
observable frontend store, Workbench epoch-loss/Reopen transitions and the
Status Bar surface as reviewable implementation work. This decision adds no
runtime package installation, external engine, automatic recovery, telemetry,
Session persistence or release/distribution claim.
