# ADR-0063: Open each Paimon history selection as a new Session

- **Status:** Accepted 2026-08-22; specification only, not implemented
- **Decision owner:** Repository owner
- **Amends:** ADR-0028's `main`-only internal selector while preserving its
  composite Paimon Target Revision and new-Session Open Latest semantics
- **Relates to:** ADR-0050's atomic Open-time Structure Snapshot, ADR-0051's
  immutable format-native arenas, ADR-0052's versioned admission policy,
  ADR-0054/ADR-0056's guarded remote closure and same-Connection-Revision
  refresh, ADR-0059's Revision Change Account workflow, and ADR-0060's Current
  Revision Account and cross-Revision alignment rules
- **Scope:** Read-only branch, tag, Snapshot, and Schema history inventory;
  immutable historical selection; Session state carryover; and the exact
  relationship that permits an ordered Revision Change Account. Presentation
  and numeric history-budget defaults are decided separately.
- **Evidence:** [Pinned capability audit](../research/paimon-deep-inspection-capabilities.md),
  [upstream diagnostic vocabulary](../research/paimon-diagnostic-surfaces.md),
  and the [reference-written fixture matrix](../research/paimon-deep-inspection-fixture-matrix.md)

## Context

Prisena currently opens the latest `main` Snapshot, binds its exact Schema,
captures one complete selected-Revision closure, and publishes one immutable
Inspection Session. Open Latest Revision deliberately creates another Session;
it copies the SQL draft and only a route that can be revalidated against the new
Revision. A concurrent newer commit does not invalidate the older Session, and
Snapshot expiration removes eligibility for later Live Source Reads without
erasing retained structure.

History adds two concepts that must not be collapsed. A list of Snapshot,
Schema, branch, or tag records is evidence about selectable history. A selected
historical Snapshot is a complete Table Format Target Revision with its own
Current Revision Account, Manifest graph, active-file account, child structure,
provider inventory, Query gate, and lifetime. Treating a history row as though
it were another Revision inside the existing Session would silently rebind the
fixed table `data`, invalidate every Revision-scoped reference, and weaken the
Session Publication Point.

The pinned dependency also makes selection order load-bearing.
`copy_with_branch` changes the branch namespace but deliberately clears time
travel and follows that branch's mutable head. `copy_with_time_travel` may
silently fall back unless the caller checks `has_resolved_travel_snapshot()`.
Tags name and retain Snapshots, but do not form a second history line, and the
pinned API does not provide authoritative tag creation or retention times.

Remote history creates an additional boundary. A published remote Session's
Operator can read only its frozen positive Object Revisions and negative
absence observations. Letting a History route discover another Snapshot after
publication would either fail or, worse, widen the Validated Object Closure and
make the Session's Revision claim mutable.

## Decision

### Keep History Inventory separate from the selected Revision

Each Paimon Inspection Session remains bound to exactly one Target Revision and
owns exactly one Current Revision Account. It may additionally retain one
**Paimon History Inventory** as an optional section of the same Open-time
Structure Snapshot. The Inventory is selection and retention evidence; it is
not a collection of Current Revision Accounts and does not change which table
`data` queries.

Every Inventory receives an opaque **History Inventory Identity** and one
immutable generation. That generation is scoped jointly to its owning Session,
the Session's exact full Target Revision, the frozen Open Budget Policy version,
the selected branch, and that branch's fixed head-Snapshot or no-head
observation. Equal tables, Revisions, contents, or policy versions in different
Sessions still mint different Inventory identities and generations. An
Inventory is never updated in place; another Open Attempt mints another
generation.

The Inventory has three independently status-bearing, complete collections:

1. canonical `main` unioned with every `BranchManager` name, deduplicated and
   deterministically ordered, with an observed head only where Open actually
   resolved and retained one;
2. for the Session's selected branch, the complete set of Snapshot roots at or
   below the fixed observed head plus the complete Schema roots at or below one
   fixed observed Schema-ID upper bound; and
3. for that selected branch, the exact tag-name set and count fixed by the
   initial listing, with each retained tag linked to the exact Snapshot and
   Schema it named at observation time.

The selected-branch coverage records the branch, the fixed observed head
Snapshot ID or explicit no-head state, the available Snapshot-ID span and gaps,
the fixed Schema-ID upper bound, the exact observed tag-name set and count,
source/decoder provenance, policy version, Inventory identity/generation, and
terminal availability. Snapshot IDs missing before the initial observation
because of prior expiration remain explicit gaps rather than fabricated
records.

Each retained Snapshot and Schema record carries its complete typed root
evidence plus bounded access to its exact retained JSON authority. A tag record
carries its name, branch, resolved Snapshot/Schema, and exact retained source
observation. The Inventory does not recursively read historical Manifest
graphs, active files, data children, or provider plans. Those belong only to a
Revision selected into its own Current Revision Account.

Each collection uses an initial list/read/final-list protocol. Capture first
freezes the expected name/ID set, count, head or upper bound; reads every root
in that set; lists the same scope again; requires exact set and count equality;
and finally revalidates every retained root witness before publication. Any
concurrent addition, deletion, replacement, name-set change, or root drift
makes that entire collection terminal. It is never described as “complete
through the prefix” or “complete through the old head,” even when every item
read before the mismatch was valid.

Each collection is therefore either complete for its frozen declared coverage
or has one honest terminal outcome such as `unavailable`, `notImplemented`, or
`notRetained`. Prisena discards all staged rows and selector references from a
terminal collection and never presents a cap-truncated or race-truncated prefix
as history. Optional Inventory failure does not block an otherwise coherent
selected-Revision Open; required selected Snapshot/Schema, graph, containment,
closure, and admission failures retain their existing hard boundaries.

History routes project only the Inventory retained at Open. They issue no
source stat, list, read, or remote request and never refill an unavailable
section. Open Latest Revision or an explicit new selection is the retry and
refresh boundary.

### Use opaque retained selectors and make latest `main` the default

The initial table picker and ordinary Explorer activation retain one default:
**latest `main`**. Open resolves `main` once, fixes the head Snapshot or
no-Snapshot state at that selection point, and never advances merely because a
writer commits again.

The first history surface admits exactly three selector intentions:

- **latest branch** — an opaque reference to one retained branch name; the new
  Open Attempt resolves that branch's head once;
- **exact Snapshot** — an opaque reference to one retained branch-scoped
  Snapshot ID and its observed Schema binding; and
- **tag** — an opaque reference to one retained branch-scoped tag and the exact
  Snapshot/Schema it resolved at inventory capture.

Timestamp, watermark, version-string, arbitrary branch/tag text, and
catalog-routed selectors are not accepted by this slice. They may be added only
after receiving equally exact resolution, failure, and provenance contracts.

Selector references are opaque, process-local addresses scoped to the exact
source Session, History Inventory Identity, and Inventory generation that
minted them. A reference from another Session, Target Revision, policy version,
Inventory generation, or terminal collection fails closed. The WebView
supplies the source Session ID and selector reference, never a table path,
bucket, prefix, object key, Snapshot path, or native source range. A reference
grants no post-Open read to its owning Session; it can only start a new Open
Attempt through that Session's already retained target authority.

Open Latest Revision means the latest Snapshot on the source Session's bound
branch. It therefore remains latest `main` for the default flow and remains on
an explicitly selected non-`main` branch rather than jumping back to `main`.
Opening another branch's head is the explicit latest-branch selector.

### Select the branch first, then verify exact time travel

Every Snapshot-bearing selector follows one native sequence:

1. resolve the source Session's exact table target and select the requested
   branch namespace;
2. resolve the selector once in that namespace—head, exact Snapshot ID, or
   tag—and read the exact Snapshot root and its referenced Schema root;
3. for a tag selector, choose and freeze the Revision root through the tag-root
   matrix below rather than assuming the ordinary Snapshot file still exists;
4. call time travel on the branch-scoped table with the exact Snapshot ID when
   the ordinary Snapshot is the root, or with the exact tag when the tag file is
   the root;
5. require `has_resolved_travel_snapshot()`, exact selected-Snapshot equality,
   and exact Schema equality; and
6. capture, validate, account, and atomically publish the complete selected
   Manifest/provider/physical-child closure under that pinned table.

There is no fallback to the branch head, latest `main`, another tag, or latest
Schema. For a local table, a latest-branch selector for an empty branch
preserves the existing no-Snapshot Session behavior when an exact Schema can be
bound. The current remote adapter still rejects a no-Snapshot table; this
history decision does not silently widen that source-kind capability.
Exact-Snapshot and tag selectors that resolve no Snapshot fail without
publishing a Session.

The format-native Paimon component of Target Revision remains table target +
branch + Snapshot ID + Schema ID (or the existing explicit no-Snapshot form).
A remote Target Revision additionally retains its source scheme, exact
Connection Revision, complete Validated Object Closure, and every positive
Object Revision and negative absence observation required by ADR-0054/
ADR-0056. The selector is provenance, not another field in the format-native
branch/Snapshot/Schema tuple. Opening the same source Revision by Snapshot ID
and by a tag therefore yields equal format-native Paimon components but two
independent Sessions and different selection-provenance evidence; equality of
their full remote Target Revisions still requires the complete remote identity
to agree.

A tag proves that its named Snapshot was protected by that retained tag
observation. It is not a permanent access capability, branch, copy of table
data, or guarantee that future Live Source Reads will succeed. The pinned
reader's absent tag creation/retention timestamps remain unavailable; Prisena
does not manufacture them from filesystem times.

### Choose one exact Revision root for a tag selection

A tag selection reads and witnesses the exact tag file, decodes its Snapshot,
and observes the ordinary `snapshot/snapshot-{id}` path before choosing a root.
It has exactly two successful cases:

| Ordinary Snapshot observation | Revision root and post-Open live rule |
| --- | --- |
| The ordinary Snapshot file is present and exactly equal to the tag Snapshot. | The ordinary Snapshot file is the Revision root. The tag file remains selector and retention provenance only. Open revalidates both through publication, but later tag deletion or recreation does not affect Live Read Availability. Drift or expiration of the ordinary Snapshot root does. |
| The ordinary Snapshot file is absent because ordinary history expired, while the exact tag file is present and stable. | The exact tag file is the Revision root and the ordinary absence is frozen. Later tag deletion, replacement, or recreation makes Live Source Reads unavailable. Continued absence of the ordinary Snapshot does not. |

If both files are present but differ, the ordinary observation changes from
present to absent or vice versa during Open, or the tag file changes at any
point before publication, Open fails without a Session. Prisena never switches
root after making the choice. The chosen root and exact Schema are required
selected-Revision evidence; selector-only tag evidence in the ordinary-root
case is retained but excluded from post-Open live-root validation. Selection
provenance records the tag, resolved Snapshot/Schema, and whether
`ordinarySnapshotRoot` or `tagRoot` won.

For remote capture, the ordinary-root case retains the tag Object Revision as
selector provenance but the Query/Live-read validation set roots at the
ordinary Snapshot Object Revision. The tag-root case retains the tag Object
Revision as a live root plus the ordinary Snapshot's negative absence
observation. The frozen Validated Object Closure may contain selector-only
objects without making every member a live root; implementation must preserve
that typed distinction rather than validating all closure members as one
undifferentiated set.

Later root failure changes only Live Read Availability. In both cases the
already published History Inventory, Current Revision Account, Manifest graph,
and physical structure remain visible and immutable.

### Every history selection creates an independent Session

Browsing History Inventory rows changes only the current File Tab's retained
structure Route. It never rebinds the Session. Explicitly opening any head,
Snapshot, or tag selection always starts a full Open Attempt and creates a new
revision-bound Inspection Session and File Tab—even when the selected Target
Revision equals one already open. It never mutates or reuses the source
Session, Current Revision Account, SQL table registration, Retained Account,
opaque references, or Live Read Availability.

The selected historical Session receives the same product contract as a
latest Session: one complete Current Revision Account, full selected Manifest
and active-file closure, terminal physical-child outcomes, a separately
cross-checked provider inventory, and an independently pinned read-only table
registered as `data`. A lightweight “history Session” that cannot be queried or
deeply inspected is not introduced.

The new Session copies only the initiating Session's SQL draft as text. It
copies no Latest successful Run, Run Tab, Preview, Page Detail, Physical
entries, retained-value window, paging cursor, scroll position, live-read
state, or opaque Manifest/data/index/DV/File/Node Reference. A copied SQL draft
may be invalid under the selected historical Schema; Prisena does not rewrite
or execute it automatically.

Route carryover is a typed re-resolution performed only after the new Session
publishes:

- Query may remain Query and top-level Overview, Current Revision, Snapshot,
  Schema, Manifests, and History destinations may survive when the new account
  actually admits them;
- a future Schema-field route may survive only by stable field ID and compatible
  meaning, never by display name or ordinal;
- Manifest occurrences, entries, data identities, index/DV occurrences,
  physical children, Pages, and Stored payloads are Revision-scoped and never
  carry by reference, name, path, or ordinal; and
- any route that cannot be proven in the new account falls back to its nearest
  valid typed ancestor, ultimately Overview.

The frontend may submit its current typed route only as a
`RouteCarryoverCandidate`; it grants no evidence or source authority. The
format/core resolver checks that candidate against the newly published account
and returns a typed `RouteCarryoverResolution` naming either the validated
destination or its nearest valid fallback and reason. Core never mutates a File
Tab, copies a draft, or applies presentation state. The frontend reducer copies
the SQL draft as text and applies exactly that returned route/fallback while it
creates the new File Tab.

### Derive evolution only from a proven ordered same-table relationship

Opening an exact historical selector from a complete History Inventory may
establish one **Paimon Ordered Revision Relationship** between the source and
new Sessions. The relationship exists only when native evidence proves:

- both Sessions came from the source Session's exact table target authority,
  which is the same retained canonical table directory locally;
- a remote pair used the same still-live Connection Revision and target
  binding, with a fresh lease for the new Open;
- both Target Revisions are on the same branch;
- one complete retained History Inventory contains both exact Snapshot records
  and their ordered Snapshot IDs; and
- the new Open independently verified and admitted the selected Snapshot and
  Schema rather than trusting the Inventory as source bytes.

For distinct Snapshot IDs, the lower ID is the baseline and the higher ID is
the subject unless the user explicitly reverses the account's presentation
direction. The provenance always retains the true branch order. Tags may label
an endpoint but do not establish order. Equal Revision selections remain
independent Sessions but produce no evolution claim.

That relationship authorizes only ADR-0060's pure, zero-source-I/O Revision
Change Account over the two independently admitted Current Revision Accounts.
It owns no synchronized navigation, selection, expansion, filtering, scrolling,
Tab placement, Session lifetime, or source access. Closing either Session makes
the derived account unavailable without affecting its peer.

Side-by-side layout, matching display paths, equal filenames, branch-name
strings, or numerically ordered Snapshot IDs without the retained relationship
never imply evolution. Cross-branch pairs, Sessions reopened independently,
different remote source bindings, or any pair without proven ordered same-table
provenance belong to the future explicit Comparison model. This decision does
not quietly turn Revision Change Account into that broader relationship.

### Treat concurrent commits and expiration as explicit observations

One latest selection fixes the selected head once. A correct concurrent commit
with a higher Snapshot ID does not restart or advance that selected Revision,
but the Snapshot list/re-list mismatch makes the entire staged Snapshot-history
collection terminal for this Inventory generation. The selected Current
Revision Account may still publish when its own required closure remains
coherent. Open Latest Revision is the explicit operation that observes the new
head and mints another Session/Inventory generation. Drift, disappearance, or
inconsistent decode of the selected Snapshot/Schema roots remains a coherence
failure and publishes no Session.

History capture performs the full initial-list/read/final-list/root-
revalidation protocol before publication. Any concurrent addition, deletion,
expiration, replacement, or listing inconsistency in an unselected history
section discards every staged row/reference in that section and retains its
terminal outcome; it does not publish a misleading prefix and does not discard
an otherwise coherent selected Current Revision Account. If the same artifact
is required by the selected Revision, the existing harder selected-closure rule
wins.

After publication, later Snapshot or tag expiration changes no retained
History Inventory or Current Revision Account. Opening an expired selector may
fail without changing the source Session. The chosen tag-root matrix decides
Live Read Availability: ordinary-root Sessions ignore later tag deletion but
validate the ordinary Snapshot; tag-root Sessions validate the tag and preserve
the ordinary absence. Either root becoming unavailable leaves retained history
and structure visible. An independently retained exact-Snapshot selector may
still open an ordinary Snapshot that remains present.

### Capture complete closures under one Open and one remote-read policy

Historical selection is a normal Open, not a metadata shortcut. Local capture
must witness the exact selected roots, Manifest graph, provider-readable
inventory, and admitted physical children before publication. Remote capture
must reacquire a fresh Credential Generation through the source Session's same
still-live Connection Revision and exact target binding, then build a new
table-rooted `PaimonTableCapture`. It never consults or adopts the current
Connection, Mounted Root Specification, or discovery Root.

Every Open Attempt freezes exactly one versioned Open Budget Policy before
binding the Revision. Every remote Open additionally freezes exactly one
versioned Remote Read Budget Policy and uses one Paimon-Open ledger for all
branch/tag/history listing, root reads, selected-closure capture, final
validation, and closure freezing. A history collection never creates a fresh
transport allowance or resets that ledger.

The remote budget applies its complete existing envelope: logical requests,
attempts/retries, admitted source bytes, received wire-body bytes, list-page
count, service continuation-token length and continuation count, request and
buffer concurrency, cache admission/use, per-attempt and overall deadlines,
revocation, and cancellation/drain. Both policy versions and the safe bounded
operation summary remain evidence; neither policy grants source authority or
weakens Object Revision validation.

Every remote history file actually read during the new Open enters that
attempt's positive Object Revisions or negative absence observations. The
selected historical Revision's exact Snapshot, Schema, Manifest lists,
Manifest and Index artifacts, active data/changelog/extra/index/DV inputs,
historical write Schemas, and provider-readable paths all enter the complete
Validated Object Closure where required by the selected workflows. Freezing
the closure revalidates those observations; after publication an unknown path
fails closed and no History route can add an object. Later Query or Live Source
Reads use fresh purpose budgets over only that frozen closure.

History Inventory uses dedicated versioned count/byte axes for branch records,
tag records, Snapshot roots, Schema roots, selector references, raw retained
history bytes, and per-root bytes. Its reads and representation also consume
the existing witnessed-subject, remote-object, metadata-source-byte, retained-
byte, high-water, deadline, and process-admission envelopes. Numeric defaults
belong to the later budget decision; format routes and the WebView may not
invent them.

Required selected-Revision capture and the remote requests needed for its final
root/closure validation reserve first. Optional History Inventory may use only
its dedicated allowance and the remaining common and remote allowances after
that reserve. If any count, byte, list, continuation, concurrency, cache, or
deadline axis of either the Open or Remote Read Budget is exceeded while
listing or reading a history collection, Open
discards that entire staged collection and records deterministic `notRetained`
evidence naming the limiting policy/version/axis. A transport or decode failure
instead yields `unavailable`. Neither case leaves selector references or a
prefix. Optional history can never crowd required selected structure out or
consume the reserved final-validation work. Conversely, an explicitly selected
historical Snapshot must still fit the ordinary required Current Revision
Account and closure budgets or no new Session publishes.

The format-native Paimon module owns branch/tag/Snapshot resolution, retained
history evidence, and pure route validation against the selected account.
`prisena-core` owns source-Session lookup, the new Open Attempt, remote lease
reacquisition, Session publication, typed route-resolution result, and the
ordered relationship. One Paimon-specific `open_paimon_revision` operation
accepts only the source Session ID, one History Selector Reference, the
ordinary `openRequestId`, and an optional typed Route Carryover Candidate. It
returns the normal File Overview plus the typed Route Carryover Resolution and
reuses the existing Open Attempt progress/cancellation lifecycle. The frontend
reducer—not core or the Tauri façade—copies the draft and applies that result.
The façade holds no history, route, or selection behavior. This does not add a
catalog, mutable metadata manager, universal storage interface, or Paimon-owned
cloud FileIO.

## Required acceptance scenarios

Implementation must prove at least these scenarios through production module
interfaces rather than Browser Mock evidence:

- initial local and remote Open still select latest `main`; a concurrent newer
  commit after selection neither advances nor invalidates the selected Current
  Revision Account, but exact list/re-list mismatch makes the affected History
  Inventory collection terminal with no retained prefix;
- `schema_evo` exposes complete retained Snapshot/Schema history, and selecting
  Snapshot 1 creates a second Session bound to Schema 0 while the source Session
  remains on Snapshot 2 / Schema 1;
- `pk_dv` opens Snapshots 4/5 and the head as independent full Sessions, so the
  non-empty historical DV declaration and empty head declaration can feed one
  ordered Revision Change Account without relabelling either Current Revision;
- a generated branch/tag fixture proves deduplicated `main` plus branch names,
  branch-first selection, exact tag resolution, verified time travel, an empty
  branch, and explicit absence of authoritative tag timing evidence;
- that fixture exercises both tag roots: equal ordinary/tag Snapshot files pick
  the ordinary live root and ignore post-Open tag deletion, while an expired
  ordinary Snapshot picks the tag live root and latches later tag deletion or
  recreation without erasing retained structure; mismatch or in-Open tag drift
  publishes no Session;
- same Revision selected by tag and Snapshot ID produces two independent
  Sessions with equal format-native Paimon Revision components and distinct
  selector provenance;
- core returns only a typed Route Carryover Resolution, the frontend reducer
  applies its validated route/fallback and copies draft text unchanged, and no
  old opaque reference, ordinal, Preview, Page Detail, Run, cursor, or live
  state crosses the boundary;
- expiring an unselected history root between initial and final listing leaves
  selected structure/query semantics intact and makes that staged history
  section terminal, while post-publication expiration of the selected Snapshot
  preserves retained evidence but rejects later Live Source Reads and a fresh
  historical Open;
- local history count/byte exhaustion and each remote request/attempt/source-
  byte/wire-byte/list-page/continuation/concurrency/cache/deadline boundary
  retain one deterministic whole-section `notRetained` outcome, preserve the
  required-current/final-validation reserve, and never publish a prefix; an
  explicitly selected Revision that exceeds required closure limits publishes
  no Session;
- every remote Open freezes one Open Budget and one Remote Read Budget, remote
  History Inventory and selected historical Open freeze every admitted positive
  and negative observation, typed live-root validation follows the tag-root
  matrix, an unknown post-Open object is rejected without dispatch, and a fresh
  lease uses the same Connection Revision rather than the current Connection or
  Mount; and
- cross-branch, independently reopened, layout-only, and different-binding
  pairs cannot create a Revision Change Account and remain candidates only for
  an explicit future Comparison.

The accepted fixture matrix already supplies multi-Snapshot, Schema-evolution,
DV-history, changelog, and compaction evidence. It explicitly requires one new
branch/tag fixture because no tracked table currently proves those selectors.
All history collections require deterministic exact-oracle checks; manager
success alone is insufficient evidence of completeness.

## Consequences

History becomes useful without weakening the deep Session seam. A user can
browse retained table history cheaply, then open one old Revision with exactly
the same inspection and Query guarantees as the head. Existing Sessions remain
stable under commits, expiration, tag changes, route navigation, and opening
another Revision.

The cost is a larger optional Open-time arena, new opaque selector namespaces,
additional policy axes, one explicit historical-open command path, and a
native ordered-relationship owner. Remote history may consume many Object
Revisions, so it can honestly become `notRetained` under conservative limits.
No post-publication convenience read may bypass that cost.

History and evolution claims remain narrower than general Comparison. Prisena
can say what changed along one proven table branch without implying that any
two visible Sessions are comparable or synchronized.

## Alternatives considered

### Rebind the existing Session when a history row is selected

Rejected. It would mutate the Target Revision, `data` binding, retained arena,
opaque references, Live Read Availability, and prior evidence under one Session
identity.

### Keep history lazy and read roots when a row expands

Rejected. It violates zero-source-I/O structure navigation and cannot work for
remote objects outside the frozen Validated Object Closure without silently
widening source authority.

### Retain every historical Manifest and data closure in one Session

Rejected. It turns one selected Target Revision into a multi-Revision dataset,
multiplies Open cost, and blurs Current Revision Account, history inventory,
and Query ownership. A selected history row earns its own full Session.

### Treat a tag as part of Target Revision identity

Rejected. A tag is selector and retention provenance for an immutable Snapshot.
The branch/Snapshot/Schema tuple is still the format-native Revision; equal
Snapshot selections do not become different data states because their names
differ.

### Infer Revision Change from any two matching paths or visible Tabs

Rejected. Paths, layout, filenames, and opaque references do not prove
same-table branch order. Unproven pairs need the explicit Comparison model and
its compatibility rules.

### Resolve historical Opens through the current Root, Connection, or catalog

Rejected. It would let an old Session adopt mutable discovery or credential
state, split local/remote semantics, and reopen catalog authority and write
scope. Selection remains source-Session-bound, read-only, and catalog-free.
