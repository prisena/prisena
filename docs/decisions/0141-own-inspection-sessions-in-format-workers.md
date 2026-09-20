# ADR-0141: Own Inspection Sessions in Format Workers

> **Frontend loss/Reopen follow-up accepted in
> [ADR-0145](0145-derive-frontend-capability-availability-from-live-worker-state.md).**
> Session Presentation Records gain a safe Worker/epoch correlation; the
> Workspace atomically marks matching Sessions lost, labels last-delivered
> evidence/reports and preserves immutable Run Tabs. Retry Worker and Reopen
> remain separate explicit actions. The single native host and frontend now
> implement that projection through the
> [Application Worker Cutover](https://github.com/prisena/prisena/pull/344).

- **Status:** Accepted on 2026-09-15 after the owner confirmed all five choices;
  the native Session seam and production-shaped lifecycle adapter were
  implemented on 2026-09-17. Production adapters and frontend routing entered
  the application with [#344](https://github.com/prisena/prisena/pull/344) on
  2026-09-20. Its Rust, frontend and Browser Mock gates passed; the real native
  picker/Open/close/Reopen matrix remained unverified in that PR. Signing,
  notarization and remote-release acceptance remain separate.
- **Decision ticket:** [Decide worker-owned Sessions and the host handle
  model](https://github.com/prisena/prisena/issues/292)
- **Map:** [Chart the redirect to a request-and-display host and fully executing
  Format Workers](https://github.com/prisena/prisena/issues/288)
- **Uses:** [ADR-0139](0139-track-format-worker-availability-independently.md)
  and [ADR-0140](0140-delegate-session-source-authority-to-format-workers.md).
- **Partially supersedes:** ADR-0050's core Session publication owner,
  ADR-0051's core arena/registry/publication ownership, ADR-0052's host audit
  and process-wide structure-account admission, and ADR-0133's candidate
  commitment clause.
- **Preserves:** complete format-native structure capture, Revision witnesses,
  immutable zero-source-I/O projections, independent live-read validation,
  last File/Run Tab reference ownership, bounded payloads and existing release
  limitations.

> **Job follow-up accepted in
> [ADR-0142](0142-run-worker-operations-as-asynchronous-jobs.md).**
> Result receipt/expiry now assigns bounded orphan cleanup and immutable Run
> delivery, with configurable Job policies and Worker-local scheduling. Receipt
> settles ownership of an already-published Session; it never authorizes
> publication. The body below preserves this decision's original context and
> handoff questions. The common runtime, Open attachment and production
> Query/Generate Jobs reached the application in #344; the dated foundation
> evidence below remains historical.

## Context and implementation baseline

At `3ef5c9e`, the selected host mints Session and Run identities and binds a
Worker-owned subject at candidate commitment. Its Session record already holds
opaque ownership rather than a concrete format arena, but the frontend decodes
the bounded private Open result before asking the host to commit. The current
private payload ceiling is 8 MiB; that bounds transport, not total host memory.

The frontend retains Session metadata projections, SQL and Latest Run state;
File Tabs retain route/Preview/Detail, and Run Tabs retain immutable bounded
Query results. Native selected-host Run records also survive Session release.
The existing last File-or-Run Tab rule keeps the native Session alive until its
final reference closes, and close currently waits for native cleanup.

The selected operation transport audits per-operation reservations and reports.
Its Window-local owner-record limit is not ADR-0052's aggregate Session/byte
ledger; that ledger exists in the compatibility composition. The redirect
removes the host's resource ledger in both cases. Historical gates for either
implementation do not verify the new model.

## Decision

### One native Session owner and one host mapping

The Worker owns the Session's native identity, arena, source/read state,
provider and execution context. The host owns presentation and authorized
routing. No arena, engine context, native pointer or provider crosses the seam.

A native Session identity is scoped by the admitted Worker and its epoch.
The host keeps a Window-owned opaque **Host Session Handle** resolving to the
tuple of Worker identity, epoch and Worker-minted Session identity. The handle
does not become a second native Session identity or a transferable authority.

Every dispatch derives the invoking Window's ownership from native state and
resolves its handle through that Window's registry. The host must not route by
a display path, an unqualified worker Session string, or a renderer-selected
Worker. Old epoch handles remain invalid even if a replacement Worker reuses
the same private Session number. Format-native File References, node references
and cursors remain scoped to their Session/Revision and acquire that epoch
qualification; they are never portable across Sessions.

Preserve existing Workspace/Editor Window ownership and Tab movement rules.
Moving a Tab within its authorized presentation does not reread the source or
create another Worker Session. This record adds no cross-Window sharing or
transfer of source authority.

### What the host retains

| Host record or presentation state | Lifetime and purpose |
| --- | --- |
| Worker/epoch/Session tuple and Window ownership | Native routing and release while referenced |
| Opaque source reference and retained non-secret Connection/Binding/Mount record | ADR-0140 authority, later job credential resolution and explicit reopen |
| Bounded private Open overview | Initial format-owned display and source/Revision identity, never a copied arena |
| SQL draft, Latest Run pointer and shared Session UI state | Host presentation; no query engine or retained provider ownership |
| File Tab route, current bounded page, Preview/Detail and UI preferences | The Tab's active presentation working set |
| Run Tab's already-delivered bounded immutable evidence | That Run's original binding and provenance until its Tab is closed |
| Worker-reported resource account and applied-policy status | Scope-labelled display, not host admission or memory audit |

The common Open envelope supplies only routing/correlation/identity and bounded
private evidence. Matching frontend format decoders normalize that evidence
from `unknown`. The native host validates the common contract, ownership,
epoch and byte bounds without learning a universal structure or Revision DTO.

The overview contains only bounded initial display evidence. It must not embed
the complete structure inventory merely to save later calls. Large schema,
member, Page or other collections stay behind bounded zero-I/O projections with
explicit coverage. Required private Open content that cannot fit the transport
contract fails honestly; it does not bypass the byte bound.

The host/frontend may keep each Tab's current bounded page, Preview/Detail and
existing Run snapshot, alongside UI state. It does not accumulate a history of
structural pages or mirror the complete Worker arena. Returning to an earlier
structure route requests another zero-source-I/O projection. Disclosure,
selection, rail and layout preferences can survive navigation without retaining
the prior evidence page. This adds no durable Session or layout persistence.

Bounded snapshots in several Tabs are not a whole-process RSS guarantee. The
Job contract must retain finite message, queue and result-retention bounds;
a Worker report is not a substitute for them.

### Worker publication and host attachment

**Session Publication Point** is now the Worker's local transition from a
complete validated Open outcome to its retained Session registry. Required
structure and final Revision-witness/closure validation precede that transition.
Every supported reachable subject has retained evidence or an explicit terminal
availability; no prefix Session or future source read completes missing Open
structure.

Terminal unavailable/rejected child outcomes still count as complete where the
format's existing rules permit them; completeness does not mean every child is
readable or every Query capability is available.

The Worker owns the publication/cancellation race for its Open Attempt. A failed
or canceled attempt cannot publish a Session. If publication wins before a late
cancel arrives, that Session may exist in the Worker even though the host can
no longer use the result. Host attachment is a separate ownership event.

**Host Session Attachment** associates a successful Open result with the exact
still-live Opening Tab and native owner. The sequence is:

1. The Worker publishes one Session and returns its identity plus a bounded
   private overview correlated with the Open request.
2. The host validates the common envelope and tracks the returned identity for
   routing or cleanup. The matching frontend decoder validates private display
   evidence.
3. The host/frontend recheck the live request, owner and target Tab, then attach
   once at that Tab's current position. Moving or reordering the Opening Tab
   does not change which result belongs to it.
4. A closed owner, absent Tab or private-format decode failure releases this
   attempt's new Session. A still-existing Opening Tab displays the failure;
   other Sessions continue.

No PreparedCandidate/CommitCandidate round trip or host resource-admission
acknowledgement authorizes Worker publication. Ordinary delivery bookkeeping
must not be renamed into a second Session commit phase.

An Open result must remain attributable to its request until it is either
attached or discarded. Repeated delivery of the same result is idempotent and
does not create another Tab or Session. A duplicate identity for a different
fresh Open, a mismatched source/owner or a stale epoch is not private-format
decode failure: common protocol fencing applies, and the host must not release
an unrelated existing Session.

The Worker Job contract must assign ownership and bounded cleanup to
undelivered Open results and orphan Sessions, including when the host never
obtains the Session handle. Closing a request prevents later attachment even
if its Worker Open had already succeeded. Cleanup remains best effort after
host closure under ADR-0140; this record does not promise synchronous drain.

This fresh-Open lifecycle does not change ordinary Explorer activation's
existing exact-Revision focus behavior or explicit fresh/Open Latest semantics.

### Session references and immediate close

Keep the existing rule: a live Session remains referenced while any of its
File or Run Tabs remain. Closing one Tab removes only that reference; it does
not close the Session used by another Tab. Each Run retains its own immutable
evidence and binding, regardless of the Session's Latest Run pointer.

Closing the final File/Run Tab or the owning Window immediately removes its
host routing handle and presentation admission and issues idempotent background
release. The UI does not retain a closing Tab merely to await a Worker reply.
Worker cleanup retires only that Session and its work; slow cleanup alone does
not terminate the shared Worker. Normal epoch failures still use ADR-0139.

The host's source/Binding lifetime reference survives individual job completion
and idle periods while Session presentation owners may need it. Final host-owner
release ends that reference and permits ordinary deferred Keychain cleanup
under ADR-0140. A background cleanup record, if needed, is not an actionable
Session, an extra Tab or a claim of live native state.

No native Run paging lifetime is silently invented here. Already-delivered Run
evidence can remain visible; the Job/result contract defines any worker-resident
Run resources and release messages.

### Epoch loss and the File/Run distinction

When a Worker epoch fails, invalidate all its Session routing handles across
the mapped Windows. Stop new Session calls and reject late epoch responses.
Keep the host presentation records needed to explain the failure, preserve
drafts/evidence, and offer explicit recovery. A live Worker with a revoked or
drifted source is a different case: its retained zero-I/O structure can still be
projected according to ADR-0140 and the format's live-read rules.

| Presentation after epoch loss | Behavior |
| --- | --- |
| File Tab | Show the lost-Session state with source identity, saved SQL and explicit recovery; no route control can invoke an old node/cursor |
| Run Tab with delivered evidence | Keep that bounded immutable evidence read-only under its original Run and Revision provenance |
| Data or pages still resident only in the Worker | Explicitly unavailable; never reconstructed by replaying Query or rereading a source |
| Resource report from the lost Session | Historical last-reported data, not a current measurement or a fabricated zero |

File page caches do not restore a Session or keep its routes callable.
Already-delivered Run snapshots do not assert that all results, plan text or
worker-resident pages were transferred. A control requiring more Worker data
is unavailable without erasing what the host already owns.

Restart remains the explicit Worker recovery action in ADR-0139. It does not
reopen a File, recreate a Session, refresh an old Run or execute SQL. Once the
Worker can accept work, the user can explicitly Reopen a failed File Tab.

### Reopen replaces the failed File Tab in place

A successful explicit Reopen replaces that failed File Tab in its current slot
with a new Session. Preserve its SQL draft and navigation intent, but copy no
Latest Run pointer, Run snapshot, Preview/Detail evidence or old node/File/
cursor references into the new Session. Older Run Tabs stay with their original
presentation record and immutable binding.

The matching format adapter validates any restored route against the new
Session and uses fresh references. If the route cannot be validated, enter the
new Session's ordinary overview. Never derive new references from a label or
claim stable node identity across Revisions.

Reopen uses ADR-0140's retained authorized source intent and exact Connection
binding. It cannot revive a revoked binding or silently switch to a current
mutable Connection. New Open may observe a newer file/table Revision; display
that new identity, not a claim to have restored the lost bytes or arena.

While Reopen is pending, correlate it with the same destination slot and preserve
the saved draft. Failure leaves an actionable failure in that slot. Owner close,
reorder or stale completion must not resurrect or duplicate the File Tab.
Success transfers only this File Tab's reference; old Run Tabs never move to
the new Session. Explicit Open Latest remains the existing separate action that
creates a new File Tab.

### Open Budget Policy is enforced locally and reported

The host persists settings and supplies a frozen policy snapshot for an Open.
The default Worker validates and applies the Open/Session limits it supports.
Required capture or retention-limit failure rejects Open. Optional evidence
retains the existing typed not-retained outcome, without displacing required
structure or becoming a silently partial Session.

The Worker reports the actual policy/version/scope it applied. Unsupported or
unapplied values are explicit and cannot masquerade as enforced limits. The
Job/settings contract must define the accepted fields and this outcome before
implementation. Existing host-process count/byte fields are not silently
relabelled into a cross-Worker guarantee.

The host neither reserves structure retention, remeasures Worker arenas, checks
an accounting digest as proof of use, nor admits a Session by a sum of reported
bytes/counts. It still rejects malformed/oversized payloads, stale handles and
unauthorized owners under fixed protocol rules. Those controls are distinct
from an Open Budget resource ledger.

There is no enforced aggregate host or cross-Worker structure-account allowance.
Any Worker-local aggregate limit must declare that scope explicitly. Closing
one Worker's Session does not imply capacity was made available in another.
Existing Sessions are not evicted, silently recaptured or shared to make a new
Open pass.

### Retained Account is a Worker report with a declared scope

Retained Account reports the Worker-owned structure representation associated
with one Session and applied policy. The default Worker can keep its local
measurement/reservation consistency checks; the host does not independently
audit them. Reports name the Worker/epoch/Session, measurement policy and scope,
and distinguish a value from not-reported/unavailable state.

Preserve the default structure-account exclusions: allocator/OS overhead,
WebView/host caches, immutable Run snapshots, Preview/Detail and engine execution
allocations are not included. Shared backing is counted once at its actual
owner under the Worker's measurement method, not once per view or File Reference.
The number is not process RSS, total Worker memory or a byte snapshot.

Reports from a failed or released Session cease to be current. Missing data is
not zero, and a last-known value remains explicitly historical. The host may
display a sum only for comparable reports with coverage made explicit; it is
still a sum of Worker reports, never an admission ledger or verified total
memory. No prediction of freed bytes follows from an immediate host close.

## Terminology and supersession

Inspection Session now names the Worker-owned native state. **Host Session
Handle** and **Session Presentation Record** name the host's routing and UI
ownership; **Host Session Attachment** names the UI association after successful
Open. Open Attempt is the Worker's capture/publication effort inside an Open
job, excluding host startup/queue waiting. Session Publication Point remains a
single Worker-local event; it is not host attachment.

Retire the old Format Candidate and Format Worker Subject terminology used for
host-authorized commitment. Private capture staging can still exist inside a
Worker, but it creates no public candidate protocol. Open Budget Policy and
Retained Account now state their Worker/local/reporting scope explicitly.

Add scoped supersession notices to ADR-0050/0051/0052 and the old native contract;
preserve the historical bodies and dated implementation evidence. Native
completeness, Revision and zero-I/O requirements remain. The broader archive and
the new Job/Run contract remain their existing map tasks.

## Implemented native slice

The 2026-09-17 `selected-worker` implementation keeps the Worker Session ID
inside native routing. A Window receives a random Host Session Handle plus the
safe inventory Entry/Epoch presentation binding only after the private decoder
accepts the fetched Open result and the idempotent result receipt succeeds.
Closing the destination or rejecting the private payload discards the result;
the runtime's receipt expiry and owner release paths remove the unclaimed
Worker Session.

The non-shipping lifecycle adapter now publishes an arena only after source
completion, cancellation, required validation and final-witness gates. It
applies the supported Session/Worker retention and Session-count Open limits,
returns a scope-labelled applied-policy and Retained Account report, and serves
bounded Overview, Structure and Outline pages solely from that arena. It is
production-shaped contract evidence, not a production Parquet implementation.

The host presentation registry keeps the bounded overview, source binding,
draft and File/Run reference counts. Final reference removal deletes routing
immediately and starts idempotent background release. Worker loss marks the
presentation lost while delivered result bytes remain host-owned. Explicit
Reopen binds the same retained source to the replacement epoch, transfers the
SQL draft, and accepts route intent only after validation against the new
Session; it copies no Latest Run or old evidence/reference.

Native tests cover repeated concurrent receipt, cross-Window lookup, exact
epoch replacement with a reused private Session ID, destination close, private
decode discard, final File/Run reference release, retained projection paging,
Open-budget rejection, cancellation, final source-fence cleanup,
final-witness failure and same-slot Reopen state. ADR-0145 still owns the
frontend lost-state and Reopen flow, and
the ordered format tickets own production arenas.

## Handoff and implementation gates

[Decide the asynchronous Worker Job model and operation
catalog](https://github.com/prisena/prisena/issues/293) must fix job/result
identities, queue and cancellation states, owner-correlated result fetching,
bounded orphan cleanup, worker-resident Run retention, frozen policy/report
fields and overall payload bounds. That includes cases where Open publishes but
the host never receives or accepts its result. It does not reinstate candidate
commitment.

[Decide frontend availability derived from live worker
catalogs](https://github.com/prisena/prisena/issues/297) owns the realm update
mechanism and detailed unavailable/recovery projection under these File/Run
rules. [Archive superseded decisions and revise the
glossary](https://github.com/prisena/prisena/issues/299) owns the coordinated
documentation rewrite.

Required future checks include:

| Scenario | Required observation |
| --- | --- |
| Worker Session identity reused in a new epoch | Old host handles and native node/cursor references stay invalid |
| Cross-Window handle or wrong Worker/source correlation | Native dispatch rejects it without routing by display data |
| Complete Open capture or final witness failure | Exactly one Worker-local publication or terminal failure; no partial public Session |
| Open succeeds after destination close | No Tab attachment or leak of an unowned Session; cleanup uses that Open's identity |
| Repeated delivery of one Open result | At most one attachment and no duplicate Session/Tab |
| Valid common envelope, invalid private overview | Release only the new Session; retain an actionable Open error and peer Sessions |
| Oversized or malformed common envelope | Fixed protocol rejection applies independently of resource reports |
| Route back-navigation | Another bounded zero-source-I/O projection; no accumulating structural-page history |
| Final versus non-final File/Run Tab close | Correct host reference removal, immediate final UI close and background release |
| Epoch loss with File and Run Tabs | File routes become unavailable; delivered Run evidence remains immutable and readable |
| Reopen success/failure with Tab moves or close | Same-slot behavior, saved SQL and validated new route; no resurrection or old reference reuse |
| Reopen observes a new Revision | New File binding is labelled accurately; old Run provenance and Latest Run history are not copied |
| Worker reports huge, missing or stale retention | No host resource admission from that report; explicit scope/coverage/state remains |
| Default Worker reaches a supported local limit | Required Open fails or optional evidence reports not-retained as appropriate |
| One Worker loses/reclaims Session storage | No false cross-Worker capacity or process-RSS claim |

These are future native, decoder, reducer and light/dark/minimum-window
acceptance gates, not tests run for this documentation change. The application
remains a local macOS prototype; no remote or distribution acceptance follows.
