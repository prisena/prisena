# ADR-0146: Own generation, publication and helpers in the Worker

> [!WARNING]
> **ORC/Hudi helper clauses partially superseded by
> [ADR-0147](0147-retire-non-rust-orc-and-hudi-generation.md).**
> The Worker retains Generate Job, output authority, cancellation/drain and
> publication for six Rust writers. The C++ ORC and JVM Hudi helper processes
> and their Generate Functions are removed; dated fake-helper evidence below
> remains historical.

> [!WARNING]
> **Output-grant path handling partially superseded by
> [ADR-0166](0166-deliver-generation-output-parents-as-opened-descriptors.md).**
> The Host delivers the selected parent as the directory descriptor it holds;
> the Worker creates, validates, publishes and cleans up only relative to
> descriptors and hands writers the staging directory, never a path. Where
> this record has the Worker open or re-check the parent by path, ADR-0166
> governs.

- **Status:** Accepted on 2026-09-16. The owner directed the map to adopt the
  recommended design without another per-question approval round. The common
  generation authority, Worker publication transaction, result and host-binding
  foundation was implemented on 2026-09-17 by #311. Production writers and
  frontend integration reached the application with
  [#344](https://github.com/prisena/prisena/pull/344) on 2026-09-20. Its Rust,
  frontend and Browser Mock gates passed, but the real native WKWebView
  generation/cancel/close/quit matrix remained unverified. The ORC/Hudi helper
  resources shipped at cutover were removed by
  [#353](https://github.com/prisena/prisena/pull/353); the six remaining Rust
  writers became independently build-selectable in
  [#355](https://github.com/prisena/prisena/pull/355). Neither build checks nor
  Browser Mock establish signed/notarized delivery.
- **Decision ticket:** [Decide worker-owned generation and helper
  processes](https://github.com/prisena/prisena/issues/298)
- **Map:** [Chart the redirect to a request-and-display host and fully executing
  Format Workers](https://github.com/prisena/prisena/issues/288)
- **Uses:** [ADR-0140](0140-delegate-session-source-authority-to-format-workers.md),
  [ADR-0142](0142-run-worker-operations-as-asynchronous-jobs.md),
  [ADR-0144](0144-build-one-default-format-worker-with-the-application.md) and
  [ADR-0145](0145-derive-frontend-capability-availability-from-live-worker-state.md).
- **Partially supersedes:** ADR-0091's host-composed Generator/runtime and
  process-wide generation gate; ADR-0092's host-current-job result door; and
  ADR-0093/ADR-0133's host-owned helper/output interface. Preserve the Data
  Generator Activity, typed profiles, one Generation Tab per request, complete
  batch/no-replace publication, read-only inspection, native Open/Reveal and
  dated resource/format evidence.

## Context

The implemented `GeneratorRuntime` is a shell-free module composed inside
`prisena-core`. Tauri resolves the invoking Window, picker directory and
bundled ORC/Hudi resource paths, then configures that runtime. It owns one Job
record per Window and one process-wide active generation. A background Rust
thread writes into a no-follow hidden sibling directory, validates the complete
output set and publishes once with `renameat(..., NOREPLACE)`.

ORC and Hudi use the same one-shot child adapter: one C++ process or JVM per
table output, launched without a shell, with a cleared environment, unusable
PATH, private temp/home, bounded pipes and protocol 2. Cancellation kills and
reaps the direct child, drains the streams and only then cleans staging. There
is no production drain deadline or process-group/descendant contract. Build
preparation verifies complete resource inventories, while runtime launch
currently checks only that selected files exist.

The frontend freezes the accepted format profile in a Generation Snapshot and
updates its Tab while active. Closing a Tab does not cancel. Closing the owning
Window or normally quitting blocks until generation drains. Only the Window's
current completed native Job can resolve Open/Reveal; an older Generation Tab
keeps evidence but loses its actions after a new batch replaces that native
record.

The redirect changes all three seams. Generate is an asynchronous Worker Job
with configurable per-Worker capacity and cancellation drain. The Default
Format Worker owns all writers and both helper resources. The host remains the
only picker/Finder/Window owner, and a Job Result Receipt has a lifetime
separate from user-owned filesystem output.

## Implemented foundation

Issue #311 implements the format-neutral and production-shaped non-shipping
slice of this decision:

- the gRPC Job envelope carries one Window/Generation/Worker-correlated native
  path-byte output grant, generation progress and an explicit publication
  disposition; the common result contract bounds and validates at most 64
  relative output records;
- the Worker runtime admits at most one unfinished Generation per Window,
  shares configurable cross-Window capacity, owns a hidden mode-0700
  same-parent staging directory and resolves cancel/owner release against one
  atomic publication claim before `renameat(..., NOREPLACE)`;
- pre-publication validation checks the exact non-overlapping requested set,
  normal contained Open paths, target kinds, link-free bounded trees and exact
  row/byte totals; identity-safe cleanup never follows or removes a substituted
  tree;
- the non-shipping default-worker lifecycle adapter produces all eight fake
  output shapes. Its fake ORC/Hudi helpers launch the exact retained executable
  directly with a cleared checked environment, unusable PATH, only stdio after
  exec, private mode-0700 home/temp, bounded input/progress/diagnostics, one
  child at a time and cancel kill/reap/drain;
- the selected host retains the chosen parent descriptor and identity, rejects
  foreign/stale selections and same-name children, validates the published
  envelope, installs one current Published Generation Binding before result
  receipt and invalidates the prior binding's opaque references; and
- the selected Tauri seam owns the local picker, Finder reveal and conversion
  of a current opaque output reference into an ordinary fresh Open source. The
  binding and those path checks survive loss and replacement of the producing
  Worker epoch.

This foundation leaves the static compatibility Generator as the active
product. Later adapter tickets connect real writers and admitted ORC/Hudi
resource closures; later frontend/cutover work owns the Generation Tab and
native presentation matrix. The lifecycle fake is implementation evidence,
not a production-format or distribution claim.

## Decision

### Divide ownership at three small interfaces

| Owner | Responsibility |
| --- | --- |
| Host/Tauri | Derive the invoking Window; authorize a local parent through the current local Workspace Root or native picker; retain the opaque selection; submit/cancel/release the Job; store one current Published Generation Binding per Window; invoke Finder Reveal and ordinary Open. |
| Format Worker | Admit the exact Generate declaration and frozen request; open/validate delegated output scope; own the Job, TPC-H rows, format writers, staging, helper processes, progress, complete-output validation, publication claim, cleanup and terminal result. |
| ORC/Hudi helper | Write exactly one requested table output inside the Worker's staging tree through its fixed bounded protocol, then exit. It owns no Job, directory grant, publication, retry, catalog, Connection or result lifetime. |

The host has no writer, Generator executor, helper client, helper pipe or output
transaction. The Worker never invokes a native picker, Finder, Tauri command or
frontend callback. A helper cannot publish the batch or choose another output.
This places complex lifecycle behavior behind the existing Worker Job interface
instead of adding a parallel Generator transport.

Remove `HelperPort`, helper grants and host-proxied helper I/O from the common
operation contract. Helper IDs/resource requirements remain exact fields in
the owning Worker package and Generate declaration. They identify private
resources and tests, not a callable host port.

### Delegate one create-only output scope per request

The renderer continues to submit only an opaque local Workspace Root reference
or Window-owned selected-directory reference plus the proposed child name. It
never supplies a filesystem path. Remote/absent Workspace Roots require the
dedicated local directory picker; selecting a directory does not bind or
replace the Workspace Root.

The host opens/canonicalizes the selected parent without following a symlink,
retains its directory identity and validates the existing 1–80 ASCII child-name
grammar. Native request acceptance freezes a **Delegated Output Authority**
containing:

- the owning Window and stable host submission identity;
- the target Worker entry/epoch and Generate Function;
- the canonical local parent path plus the host-observed directory identity;
- exactly one proposed normal child name; and
- create-new-directory/write-staging/atomic-no-replace-publication semantics,
  with no read/write/delete authority outside that new child.

The Worker receives this native-only path grant in its bounded Generate Job
envelope, opens the parent itself with no-follow directory semantics and checks
that its identity matches before creating anything and again before
publication/cleanup. It creates no existing destination and follows no
symlink. This is cooperative scope enforcement by a trusted first-party Worker,
not descriptor confinement or an OS sandbox.

One picker selection may authorize later Window requests, but each accepted
request receives a fresh immutable grant and child name. Root refresh/removal
after native acceptance does not revoke it. A canceled request or closed owner
before Worker dispatch sends no path. Once dispatched, copied path knowledge
cannot be retracted; cancellation/owner-release fences govern actual work.
Output authority carries no Connection, credential or permission to write an
opened Inspection Session/table.

### Make one Generation Request become one Worker Job and Tab

Keep at most one unfinished Generation Request per Window/Generator Activity.
Different Windows compete through the Worker's configured Generate queue and
capacity, whose default remains one. Raising that setting permits independent
Window Jobs; it does not let one Window create hidden concurrent generations.
Remove the process-wide host execution gate.

At native host acceptance, create the Generation Tab immediately with its
stable request/submission identity and frozen input. It can show waiting for
Worker/package verification, lazy start or the Worker queue before a Worker
Job ID exists. The output parent is already picker/Root-authorized at this
point; the Worker may still be revalidating the delegated directory. Worker
acceptance binds the epoch-scoped common Job ID once; a lost Submit response
reconciles that same identity and never opens another Tab or executes twice.

A Generation Attempt is the Generate Worker Job's execution, not a second
asynchronous state machine. Use ADR-0142's queued, running, canceling and
terminal states plus one bounded latest generation-progress projection:
preparing, generating, verifying, publishing or cleaning. The existing
Prepare → Generate → Finalize → Published rail maps those facts for display.
Queue/startup wait is outside execution time. Query/Generate's whole-Job
timeout remains nullable and defaults to none; the Job's frozen cancel/drain
and common control/transfer settings still apply.

Freeze scale, selected tables, exactly one Activity format, resolved complete
format options, child name, output grant identity and generator-private policy
in the Job Policy Snapshot. Keep the internal/test batch request's existing
maximum of eight unique tables × eight unique formats and the result's maximum
64 outputs, but the product Activity submits one format. Typed format options
remain per-attempt Generation Profile values, not arbitrary application
Settings or writer-property passthrough.

Progress is constant-size and monotonic: current table/format, acknowledged
rows and completed output count. It follows the common polling/coalescing
interval and retains no history, percentage or ETA. Output rows remain absent
until the whole batch publishes. The Worker validates all counts, enums,
options, structural envelopes and result bounds independently of the frontend.

### Launch one one-shot helper per output inside the Worker

The Worker bootstrap receives only the exact verified package resource
locations/identities selected by the fixed inventory. On each Worker start or
manual retry, package admission verifies the complete ORC/Hudi resource closure.
Before the first use of each helper in an epoch, the Worker rechecks its complete
manifest/digests. Immediately before every launch it rechecks the frozen path,
ordinary file/directory kind, executable mode, size and retained identity of
the launch files against that admitted package. An identity/contract drift is
a Worker package failure, not a user Job error. Build receipts and runtime
checks remain distinct from code signing/notarization.

Within each Generate Job, process outputs in deterministic table order and run
at most one helper at a time. Each ORC or Hudi output starts a fresh direct
child; do not keep a helper pool, daemon, JVM Session or mutable state across
outputs/Jobs. The maximum simultaneous helper count is therefore bounded by
the Worker's active Generate slots. Other six formats start no helper.

Launch the admitted executable directly, never through a shell or PATH search.
Allow only the exact stdin/stdout/stderr pipes; mark every unrelated Worker,
gRPC, source, staging and package descriptor close-on-exec. Clear the
environment, set the unusable PATH and owned current/temp/home directories,
and preserve the required locale/headless/UTF-8 plus Hudi 512 MiB heap policy.
Pass only the exact table, new staging output path, protocol marker, typed
schema/key/options header and bounded row stream. No Connection credential,
Session source, endpoint or application setting enters the helper.

Preserve protocol 2's exact header/argument validation, 16 KiB retained stderr,
512-byte progress-line parsing, monotonic acknowledged rows, row/schema/input
bounds and final pumped-versus-acknowledged equality. Unknown/malformed output,
nonzero exit or early EOF fails that Job and enters normal cleanup; it does not
by itself fail unrelated Inspection Sessions.

Helpers remain direct children in the supervised Worker's process group and
are forbidden to detach or spawn subprocesses. Explicit Job cancellation kills
the direct child, waits/reaps it, joins/drains all three pipe owners and removes
its private temp directory before staging cleanup can complete. If the Worker
dies, the host supervisor terminates/reaps its whole process group, covering an
inherited helper. A helper that cannot be killed/reaped/drained within enforced
cancel drain, or a violated package/process ownership invariant, fails the
Worker epoch under ADR-0142.

This is supervised first-party cleanup, not proof of network isolation or
complete memory erasure. Keep the real denied-network helper tests and exact
resource verification; neither creates an OS sandbox.

### Publish the complete batch at one Worker-local claim

Inside the delegated parent, the Worker creates one unique hidden mode-0700
staging child with no-follow/create-exclusive semantics and holds its directory
handle and device/inode identity. Writers and helpers may write only beneath
that tree. Per-output helper temp directories also remain inside it. Preserve
the bounded identity-safe cleanup walk: depth 64, at most 200,000 entries,
never reopen a substituted name or follow a link.

Before publication, require exactly the requested table/format set, safe normal
relative paths, every target and Open-relative target inside its matching
output root, no symlinks, coherent row/byte totals and all existing
format-specific writer finalization. This validation belongs to the Worker.
The host checks only the common result/path envelope and never parses generated
format metadata.

Cancellation, owner release and publication compete for one Worker-local
**Generation Publication Claim**:

- accepted cancel/owner release installs a fence before acknowledging and no
  later publication claim can succeed;
- a publication claim that already won makes a later explicit cancel too late;
- the winner revalidates the parent/staging identities and final-name absence,
  then performs one same-parent no-replace rename; and
- rename success makes the complete directory user-owned and the Job's success
  immutable. No later cleanup, result expiry, Tab close, Window close, Worker
  restart or retry may remove it.

There is no host prepare/commit acknowledgement around this rename. The Worker
owns validation and publication; the host's later Job Result Receipt records
delivery only. If no-replace sees an existing child, fail with name conflict
and clean only the owned hidden tree.

Failure or accepted cancellation before publication kills/drains helpers and
attempts identity-safe cleanup before terminal state. Cleanup failure becomes
typed `cleanupFailed`, reports that unpublished material may remain and never
deletes a changed identity. Abrupt process/host termination can leave a hidden
unpublished directory; no new epoch scans for or automatically deletes such
paths. The existing prototype limitation remains visible.

### Keep publication disposition honest across Worker loss

Every terminal Generation presentation distinguishes:

| Output disposition | Meaning |
| --- | --- |
| `notPublished` | Worker evidence proves the publication claim did not win; owned staging was cleaned or has an explicit cleanup failure. |
| `published` | A valid Worker terminal outcome proves the no-replace rename succeeded. The separate host binding may still be unavailable because the result was not received/accepted. |
| `unknown` | The Worker epoch ended after publishing could have begun but before the host accepted proof. The final child may or may not exist. |

Never infer `notPublished` merely because the Worker disappeared or its Job
Result expired. An accepted cancellation fence may prove no later publication;
a cancel that was too late preserves success. `unknown` tells the user to
inspect the selected parent and choose another name or open the result manually.
It authorizes no automatic retry, deletion, adoption or overwrite. A later
same-name generation still uses no-replace and fails if a directory exists.

### Turn a received result into one host-owned output binding

The Worker Job Result contains at most 64 entries and remains within ADR-0142's
configured aggregate bytes. Each entry carries table/format/target kind,
row/byte totals and safe relative output/Open paths beneath the published child.
It sends no renderer-selected or helper-supplied absolute path. The host derives
display/canonical paths from its original output grant, verifies ordinary
relative components, no symlink/substitution and containment, and creates
opaque **Generated Output References** inside a **Published Generation
Binding**.

The host stores that bounded binding and immutable terminal Generation Snapshot
before acknowledging the Job Result. Receipt assumes presentation/reference
lifetime, not filesystem deletion responsibility or permission for Worker
publication. The Worker may then release its result copy and every Job-local
path/handle. An unclaimed result expiry/discard releases the Worker record but
never the published directory. A separately known `published` terminal outcome
without an accepted binding is displayed without Open/Reveal actions. If the
Window closed before receipt, the output stays user-owned and can be selected
manually even though no Prisena reference survives.

Retain exactly one current native Published Generation Binding per Window,
matching the current Activity/controller contract. A later accepted batch
replaces/releases the prior binding; an older open Generation Tab keeps its
bounded immutable snapshot but labels Open/Reveal unavailable, as ADR-0092
already requires. Closing the Tab never cancels an active Job or deletes output;
the Activity can show the current Tab again. Closing the Window releases its
binding without touching the filesystem. This avoids introducing unbounded
native generation history.

A completed, received current binding survives subsequent Worker loss. Finder
Reveal and output-path validation are host shell operations and require no live
Generator Job. Open resolves only the opaque Generated Output Reference,
revalidates the exact target path/root and starts an ordinary fresh Open through
that target kind's Inspection owner. It creates an independent Inspection
Session/Revision and asserts no relationship to the Generation beyond source
provenance. If the default Worker is unavailable, the binding remains but Open
waits/fails through normal Function Callability; retrying the Worker does not
regenerate data.

### Distinguish explicit cancel, owner close and application quit

Queued cancellation performs no directory/helper I/O. Explicit user Cancel
uses ADR-0142's configurable control acknowledgement (default five seconds) and
cancel drain (default 30 seconds). The Worker acknowledges only after the
publication fence is installed, remains `canceling` while helpers/pipes/staging
drain and releases its Generate slot only at `canceled`/failed terminal state.
Missing acknowledgement or enforced drain fails the Worker epoch and the host
terminates its supervised process group; a hidden staging directory may remain
and must not be described as cleaned.

Closing a Generation Tab remains presentation-only. Closing the owning Window
immediately removes its interactive request/binding authority and sends
background owner release. On receipt, the Worker installs the same publication
fence and cancels/cleans the unfinished Job, but slow ordinary release alone
does not kill the shared Worker. If publication already won, the directory
remains and an unclaimed result expires normally. No closing UI waits merely to
retain the Tab.

Normal application quit first fences all new requests, installs cancellation
for active Generate Jobs and waits up to each Job's frozen cancel-drain policy
for helper/staging cleanup. Only after Jobs drain does the separate two-second
Worker shutdown grace begin. Failure to cancel/drain fences and terminates the
Worker process group; forced application/OS termination can still leave hidden
staging. Do not restore unbounded quit waits.

A helper spawn failure, nonzero exit or validly reported writer failure is
Job-local after cleanup. A changed/mismatched helper package, common protocol
violation, missing cancel fence, lost mandatory channel or failed enforced
drain is a Worker failure. Cleanup identity mismatch is a typed Job failure and
does not authorize deleting the replacement or automatically killing unrelated
Sessions.

### Project the common Job truth into the Generation Tab

The Window-owned controller remains the sole frontend driver; Editor Windows
receive its Workbench projection and start no second monitor. A Generation Tab
binds the stable host request, optional accepted Job/Worker epoch, frozen
profile/output name and latest bounded progress/result. It follows only that
request while nonterminal and becomes immutable after completed/canceled/
failed/Worker-lost outcome. Late polls, result receipts or a newer batch cannot
rewrite it.

Generate Function Callability comes from ADR-0145. Checking/not-started/
starting activation may create the immediate Tab and wait; failed/stopping
opens the shared Worker explanation and creates no request. Job progress stays
in the Tab/sidebar and never enters the global Format Capability Directory.

On Worker loss, a queued/running/canceling Tab receives a typed `workerLost`
outcome and the honest output disposition above; it must not remain spinning or
be relabelled canceled. **Retry Worker** only restores Function Callability.
**New batch** creates a new request/Tab using the retained draft and a fresh
name/grant; it never replays or overwrites the old Job. A status reread of the
same Job is transport recovery, not regeneration.

Keep the frozen writer configuration, progress/outcome accounts, 64-output
decoder bound and single-format Activity behavior. Completed received output
actions remain available only while that binding is the Window's current
generation. Reveal/Open use opaque references; display paths are non-authority.
No Generation Tab becomes a Session, Run, durable history or benchmark result.

## Consequences, alternatives and implementation gates

The Worker becomes the deep generation module: it owns all mutable writer,
helper, staging and publication state behind one Job interface. The host keeps
the capabilities only it can safely provide—user-authorized local location,
Window lifetime, Finder integration and normal Open—without learning format
writers or helper protocols.

One-shot sequential helpers cost startup per ORC/Hudi output but bound mutable
state and make cancellation/row acknowledgement auditable. Packaging both
resource closures costs application size, already accepted by ADR-0144. Host
output bindings let a received published result survive Worker loss without
turning output deletion into a Job-result side effect.

Rejected alternatives are retaining host Generator execution, sending a
directory or helper port, a shared helper daemon/JVM, helper launch through
PATH/shell, per-format product generation processes, cancel-on-Tab-close,
deleting published output on result expiry, automatically adopting an unknown
final directory, retrying a lost Job, retaining every completed native binding,
or calling abrupt process cleanup guaranteed.

Implementation must prove:

1. Opaque picker/Root inputs, Window ownership, parent identity and exact
   create-one-child grants; stale/foreign references, symlink/substitution,
   pre-dispatch close and same-name collision before any unintended write.
2. One unfinished request per Window, configurable cross-Window Worker queue/
   execution, uncertain Submit reconciliation, frozen profiles/policy and an
   immediate Tab through lazy startup without duplicate Job or Tab.
3. All eight default/advanced writer matrices, exact complete outputs and
   no-replace Worker-local publication with private relative-result schemas;
   ordinary fresh Open and Finder Reveal through host bindings.
4. Exact ORC/Hudi package/resource identities on both macOS architectures,
   no host helper dependency/`HelperPort`, direct one-shot launch, clean
   environment/FD allowlist, protocol/input/progress/diagnostic bounds and no
   helper pool or subprocess escape.
5. Normal helper exit, spawn/nonzero/protocol failure, explicit cancel at input/
   write/finalization/publication races, direct child kill/reap, Worker process-
   group loss and all stream/temp/staging cleanup before terminal success/cancel.
6. Cancel acknowledgement/drain timeout Worker-failure scope, slow ordinary
   Window release without Worker kill, bounded application quit and honest
   hidden-staging limitation after forced loss.
7. Result Fetch/Receipt/expiry, closed owner, lost reply and Worker loss before/
   during/after rename, including `notPublished`/`published`/`unknown`; no path
   may be deleted, adopted, duplicated or silently retried from an ambiguous
   outcome.
8. Current Published Generation Binding replacement, old Tab actions disabled,
   current binding surviving Worker loss, Tab close without cancel, typed lost
   active Tab, New batch versus status reread and multi-realm Workspace display.
9. Frontend strict decoding, Browser Mock presentation, required-size light/
   dark/Panel-Alignment checks and real native picker/generation/cancel/close/
   quit/Open/Reveal acceptance. Browser evidence remains presentation only.

[Archive superseded decisions and revise the glossary](https://github.com/prisena/prisena/issues/299)
owns the coordinated Generator/native/build documentation rewrite.
[Hand off the implementation chain that replaces #269 and #273 to #283](https://github.com/prisena/prisena/issues/300)
must include delegated output authority, Worker Job/writer migration, helper
ownership, host result binding, frontend transitions and destructive-race tests
as reviewable implementation steps. This record adds no remote generation,
writes to opened tables, durable job recovery/history, helper sandbox, runtime
download, signing/notarization or distribution acceptance.
