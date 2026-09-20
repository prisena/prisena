# ADR-0139: Track Format Worker availability independently

> [!WARNING]
> **PFO1 transport premise partially superseded by
> [ADR-0142](0142-run-worker-operations-as-asynchronous-jobs.md).**
> The accepted transport is tonic/prost gRPC over private inherited Unix
> streams with bounded private JSON payloads. This record's availability and
> epoch decisions remain current. The native supervisor, capability directory
> and frontend recovery presentation reached the application in the
> [Application Worker Cutover](https://github.com/prisena/prisena/pull/344).

> **Frontend projection follow-up accepted in
> [ADR-0145](0145-derive-frontend-capability-availability-from-live-worker-state.md).**
> A revisioned Format Capability Directory now projects these per-Worker states
> into every frontend realm, with a Status Bar summary, safe retry and retained
> lost-Session presentation. Availability/epoch rules below remain unchanged.

- **Status:** Partially superseded by ADR-0142 on 2026-09-15 as scoped above.
  The remaining decisions were accepted after two owner-confirmed rounds. The
  native availability slice was implemented on 2026-09-17; the application
  cutover merged on 2026-09-20 as [#344](https://github.com/prisena/prisena/pull/344)
  (`cfc058d86664e585b28075a3fcdc2aef885c9e4c`). Its automated and
  required-size light/dark/four-Alignment Browser Mock gates passed. The real
  native WKWebView failure/retry check was not exercised in that PR; Browser
  Mock and isolated Worker tests do not close it. Build-selected Functions
  under [ADR-0148](0148-select-first-party-format-capabilities-at-build-time.md)
  still use this live availability model.
- **Decision ticket:** [Decide per-worker availability, lazy start and manual
  restart](https://github.com/prisena/prisena/issues/295)
- **Map:** [Chart the redirect to a request-and-display host and fully executing
  Format Workers](https://github.com/prisena/prisena/issues/288)
- **Partially supersedes:** ADR-0136's application-wide Ready/Blocked terminal,
  shared startup deadline, all-worker failure propagation, liveness-dependent
  recognition, and prohibition on restarting a failed Worker in-process.
- **Preserves:** fixed first-party inventory, host-verified artifact identities,
  bounded host/WebView payloads, host-owned Workspace recognition, one frontend
  bundle, and the existing macOS prototype and distribution limitations.

## Context

The implemented ADR-0136 startup path validates every selected package and
starts every selected Worker before publishing one immutable Ready/Blocked
result. Its five-second Hello deadline is shared by all sequential launches.
After startup, the Tauri command and recognition guards check all Workers;
losing one group fences the application and drops the other groups.

The parent map changes the host into a request-and-display application. Workers
own Sessions and execution, and one failed Worker must affect only its own
functions and Sessions. A grouped default Worker may own all eight formats;
process grouping therefore still determines the extent of one failure.

## Decision

The host opens its ordinary Workbench without waiting for every Worker to
become ready. It retains a fixed inventory for this application lifetime and
tracks availability separately for each entry. Worker failure never disables
unrelated Workers or the host's Windows, Workspace, Connections and settings.
Host operations still enforce their own authorization and availability checks;
removing the global Worker gate grants no new renderer source authority.

### Inventory admission and failure scope

Validate the root inventory and the bounded declaration/ownership graph before
launching any Worker. Then verify each package's declared artifact tree
independently, including entries whose process will start lazily. Host rendering
does not wait for those artifact checks or process handshakes. A verified eager
entry proceeds to launch; a verified lazy entry remains unstarted until needed.

The trusted inventory must name each entry independently of its manifest.
Stable entry identities and expected ownership must remain usable when a
manifest is missing or rejected. Never use an unverified manifest's group ID,
function list, recognition rules or display text as trusted failure metadata.

| Failure | Affected availability | Host behavior |
| --- | --- | --- |
| Missing, malformed, wrong-platform, incompatible or digest-mismatched package | That entry is failed | Show its trusted entry identity and a safe reason; independent entries may run |
| Ownership collision | Every implicated entry is failed | Never choose an owner by order; unrelated entries remain eligible |
| Missing prerequisite or invalid declaration closure | Entries whose closure cannot be proved are failed | Never advertise a partial function as available |
| Unreadable/unparseable inventory, incompatible global identity, or global bounds violation | Admit no Workers | Keep the ordinary host usable and show an installation diagnostic |
| Timeout, malformed Hello, unexpected exit or later connection loss | Only that Worker's epoch is failed | Fence its functions, jobs and handles; do not stop other Workers |

Only entries whose identity, ownership and required declarations are provable
may run. If a failure prevents the host from establishing the global graph at
all, use the root-level outcome. Do not accept the first entries that fit a
bound, invent Worker identities from rejected inventory bytes, or let a failed
package silently donate its functions to another owner.

Fixed resource locations, no-follow traversal, bounded parsing and artifact
hash/mode/size verification remain required. There is no directory discovery,
fallback provider or implicit adoption of a changed inventory.

### Worker states

One process-owned supervisor record is authoritative across all Windows.
Worker Availability is separate from source-derived capability outcomes and
from whether a function is declared at all.

| Status | Meaning |
| --- | --- |
| `checking` | Initial package verification or verification for a retry/later lazy launch is in progress |
| `notStarted` | The lazy entry has passed verification and has no running process |
| `starting` | The admitted process is launching and completing the exact handshake |
| `ready` | The current epoch and its verified catalog may serve declared operations |
| `failed` | Validation, startup or the current epoch has failed; dispatch is fenced |
| `stopping` | The application is shutting this Worker down; new work is fenced |

Failure is published immediately, even while cleanup continues. A failed record
also states whether recovery is waiting for cleanup, can retry the Worker, or
requires installation repair/application restart. Cleanup never keeps a failed
epoch callable or delays its failure display.

```mermaid
stateDiagram-v2
    [*] --> checking: Validate selected entry
    checking --> notStarted: Valid lazy entry, no waiting action
    checking --> starting: Valid eager entry or requested launch
    checking --> failed: Verification failure
    notStarted --> checking: First authorized action, revalidate
    starting --> ready: Exact current-epoch handshake
    starting --> failed: Timeout, mismatch or exit
    ready --> failed: Epoch lost
    failed --> checking: Explicit retry after cleanup
    ready --> stopping: Application exit
    starting --> stopping: Application exit
    stopping --> [*]: Process group terminated and child reaped
```

The retry edge is absent for an installation identity failure requiring an
application restart. Every startup phase also stops accepting work on
application exit; no late check or Hello may launch a new epoch during
shutdown. Repeated commands for one Worker join its existing attempt instead of
creating overlapping launches.

### First-use lazy startup

The first authorized user action needing an unstarted Worker starts it and
waits for the attempt to finish. Concurrent actions for that Worker share one
startup attempt. An action arriving during initial checking waits for that
check and the same launch. Rendering, Explorer enumeration and availability
probes do not start a Worker.

Requests retain their own owner and cancellation state: closing a Window or
canceling an action prevents its later dispatch after readiness. Waiting does
not create a Worker Session or start the operation's execution deadline. Job
queue limits and admission belong to the Worker Job decision.

A startup failure completes waiting actions with an explicit unavailable
outcome. Subsequent ordinary actions do not retry automatically. An explicit
user retry is required. There is no manual restart control for a healthy
Worker; ordinary application shutdown remains available.

### Recognition while offline

Host recognition continues to use already-verified rules when the corresponding
Worker is not started, checking, starting or failed. Explorer can keep naming
the candidate's format while displaying the separate operation availability.
Activation of an unstarted Worker can start it; activation of a failed Worker
explains the failure and offers the explicit recovery action.

Declarations that never passed verification contribute no recognition rules.
Rules involved in an unresolved ownership/declaration conflict are not admitted.
An admitted rule is retained across process loss; liveness does not make it
untrusted. Recognition remains bounded by Workspace rules, requires no
per-entry Worker call, and does not establish that Open will succeed.

### Per-worker deadlines

| Phase | Limit | Start of the clock |
| --- | --- | --- |
| Package verification | 30 seconds | Begin that Worker's complete verification attempt |
| Launch and Hello | 5 seconds | Begin spawning that verified Worker's process |
| Graceful shutdown | 2 seconds | Request shutdown from that Worker |

Each attempt has its own monotonic absolute deadline. Partial bytes, retries
within a phase, or another Worker's progress do not reset it. These are fixed
initial contract values; changes require a versioned contract decision. They
are independent of later Worker Job execution limits.

Verification timeout fences that attempt, requests cleanup and rejects late
success; it cannot subsequently launch a Worker. Launch/Hello timeout fences
the new epoch. After shutdown grace, terminate the supervised process group and
reap the direct child. One Worker's failure never consumes another Worker's
deadline or delays reporting its independently known state.

The grace period does not guarantee operating-system reap by that instant.
While cleanup remains incomplete, report that state and disable replacement
launch. Host functionality and other Workers remain available.

### Manual restart, identity and cleanup

An explicit recovery action may start a new epoch for a failed Worker. It
revalidates the same manifest, artifact tree, contract and catalog identities
selected for this application lifetime. It does not reload the active inventory
or silently adopt changed bytes. Changed selection or artifacts require
application restart.

Initial verification may serve an immediately adjacent eager launch through
the retained verified launch ticket. A later lazy launch or manual retry
re-verifies the complete selected package under its own verification deadline;
an old executable path stamp cannot prove unchanged helper/resource bytes.
Keep the existing executable rebind checks immediately before spawn and after
Hello. This is a first-party integrity check, not an OS sandbox or a claim that
macOS provides descriptor-bound execution.

Retry transient verification/startup/process failures against the frozen
identities only. A deterministic contract, ownership or artifact mismatch
requires repair and application restart. The supervised old process group must
have terminated and its direct child been reaped before a replacement launches.
Every replacement gets a fresh epoch and nonce; no overlapping process for the
same entry is admitted.

Epoch loss invalidates that Worker's Sessions and handles across every mapped
Window, as required by the parent map. Restart never replays a failed job or
automatically reopens a Session. Existing Tabs remain visible with the lost-epoch
state; after restart, explicit reopen creates a new Session. Prior-epoch replies,
catalogs and handles remain invalid even if private IDs are reused. Detailed
Tab presentation and retained display data belong to the Session and frontend
decision tickets.

### Host failure presentation and invocation

Replace the application-wide blocked screen with a bounded, non-modal
availability summary in the ordinary host. It reports trusted Worker names or
entry IDs, current status, affected capabilities and stable safe reasons.
Unavailable actions lead to the same explanation and eligible recovery action;
a rejected root inventory gets an installation-level explanation.

Recovery is enabled only for a failed Worker whose cleanup and identity permit
retry. A healthy Worker exposes no restart action. Restart restores readiness,
not old Tabs or jobs. The renderer submits an opaque entry reference that the
native host resolves; it cannot supply executable paths, arbitrary restart
targets or credentials.

Every native dispatch rechecks the owning Worker's epoch and catalog.
Frontend state is a presentation projection, never authorization. Keep Function
IDs and the separate `notProvided`, `notApplicable` and `unresolved` meanings.
Live catalog/status projections must not rename worker failure into absence or
source damage. The frontend ticket defines their exact shape and realm updates.

## Contract changes and handoff

Version the startup contract for inventory-owned entry identities, launch
policy, independent status/failure semantics, per-worker deadlines, repeatable
artifact verification and fresh-epoch manual recovery. Preserve separate
contract/artifact identities and exact nonce/epoch Hello validation. Readiness
must also satisfy the operation catalog contract before any operation is
dispatched. Never use an old startup digest to claim the changed semantics.
The operation catalog and PFO1 job messages remain the job decision's work.

- [Decide frontend availability derived from live worker
  catalogs](https://github.com/prisena/prisena/issues/297) owns the exact frontend
  projection, placement of the availability summary/recovery control, and
  multi-realm updates.
- [Decide worker-owned Sessions and the host handle
  model](https://github.com/prisena/prisena/issues/292) owns detailed Tab loss,
  retained display and reopen state.
- [Decide the asynchronous Worker Job model and operation
  catalog](https://github.com/prisena/prisena/issues/293) owns job admission,
  waiting-request bounds and deadlines after readiness.
- [Decide worker-owned generation and helper
  processes](https://github.com/prisena/prisena/issues/298) owns helper lifecycle
  within the supervised Worker's cleanup obligations.
- [Archive superseded decisions and revise the
  glossary](https://github.com/prisena/prisena/issues/299) owns the broad document
  rewrite. This record adds only scoped supersession notices to ADR-0136 and
  the current startup guide; it does not rewrite unresolved authority, job or
  packaging contracts.

## Acceptance matrix for implementation

These are required future checks, not evidence of a completed implementation.

| Scenario | Required observation |
| --- | --- |
| One invalid package beside a valid package | Only the failed entry is unavailable; the independent Worker and host functions work |
| Root inventory rejected | No Worker or unlisted package launches; ordinary host and safe installation diagnostic remain usable |
| Missing/untrusted manifest | Diagnostics use the trusted inventory entry; no rule or name comes from rejected content |
| Duplicate ownership or missing closure | Every implicated entry is unavailable; no order-dependent winner or partial function appears |
| Lazy entry and Explorer enumeration | Verified rules work, with zero Worker launches from discovery or rendering |
| Simultaneous first-use actions across Windows | Exactly one startup attempt; only live authorized actions dispatch after readiness |
| Canceled action or closed Window during startup | No late operation, Session or Tab is created for that owner |
| Verification/Hello timeout and partial frames | Absolute per-worker limits hold; late success is ignored; other Workers remain usable |
| Runtime epoch loss | All mapped Windows fence that Worker's handles; other Workers and verified recognition remain live |
| Repeated failure/retry clicks | No automatic retry, healthy restart or concurrent replacement; cleanup status stays visible |
| Restart of unchanged package | Complete revalidation, old-process cleanup and fresh nonce/epoch; no old job or Session replay |
| Changed bytes, inventory, catalog or contract | Retry adopts no new version; repair/application restart is required |
| Late old-epoch result after restart | Rejected even when its private ID equals one from the new epoch |
| Application exit during startup/retry | No late launch; every started process follows its own shutdown/reap path |

Implement native supervisor/contract and multi-Window integration checks, then
strict frontend decoding and light/dark/minimum-window checks for the
availability surface. Browser Mock checks prove presentation only. This
documentation change runs documentation verification, not those future gates.

## Consequences, alternatives and revisit conditions

The host remains usable when format execution is unavailable. One default
Worker still makes all eight of its formats share a failure; independent
availability does not manufacture per-format process isolation. Lazy startup
saves idle processes but does not skip artifact verification.

Whole-application failure was rejected because it couples unrelated functions.
Automatic restart/replay was rejected because new epochs cannot preserve
Worker-owned Sessions. Healthy restart and in-process artifact replacement were
excluded to avoid involuntary Session loss and an implicit upgrade lifecycle.
Losing verified recognition with the Worker was rejected because the host
already owns those bounded rules.

Revisit fixed startup limits if measured first-party startup requires a change.
A second engine Worker may revisit routing and packaging, but does not
authorize another-language SDKs, untrusted plugins, automatic Session recovery,
runtime installation or any release/distribution claim.
