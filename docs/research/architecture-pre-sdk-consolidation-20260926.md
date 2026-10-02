# Historical Architecture snapshot — 2026-09-26

This archive preserves the complete pre-consolidation contents of
[`docs/ARCHITECTURE.md`](../ARCHITECTURE.md). It includes superseded architecture,
product proposals and dated acceptance claims; use the current entry page
for present behavior. Original relative links are rebased one directory
up; original headings and prose below are unchanged. Original file SHA-256:
`bbb84b7d4add9d13dd7fc95091a107b4cea85e6013c397f9df79918f57e073c3` (247802 bytes).

---

# Architecture

> **Credential storage update (ADR-0152):** The host now owns a user-controlled
> SQLCipher vault shared across Windows, with master-password protection or an
> explicitly warned public default key. Current sources are vault-static and
> anonymous; historical Keychain/environment/profile descriptions below retain
> prior design evidence only. See [Credential Vault](../CREDENTIAL_VAULT.md).


> **Current product scope:** Prisena is a macOS data engineering application
> supporting Parquet. The default build includes Parquet inspection, Query and
> generation; other formats are under development and disabled by default
> ([ADR-0149](../decisions/0149-focus-the-default-product-on-parquet.md)). This
> document also describes their retained development interfaces and history.

## Accepted next: complete Format Frontend Modules

[ADR-0150](../decisions-archive/0150-assemble-complete-format-frontend-modules-at-build-time.md)
accepts [build-time Format Plugin composition](FORMAT_PLUGIN_COMPOSITION.md).
Plugin-owned types, state transitions, loaders, views and navigation will sit
behind one typed frontend interface. A declarative source catalog will
generate native/frontend composition; the shared Workbench will retain its
existing Window, Tab, Tool, Query/Run and authority responsibilities.

The source-manifest/generation foundation is implemented in the working tree.
Standalone Parquet File pages, Session data, Preview/Quick Look, structure and
Page Detail I/O, initialization, Outline and Breadcrumb projections now cross
the format module interface. Its action binding, fixed Tool capability, Quick
Access route labels and initial Query draft cross it as well. Generic Generator
controls/runtime and remaining-format page/state/navigation/I/O branches remain
shared; the independently selected Parquet Generator entry owns its option
defaults, fields, copy and cross-field validation, and the Parquet frontend owns
its bounded full-Outline projection. The default is still Parquet.
No runtime plugin loader or universal evidence DTO is introduced by the design.

## Accepted Format Worker redirect

The [request-and-display host decision map](https://github.com/prisena/prisena/issues/288)
redirects the earlier Format Plugin plan toward Worker-owned Sessions and
execution. [ADR-0139](../decisions/0139-track-format-worker-availability-independently.md)
accepts independent Worker Availability: ordinary host functions survive
Worker or inventory failure, lazy Workers start on first use, verified host
recognition survives process loss, and explicit recovery starts a fresh epoch
of the same selected artifact after cleanup. The per-worker verification,
Hello and shutdown-grace limits are 30, 5 and 2 seconds.

[ADR-0140](../decisions/0140-delegate-session-source-authority-to-format-workers.md)
keeps each Session's delegated location and Connection binding fixed while
the host resolves fresh credentials for every remote reading job. Workers
enforce scope, expiry and exact-revision/object-closure checks. Host closure
does not wait for Worker drain; Connection revocation requires confirmation of
the read fence and fails the Worker if confirmation is absent. Connections,
Credential vault and Workspace discovery stay in the host. Copied paths/credentials
are not retractable capabilities or an OS sandbox.

The exact Protobuf contract, inherited dual-lane gRPC transport, bounded Job
runtime and default Worker package seam are implemented, and the Application
Worker Cutover ([#322](https://github.com/prisena/prisena/issues/322),
[PR #344](https://github.com/prisena/prisena/pull/344), 2026-09-20) made this
redirect the application composition: `prisena-core` and the
Tauri package `prisena` carry no Cargo features,
`crates/prisena-core/src/host.rs` is the single Workbench host, the static
`compatibility-all` kernel, the `selected-worker` feature, every
`embeddedMigration` provider and every per-format Tauri command are gone, and
the one `prisena-default-worker` package is the only provider. The default
[build configuration](../../build-configs/default.json) selects Parquet Inspection,
public Query and Parquet Generate. [ADR-0148](../decisions-archive/0148-select-first-party-format-capabilities-at-build-time.md)
and [PR #355](https://github.com/prisena/prisena/pull/355) allow validated
subsets at build time while retaining one Worker and the featureless Host;
[PR #356](https://github.com/prisena/prisena/pull/356) prunes unselected
frontend format import roots. The broader direction is
consolidated in the
[native](FORMAT_PLUGIN_NATIVE_INTERFACE.md),
[startup](FORMAT_PLUGIN_STARTUP.md) and
[frontend](FORMAT_PLUGIN_FRONTEND_INTERFACE.md) interfaces. The dated
regression section below remains historical.

| Merged change | Verified scope | Remaining acceptance |
| --- | --- | --- |
| [#344](https://github.com/prisena/prisena/pull/344), cutover `cfc058d` | 760 Rust tests passed with 4 ignored; 1,849 frontend tests; both-target Host graph gate; dev-profile prepared `d4ab74e6…`, release-profile prepared `b7be43c7…` and application `9dc91173…` receipts; required-size light/dark/four-Alignment Browser Mock matrix; pinned Silo CI. The [rollback record](../research/application-worker-cutover-rollback-20260920.md) found 1,389 of 1,390 artifacts byte-identical, with `Assets.car` nondeterministic under unchanged input | Real native WKWebView and x86_64 application receipt unverified |
| [#355](https://github.com/prisena/prisena/pull/355), configurable build | Default and Paimon inspection-only `.app` builds and exact selected package/receipt verification; Worker/Host and frontend gates; its Silo black-box lane passed | A reduced build receipt proves its selected artifact, not an untested format/source combination |
| [#356](https://github.com/prisena/prisena/pull/356), frontend pruning | Rendered-module audit for Paimon-only Inspection and Generate bundles excludes unselected Delta/Hudi/Iceberg roots while retaining required child projections | Browser/bundle evidence does not replace native presentation acceptance |

Signed credential UX, notarized artifacts and distribution acceptance remain
separate and unverified. Browser Mock proves presentation only; the pinned Silo
lane proves the tested remote Worker path, not a native WKWebView workflow.

[ADR-0141](../decisions/0141-own-inspection-sessions-in-format-workers.md) places
Session identity, arena and publication inside the Worker. The host retains
Window-scoped handles, a bounded overview/current-page working set, SQL/UI
state and immutable delivered Run evidence. Failed File Tabs reopen explicitly
in their existing slots with fresh Session references; old Run provenance stays
unchanged. Default Workers enforce supported local Open/Session limits and
report their scope and use. The host owns no structure-resource audit or
cross-Worker admission ledger. The production Session model has eight possible
Default Format Worker adapters; a build compiles its selected public subset.

[ADR-0142](../decisions/0142-run-worker-operations-as-asynchronous-jobs.md) selects
private tonic/prost gRPC with Protobuf common messages and bounded private JSON.
Open, Query, Generate, Preview and Introspect have independent Job lifetimes;
retained projections stay zero-source-I/O. Each Worker schedules its own queue,
with one unfinished Query per Session, explicit cancel/drain, bounded result
receipt/expiry and safe submission retirement. The agreed capacities, deadlines
and result bounds are editable Settings defaults: Job snapshots stay frozen,
shared limits drain down after reductions and calls keep their starting
budgets. The production contract crate, host connector, Worker server, common
Job runtime and non-shipping lifecycle adapter pass focused gates; durable
Settings (#306) and product integration (#322) are implemented.

The in-memory Job defaults include four retained projections, 4,096 unretired
submission/fence identities and a 30-second staged-input expiry. Common poll
pages carry at most 256 Job IDs; progress phase text is bounded to 64 ASCII
bytes and failure code/subject text to 96 ASCII bytes. ADR-0142 owns these
defaults and distinguishes editable values from fixed wire-safety caps.
The Worker separately retains at most 4,096 lightweight post-retirement result
receipt reconciliation records; each expires after the fixed 35-second
transfer-plus-control allowance and carries no result bytes.

The transport fixes encoded control messages at 64 KiB and encoded
bulk messages at 256 KiB. One transferred object is at most 64 MiB and 4,096
chunks. Control and bulk admit at most 16 and 8 concurrent streams with 1 MiB
and 16 MiB aggregate buffer ceilings respectively; these parser and transport
bounds are contract identity, not editable Job Settings.

[ADR-0143](../decisions/0143-route-query-by-target-kind-and-capability.md) separates
one Inspection owner per target kind from Worker-qualified Query implementations.
The destination's current Query route uses the Session's owner and preserves
its exact binding; the host contains no execution engine or engine-specific
SQL/settings implementation. Independent Run engine provenance, declared native
evidence outcomes and registered engine settings/editor profiles keep results
interpretable without a Plan. Compute authority and named-source bindings are
reserved for a later external-engine effort. The common route, settings and
Run-envelope foundation plus a non-shipping DataFusion lifecycle adapter are
implemented by #310; the production format adapters, live frontend profiles
and the cutover landed with #322. DataFusion's workspace dependency policy
remains unchanged.

[ADR-0144](../decisions-archive/0144-build-one-default-format-worker-with-the-application.md)
fixes the package topology: the featureless `prisena-core`/Tauri host, one
`prisena-default-worker` executable and one frontend. ADR-0147 retires the
ORC/Hudi C++/JVM helper resources. ADR-0148 makes the eight possible
Inspection formats, public Query and six Rust writers a strict build-time
selection; private DataFusion and child-reader dependencies can remain when
their public entry is absent. A future engine needs a separate decision. The
Application Build Plan retains worktree-local cache separation, closed source
manifests, exact phase-labelled receipts/reports and atomic staging. The
cutover removed the former selection model, both cohort features,
`embeddedMigration` and per-format product
cutovers in one switch; ADR-0148 partially supersedes its fixed
full-composition rule with a new closed build configuration.
The package retains a validated internal adapter catalog; `all-formats` is an
inspection feature alias, and validated reduced compositions can be staged.

[ADR-0145](../decisions/0145-derive-frontend-capability-availability-from-live-worker-state.md)
replaces the immutable startup selection with a generated Frontend Format
Registry plus a native, bounded and revisioned Format Capability Directory.
Every realm subscribes before its authoritative read and derives Function
Callability from the selected Worker's checking/not-started/starting/ready/
failed/stopping state; source applicability remains separate. Revision events
carry invalidation only, consumers share one observable frontend module, and
native dispatch stays authoritative. A persistent Status Bar summary opens the
safe per-Worker recovery panel. Worker epoch loss preserves labelled last-
delivered File evidence and immutable Runs while making old Session references
uncallable. This design reached the application in
[PR #344](https://github.com/prisena/prisena/pull/344); selected frontend
registration and reduced bundle pruning followed in
[PR #355](https://github.com/prisena/prisena/pull/355) and
[PR #356](https://github.com/prisena/prisena/pull/356).

[ADR-0146](../decisions/0146-own-generation-publication-and-helpers-in-the-worker.md)
puts each Generation Attempt, typed writer, hidden
staging tree, complete validation, publication claim and cleanup inside the
Default Format Worker. The host delegates one picker/Root-authorized create-only
local child and retains one current Window Published Generation Binding after
result receipt. Finder Reveal and ordinary fresh Open use that binding and do
not require a live completed Job. Explicit Cancel enforces staging drain;
Window close requests background cancellation; published output is user-owned
and never deleted by result expiry/restart. Unknown publication after Worker
loss remains explicit. Issue #311 implements the common output authority,
Worker Job/staging/publication transaction, bounded result and current host
binding, plus a non-shipping eight-format fake-writer and one-shot-helper
proof. The production writers and frontend Generation route landed with the
cutover (#322); ADR-0147 retires the old ORC/Hudi helper route.

## Implemented baseline retained for regression

> [!WARNING]
> This section describes the static product and the pre-Job foundation
> behavior that ADR-0139 through ADR-0146 superseded and that the Application
> Worker Cutover (#322, 2026-09-20) removed from the source tree: the
> `compatibility-all` kernel, the `selected-worker` feature, `embeddedMigration`
> providers and per-format Tauri commands no longer exist. Use it to understand
> the behavior the Default Format Worker preserves and the history of existing
> tests, not to reintroduce host ports, candidate/accounting, static
> availability, selected builds or per-format cutovers. The three interface
> documents above are authoritative for new work.

[ADR-0133](../decisions-archive/0133-run-each-format-behind-a-supervised-worker-interface.md)
selects supervised worker processes and a host-controlled source, accounting
and publication interface. One worker may own one or more complete top-level
format cohorts; process grouping is a packaging choice. Its historical native
contract keeps complete
Query execution and static table-child implementations inside each worker.
Format implementations remained in the static kernel until the cutover moved
them into the Default Format Worker.

[ADR-0134](../decisions-archive/0134-select-format-native-functions-with-complete-open-capture.md)
adds the [format-native capability selection contract](FORMAT_PLUGIN_CAPABILITIES.md):
function-level native views and operations, complete required Open capture,
independent Generator and deterministic capability closure. ADR-0135 maps that
fine closure onto coarse native build groups and one complete frontend build.
Capability availability is separate from source evidence. Conditional native
production-format builds are not implemented yet.

[ADR-0135](../decisions-archive/0135-register-format-native-presentation-in-one-frontend.md)
keeps one Vite/React bundle and introduces the representative
`FormatFrontendModule` / `AdmittedFormatFunctions` seam for Parquet and Paimon.
One pure File-Route projection returns the function required by that native
route. Workbench Query reads the registered descriptor, while format-owned
helpers map Preview, Page Introspect, Quick Look and actions whose semantics
differ by format. Paimon owns its embedded Parquet/ORC/Avro presentation IDs
without consulting standalone file-format modules. The snapshot and projections
are immutable after admission. One React Provider supplies the realm-local
registry to routes, navigation, Tools and operation adapters. ADR-0136's
implemented baseline admits one fixed native
inventory before the main WebView, expose the same process-owned terminal to
main and detached Editor realms, and remove the implicit all-bundled fallback.
That inventory recorded the then-static Parquet/Paimon implementation as
`embeddedMigration`; the cutover removed every `embeddedMigration` provider,
schema and path. Paimon member identity preflight remains single-flight
and latest-intent guarded.

[ADR-0137](../decisions-archive/0137-build-selected-format-worker-cohorts.md) fixes the
build transition before that startup seam: an explicit Format Build
Selection resolves into coarse format × inspect/query/generate Worker Groups,
worktree-local host/worker cache cohorts, one exact Build Receipt and a
selected-only staged inventory. The [archived build contract](FORMAT_PLUGIN_BUILDS.md)
defines numeric cold/edit gates and the complete eight-format verification
matrix. #270 implements strict planning, cache roles, closed source manifests,
worktree-bound receipts, execution reports, selected ORC/Hudi helper staging,
atomic active-tree replacement, and a real admitted/reaped test worker. No
production format crossed this seam before the fixed Application Build Plan
replaced it.

#271 implemented the superseded PFO1 operation foundation. #303 and #304 remove
its frames, host ports/accounting, candidate commitment and permanent terminal
handles. The current non-shipping foundation uses the exact generated gRPC
contract and Worker-owned bounded Jobs described above.

#305 adds `prisena-default-worker` as one library and one native executable.
Its private adapter seam validates unique Inspection ownership, Function and
operation prerequisite graphs, exact private profile kinds/digests and the
complete public Function/operation production closure before Hello. One
canonical private-catalog digest binds all target, prerequisite and profile
identities into Request/Hello, and Session-bound calls must match the adapter
that published the Session. Eight isolated format features have
the accepted child closures, `all-formats` expands to exactly those features,
and the package graph reaches neither core, Tauri nor the host. The lifecycle
adapter remains non-shipping; the eight production adapters landed afterwards
and ship since the cutover.

#306 implements ADR-0142's Settings boundary. The strict document is schema v3
with lossless v1→v2→v3 and portable import migration, one optional `workerJobs`
section, write-default-unsets and all 20 typed settings in Opening & Resources.
One artifact-bound catalog supplies defaults, units and finite ranges to core,
host, Worker and frontend, including class/call scopes and cross-field
constraints. Native request acceptance mints a connection-independent token
with Worker Job plus Open/Evidence limits; each RPC freezes `nextCall`;
versioned `nextAdmission` updates block later dispatch until acknowledged and
drain reductions without canceling queued/running work or shrinking old result
reservations. Settings distinguish unresolved catalog, saved/pending policy and
the last applied revision without treating a durable commit as failed. The
non-shipping lifecycle matrix covers stale revisions, policy races and retained
results; the static product route was unchanged at that point.

#272 added the then mutually exclusive `selected-worker` composition for
`prisena-core` and the Tauri shell. Its Workbench stores Window-scoped
prepared submissions and Job/result handles behind generic submit, lookup,
retry, poll, cancel, fetch, receipt, retirement, projection and release
commands. Host-owned Workspace pagination/recognition and durable
settings/Connection/Keychain authority remain available. The common host records
Worker-minted Session references before result receipt and releases them on
discard; source delegation and production Session attachment followed later in
the chain. The cutover (#322) made that composition the only one:
`crates/prisena-core/src/host.rs` holds it without a feature, and
`format-host:check` (`scripts/check-host-graph.sh`) proves the featureless
host graph contains no format leaf/provider, DataFusion, Query, Generator,
capture, or worker runtime on both macOS targets.

#273 connects one verified operation catalog and inherited control/data socket
pair for each supervised worker before Ready. Commit binds a preallocated host
Session identity to the opaque worker subject. The selected process scheduler
then owns two Open slots, one Query/logical-Preview execution and one Generation
across Windows; cancel, delayed/lost acknowledgement, closed-owner completion,
worker loss, no-replace output and normal/forced teardown have a non-shipping
lifecycle-worker proof. The production format adapters followed in the Default
Format Worker.

[ADR-0138](../decisions-archive/0138-migrate-formats-through-selected-worker-cohorts.md)
and the [archived migration handoff](FORMAT_PLUGIN_MIGRATION.md) historically ordered:
four shared foundations, then Parquet, CSV, Avro, ORC, Paimon, Iceberg, Delta
and Hudi, followed by complete acceptance and Static Composition Retirement.
ADR-0144 replaced that sequence with one Application Worker Cutover, which
#322 performed on 2026-09-20; no Compatibility Cohort, Selected Worker Cohort
or in-process fallback exists in the source tree.

## Concurrent source Open requests

ADR-0117 implements two active source readers across the process. Each native
Window owns its request records, source grants, Tabs and Sessions; the shared
`open_scheduler` module owns FIFO tickets and two running-or-draining permits.
There are at most 32 pending requests per Window and 64 per process, with a
bounded cache of 64 terminal request records per Window. A native picker owns
no read permit. Requests become queued after their source authority is prepared,
and get a CaptureRuntime only after admission. Query start and Open dispatch
arbitrate at the same Window gate, while the process retains its one Query Run.
The two directions are not symmetric, and the asymmetry is deliberate: an Open
submitted while this Window runs a Query is **queued**, with `waitReason:
"query"`, and dispatches when the Query releases the gate; a Query started while
this Window has a running or draining reader is **refused** outright rather than
queued, because ADR-0117 introduces no Query queue. The renderer therefore
states that refusal itself — it disables Run from the same running-or-draining
condition and names the cause — since nothing arrives later to explain a button
that simply went dead, and the 250 ms poll can leave it live for one tick after
native has already begun refusing.

`open_requests` keeps source requests addressable before a capture exists.
`get_open_requests` returns one batch of matching snapshots for at most 32 ids;
an unregistered id is omitted, without failing unrelated items in the batch.
The frontend retains a pre-registration cancel intent and resends it when that
exact id appears. `cancel_open_request` distinguishes accepted, already requested,
too late and not registered. Existing single-attempt commands remain compatible
for narrower native consumers. No new command accepts a source path from the
WebView.

The Workspace reducer owns `openAttempts` by request id and one Opening Tab per
request. Success replaces only its matching Tab slot, preserving moves, order
and focus. Failure stays on that Tab; Retry replaces the same slot using a new
request id. A queued cancel removes the request after native acknowledges it;
a running cancel retains its permit until readers and workers drain. Closing a
Tab after publication won cancellation releases its new unreferenced Session.
Unrelated navigation, SQL draft edits, Tab movement and Session close remain
usable. Root selection retains separate discovery state.

The frontend batches progress at no more than 4 Hz for the entire Window. Queued
Tabs use a static waiting icon, queue position and waiting duration, with no
read counters. Active Tabs show the existing indeterminate loading presentation
and actual source-specific readings. Native policy/deadline freezes at dispatch,
so queue time consumes no capture deadline and a settings edit cannot make the
renderer display a different bound. Local bytes remain requested metadata bytes,
including in-flight allowances; only remote received bytes support the average
download calculation. No percentage, ETA or file-size denominator is inferred.

Native pickers and prepared Explorer/Open Latest/member sources hand safe display
names to their request before capture finishes. Prepared member grants retain
only the exact file witness rather than a parent arena. Remote native facade
paths reacquire fresh credentials after dispatch against the exact deferred
Connection/Mount binding, and compare the member witness before decoding. Existing
per-attempt budgets, process published-Session admission and shared transport/cache
bounds remain authoritative. Blocking workers retain their own capture permits
even if an awaiting future is abandoned. Window/app close stops admission,
cancels its requests and waits for drain.

The maintained native command facade uses prepared source grants. Low-level
injected-transport helpers remain available to tests with caller-supplied leases
and scopes; they do not authorize credential reuse in the native facade.
The local debug WKWebView smoke on 2026-09-08 exercised overlapping real Parquet
Opens, a third queued Tab, automatic advancement, queued cancellation, independent
close, picker dismissal and Window close during capture. Required-size light/dark
Browser Mock checks cover presentation only. This is development acceptance, not
remote distribution, signing or notarization acceptance.

## Offline generation module

`prisena-generator` owns TPC-H rows and six Rust format-native writer
implementations. A build selects each Generate capability independently from
the selected Inspection formats; ORC/Hudi writers and their non-Rust helpers
are retired. The Default Format Worker owns each accepted Generation Attempt,
its bounded Job, hidden staging tree, complete validation, no-replace
publication and cleanup. Window close and normal app quit revoke late
admission and drain active work. Recursive cleanup walks retained directory
handles and never reopens a substituted staging path.

The featureless Host delegates one create-only local output grant and keeps
the current Window Published Generation Binding after result receipt. Tauri
owns the picker, Finder Reveal and native lifecycle; the frontend controller
uses strict decoders and at most four sequential polls per second. It owns no
source truth or Inspection Session. Ordinary fresh Open of published output
still passes through the selected format's Worker-owned Open capability.

ADR-0092 adds the generation Tab, a Session-less Workbench Tab
kind. `generation/tab-opened` appends one Tab per job to the asked-for Pane
(or activates the existing one); `generation/tab-synced` replaces a Tab's
snapshot copy only while its held phase is still active, so an ended batch is
immutable Tab state. The Tab moves, splits and closes through the ordinary
Tab intents and releases nothing native. Pane bindings carry
`activeGeneration` beside `activeSession`, never both; `tabSessionId` and
`isSessionTab` are the seams every Session lookup narrows through. The page
asks the controller only for live-job operations (Cancel, Reveal, Open, New
batch) and offers none of them once the Window holds a later job.

ADR-0089 adds a typed `FormatOptions` value to requests and retained snapshots.
Each writer consumes its own settings; Delta and Iceberg have independent
nested Parquet options. Native range/combination/structural admission precedes
creation, and the accepted values remain immutable through progress/results.
ADR-0147 retires the old C++ ORC and JVM Hudi writers and their writer options.
Only selected Rust writers enter a built Worker and the Generator Activity's
format choices; each uses the same Worker-owned staging, cancellation/drain
and publication authority.

See [the complete generator contract](../DATA_GENERATOR.md) and ADR-0088, ADR-0089, ADR-0091 and ADR-0093
for profiles, publication, subprocess and dependency decisions. Generation does
not relax any read-only SQL, remote transport or opened-table interface.

- **Status:** Describes the accepted File/Run Tab Session Workspace in
  development build `0.1.0`; ADR-0045's frontend/Rust, production-build, and focused
  1280×720 Browser Mock gates pass, while the complete required-size matrix and
  native WKWebView acceptance remain pending. The Apache Paimon
  Table Format Target (ADR-0021 through ADR-0028) is likewise implemented
  behind the same automated gates. The 2026-08-04 native GUI sign-off predates
  the current Tab lifecycle and does not verify either newer UI slice.
  ADR-0031 accepts a second-stage Workbench presentation contract. Issue #77's
  role surfaces, neutral Pane/Tab framing, Codicons adapter, and typography
  floor, #78's bounded Command Center, and #79's shared structural navigation
  and named editor-frame flattening are implemented; #80 passed native
  acceptance on 2026-08-08. ADR-0034's later presentation-only Tool Dock
  Layout is implemented behind passing pure/frontend/browser gates; its
  separate native acceptance remains pending. ADR-0035 refines that production
  layout's region controls, fixed projections, Outline, Results placement,
  Plan Inspector placement, and Breadcrumb presentation. Its automated/build
  and required-size light/dark Browser Mock gates passed on 2026-08-08; native
  acceptance remains pending. ADR-0036 moves File-owned current-data rendering
  into Results, fixes named-region Grid placement and Explorer toggle, and
  adapts pinned Modern UI Tab/Tool header rules; its native acceptance remains
  pending. ADR-0040 supersedes the combined Results projection with mutually
  exclusive File Preview and immutable Run Result Tool Views; its 404 frontend
  tests, production build, and focused plus required-size light/dark Browser
  Mock gates passed 2026-08-11, while native acceptance remains pending.
  ADR-0041 adds one lazy bounded Page Detail operation and scope-specific
  structural Preview columns; its 423 frontend tests, 71 locked Rust workspace
  tests, build, formatting, Clippy, and focused Browser Mock gate passed on the
  same date, while native acceptance remains pending.
  ADR-0043 historically accepted a sixth physical-Page-only Physical entries Tool View and
  explicit-activation Page Detail loading. Its 435 frontend tests with 2,457
  assertions, 71 locked Rust workspace tests, production build, rustfmt,
  workspace all-target Clippy with warnings denied, and focused Browser Mock
  checks passed 2026-08-12. The complete required-size light/dark
  four-Panel-Alignment matrix and native acceptance remained pending when
  ADR-0044 superseded that Tool placement.
  ADR-0044 then historically migrated that sixth Tool View to typed Page
  Introspect and nested Stored payload Editor destinations and restored five
  fixed Tool identities.
  Its 438 frontend tests across 44 files with 2,472 `expect()` calls, 71 locked
  Rust workspace tests, production build, rustfmt, and workspace all-target Clippy with warnings
  denied passed. A focused 1280×720 DPR-1 Browser Mock smoke passed the
  Page/Introspect/Stored-payload path with zero application-console errors; the
  complete required-size light/dark four-Panel-Alignment matrix and native
  acceptance remain pending.
  ADR-0045 corrects the placement without changing native Page Detail: Page
  Detail expands inline on the ordinary Page after explicit Introspect,
  Physical entries is again a contextual Tool beside Preview, and Stored
  payload is the Page's direct child. Its 455 frontend tests across 47 files
  with 2,608 `expect()` calls, 71 locked Rust workspace tests, production
  frontend build, rustfmt check, and workspace all-target Clippy with warnings
  denied pass. A focused 1280×720
  Browser Mock passes the corrected route, placement, selection, focus,
  overflow, and clean-console checks. Complete required-size light/dark
  four-Panel-Alignment and native WKWebView acceptance remain pending;
  ADR-0044's focused Browser result is historical.
  ADR-0046 removes the Bottom Panel's fixed state-level height ceiling, keeps
  normal effective geometry within the current viewport behind a 35px Editor
  restore strip, and admits full-Workbench Maximize from every normal
  Alignment. Its 457 frontend tests across 47 files with 2,641 `expect()`
  calls, production frontend build, and focused 1280×720 Browser Mock
  interaction pass; the complete required-size matrix and native acceptance
  remain pending.
  ADR-0050 through ADR-0052's product-critical structural and admission slice
  is implemented in the working tree: every
  successful Open publishes a complete admitted Structure Snapshot, every
  format-native structure/account page performs zero later source I/O, one foreground
  Open Attempt owns progress/cancellation/drain, and a versioned policy admits
  the Session plus Retained Account atomically. The current gate passes the
  complete frontend and locked Rust workspace suites, the production build,
  rustfmt, and workspace all-target Clippy with warnings denied. Their ADR
  status sections retain the larger representation, cancellation, parallelism,
  settings, and diagnostic acceptance work; native WKWebView
  source-mutation/Open-lifecycle acceptance also remains pending.
- **Paimon Deep Inspection Phase 0/1:** The working tree implements Open Budget
  V2, Run Evidence V1, Physical Detail V1, Remote Read V2, exact namespaced
  capture and remote-closure accounting, the closed capability/coverage
  contracts, and one immutable Current Revision Account from Rust arena through
  strict frontend projection. The complete required-size Browser Mock matrix
  and real native WKWebView acceptance remain pending. History/Revision Change,
  an available same-pass Query Scan Account, and Physical Artifact Detail are
  not implemented; the query surface exposes only the accepted four-state
  availability contract and reports Paimon scans as
  `notImplemented/samePassObserverUnavailable` at the current dependency pin.
  The repeatable frontend/build and locked Rust formatting/test/Clippy gates
  pass; exact suite counts belong to the test runner rather than this
  architecture contract.
- **Static sibling table formats:** ADR-0082 through ADR-0086 add
  `prisena-iceberg`, `prisena-delta`, and `prisena-hudi` at the same closed
  Session seam. Local Open/Account paging/member drill-in/Query/Open Latest and
  the contained S3 adapters are implemented with separate Iceberg Bound
  Snapshot, Delta Bound Version, and Hudi Bound Instant arenas. Their strict
  frontend decoders and routes render through the Account Grid while retaining
  format-native labels and DTOs. The cross-format Browser Mock matrix and the
  exact pinned per-format Silo lane pass; neither substitutes for native UI
  evidence. A separate 2026-08-30 local debug-bundle native functional matrix
  exercised native pickers, revision pages, navigation, member Preview,
  Query/Run, Open Latest,
  focus, and Panel maximize/restore for all three. Computer Use capture still
  emits three pairs of Tauri-shell-level AppKit negative-geometry faults, and signed
  credential, signing/notarization, delivered-artifact, and shipping-exclusion
  acceptance remain open. The application is still under development and the supported release
  claim remains local-only.
- **Remote Paimon logical Preview:** ADR-0114 extends the same File-Tab Preview
  command to a remote Session's frozen object closure. Core owns the execution
  gate, before/after revision checks, fresh Live Read budget and typed summary
  or failure; the leaf shares complete ordered split reading and retained
  table/Partition/Bucket scope selection with local Preview. It creates no
  Run and the full remote response stays within the 2 MiB Preview bound.
- **Dated pre-cutover remote slice (2026-08-30), not release-accepted:** ADR-0053 through ADR-0056 and
  [`S3_REMOTE_READING.md`](../S3_REMOTE_READING.md) define application-wide
  Connection/settings authority, per-native-Window Workbenches, one concrete
  guarded S3 module, local/remote format adapters, and unchanged Session/query
  composition. The Tauri-composed settings/authority foundation owns bounded
  owner-only descriptor-relative fixed-child access, lifetime locking, explicit
  startup classification, and strict typed V1 Connection, Mount, and tombstone
  parsing/retention with field, identity, reference, and collection-limit
  validation. One cleanup-reconciliation mutation now exercises optimistic
  concurrency and atomic current-mirror commit. Explicit recovery keeps the
  backup's revision and quarantines an unreadable primary. Typed
  Connection/Mount/cleanup mutations use that same boundary. Connection
  Authority also implements the exact anonymous,
  environment-only, and named shared-static-profile Source boundary, fresh
  zeroizing Generations per Check/lease, revision-bound non-serializable
  leases, and process-local revocation/late-completion admission. The owner-
  Window AppKit handoff, device-local Keychain operations, safe Connection and
  discovery commands, caller-derived Window directory, guarded transport,
  complete remote Parquet Session path, and the contained remote Paimon,
  Iceberg, Delta, and Hudi vertical slices are composed. Remote Paimon uses a caller-owned
  Operator, frozen positive/negative object closure, retained Manifest plus
  Parquet/ORC/Avro child structure, and fresh-budget Query. The three sibling
  modules likewise receive only caller-owned revision-aware storage and retain
  their own positive/negative closures; core then owned leases, credentials,
  S3 body transport, and lifecycle. The cutover moved object-body reads and
  format Sessions to the Worker, as the current architecture below states.
  The local debug-bundle native functional matrix
  for the three formats passes; properly signed/entitled native credentials, broader
  provider/adversarial coverage, and delivered-artifact acceptance remain open.
- **Last updated:** 2026-08-30

This document defines the current runtime architecture and labels deferred
interfaces separately. The
File/Run Tab Session Workspace is implemented and has passing automated
evidence; ADR-0045 and ADR-0046 focused Browser Mock checks also pass, while
their complete-size matrix and native gates are still pending. Native
compilation and startup previously passed, and
real native file selection plus the pre-ADR-0018 GUI workflow received manual
acceptance on 2026-08-04. The current Tab lifecycle remains a distinct native
manual acceptance boundary.

## Accepted Connection and remote architecture — implemented, release acceptance pending

The final target ownership is specified in
[`S3_REMOTE_READING.md`](../S3_REMOTE_READING.md) and recorded by ADR-0053 through
ADR-0056. It adds no universal storage or plugin interface:

```text
Application Host
├── application_settings + ConnectionAuthority       application-wide
├── remote_discovery                                 S3 metadata only
└── Window Workbench                                 zero/one Root per Window
    └── opaque Session handles + delegated source authority
        └── one Default Format Worker
            ├── format-source adapters               contained object-body reads
            ├── format leaves                        exact arenas and providers
            └── prisena-query                        public only when selected
```

Connections and Mounted Root Specifications are application-wide. Runtime
Roots, Tabs, Sessions, Activity/draft/task/discovery state, and focus are
Window-owned. The invoking native Window establishes IPC ownership; the WebView
does not submit an authoritative Window ID. Selecting Connections replaces only
the Primary Sidebar Activity and creates no Editor Tab.

The Tauri-composed `connection_registry` owner mints native identities, exposes
safe sorted projections, admits document/Connection revisions, and performs
non-secret Connection/Mount mutations over `application_settings`. Its native
AppKit/vault adapter stages, reads and cleans exact static bindings without
sending credentials through the WebView. Vault-static and anonymous resolution
run only their selected source. Settings v4 retires old source kinds and mints
missing vault Bindings while preserving non-secret configuration. Non-serializable
Access Leases bind the exact Connection Revision and credential generation to
a registry-derived target; process-local gates reject revoked requests and
late completions. The caller-derived Window directory now owns an isolated
Workbench per native Window and enforces zero/one path ownership.

`prisena-core::remote_discovery` owns the Host's bounded bucket/region checks,
Mounted Root listing and format recognition, using its own signer but reading
no object body. The Default Format Worker's format-source adapters under
`crates/prisena-default-worker/src/` own contained object-body transport,
revision guards, retry/read accounting and bounded range/cache behavior under
the delegated source authority and Remote Read Budget Policy V2. Each table
adapter stages optional
observations transactionally, reserves its required final-freeze work, retains
an exact sorted positive/negative closure, and remeasures its namespaced keys,
revision guards, object-set owner, and one retained lease/binding without
charging credentials or the process cache to the Session. Paimon uses its
table-rooted Operator; Iceberg, Delta, and Hudi receive only their narrow
caller-owned revision-aware storage seam. None receives an Access Lease,
credential, bucket, endpoint, signer, catalog, or arbitrary object-key API.
`prisena-parquet` owns the asynchronous random-read interface used to capture a
complete remote structure arena and perform guarded live reads. The Worker
publishes its Session and registers the exact private provider for internal
or selected public DataFusion use; the Host retains only opaque handles and
bounded safe presentation, never a reader factory or raw `AmazonS3`.
Successful operations retain safe source/read summaries; remote-capable shell
failures use one bounded typed envelope. Open Latest reacquires a fresh
credential Generation through the source Session's exact retained Connection
Revision and Mount binding. Connections Activity, Bucket Discovery/manual
Mount, Root listing/activation, Preview/Page Detail/Query, contained remote
Paimon/Iceberg/Delta/Hudi, deterministic injected-transport integration, and
the compatible pinned Silo matrix are composed. The dated pre-cutover
three-format local debug-bundle WKWebView lifecycle passed functionally;
it is not the current cutover's native acceptance. Complete
provider/adversarial coverage,
signed/entitled native credentials, notarized artifact, and shipping-exclusion
acceptance remain pending. `prisena-query` remains
storage-agnostic, and
`src-tauri` remains a safe command/native-platform adapter. Secrets stay in the
AppKit/Security.framework boundary and opaque native leases.

Remote Open consumes ADR-0050 through ADR-0052: it must capture and atomically
publish the complete retained Structure Snapshot, while Preview, Page Detail,
query, and separate-target Open remain guarded Live Source Reads. The current
local product claim remains authoritative until the remaining
provider/adversarial, properly signed/entitled credential, artifact, and
shipping-exclusion release gates pass.

## Workbench presentation contract — implemented and natively accepted

[ADR-0031](../decisions/0031-adopt-the-vs-code-2026-workbench-direction.md)
locks the owner-reviewed Variant A target without changing reducer, adapter, or
native ownership. Issue #77 now implements the distinct Editor, Tool, and
Action roles, neutral resting Pane/Tab framing, exact Codicons adapter, and
visible-type floor. Issue #78 implements the bounded Command Center and title
actions. Issue #79 implements the single shared active-Tab Outline, Pane-local
typed Structural Quick Navigation, and explicit route-level editor-section
flattening without changing any reducer, adapter, native, or evidence owner.

The role and navigation baseline introduced here was:

```text
Workspace Shell backdrop
├── title / Activity / Status chrome
├── shared Tool surface
│   ├── Workspace Explorer (Root discovery only)
│   └── one collapsible Tab Outline (active Pane + active Tab projection)
└── recursive Split Tree
    └── Pane / Editor surface
        ├── Workbench Tab Group
        ├── Structural Breadcrumb + on-demand Structural Quick Navigation
        └── continuous evidence editor
```

Marks are a presentation contract of their own. ADR-0098 puts every
in-application Target, Structure and Storage mark under one versioned source
graph, `design/icon-system/`, which `scripts/semantic-marks/compile.ts`
validates against eighteen rules and compiles into `src/generated/semanticMarks.ts`
(the typed catalog and the target, structure and storage binding tables),
`src/generated/semanticMarks.css` (one derived colour token per Color Owner,
per theme), an audit and a specimen catalog; `bun run marks:check` fails on
drift. Format Adapters classify typed native facts into Semantic Mark IDs —
a target kind, a native structure kind, an exact codec or encoding token, and
the Data Type family (`prisena_model::DataTypeFamily`, serialised as
`physicalTypeFamily` / `logicalTypeFamily` on Parquet schema fields, Column
Chunks and Page Detail and as `typeFamily` on ORC, Avro and Paimon schema
nodes and fields and on preview and result columns) — and no presentation
module classifies a rendered string; the frontend decoder reads a family it
does not recognise as `other`. ADR-0032's single
`WorkbenchIcon` seam stays the way a caller asks for a mark by name, and
since ADR-0105 the names are the registry's own binding table
(`bindings/workbench.json`, emitted `as const`): 27 resolve to Target and
Structure drawings and 57 to `workbench.*` marks whose renditions are the
pinned Codicons, while `Glyphs.tsx`'s ten hand-drawn marks read their
authored renditions and named variants from the same catalog. Neither module
holds a table or a path; the visual contract test forbids a literal character
or a stray inline `<svg>` as a mark. `docs/SEMANTIC_MARK_SYSTEM.md` is the specification
and names what is decided but not wired.

Editor, Tool, and transient Action are semantic presentation roles, not new
domain modules. The required Tab Outline is a single contextual projection:
it follows the active Pane and active File/Run Tab and never becomes part of
Workspace Explorer's discovery model. ADR-0034 later supersedes only its fixed
placement beside Explorer; it preserves the single-projection contract.
Structural Quick Navigation is Pane-local and projects only typed, currently
valid Routes. Both entry points re-resolve current evidence before dispatching
the existing navigation action and own no Tab, Route, Session, Revision, Run,
evidence, scroll memory, or native lifetime.

The title now has a bounded Command Center over open Tabs, valid projected
Routes, and a fixed admitted action union. It adds no arbitrary-path or content
search, extensible command registry, history, configurable keybindings, native
command, or Workspace-state owner. Overview, Query, and Run Summary flatten
their generic route frames into a continuous Editor surface while tables,
CodeMirror/SQL, Raw Plan/evidence blocks, inline preview, notices, and repeated
physical entities remain Semantic Evidence Islands. Shared disclosure must
still hide without unmounting.

The presentation acceptance baseline is 13px primary Workbench text, 12px
body/evidence, at least 11px secondary copy, and 12px monospace evidence. A
resting Pane has no accent perimeter; accent is limited to focus, selection,
primary action, and drag/drop, while evidence and status colors remain
independent. Issue #80 verified 1440×920 and 1080×700 in light, dark, and
system modes on 2026-08-08. These role, navigation, and editor contracts remain
current beneath ADR-0034's movable Tool placement and ADR-0035's projection
refinements.

## Tool Dock Layout — ADR-0045/ADR-0046 focused browser passed; full matrix/native pending

[ADR-0034](../decisions/0034-adopt-a-presentation-only-tool-dock-layout.md)
accepts the later Docking Workbench Variant A; it is not ADR-0031's earlier
Variant A and does not rewrite that implementation or its native acceptance.
The current projection is:

```text
Workspace Shell backdrop
├── Activity Bar / title / Status chrome
├── Primary Sidebar
│   └── stacked fixed Tool Views (Explorer by default)
├── Editor Part
│   └── existing recursive File/Run Editor Split Tree
├── Secondary Sidebar
│   └── stacked fixed Tool Views (active-Tab Outline by default)
└── Bottom Panel
    └── contextual fixed Tool Views
        ├── File Tab → Evidence + Preview; matching Parquet Page or ORC Stream Detail adds Physical entries
        └── Run Tab → Run Result only
```

Merely selecting an exact physical Page or ORC Stream changes no Tool
availability. Explicit Introspect keeps that subject's Route, expands
structural Detail inline, and admits the matching discriminated Physical
entries variant. Stored payload is the Page/Stream's direct typed child.

The **Tool Dock Layout** is a pure presentation module with one closed
transition interface for fixed-View move/reorder/reveal/toggle/collapse, region
toggle/resize, Panel move/alignment/maximize/restore, responsive projection, and
reset. It owns placement, order, visibility, collapse/active state, requested
dimensions, effective responsive dimensions, and transient maximize occlusion
only. The existing Workspace reducer remains the sole
owner of File/Run Tabs, Panes, recursive Split Tree, Routes, Sessions, Runs,
evidence, and native lifetime. Tool View drag therefore uses a separate adapter
and payload namespace from `WorkspaceTabDnd`; documents can never be dropped
into Tool regions and Tool Views can never create Editor Groups.

ADR-0045's implemented closed set admits six Tool Views: discovery-only
Workspace Explorer, the one shared active-Tab Outline, File-only Evidence and
Preview, contextual Physical entries, and Run-only Run Result. Evidence may project exact typed facts already
present in the active File Tab/Session/Route bindings, but it creates no
evidence and synthesizes no log, history, timestamp, filesystem observation,
query Results, or native status. Preview projects the File Tab's one
replaceable route-local slot and never falls back to Latest Run. Physical
entries projects matching decoded Page Detail positions after explicit
Introspect and never occupies Preview's logical-row slot. Run Result
projects only the active Run Tab's immutable `QueryResult`. Reveal keeps a View
in its current region and exposes/expands/selects it. Sidebars stack assigned
Views; Bottom Panel tabs only the Views available for the active Tab. Reset
stores Explorer, Outline, and Evidence + Preview + Run Result in Primary,
Secondary, and Bottom order respectively, then restores default in-memory
visibility, collapse/active state, and sizes; contextual projection selects
Evidence for File and Run Result for Run without deleting unavailable Views'
placement.

Panel Alignment is part of that same pure layout state, not a React- or
Workspace-owned flag. For a bottom-positioned Panel, Left spans Primary plus
Editor, Center spans Editor only, Right spans Editor plus Secondary, and
Justify spans all three while the Activity Bar remains full-height. Reset keeps
Prisena's previously accepted Justify geometry. Selecting an Alignment while
the Panel is side-positioned atomically returns it to the bottom and preserves
the existing remembered cross-axis size. `WorkbenchLayoutControls` is only the
titlebar adapter over this closed transition interface; Editor Tab split/move
actions remain Pane-local.

[ADR-0046](../decisions/0046-let-the-bottom-panel-use-the-viewport.md) makes those
four spans normal-mode footprints only. A bottom-positioned Panel may remember
any finite requested height without a fixed state-level maximum. Its effective
normal height is clamped to the current viewport and retains a 35px Editor
restore strip; the pointer, keyboard, and ARIA separator edges use that same
finite projection. For Workbench viewport height `H`, the accepted 59px chrome
and inset, 6px sash, and restore strip make the effective normal maximum
`H - 100px`. Explicit Maximize is available from every Alignment and
temporarily ignores the normal footprint. It occludes the Activity rail,
Primary Sidebar, Secondary Sidebar, and Editor across the Workbench content
surface at `H - 59px` while leaving App Chrome and Status Bar visible. Requested visibility,
sizes, Tool placement, active Tool, and Alignment remain intact for Restore.
This deliberately differs from Code-OSS 1.132's Center-only top/bottom
maximize gate.

The accepted geometry follows the pinned Code-OSS Modern UI roles through
Prisena tokens: backdrop-aligned shell chrome with a role-specific titlebar
tone, rounded floating Parts, compact neutral headers, tight gaps, neutral
borders, and three-dot resize sashes.
The central Editor Part carries a neutral 1px border, matching upstream's
`editorBorder.css`; it is not an active-Pane, accent, or focus perimeter.
[ADR-0037](../decisions/0037-move-the-panel-and-editor-groups-by-drag.md) corrects
the earlier ADR-0034 note that described this border as a deviation. The
decision adds no layout persistence, native command or capability,
PTY/Terminal, extension registry, detached window, telemetry, or Code-OSS
Workbench service graph.

Part metrics come from the same pin and live as tokens rather than literals:
`--titlebar-height` 35px, `--statusbar-height` 22px, `--activitybar-width` 36px
with a centred 32px square selection, and a three-step corner ramp of
`--radius-control` 4px, `--radius-inner` 6px, and `--radius-outer` 8px.

The ADR-0034 pure transition tests, complete frontend suite/build, and 1440×920 /
1080×700 light/dark Browser Mock geometry and interaction checks passed on
2026-08-08. Native acceptance remains pending until the separate macOS
WKWebView checklist in [Local Acceptance](../LOCAL_ACCEPTANCE.md)
is completed; Browser evidence does not stand in for title-drag, real pointer,
or Session/native lifecycle evidence. ADR-0035's separate automated/build and
1440×920 / 1080×700 light/dark Browser Mock gates also passed on 2026-08-08;
its native gate remains pending.

ADR-0046's final frontend gate passes 457 tests across 47 files with 2,641
`expect()` calls and the production frontend build. Its focused 1280×720 DPR-1
Browser Mock interaction drags the Bottom Panel from 220px to 620px, leaves a
35px Editor restore strip, maximizes the Panel to 661px inside the 663px
Workbench content row, restores 220px, and reports zero application-console
errors. The complete required-size light/dark four-Alignment matrix and native
WKWebView/macOS acceptance remain pending.

### ADR-0035 region and projection refinements

[ADR-0035](../decisions/0035-refine-tool-regions-and-active-context-projections.md)
partially supersedes ADR-0034 without widening the Tool Dock Layout's ownership
boundary:

- a title control toggles only its named Primary, Secondary, or Bottom region;
  an explicitly visible region with no assigned Views remains mounted as a
  labelled Tool-drop target, while responsive suppression remains a reversible
  projection over the user's requested state;
- Activity Bar admits only Workspace Explorer. Outline, Evidence, Preview, and
  Run Result are selected or moved through region controls and Tool headers,
  menus, drag, and keyboard actions;
- `projectInspectionOutline` supplies the shared Outline's complete bounded
  structural address tree. Disclosure is local and collapsed by default;
  descendant evidence loads lazily through existing typed actions, and large
  direct-child sets remain bounded by range projection. The narrower Command
  Center and Structural Quick Navigation continue to use their current-trace
  projection;
- Column paths are schema-scoped structural labels accumulated through bounded
  projections of the current Parquet subject's already-retained native arena.
  The Outline projection lane cannot replace the Editor Route's richer Column
  Chunk window, and one resolver supplies Outline, Quick Navigation, and
  Breadcrumb labels for both standalone Parquet and Paimon child subjects;
- the Plan editor publishes only transient Tab/Run, mode, Artifact, Projection
  node, and representation IDs. Shared Outline resolves those IDs against the
  active Run Tab's immutable Plan evidence before rendering the single selected
  operator Inspector; Raw and Phase Pair publish no single-node Inspector.

### ADR-0040 contextual Preview and Run Result

[ADR-0040](../decisions/0040-split-preview-and-run-result-tool-views.md)
partially supersedes ADR-0035/0036's single combined Results Tool without
widening either Tool Dock or Workspace ownership:

- `projectActiveTabTools` in
  `src/components/workbench/activeTabTools.ts` converts the active Tab
  discriminator into a closed presentation projection. A File Tab supplies
  `availableViews` for Evidence and Preview plus that File Tab's Preview state;
  a Run Tab supplies only Run Result plus that Tab's immutable `QueryResult`;
  no active Tab supplies no contextual Bottom-Panel View;
- `projectWorkbenchLayout(state, viewport, availableViewIds)` performs generic
  contextual filtering and resolves an effective active View. It knows neither
  File nor Run semantics, mutates no remembered placement/order, and owns no
  Preview or Results evidence;
- `PreviewToolView` renders the File Tab's single replacement slot. A new
  accepted structural-scope request or page replaces the displayed slot,
  dismissal exposes its honest empty state, and no path falls back to Latest
  Run; and
- `RunResultToolView` renders only the active Run Tab's exact immutable
  Results. The typed Run Results Route remains temporarily as a compatibility
  reveal bridge to this Tool and renders no duplicate table in Editor.

Starting a Preview request reveals Preview in its remembered region and the
same slot then advances from loading to its terminal state. A successful query
still creates a new immutable Run Tab; activating it makes Run Result the
only contextual Tool View. The availability projection changes no native
command, request limit, Session lifetime, Latest Run pointer, or evidence
owner. The 404-test frontend gate, production build, and focused plus
required-size light/dark Browser Mock gates passed 2026-08-11. Browser
reacceptance covered 1440x920 and 1080x700, mutually exclusive File/Run
projections, all four Panel Alignment footprints, an adjustable Preview rail,
distinct context/data cards, a stacked narrow-side fallback, Pane-local split
ownership, honest structural provenance, no page-level overflow, and no new
console warnings/errors after the final reload. Native WKWebView acceptance
remains pending. ADR-0035/0036 passes are historical baseline evidence only.

### ADR-0043 historical Physical entries Tool View

[ADR-0043](../decisions-archive/0043-separate-physical-entries-from-preview.md)
supersedes ADR-0042's nested Data rows/Physical entries mode without changing
Preview or Page Detail ownership:

- `projectActiveTabTools` admits Physical entries only when the active File
  Route resolves to one exact physical Parquet Page, including a nested Paimon
  data-file subject already gated by its walk-minted File Reference;
- selecting that Route performs no Page Detail I/O and does not change the
  effective active Tool. The first explicit activation of Physical entries
  dispatches the existing bounded Page Detail request and shows loading in that
  View;
- Preview continues to project only the File Tab's one replaceable logical-row
  slot. Physical entries projects only matching Page Detail decoded positions,
  and route subject/ordinal guards prevent stale evidence from crossing Pages;
- Preview and Physical entries share one presentation-only current-application
  preference for metadata-rail visibility and width. It defaults visible and
  is neither persisted nor owned by Tool Dock, Workspace, Tab, Session,
  Preview, Page Detail, or evidence state; and
- the Page Overview may render the already-retained 64-byte payload prefix in a
  local read-only Hex + ASCII sample viewer with Page-payload-relative sample
  offsets and selected-byte forms. This transformation performs no native read
  and creates no Route, Tab, or Tool View.

This accepted delta adds no native command. A complete-Page viewer remains
deferred behind a separate bounded native interface addressed by Session,
optional walk-minted File Reference, structural Page ordinals, and an opaque
continuation cursor. The WebView may never provide a file offset or byte range.
The implementation passed 435 frontend tests with 2,457 assertions, 71 locked
Rust workspace tests, the production build, rustfmt, workspace all-target
Clippy with warnings denied, and focused Browser Mock checks on 2026-08-12.
Those focused checks cover Page-only admission, activation-only loading, the
shared metadata rail, bounded stored-payload sample inspection, Run-only Run
Result, and no horizontal overflow at 1440x920 light and 1080x700 dark. The
complete required-size light/dark four-Panel-Alignment matrix and native
WKWebView verification remained pending when ADR-0044 superseded that Tool
placement; ADR-0040/0041's dated passes remain their historical baselines.

### ADR-0044 historical Page Introspect Editor route

[ADR-0044](../decisions-archive/0044-move-page-introspection-into-the-editor.md)
supersedes ADR-0043's placement without changing Preview ownership, the native
Page Detail command, its budgets, or its structural identity:

```text
File Tab
├── File structure
│   └── physical Page
│       ├── Overview (default; no Page Detail I/O)
│       │   ├── Preview data → logical Preview slot + Preview Tool
│       │   └── Introspect → typed Editor child + explicit Page Detail load
│       └── Introspect
│           ├── Page/header and stored-payload evidence
│           ├── stream-level encoded layout
│           ├── decoded physical positions
│           └── Stored payload (typed Editor child; retained 64 B; no I/O)
└── Query

Tool Dock Layout
├── Workspace Explorer
├── active-Tab Outline
├── Evidence
├── Preview
└── Run Result
```

The implemented transition contract is explicit:

- Page Overview and Introspect are typed destinations at the exact structural
  Page address. Stored payload is a second typed Editor depth beneath
  Introspect. All three carry Session, optional File Reference subject,
  Revision, Row Group, Column Chunk, and physical Page ordinal, but none is a
  native Structure Node or another Tab. Breadcrumb renders
  `Page > Introspect > Stored payload`, and Outline projects the same ancestry;
- selecting or rendering Page Overview performs no Page Detail I/O. The user
  entering Introspect is the admission point for the existing bounded request;
  rendering the Introspect component is not. Matching retained evidence may be
  reused, while idle/error Retry remains an explicit second admission point;
- Preview data and Introspect are peer Page actions. Preview data mutates only
  the File Tab's logical-row Preview slot and reveals Preview; Introspect mutates
  only the Editor route and Page Detail lifecycle;
- Tool Dock returns to ADR-0040's five fixed identities. Physical entries has no
  placement, active/collapsed state, drag payload, availability projection, or
  shared metadata-rail preference. Preview retains its own data-frame rail;
- encoded stream facts are shown once per definition-level,
  repetition-level, or value stream/section. Decoded-position rows may report
  levels, value consumption, and decoded value, but never an inferred encoded
  byte offset or span; and
- the 64-byte on-disk prefix viewer occupies the full typed Stored payload
  Editor child. It reuses matching retained Page Detail, issues no native
  request, does not inspect codec-decoded section samples, and returns to
  Introspect with focus restored to its invoking control on Back.

This migration adds no command, native read, payload budget, persistence,
evidence owner, or complete-Page interface. It passes 438 frontend tests across
44 files with 2,472 `expect()` calls, 71 locked Rust workspace tests, the
production build, rustfmt, and workspace all-target Clippy with warnings denied. A focused
1280×720 DPR-1 Browser Mock smoke passes the Page/Introspect/Stored-payload
path, focus restoration, semantic tones, bounded header layout, and zero-error
application console. The complete required-size light/dark four-Panel-Alignment
matrix and native WKWebView acceptance remain pending; the six-View ADR-0043
description above is historical only.

### ADR-0045 inline Page Detail and contextual Physical entries — focused browser passed; full matrix/native pending

[ADR-0045](../decisions/0045-keep-page-detail-inline-and-restore-physical-entries.md)
supersedes ADR-0044's presentation placement while preserving its explicit
load admission, evidence budgets, structural subject identity, stream-level
provenance, and retained-byte boundary:

```text
File Tab
├── File structure
│   └── physical Page (ordinary Route)
│       ├── Preview data → logical Preview slot + Preview Tool
│       ├── Introspect → explicit Page Detail load; Route unchanged
│       ├── inline Page Detail → header / storage / encoded-stream layout
│       └── Stored payload → direct typed child; retained 64 B; no I/O
└── Query

Tool Dock Layout
├── Workspace Explorer
├── active-Tab Outline
├── Evidence
├── Preview
├── Physical entries → matching decoded Page Detail positions
└── Run Result
```

The current transition and presentation contracts are:

- selecting, restoring, rendering, previewing, or projecting a physical Page
  performs no Page Detail I/O. The explicit Introspect command on that Page, or
  Retry after terminal failure, is the only load admission. Introspect creates
  no Route, Breadcrumb segment, Outline node, or Tab;
- matching loading, unavailable, failed, and available structural Page Detail
  expands inline beneath the Page summary. The inline evidence includes header,
  storage, compression, retained sample, and stream layout, but deliberately
  excludes the decoded physical-position table;
- matching Page Detail conditionally admits Physical entries immediately after
  Preview in Tool order. The Tool projects decoded positions only and never
  replaces or mutates the File Tab's logical Preview slot. Page selection alone
  neither admits nor focuses it;
- Preview and Physical entries share ephemeral, default-visible File-data
  presentation preferences for metadata-rail visibility and requested width
  and for table metadata-column visibility. In the Bottom Panel, each Preview
  or Physical entries tab shows a Metadata restore icon and divider only while
  the rail is hidden. With the rail expanded, the action slot disappears and
  the tab contracts to its label without reserving blank space. The label and
  restore action are sibling buttons; the restore has an accessible name/title.
  Tab width follows visible content while switching active Tools changes only
  selection styling. Clicking restore also reveals its Tool. A stacked Sidebar keeps
  restore in its matching View header. Hiding from the rail focuses restore;
  showing focuses Metadata columns on the next animation frame. Sidebar headers
  at or below 320px suppress only the restore label, preserving its icon and accessible name.
  Toggling metadata columns happens inside the visible rail and changes only
  the structural/provenance columns in the table; it retains the rail and its
  separator. These preferences are presentation state, not Tool Dock,
  Workspace, Tab, Preview, Page Detail, native Session, or evidence state;
- Stored payload is the sole typed child directly beneath Page. Breadcrumb and
  Outline render `Page > Stored payload`; the viewer reuses the matching
  retained 64-byte on-disk sample, issues no native request, and returns focus
  to the invoking control in inline Page Detail; and
- encoded provenance stays stream- or payload-section-level. Physical-entry
  rows may show position, levels, physical-value consumption, and decoded value
  but never an inferred per-entry encoded byte offset or span.

The migration adds no native command, read authority, payload budget,
persistence, or evidence owner. Its working-tree gate passes 455 frontend tests
across 47 files with 2,608 `expect()` calls, 71 locked Rust workspace tests, the
production frontend build, rustfmt check, and workspace all-target Clippy with
warnings denied. A focused
1280×720 Browser Mock passes: Breadcrumb stays on Page after Introspect; Detail
expands beneath the Page summary; Bottom tabs are Evidence, Preview, and active
Physical entries; the Editor has zero decoded tables and the Tool has one;
Physical entries shows a bounded loading state, uses a vertical colored scope
hierarchy, locates value provenance in the metadata rail, and keeps encoded
source summaries compact with full detail in hover titles; Preview and
Physical entries switch independently and share rail visibility, requested
width, and table metadata-column visibility. With the rail hidden, its restore
control was historically the Bottom Panel's leading accessory (`x = 51`)
before the Tool tablist (`x = 166`), which contained no ordinary buttons. Moving the
Tool to a Sidebar keeps restore in that stacked View header; Hide focuses the
replacement restore, Show focuses the rail's Metadata columns control, and a
header at or below 320px uses an icon-only restore without losing its accessible
name or title. The owner's 2026-09-11 tab redesign supersedes that leading
accessory placement with the per-Tool restore action described above. In a Column
Chunk Preview, turning metadata columns off removes Physical Page, Column Chunk
row offset, and Page row offset while retaining the data column, metadata rail,
and separator. Dismissing Physical entries preserves the Page Route and
logical Preview; Stored payload is the
Page's direct child while Tool selection persists; Back returns to Page and
restores **Inspect bytes** focus; horizontal body overflow and console errors
are both zero. Complete required-size light/dark four-Panel-Alignment and
native WKWebView acceptance remain pending. ADR-0044's focused browser evidence
does not accept this corrected placement.

The 2026-09-11 tab refinement removes an empty leading accessory whose flex
gap shifted both tabs by 4px when Preview became active. Browser Mock checks
at 1440×920 and 1080×700 in light and dark appearance confirm identical tab
rectangles across selection, hide, and restore, keyboard activation and focus
handoff, no document overflow, and no console warnings/errors. The frontend
build and 71 focused tests pass. The wider frontend run passes 1,608 tests;
the icon suite's Xcode service access fails in the sandbox and all six icon
tests pass when rerun outside it. The same-size light/dark checks, build, and
71 focused tests pass again after the owner's follow-up makes the icon visible
only while Metadata is collapsed. The final content-sized refinement removes
the placeholder: Preview measures 89.54px without restore and 116.54px with it,
and returns to its original width after restoration. Both sizes and appearances
pass again; switching selected Tools preserves geometry, keyboard restoration
returns focus to Metadata columns, and the build plus 71 focused tests pass.
This is presentation evidence only.

### ADR-0037 movable Panel and group drag

ADR-0119 additionally lets a Tab leave its native window. The Workspace reducer
retains the Tab, its Session and every pending request; `editorWindows` owns a
separate Split Tree and active Pane for each auxiliary presentation. Window
projections select those Panes without copying evidence. The exact opener/child
handshake admits the move only when the child is ready. Source I/O and query
actions remain closures owned by the original Workbench; the child mounts its
own document, UI, Outline and contextual Tool Dock. The Dock's viewport declares
whether an Activity rail exists so auxiliary geometry spends no phantom rail
width. Closing an Editor Window merges its Tabs back; closing the Workspace
owner closes all of its children. No Session-transfer IPC or Root duplication
is involved. See [ADR-0119](../decisions/0119-detach-tabs-into-workspace-owned-editor-windows.md).

ADR-0120 gives the linked WebKit configuration a fresh user-content controller
before Wry initializes the child, preserving the supplied configuration and
opener while separating script/message-handler lifetimes. Registered URL-scheme
handlers cannot be replaced and remain inherited. That isolation is what
attributes the child's own `invoke` to the child; the visible AppKit title bar
this record introduced for native movement is replaced by ADR-0126 below with
the Workspace window's fused chrome. The native application appearance follows the
committed application setting on startup and mutation, including later windows.
See [ADR-0120](../decisions/0120-use-native-title-bars-for-editor-windows.md).

ADR-0121 makes those windows agree about where work goes. Window focus is an
explicit reducer action, so `activePaneId` follows the focused window and a new
Tab opens in the active Pane of the window that asked for it. Because every
action runs in the owner's realm, an Editor Window's Open also names its own
native window label, and the eight picker commands present their sheet there
when the shell recognises that label as a child of the caller. The tear-off
contract carries only the pointer's screen position; the Editor Window host
hit-tests it against the owner's and every connected child's outer rectangle, so
a drop inside an existing window moves the Tab into it and a drop on the source
window is a no-op, with a new window reserved for a point beyond all of them.
The same move is a per-Tab command, while returning the whole group belongs to
the Tab strip's menu. The Tool Dock projection now separates a View this window
lacks from one the active Tab lacks: the first makes its Region unavailable, so
no control — including Reset Layout — can open an empty Explorer Region in an
Editor Window, while the second keeps the Region as an explicit drop
destination. One `workspace`/`editor` role descriptor replaces the scattered
auxiliary-window branches. The Workspace owner runs the single generation
controller and passes it down, and publishes to each child through that child's
own identity-preserving Pane projector, with unchanged snapshots skipped.
See [ADR-0121](../decisions/0121-open-new-tabs-in-the-focused-window-and-move-tabs-between-existing-ones.md).

ADR-0122 corrects the shell lifecycle that carries those windows. Because the
configured `main` Window is declared with `"create": false` so the popup
handshake can be attached to its builder, one setup hook — the only one Tauri
keeps — now creates it on every platform, with the macOS Connection registry
install as a gated statement inside it. The fixed `prisena-editor-` label
namespace becomes one shared constant, and the extractor that derives a
Workbench from the invoking Window refuses it, so a child never materialises an
empty Workbench of its own. The Editor Window registry keeps a named
`forget_editor_window` for the child side beside `close_editor_windows` for the
owner side. Its 2026-09-10 follow-up makes that extractor the only way any
command reaches a Workbench — the get-or-create lookup that took a Window is
gone, and the one that takes a label is Workspace-owner-only — gives the
non-macOS build a counterpart Connection registry so the registered command
surface no longer depends on the platform, and lets a native Open picker be
presented on the caller's own registered Editor Window.
See [ADR-0122](../decisions/0122-create-the-main-window-once-and-deny-editor-windows-a-workbench.md).

ADR-0124 replaces the AppKit parent relationship introduced by ADR-0123 with
independently managed native windows. `native_window_management` configures
normal macOS windows with separate movement, minimization, fullscreen and
tiling eligibility, native Window-menu membership and no automatic OS tab
grouping. `WorkspaceWindowPlatform` separates native geometry/focus/close and
targeted lifecycle events from the retained frontend host. The directory
continues to own Workspace membership and close-after-drain behavior without
coupling window frames or Spaces. Source placement is checked across every
asynchronous move, and the same admitted pointer is used for destination
selection and creation. Application menu events are scoped to the focused
native window and its logical owner. See
[ADR-0124](../decisions/0124-manage-workspace-editor-windows-as-independent-native-windows.md)
for the VS Code 1.136.2 source comparison and current native acceptance.

ADR-0125 states what that presentation looks like when a Tab is dragged out.
A Tab drag never slides back. The shell adds five drag-source methods to Wry's
live WKWebView subclass once — `draggingSession:movedToPoint:`,
`draggingSession:willBeginAtPoint:`, overrides of
`beginDraggingSessionWithItems:event:source:` and `…:gesture:source:` that
forward to the installed class's superclass and then decide on the session it
returns, and an override of the deprecated
`dragImage:at:offset:event:pasteboard:source:slideBack:`. That last one is the
entry the shipping WebKit actually uses: `WebViewImpl::startDrag` begins a
session with items only for a promised attachment and calls the legacy `NSView`
method with `YES` for every other page drag, which takes the slide-back as an
argument AppKit never asks the source about — so the override forwards every
argument unchanged except that one, which becomes false unless the supplied
pasteboard advertises content and is never raised from a caller's own false.
Every one of the five withholds AppKit's slide-back — through
`animatesToStartingPositionsOnCancelOrFail` at the four session hooks and
through the argument at the legacy one — for a drag whose pasteboard declares
none of AppKit's content types, which is what a Tab drag is, and leaves a
content drag alone. There is no geometry gate: during a drag AppKit's own
drag-image window is an application window under the pointer, so where the
release lands is the *host's* decision from projected geometry and never the
shell's. At the two begin overrides WebKit's pasteboard still holds only the
placeholder item it hands the dragging-item initializer, so `movedToPoint:` —
which re-reads the pasteboard after WebKit has restored its own types — is what
hands a real content drag its slide-back back. Whichever moment AppKit samples
the flag, the ghost ends where it was let go instead of sliding home before
`dragend` fires. `prepare_independent_window` states
`NSWindowAnimationBehavior::DocumentWindow` on both Workspace and Editor
Windows, and `present_editor_window` remains the only path that shows one. The
window is revealed at admission, not at render: the host applies the detach and
*immediately* requests `present`, so the window is ordered front bare while the
owner's render, the publication and the child's render fill it — upstream opens
its auxiliary window first for the same reason. `didRender` only acknowledges
that the Tab arrived and stops the watchdog, which now takes away a window that
was revealed but never filled. The gesture lease records the grab offset the
drag image already hangs from together with the Tab element's own measured size,
`moveTabAtNativePointer` and the host carry both to `present`, and the native
adapter sends them as one strict `tabOffset: { x, y, width, height }` argument
beside `screenPoint`; placement then puts the new window's first Tab at
`pointer − grab`, using the Tab strip's measured offsets inside an Editor Window
document, still clamped to the destination display. The reveal then grows out of
that Tab: the window is ordered front at the band the released Tab occupied —
the same top-left, the strip's padding either side of the Tab and the title bar,
toolbar and list padding around it — with its animation behaviour suspended, and
an `NSAnimationContext` group animates it into the prepared frame in 180 ms
before restoring `DocumentWindow`. A programmatic frame is not bounded by the
window's minimum size, which the window harness proves on a real window. Without
a grab — the Tab menu, the Browser Mock — the reveal stays the plain
document-window materialisation. The child learns
from the host that its window is on screen and only then starts the 400 ms
after which a wait is worth explaining, so a window nobody can see never
explains anything. The host records silent `prisena/editorWindow/*` marks and
measures in the owner's realm the way upstream marks `code/auxiliaryWindow/*`,
and a debug build started with `PRISENA_TRACE_TEAR_OFF` set prints one stderr
line from each hook and each reveal. See
[ADR-0125](../decisions/0125-reveal-a-torn-off-editor-window-under-the-released-tab.md).

ADR-0126 makes the two windows look the same. An Editor Window is built with the
three chrome properties the Workspace window already uses — `TitleBarStyle::Overlay`,
`hidden_title(true)` and traffic lights at `(14, 17)` — so it wears one fused
35-point row instead of AppKit's title bar above a separate toolbar, and the
active Tab still names it for the Window menu through
`on_document_title_changed`. `windowCapabilities` no longer describes a title
bar: the `nativeTitlebar` capability, the prop that carried it and the
`is-native-toolbar` rules are gone rather than set false, and both roles render
the same `AppChrome` with its leading column, traffic-light spacer and the press
that moves the window. ADR-0127 settles which window that is. Tauri carries
every `invoke` over the `ipc://localhost/<command>` scheme, whose handler is
registered per WebView, and WebKit refuses to replace a popup's inherited
URL-scheme handler, so an Editor Window's `invoke` arrives as its opener and
anything window-scoped it asks for has to carry an explicit label. The chrome's
drag does exactly that: a primary, single press on the row itself invokes
`plugin:window|start_dragging` with the label the per-WebView bootstrap gave
this document, and no drag region is rendered at all. So
`core:window:allow-start-dragging` stays on the Workspace capability alone,
where the invoking window always is, and the editor capability holds
`core:default` and nothing more. This rests on ADR-0120's controller isolation,
which is what gives the child its own bootstrap and therefore its own label;
only that record's chrome choice is superseded. Because a
fused window's content view spans the whole frame, ADR-0125's placement stops
measuring `contentLayoutRect` — which still subtracts a title band from such a
window — and measures `frame.height − contentView.frame.height` instead: the
document's own top offset, a title height for a titled window and zero for a
fused one. See
[ADR-0126](../decisions/0126-give-an-editor-window-the-workspace-windows-chrome.md).

[ADR-0037](../decisions/0037-move-the-panel-and-editor-groups-by-drag.md) widens
what can be moved without widening who owns layout:

- the Panel Region carries a `bottom`, `left`, or `right` placement plus a
  remembered cross-axis size, both owned by the same pure Dock module. A
  side-docked Panel becomes a column between its Sidebar and the Editor, is
  charged to the width budget, takes Sidebar-like width bounds, and yields
  space after the Secondary Sidebar but before the Explorer. The Shell carries
  one named Grid template per placement;
- the empty space in a Pane's Tab strip drags the whole Editor Group.
  `pane/move` merges every Tab into a target Pane; `pane/split` opens one Pane
  beside the target and lands the group there. Both compose the existing Pane
  primitives, so an emptied Pane contracts exactly as it does on last-Tab
  close and no Tab is ever duplicated. Group drags widen the directional edge
  zones from 10% to 30%; and
- drag affordances follow upstream: a 1.5s rest over a Tab reveals it, the
  platform toggle chord (Alt, or Shift on macOS) inverts merge and split, and
  Tool insertion indicators hold their slot through a sticky middle band.

The production adapter keeps Panel chrome in one Code-OSS-shaped 32px title
row: Tool tabs, active-View actions, View/Panel movement, Maximize/Restore, and
Close share that row. A Bottom-Panel Tool renderer therefore contributes only
its content body and does not repeat an Evidence, Preview, or Run Result frame
header.
`panelMaximized` is transient Dock presentation state. For a bottom-positioned
Panel, maximizing marks Primary Sidebar and Secondary Sidebar as occluded,
projects the Editor at zero size, and lets the Panel replace the Workbench
content surface; the Shell adapter also hides the Activity rail during that
occlusion. Requested Sidebar visibility and sizes, Panel size and Alignment,
Tool placement, and active Tool remain unchanged. A side-positioned maximized
Panel continues to replace only the Editor along its horizontal dock axis and
does not apply bottom-mode peer occlusion. Restore recovers the previous
requested Panel size and normal Alignment, reprojected against the current
viewport. Closing toggles only the Panel Region and keeps its Tool placement
intact.

Editor action ownership is likewise singular: the Pane toolbar exposes one
split/move affordance, while **Open Latest to Right** lives in its overflow.
Explorer and Outline rows select icons from typed resource/address kinds and
apply theme-adaptive category tones; nesting continues to be expressed by tree
indentation and disclosure, never by color alone. Preview and Run Result
provenance is content metadata resolved from the active File or Run binding,
not a second Tool title.

`PaneNavigation` keeps typed Route ancestry and validation as the authority for
the Structural Breadcrumb. Only its presentation adapts the pinned Code-OSS
1.132 Breadcrumb geometry: compact 22px row, icon/separator ordering,
truncation, and underline-based focus/selection, with Prisena semantic color
and active emphasis. No Code-OSS editor, context-key, menu, or Workbench service
enters the runtime seam.

## System context

```mermaid
flowchart LR
  User["Trusted local macOS user"] --> FilePicker["Native file picker"]
  User --> RootPicker["Native folder picker"]
  User --> WebView["React WebView"]
  WebView --> Adapter["inspectorApi adapter"]
  Adapter -->|"opaque Session / Root / Entry / Cursor refs"| Native["Rust native modules"]
  Adapter -.->|"browser development only"| Mock["Mock adapter"]
  FilePicker --> Native
  RootPicker --> Native
  Native --> RootRegistry["Bounded Window-owned Workspace Root registry"]
  RootRegistry --> Discovery["Authorized local directory or committed S3 Mount"]
  Native --> Registry["In-memory Inspection Session registry"]
  Registry --> Footer["Revision-scoped file-format arenas"]
  Registry --> Tables["Paimon / Iceberg / Delta / Hudi revision arenas"]
  Registry --> PageInspect["Bounded Page inventory + inline data preview"]
  PageInspect --> File["Session-bound local or guarded remote source"]
  Registry --> DF["DataFusion SessionContext per Execution Run"]
  Tables --> DF
  DF --> File
  DF --> Arrow["Arrow output batches"]
  Arrow --> Native
```

The application is a single Tauri process with WebKit WebViews and a Rust
backend. It starts no application server, database, daemon, or remote
collector. Non-secret Connection/Mount settings persist through the native
settings owner; data access remains direct local or contained read-only S3.

The macOS main window keeps native decorations and native traffic-light
controls, but configures Tauri's title bar as an overlay with its native title
hidden. The slim WebView `AppChrome` strip is therefore the visible title-bar
surface and reserves its leading area for the overlaid native controls instead
of drawing a second set of simulated traffic lights. `AppChrome` declares one
deep Tauri drag region; its bounded Command Center and real title actions are
explicit no-drag islands. The Command Center projects open Tabs, the active
Tab's fixed valid roots, and a finite action union through existing Workspace
actions. It owns only transient overlay/filter/highlight state, never accepts
an arbitrary path or evidence query, and adds no native command or history
owner. ADR-0094 fixes its presentation to the 1.132 Modern UI: a
transparent-at-rest trigger that hides while the widget is open, a
`min(62vw, 600px)` widget anchored 6px under the window top over the title
bar through the Popover seam's fixed anchor, 22px rows carrying group
separator labels, an accent-filled focused row, highlighted matches, and an
off-screen live result count; the Pane-local structural picker shares that
grammar at the anchored 380px width. The Activity Bar reveals only Workspace Explorer; title controls expose
the named Tool regions, and Tool headers/menus handle the other fixed Views.
ADR-0095 draws the Activity Bar as a `--surface-tool` card framed by
`--card-border`, 44px wide (a 36px action column in an 8px lane), whose
outer corners are rounded and whose inner edge is flat against the Primary
Side Bar card, which drops its facing border and corners; the selected and
hovered item is a 32px, 4px-radius square filled with the theme's
`list.inactiveSelectionBackground` and `list.hoverBackground` tokens, the
same two fills the editor Tabs, the Tool tabs and the Explorer's active
source use. This is presentation only: Tool Dock placement, Workspace and
Session ownership are unchanged.
ADR-0030's shared backdrop, rounded hosts, radius, and gutter remain
current. Issue #77 maps Tool regions to `--surface-tool`, each Pane to
`--surface-workbench`, and transient menus to `--surface-action`, with
role-specific neutral borders; the active Pane and Tab have no resting accent
perimeter. The main-window capability grants only
`core:window:allow-start-dragging` for that bridge operation; it does not grant
general window mutation commands.

## Modules and interfaces

### Current Worker composition — implemented, acceptance scoped

| Module | Interface | Responsibility |
| --- | --- | --- |
| Format-neutral host | Window/Workspace registries plus generic Worker/Job/Session/output handles in `prisena-core` and Tauri | Own host presentation, Connections, Settings, discovery, native pickers and bounded records; own no format, engine, writer or helper implementation. |
| Format Plugin contract/host | Protobuf/catalog identities, fixed inventory, package admission, two inherited gRPC lanes and per-Worker supervisor | Own exact compatibility, Worker Availability/epochs and native routing/fencing without format evidence. |
| Default Format Worker | Worker runtime plus one `prisena-default-worker` executable built with selected Cargo features | Own the selected public Inspection adapters, Worker Sessions and Jobs, selected public Query and Rust Generate Functions, and format-native Preview/Introspect. Internal DataFusion and child readers may remain for Open without publishing their public Functions. |
| Frontend Format Registry | Complete generated semantic Function catalog and build-selected format modules | Own format-native route/evidence/editor implementations for selected targets, not live Worker state; private table child readers do not create standalone targets. |
| Format Capability Directory | Revisioned native projection plus one observable store per realm | Derive Function Callability, Status Bar recovery and lost-Session presentation without granting authority. |
| Application build orchestration | Strict `build-configs/*.json` input, Application Build Plan, closed source manifest, per-role worktree caches, atomic staging and phase-complete receipt | Resolve and bind the selected Inspection/Query/Generate closure to one Host, one Worker and one frontend; verify the exact package and application receipt. |

The [native](FORMAT_PLUGIN_NATIVE_INTERFACE.md),
[startup](FORMAT_PLUGIN_STARTUP.md) and
[frontend](FORMAT_PLUGIN_FRONTEND_INTERFACE.md) documents are the detailed
interfaces. `format-host:check` must prove the host graph has no engine/format/
Worker-runtime/helper path. One build selects the public format set together;
there is no mixed-provider target state or in-process fallback.

### Current module map and retained baseline details

> [!WARNING]
> Dated static-kernel explanations elsewhere in this document are regression
> history. The current rows below use the cutover and ADR-0148 composition:
> format leaves, `prisena-query`, `prisena-generator` and `prisena-capture`
> are reached from the selected Default Format Worker, never `prisena-core`.

The frontend-independent kernel is split by concern so a second frontend, or a
CLI, can take only what it needs. `prisena-model` holds the types and pure
helpers everything shares, including `quick_look`, the format-neutral Quick
Look Account contract and the assembly every format projection folds, bounds
and weighs its axes with (ADR-0087); `prisena-capture` owns bounded Open
lifecycle,
progress, cancellation/drain, reservations, and retained-resource audit.
`prisena-parquet`, `prisena-orc`, `prisena-avro`, `prisena-csv`,
`prisena-paimon`, `prisena-iceberg`, `prisena-delta` and `prisena-hudi`
own format-native evidence and the four table-revision arenas;
`prisena-query` owns DataFusion execution. Format leaves do not call one
another except Paimon's accepted reuse of the Parquet footer loader. The
selected Default Format Worker composes those leaves and privately captures
admitted Parquet/ORC/Avro children inside table Sessions. `prisena-core` owns
the format-neutral Workbench, source authority, Workspace discovery and
bounded host presentation records, with no engine or format leaf dependency.
No crate in this set depends on Tauri. `src-tauri` owns native pickers, Window
and OS adapters and application lifecycle; it does not implement format
inspection. Native picker or Root authority grants a source, and Worker
admission validates its use, so the frontend cannot widen discovery by
handing over a string.

`prisena-format-plugin-build` is a separate build-time module. Its
`FormatBuildWorkspace` interface accepts the build profile, macOS target and
strict repository-local configuration. It owns the normalized selection,
deterministic Application Build Plan, worktree-local cache cohorts, the closed
tracked-plus-dirty source manifest, the selected Default Format Worker build
and package declaration,
startup admission, atomic active staging, host and frontend builds, `.app`
assembly, phase-complete receipts, execution reports and the engine-free host
graph gate (see [the build plan](../APPLICATION_BUILD_PLAN.md)). It depends on the
startup contract and host admission modules but no Tauri shell. Since the
cutover it is the only way to build the application; the host it builds
carries no Cargo feature of its own, and the application host adds only
`tauri/custom-protocol`.

`prisena-format-plugin-contract` also owns the complete operation envelope and
identity. `prisena-format-worker-runtime` is the first-party worker-side module;
it invokes one format-private adapter without learning any Structure DTO.
`prisena-format-plugin-host::WorkerConnection` is the host-side authority and
transport seam. These modules have no Tauri dependency. The single Workbench
host in `crates/prisena-core/src/host.rs` consumes that host connection behind
a generic registry; the static kernel is gone.

[ADR-0039](../decisions/0039-split-the-rust-kernel-by-concern.md) records this
ownership split and the root Cargo workspace. It is a locality and
selective-consumer decision, not a claim that the complete application has a
lighter dependency graph.

The architecture favors deep modules: callers learn a small interface while
file parsing, normalization, execution, and rendering complexity remain local
to the implementation.

| Module | Interface | Implementation responsibility |
| --- | --- | --- |
| Workspace state | Workspace bindings/actions in `src/types.ts`, `workspaceActions.ts`, and reducer modules under `src/workbench/` | Own one native Window's zero/one Root generation, bounded lazy entry pages, stale discovery completions, File/Run Tab and Session projections, recursive Split Tree, Pane-local Tab order/activation, query-request state, and categorized errors |
| Tool Dock Layout | `createWorkbenchLayout`, `transitionWorkbenchLayout`, and `projectWorkbenchLayout(state, viewport, availableViewIds)` under `src/workbenchLayout/` | Own ADR-0045's six fixed Tool Views, including contextual Physical entries. Own placement/order, region/View visibility and collapse/active state, generic availability filtering/effective-active projection, requested/effective dimensions, responsive suppression, explicit empty-region projection, Panel position/alignment with remembered cross-axis size, and ADR-0046's transient maximize/occlusion and restore state; own no active-Tab policy, Workspace, Editor subroute, Session, Run, evidence, or native state |
| Workbench Tab state | Discriminated `InspectionTabBinding` plus reducer Tab state under `src/workbench/` | Bind a File Tab to one Session and mutable File-or-Query Route plus one replaceable route-local Preview slot, or bind a Run Tab to one immutable `QueryResult` snapshot and mutable Run Route. A Page remains its ordinary Route through Introspect; Stored payload is its one direct typed child |
| Inspection Session state | Session-scoped `InspectorData`, UI state, and actions | Own one Revision, bounded metadata evidence, SQL draft, Latest successful Run, async request guards, and native lifetime until its final File/Run Tab closes; own no durable presentation Route |
| Frontend source adapter | `inspectorApi` | Select Tauri or mock adapter and normalize untrusted payload shapes |
| Native frontend source lifecycle | `createNativeInspectorApi` behind `inspectorApi` | Register caller-bound Roots from local selection, remote mounting and Window synchronization before returning them; retain listed/recognized Entry correlations for source activation, and forget discovery on Root removal without closing Sessions. A focus/new-Window result registers no Root in the caller. All entrypoints use this same adapter; callers never seed its cache or rely on an extra synchronization event. Host source acceptance remains authoritative |
| Format frontend registration | The complete generated catalog (`formatPluginStartup.generated.ts`), build-selected `FormatFrontendModule`s, strict directory decoder/admission, one `FormatCapabilityStore` per realm and the `FormatCapabilities` facade under `src/formats/frontend/` | Keep one selected frontend bundle; cross-check its compiled module subset against the complete managed catalog (one owner per declared Function, exact ownership and acyclic same-format prerequisites); strictly admit the native Format Capability Directory and derive live Function Callability per realm; map actions through format-owned helpers without fabricated Function IDs; keep table child routes parent-owned and private even when their standalone formats are unselected; own no native authority or Workspace lifecycle |
| Format build orchestration | `FormatBuildWorkspace`, `prisena-format-build` and `check_host_graph` in `crates/prisena-format-plugin-build` | Parse and validate one `build-configs/*.json` selection; resolve its Inspection, Query and per-format Generate closure into one Worker, frontend and featureless Host; bind config and source identities to cache, package declaration, inventory, staging and phase-complete receipts; admit the staged Worker through real startup; assemble the exact per-platform `.app`; and reject engine, format, Worker-runtime or helper packages in the Host graph. Own no runtime format operation or Tauri lifecycle |
| Format operation contract | Generated Protobuf descriptor, exact contract/catalog identities and fixed gRPC bounds in `crates/prisena-format-plugin-contract` | Define the two common gRPC services and typed identity/lifecycle/authority/policy/transfer messages; derive one platform/SDK-specific identity from the descriptor set, RPC modes, fixed bounds and semantic revisions; keep format-private JSON behind exact schema digests without defining a common evidence shape |
| Format worker runtime | `run_native_worker_process`, `GrpcWorkerRuntime` and its private `JobRuntime` in `crates/prisena-format-worker-runtime` | Validate the cleared process envelope, exact three inherited Unix streams, startup Request/Hello/Stopped correlation and compiled catalog before serving two one-shot tonic connections; bind both lane Hellos to one artifact/catalog/epoch/bootstrap identity; own bounded submission retirement, oldest-eligible queues, class/Session/Window capacity, credential readiness, coalesced progress, cancel drain, repeatable result fetch/receipt/expiry, orphan Open Session release, retained projection admission, owner release and shutdown around one private adapter seam |
| Default Format Worker package | Private adapter catalog and one `prisena-default-worker` executable in `crates/prisena-default-worker` | Assemble the selected public format adapters and Function/operation closure; validate unique owners, prerequisites, callable Functions and private profiles before Hello; bind the canonical private-catalog digest into Request/Hello; route each Session-bound Job/projection and cleanup through its publishing adapter. `all-formats` is an Inspection feature alias, not a required product topology. Public Query and each of six Rust writers are independently selectable; DataFusion can remain private for Open even when public Query is absent. The lifecycle adapter is non-shipping |
| Workbench host | `ProcessWorkbenchRuntime`, `FormatWorkerRegistry`, `Workbench`, `FormatJobTarget` and `PrivateFormatPayload` in `crates/prisena-core/src/host.rs`, the single host composition | Own Window-scoped prepared submissions and Job/result bindings; derive Worker/function/private schema from the admitted catalog; expose generic submit/reconcile/poll/cancel/fetch/receipt/retire/project/release operations; retain no source byte port, candidate, host scheduler or format evidence |
| Format worker host connection | `WorkerConnection` in `crates/prisena-format-plugin-host` | Consume each inherited Unix stream once through a custom tonic connector; validate matching control/bulk Hellos and exact identities; stage bounded inputs; submit/reconcile/poll/cancel Jobs; fetch and receipt immutable results; issue retained projections and owner release; refuse reconnect. The startup supervisor attaches both lanes before Ready |
| Semantic Mark Registry | `design/icon-system/` compiled by `scripts/semantic-marks/compile.ts` (`check` / atomic `write`) into `src/generated/semanticMarks.{ts,css}`, read only behind `WorkbenchIcon`, `Glyphs.tsx` and `storageMarkAdapter` | Own every in-application mark's stable id, meaning, Color Owner, per-namespace Render Profile renditions and named variants, bindings from typed facts and from the Shell's icon names, colour derivation against both surfaces, the audit and the specimen catalog; own no App Icon, no caller, and no classification of rendered strings |
| Native Workspace Root registry | Discovery commands backed by `crates/prisena-core/src/workspace_root.rs` | Own one authorized local-directory or committed S3 Mount Root per native Window, opaque references, generation-scoped lazy listings, bounded recognition, and discovery caches; activation can open recognized file targets, Paimon/Delta/Hudi table directories, or an explicit Iceberg metadata JSON without exposing a path or object key to the WebView |
| Native capture lifecycle | `CaptureRuntime` in `crates/prisena-capture` | Freeze Open Budget V2, bound namespaced reservations/source readers/blocking work, expose constant-size progress, make cancellation wait for drain, transact optional sections without displacing required capture, and require independent fallible Current-arena plus whole-Session remeasurement before sealing the common account and one closed Paimon/Iceberg/Delta/Hudi resource vector without learning format routes |
| Native Parquet inspection | The `prisena-parquet` module interface, reached by the selected Worker adapter after source admission | Capture one immutable footer/Schema/Row Group/Column Chunk/physical-Page arena at Open, project every structure page without source I/O, and keep Preview/Page Detail as separately validated live source reads; public Query exists only when selected |
| Native Paimon table inspection | The `prisena-paimon` module interface, reached by the selected Worker adapter after an authorized table-directory Open | Select one exact Snapshot then its exact referenced Schema and build one immutable Current Revision arena: preserve Manifest occurrences, shared artifacts, entry occurrences and data identities; derive exact active/inactive/conflict membership and typed layout/changelog/index/DV/provider evidence; retain bounded raw-value owners; let the Worker compose each admitted active Parquet, ORC and Avro child arena and mint namespace-specific references. Structure projection performs no later source read; format-native live reads remain validated, and public Query exists only when selected |
| Native Iceberg table inspection | The `prisena-iceberg` module interface, reached by the selected Worker adapter after an authorized metadata JSON Open | Bind the explicit metadata value to one exact v1/v2 Snapshot; retain and audit metadata, Manifest, data, and delete inventories; mint admitted Parquet/ORC/Avro member references; and construct the exact uncached static provider over caller-owned local or contained storage. Catalog refresh, v3, encryption, and Puffin DV remain typed terminal outcomes |
| Native Delta table inspection | The `prisena-delta` module interface, reached by the selected Worker adapter after an authorized table-directory Open | Reconcile one exact Bound Version from JSON/checkpoint/sidecar inputs; retain protocol, metadata, action, data/CDF/DV, member, and resource-account evidence; and expose only the exact `DeltaScanNext` provider over caller-owned mutation-denying storage. Catalog-managed authority and unsupported reader features fail closed |
| Native Hudi table inspection | The `prisena-hudi` module interface, reached by the selected Worker adapter after an authorized table-directory Open | Select one completed Timeline Instant; retain Timeline, File Group, File Slice, artifact/log, capability, provider-inventory, and resource-account evidence; mint admitted active-base references; and construct the exact admitted COW/MOR provider over caller-owned mutation-denying storage. Unproved table-version, MDT/LSM, index, and payload paths remain explicit |
| Native Execution Run | `prisena-query` behind the selected Worker's Query operation | When public Query is selected, own logical and physical planning, the exact executed plan instance, complete drain, result capture, native Plan Artifacts and derived Plan Projections; internal DataFusion use by Open does not publish a Query Function |
| Presentation | Scoped Workbench projections plus typed leaf props under `src/components/`, using `AccountGridPage` and its evidence primitives | Render every ordinary File and Run middle page as an Account Grid of identity, claims, coverage/provenance-declared evidence, bounded collections, and a typed boundary. Query and Plan remain the two full-bleed exceptions; presentation never invents or rewrites native evidence |
| Contextual Tool projection | `projectActiveTabTools` in `src/components/workbench/activeTabTools.ts` | Admit Evidence plus Preview for File, conditionally admit matching Physical entries after explicit Parquet Page or ORC Stream Introspect, admit Run Result only for Run, and admit no contextual View for no active Tab; mere Page/Stream selection changes no Tool availability. Own no layout or evidence |
| Tool Dock adapter | `WorkbenchDockHost`, `WorkbenchLayoutControls`, plus the fixed Explorer, shared Outline, `ActiveEvidenceView`, `PreviewToolView`, `PhysicalEntriesToolView`, and `RunResultToolView` renderers | Project Tool Dock state into Primary/Secondary/Bottom regions, including a labelled empty-region drop target, four normal Bottom Panel Alignments, finite viewport-derived resize bounds, full-content maximize occlusion, and one-row Panel title; keep Tool drag/menu, Panel maximize/close, and separator interaction independent; project exact typed File Evidence/Preview/Physical entries or Run Results without dispatching Editor Tab ownership transitions |
| Workbench projection | `WorkbenchProjectionProvider`, `WorkbenchPaneProjectionProvider`, and `createWorkspacePaneBindingsProjector` | Distribute reducer-owned layout, Pane, and action projections without owning transitions; preserve unchanged Pane identities so unrelated Session changes do not invalidate their presentation subtrees |
| Workspace Explorer | `WorkspaceExplorer` receives the projected Root binding, or null, and Workspace actions | Render discovery outside the Split Tree, own only expansion/disclosure state, and dispatch focus/open/fresh/refresh/remove actions without owning Tabs or evidence |
| Structural navigation projection | `projectInspectionOutline` supplies the complete bounded/lazy shared tree; `projectInspectionNavigation` supplies the narrower current-trace picker/Command Center projection | Project only the globally active Tab into one shared default-collapsed Tool Outline, while each Pane retains an on-demand picker and Breadcrumb; load descendants through existing typed actions and own no Tab, Route, Session, or evidence |
| Tab drag adapter | `WorkspaceTabDnd` around `@dnd-kit/react` and `@dnd-kit/dom` | Own only transient pointer activation, sortable geometry, center/ordered/directional-edge drop targeting, and the drag overlay; dispatch one reducer-owned move or split intent and never own Tab, Pane, or Session lifetime |
| Parquet detail presentation | `parquetModel.ts`, `ParquetDetailInspector`, `PhysicalEntriesToolView`, plus Page, Stored payload, and inline-preview views | Derive compression, coverage, and typed Page labels without React; select route-relevant evidence; admit Page Detail only through explicit Introspect or Retry; render structure inline, decoded positions in Physical entries, and retained-byte inspection as a typed full Editor page without additional I/O |
| Paimon structure presentation | `PaimonStructureViews` and `PaimonCurrentRevisionViews` under `src/components/paimon/`, fed by strict normalization in `src/api/paimonDecode.ts` | Render the Current Revision Evidence Spine and bounded layout/partition/bucket/changelog/index/DV/account routes plus Snapshot/Schema/Manifest/Data-file projections. Keep the default-collapsed Outline's lazy retained-page lane independent from the Editor route page. Reuse the Parquet Row Group/Column Chunk/Page components for the only nested File Reference drill-in instead of reimplementing them; own no new Tool View or evidence |
| Iceberg/Delta/Hudi structure presentation | `IcebergStructureViews`, `DeltaStructureViews`, and `HudiStructureViews` under their format directories, fed by separate strict decoders | Render the three native revision/account hierarchies through the Account Grid, Outline, and Breadcrumb while keeping Snapshot/Manifest, Log Action, and Timeline/File Slice DTOs distinct. Reuse admitted physical member routes without creating a universal table-structure DTO or new Tool identity |
| Plan presentation | `PlanPane`, `PlanInspectorProjectionContext`, and `SharedTabOutline` | Enumerate native Plan Phases and render supported Map, Profile, and Raw View Modules with Raw fallback; publish only transient selected-node presentation IDs and resolve the single selected-operator Inspector against immutable Run evidence in Outline |
| Plan Phase Pair | `PlanComparePane` behind `PlanPane` | Present two Plan Artifacts from one Execution Run through Evidence Overview → Twin Canvas without semantic alignment |
| Theme | `ThemeProvider` / `useTheme` | Resolve system/light/dark mode for this session; fixed semantic accent tokens remain presentation roles rather than a user-selected palette |
| Language | `I18nProvider` / `useI18n` | Typed static copy, interpolation, document locale, and formatters |

`crates/prisena-paimon/src/lib.rs` opens a Paimon table directory as a second
Inspection Target kind behind the same Session seam, rather than through a new
per-command structure interface. `open_paimon_table` probes for a
`schema/schema-N` file, selects one observed latest `main`-branch Snapshot,
reads that exact `snapshot/snapshot-N` file and its exact referenced
`schema/schema-N`, and compares both decoded objects with the table pinned by
`copy_with_time_travel`. Only a no-Snapshot table resolves latest Schema as its
root. It then performs one retained structural walk of the selected Snapshot's
closed Manifest set, decodes each unique artifact once, and constructs the one
Current Revision arena. Occurrences keep their declaring role and ordinal;
shared artifacts keep decoder order; complete entry occurrences link to
interned native identities; exact DELETE-set membership and intrinsic conflicts
remain separate from child capability. Typed layout, changelog, Index, DV,
statistics, bounded raw owners, and the exhaustive capability matrix are
derived only from that retained evidence. Every admitted active Parquet, ORC,
or Avro child is captured before publication. The exact pinned provider then
performs a separate Open-time plan traversal to enumerate primary data,
sidecar, active-file Schema, deletion-vector, and index paths that later SQL may
read. A caller needs to know that the structural walk both enforces open-time
containment — an allowlist over every manifest-list, manifest, and
data/changelog/deletion-vector/index file name the snapshot can cause to be
read — and produces the structure evidence the Current Revision/Snapshot/
Schema/Manifest/Data-identity routes render, so evidence can never authorize a
path the walk did not validate. The provider traversal contributes an
independent agrees/disagrees/unavailable cross-check and witnesses, not
later-fillable structure or membership reconciliation. Pure identity and
Paimon Artifact References grant no file read. The opaque File Reference that
lets only an admitted active Paimon child drill into the existing Parquet Row
Group/Column Chunk/Page routes is minted by that walk; no other code path can
produce one, so containment on drill-in holds by construction rather than by a
rule callers must remember.

ADR-0082 keeps Iceberg, Delta, and Hudi as three peers rather than translating
them through that Paimon arena. `prisena-iceberg` binds one explicit metadata
authority to an exact Snapshot and preserves its Manifest/data/delete graph;
`prisena-delta` replays one exact Log Version and preserves checkpoint/action/
data/CDF/DV evidence; `prisena-hudi` selects one completed Instant and
preserves Timeline/File Group/File Slice/log evidence. Each leaf owns its
bounded page requests, raw-value windows, opaque references, capability
outcomes, numeric retained audit, and exact provider. Core composes admitted
Parquet/ORC/Avro children and local or contained-S3 authority. Shared frontend
Account Grid primitives standardize identity, claims, coverage, provenance,
collection windows, and boundaries; they do not standardize the formats'
domain objects.

`src/api/index.ts` is the important frontend/native seam. It intentionally receives
Tauri responses as `unknown`, supplies defaults, and converts them into the
frontend contracts in `src/types.ts`. Presentation code does not call Tauri
directly.

`App.tsx` remains the reducer host and composition root. `useInspectionSessionIO`
generates monotonic request IDs and executes only reducer-admitted bounded
metadata/preview effects; `useWorkspaceSources` does the same for Root discovery,
Root removal, file opening/refresh, and final-reference native Session release.
Typed reducer pending state is the sole admission, invalidation, and completion
authority; the hooks retain no parallel request `Map` or `Set`. The Workbench
projection module is an in-process presentation seam only: it structurally
shares unchanged Pane bindings, distributes stable Workspace actions by scope,
and owns no Root, Tab, Session, Route, Run, or Split transition. Entry-drag
state and scroll memory remain presentation-local and never become a second
durable state source.

The reducer boundary under `src/workbench/` is split by responsibility:
`workspaceState.ts` defines the internal state shape and bounded collection
defaults; `workspaceActions.ts` defines the closed action union;
`workspaceRootReducer.ts` owns Root generation, cursor, and frontend-retention
bounds; `workspaceReducer.ts` owns Session, Tab, metadata, preview, query, and
layout transitions; `workspaceSelectors.ts` projects read-only Pane, Session, Tab, and Root
bindings; and the pure `inspectionRoute.ts`, `layoutTree.ts`, and
`previewScope.ts` modules own their respective algebras. The former
`inspectorWorkspaceState.ts` path is only a compatibility barrel. None of these
in-process seams creates a second owner for Workspace state.

Frontend errors retain backend text without translation or rewriting. Reducer
state adds a lightweight `InspectorErrorCategory` for Workspace discovery,
source opening, metadata, preview, query, and Session lifecycle ownership.
Inactive Session failures remain visible on their File/Run Tabs; the active
owner exposes dismissal, while retry uses the original bounded operation.

Shared presentation primitives centralize paging math and controls, observed
element size, evidence-cell rendering, table geometry/overscan, and spacing/type
scales. Static React primitives live under `src/components/primitives`; pure
class-name and keyboard-index helpers live under `src/shared`; Workbench errors
and Plan evidence badges remain feature-local. `InspectorViews` exports feature
views only and is not a primitive barrel. Plan Map geometry remains in its Plan
model/view configuration rather than leaking into generic table code.

Selectable `VirtualTable` instances expose one composite `grid` focus target.
Arrow, Home, End, Page Up, and Page Down move an `aria-activedescendant` cursor
without changing reducer selection; Enter or Space commits the active Row, and
pointer activation focuses and commits it. Offscreen keyboard targets are
scrolled into the mounted virtual window before becoming the active descendant.
Embedded buttons and links retain their native keyboard behavior.

`src/components/overlays/` is the only Radix seam. It wraps the exactly pinned
Dropdown Menu and Popover packages while Prisena owns semantic tokens, copy,
and feature actions. Open Source and Pane Tab overflow are menus; Appearance is
a non-modal popover dialog. The adapters own Portal positioning, collision
handling, Escape/outside dismissal, and focus restoration without becoming a
second theme or Workbench state owner.

`useWorkspaceReducer` exposes the reducer through a synchronous admission
interface. It applies the same pure transition to the current state reference
before enqueueing React's update and returns whether the reducer accepted the
action. Source-open and query callbacks therefore start native work only after
the reducer accepts `workspace/open-started` or `run/started`; there is no
separate mutable open/query guard with competing ownership.

`InspectorWorkbench` is the shell and recursive Split/Pane composer. It delegates
the Pane navigation frame to `PaneNavigation`, the active File/Query/Run Route
to `SessionRoute`, and pointer/keyboard resize behavior to `WorkspaceDivider`.
Those modules expose presentation interfaces and dispatch typed actions through
the Workbench projection seam; they do not recreate reducer ownership rules.
Schema ancestry shared by the Outline, Pane-local picker, Structural
Breadcrumb, Command Center, and Schema-field Route is derived by the pure
selectors under `src/workbench/`. The presentation-only full Outline projector
is intentionally separate from the narrower current-trace navigation projector
used by the picker and Command Center; both remain under
`src/components/workbench/` and dispatch the same typed actions.

The Workspace, Workbench Tab, Inspection Session, and native Session registry rows describe
the implemented interface. Their automated and Browser Mock gates pass; native
GUI interaction remains a separate manual acceptance boundary.

`Panel` owns only ephemeral disclosure state. Standard evidence panels and the
specialized Plan/Phase Pair panels use the same accessible title-header
contract, keep header actions outside the disclosure button, and apply `hidden`
without unmounting the body. Folding therefore changes presentation geometry
but does not reset Session evidence, query drafts, table scroll, or
Artifact-local Plan selection. Fill panels explicitly contract to header height
while folded.

Presentation tables keep column width, active sort, and keyboard-focus state in
the WebView only. Pointer and keyboard resizing keep each column's declared
minimum but have no maximum width. Declared maxima apply only to initial layout
and automatic growth; spare width is assigned only to columns that explicitly
opt into growth, so a final identifier column never expands implicitly.
Arrow keys resize, Home returns to the minimum, and double-clicking the
separator restores automatic sizing. Type, codec, and encoding tags in table
cells truncate at the available column width. Sorting applies
only to the already-loaded bounded page and is labeled **Current window**. The
Schema tree is the exception in shape, not scope: it sorts siblings within each
visible parent while preserving every parent/subtree relationship and labels
that projection **Current structure**. Neither mode claims a backend-wide sort.

Quick Look's **Expand all columns** opens every individual column name in the
drawn account and gives the picture equal-width columns sized to the widest
head, scrolling horizontally inside the card. **Collapse all columns** restores
compact heads; individual head toggles remain available. This local presentation
choice resets with the account and does not load folded members; **Load all**
remains the separate bounded account projection.

The presentation theme also distinguishes storage structure evidence from row
values without reclassifying either as status: Parquet structure and Arrow
batch-summary surfaces use the Metadata semantic, while bounded query results
and inline current-data previews use Data. Physical/logical types, codecs, and
Page encodings retain their exact evidence text and receive only derived visual
families. Success, warning, evidence-origin, accent, Metadata, and Data colors
remain independent semantic tokens.

### Implemented Workspace discovery and File/Run Tab navigation

[ADR-0014](../decisions/0014-use-workspace-roots-and-tab-local-navigation.md)
accepts Workspace Roots, a Workspace Explorer, and structural navigation;
[ADR-0031](../decisions/0031-adopt-the-vs-code-2026-workbench-direction.md)
creates one shared active-Tab Outline projection, ADR-0034 makes that Tool View
movable independently from Explorer, and ADR-0035 makes its address tree
complete within existing bounded/lazy collection contracts.
[ADR-0018](../decisions/0018-bind-tabs-to-files-and-runs.md) supersedes the
route-per-Page model from ADR-0016/ADR-0017: File Tabs bind Sessions, Run Tabs
bind successful execution snapshots, and depth remains in-Tab Route state. The
implemented local slice keeps those modules deliberately narrow:

- the native folder picker is the only interface that introduces a Root path;
- `workspace_root.rs` retains one canonical authorized directory path per
  Window Workbench and returns opaque Window-owned, process-local Root, Entry,
  and single-use Cursor references;
- directory scans run on blocking workers, reject symlink Roots and skip
  symlink or special entries, retain directories, regular Parquet/ORC/Avro/CSV
  candidates, Paimon/Delta/Hudi table-directory candidates, and explicit
  Iceberg metadata-JSON candidates, and return bounded lazy pages;
- listing the Root without a Cursor starts a new generation, atomically
  invalidating its prior listings, Entry references, and Cursors;
- each Window's reducer owns its zero/one open Root's generation, cached collection bindings,
  request IDs, and stale-completion rejection, while Explorer expansion remains
  component-local presentation state;
- ordinary candidate activation resolves the candidate's current canonical path
  and file stamp, then focuses a matching File Tab or creates a File Tab for a
  new Session; explicit fresh, fresh-to-side, and Explorer drag actions create
  a new Session and File Tab; and
- Root removal releases only discovery state. It never closes an Inspection
  Session or mutates a Tab.

Each Pane owns one ordered group of File and Run Tabs and its active Tab. File
structure and Query navigation mutate the File Tab's Route in place. A
successful query creates a Run Tab; Summary, Plans, Results, and Arrow mutate
that Run Tab's Route in place. The typed Results Route is a compatibility
Editor bridge to Run Result, not a duplicate result table. The 32-pixel Tab row and 22-pixel
Structural Breadcrumb remain visible in every Pane. One shared,
default-collapsed Outline follows the global active Pane/Tab and may lazily
expand every bounded structural address; every Pane also exposes a narrower
bounded Action-surface picker over the current typed, evidence-backed trace.
Their collapsed/open/query/highlight state is presentation state; the reducer
remains the sole authority for Tabs, Routes, Run snapshots, Pane membership,
and final-reference Session cleanup.

This slice adds no arbitrary-path/object-key command, filesystem watcher,
Workspace persistence, directory-backed dataset, production-accepted remote
capability, catalog, or database adapter. The implemented S3-compatible file
and Paimon Roots have passed the compatible Silo gate but retain their own
native/release gates. Iceberg/Delta/Hudi additionally pass their local debug
native functional matrix; all remain behind signed credentials,
signing/notarization, delivered-artifact, and shipping-exclusion gates.
Discovery does not define
dataset membership, partition discovery, schema reconciliation, or multi-file
query registration. Browser Mock Roots remain visual-development data and are
not native filesystem evidence.

## Dependency policy

The production Workbench pins `@dnd-kit/react` and `@dnd-kit/dom` at `0.5.0`
behind the single `WorkspaceTabDnd` adapter. They provide pointer activation,
collision geometry, sortable movement, and the drag overlay only. The reducer
owns every durable Tab, order, Pane, Split Tree, and Session
lifetime transition; no dnd-kit state is serialized or treated as a domain
contract. A five-pixel pointer activation threshold preserves Tab click
behavior. Keyboard activation and reorder remain explicit
Prisena interactions, so native WKWebView, trackpad, touch, cancel, and richer
screen-reader announcement parity remain future acceptance work.

Prisena does not depend on the Code-OSS Workbench. VS Code documentation and
source are behavioral references only; importing that application subsystem
would introduce a conflicting editor/service ownership model.

The production WebView pins `@radix-ui/react-dropdown-menu` `2.1.24` and
`@radix-ui/react-popover` `1.1.23` behind the overlay adapters. It also pins the
eight directly imported CodeMirror/Lezer packages and preloads them through one
deferred chunk after the first Workbench paint. The current editor chunk is
127.15 KiB gzip against
the accepted 130 KiB budget. Neither dependency family adds network, Worker,
filesystem, native-command, persistence, or evidence semantics.

The root Cargo workspace selects the published crates.io DataFusion `54.1.0`
release with Cargo's compatible `54.x` requirement. Kernel crates inherit that
single policy where they use engine-native types or providers.
The committed application `Cargo.lock` is at the repository workspace root and
currently resolves exactly DataFusion `54.1.0` and Arrow/Parquet `58.4.0` from
crates.io. Builds and tests require no sibling DataFusion source checkout.
The exact table-provider dependencies below are explicit exceptions. ADR-0039 supersedes ADR-0003 only for the manifest and
lockfile locations; its published-release policy remains current.

[ADR-0022](../decisions-archive/0022-adopt-the-paimon-crates-under-a-bounded-dependency-policy.md)
pins `paimon` and `paimon-datafusion` together to immutable community revision
`403a2b2e9bfc4ea66cd7e633619f1460efd18bc8` (version `0.4.0`) with their default
features kept. `paimon-datafusion` requires DataFusion `^54`, so DataFusion stays at
the pinned `54.1.0` and this adoption needed no engine upgrade. The minimum
supported Rust version rises from 1.88 to 1.91. Trimming to a narrower
feature set is unattainable: `paimon-datafusion` restores the default
features through Cargo's feature unification regardless of what the
application declares, so declaring anything narrower would be a claim the
build cannot honor.

ADR-0083 pins the official delta-rs repository revision
`20bdf3c2c62416923fe327bd0e41976627f143ec` and freezes its formerly floating
kernel dependency to published `buoyant_kernel 0.22.2`. ADR-0084 pins official
Iceberg Rust revision `1203f2c43166fbc3c0b28114aaec8a927e2a706e` for both
`iceberg` and `iceberg-datafusion`. ADR-0085/ADR-0086 admit the indivisible,
checksum-audited Hudi snapshot under `third_party/hudi-rs/` with default
features disabled. All three stay on the workspace's single DataFusion 54.1,
Arrow/Parquet 58.4, and object_store 0.13 cohort. They are development dependency
identities with explicit replacement, license/notice, and release gates; no
branch range, opportunistic patch, or silent provider fallback is permitted.

The crate split does not make this full production graph lightweight. The
Tauri adapter depends on `prisena-core`, which composes every file/table leaf
and query execution, so those complete dependencies remain in the application
graph. A narrower
Rust consumer can avoid unrelated Prisena modules only by depending directly
on a leaf crate rather than on the complete kernel. Treat any build-size or
compile-time benefit as a measurement question, not a consequence of module
count.

Dependency upgrades are deliberate changes: update the manifest when selecting
a new supported release line, update and review the lockfile, compile all
targets, regenerate a disposable fixture, and run the native query workflow.
Do not substitute an unreviewed path or Git dependency.

The bounded Page-header scanner is isolated in
`crates/prisena-parquet/src/inspection.rs`. It uses
the locked Parquet `58.4.0` compact-Thrift Page-header types together with the
direct `thrift 0.17` dependency; parquet-rs `58.4.0` marks that format API
deprecated and plans to remove it in version 59. A Parquet dependency upgrade
must therefore replace or revalidate the private scanner and fixture coverage.
That migration stays behind `get_parquet_pages`, `preview_parquet_data`, and
`get_parquet_page_detail`; the
header representation is not part of their frontend contract.

## Runtime state

### Superseded single-Document baseline

The last passing automated gate and recorded Browser Mock inspection cover one
current local Parquet Document, one shared latest Run, and an optional second
independently navigated view over that same Document. The native GUI checklist
for that baseline remained pending. It uses a fixed primary/secondary layout
and is being replaced rather than extended as a second state model.

### Current File/Run Tab Session Workspace

Each native Window's Rust `Workbench` uses:

- an in-memory map from opaque process-local Session ID to `InspectionSession`,
  a closed target-kind-discriminated enum whose file-format and
  Paimon/Iceberg/Delta/Hudi variants hold their format-native Session owner;
- a matching Retained Account map plus a Window-local admission gate, so a Session
  and its independently remeasured account publish or disappear together;
- one non-queued foreground Open Attempt with constant-size progress,
  cancellation/drain state, and a frozen versioned Open Budget;
- a bounded `WorkspaceRootRegistry` containing canonical authorized local
  directories, generation-scoped entry/listing caches, and opaque cursors;
- one cloned `ProcessWorkbenchRuntime` handle whose `Mutex<()>` serializes
  query execution across Sessions in every Window;
- atomic Session and Run sequences used to create Window-owned process-local
  identifiers.

A `ParquetSession` contains one canonical path, its opening file stamp, the full
parsed `ParquetMetaData`, precomputed overview, normalized Row Groups and Column
Chunks, retained eligible Offset Index locations, and the complete admitted
physical Page inventory. The immutable structure arena remains native until the
Session closes. Row Group, Column Chunk, and Page paging only slice that arena;
Preview and Page Detail remain separately validated Live Source Reads.

A `PaimonSession` additionally retains the pinned `Table` handle returned by
`copy_with_time_travel`, the selected Snapshot and exact referenced Schema
objects plus their complete JSON, the closed Manifest graph, complete retained
native entry values, active-file merge decisions, and every unique admitted
active Parquet, ORC, or Avro child's immutable format-native structure arena.
Repeated Manifest artifact
declarations share one decode; repeated occurrences of one active Data File
Identity share one File Reference and child arena. Conflicting identities that
resolve to one path remain explicit conflict evidence and disable Query. Equal
paths, table directories, or Revisions across separate Opens still create
independent Inspection Sessions.

An `IcebergSession` retains one Bound Snapshot, metadata/Manifest and planned
data/delete inventory, admitted physical member arenas, and the exact static
provider inputs. A `DeltaSession` retains one Bound Version, log/checkpoint/
sidecar Action arena, logical data/CDF/DV inventory, admitted Parquet members,
and exact `DeltaScanNext` inputs. A `HudiSession` retains one Bound Instant,
Timeline/File Group/File Slice/log arena, active base members, and admitted
COW/MOR provider inputs. Local variants retain only authorized local roots and
stamps; remote variants retain the native closure plus its exact Connection
Revision/Mount binding, never credentials or serializable object authority.
All structure/account paging slices the immutable retained arena; Preview,
Introspect, Query, Open Latest, and independent-target Open remain separately
guarded live operations.

The React Workspace owns separate discriminated Tab and Session collections
plus a recursive Split Tree. A File Tab references one Session and owns one
File-or-Query Route plus route-local inline-preview state. A Run Tab references
that Session, retains one immutable bounded `QueryResult` snapshot, and owns one
Run Route. A leaf Pane owns only its ordered Tab IDs, active Tab, and layout
position. The Split Tree has no fixed leaf-count cap: a directional `tab/split`
intent may insert one Pane above, below, left, or right of any existing leaf.
Moving, reordering, or splitting a Tab updates only layout references. When the
last Tab leaves a Pane, the empty Split Tree leaf is removed and its parent
contracts.

The React Workspace separately owns ordered Workspace Root state. Every Root
tracks its current discovery generation and lazy collection state by parent
Entry reference: load status, retained entries, continuation Cursor, truncation,
error, and request identity. Root removal first records a correlated pending
request, invalidates enumeration requests, and keeps the Root visible but
disabled. Only matching native success removes discovery state; matching
failure restores the Root without touching open Tabs or Sessions. Root-level refresh replaces the complete retained
tree. A directory refresh replaces that directory's retained descendants.
Completions for superseded requests, older generations, or removed Roots are
ignored. The frontend retains at most 500 entries for one parent and 2,000
entries across one Root even though the native registry has larger safety
limits. Explorer expansion and directory-disclosure state are not reducer state
and disappear when the component unmounts.

Each Inspection Session independently owns:

- the normalized overview and one fixed Target Revision;
- bounded Row Group, Column Chunk, and physical Page evidence plus one
  discriminated pending-metadata request and route-keyed scroll memory. For a
  Paimon Session, the same metadata state additionally retains one manifest
  window and, keyed by manifest reference, the manifest entry windows opened so
  far; the Row Group, Column Chunk, and Page windows carry no independent
  Paimon meaning of their own and instead do double duty as the Parquet levels
  of whichever data file the Route has currently drilled into;
- one SQL draft; and
- zero or one Latest Run, meaning the most recent successful Execution Run in
  that Session.

The reducer SQL draft is authoritative. Query presentation imports CodeMirror
through a deferred chunk preloaded after the first Workbench paint, avoiding a
legacy-editor-to-CodeMirror swap on first Query entry. The adapter keys
transient selection, scroll, and undo state by opaque Session ID, rebuilds from
the reducer whenever retained text differs, and projects only Parquet Schema
leaf paths into syntax-aware completion for the fixed table `data` and adds at
most 128 identifiers from the current draft. A Paimon Session's Query editor
completes from its logical field list the same way, one level deep rather than
by leaf path since a Paimon schema has no nesting to project into. Quoted identifiers retain
identifier semantics, and highlighting uses VS Code Light+/Dark+ semantic
colors. A Run owns captured SQL
text, never an editor document. Typing or `Ctrl+Space` opens completions, and a
conditional Tab binding accepts the selected completion only while the list is
open; otherwise it returns control to normal focus navigation. When a Session disappears after matching final
native close success, `App.tsx` releases the transient editor state; a failed
close keeps it. Suspense retains only a geometry-matched, read-only loading
shell for unusually slow chunk startup; it never renders the former editor.

P07 applies the same deferral to the two heaviest presentation subtrees. The
Plans page (`PlanPane` with its Map, Profile, compare and Raw views) and the
Generate Tab page each load from their own chunk
(`src/components/primitives/deferredPresentation.tsx`). Plugin declarations,
capability validation, Run page admission, Outline Plan inspection and the
Generator sidebar stay synchronous in the initial bundle.

- **Preloading.** The Workbench preloads the deferred chunks after its first
  paint, and an Editor Window preloads them before it connects a moved Tab.
- **Pending content.** Until a chunk arrives, the page shows one bounded,
  reduced-motion-aware status line inside its File, Run or Generate
  presentation boundary.
- **Failure and retry.** A failed import is shown only as that boundary's
  failure surface; the rejected value is never rendered. It stays failed
  until the reader chooses *Retry display*, which reopens the import. Generate
  Tabs now have their own local failure surface.
- **Scope.** The module loader holds no Workspace, Session, Tab or Run scope:
  a view closed or moved while loading publishes nothing, and a later mount
  renders only its own current props.
- **Styles.** Plan and Generator stylesheets remain global.

Each File Tab independently owns:

- one File-or-Query Route and its Structural Breadcrumb projection;
- its bounded inline-data preview state, including correlated typed scope,
  offset, limit, request ID, and terminal evidence or error.

Each Run Tab independently owns one immutable successful `QueryResult` snapshot
and one Run Route through Summary, Plans, Results, or Arrow. Closing one Tab
removes only that reference; the frontend calls `close_inspection_session` and
removes the Session only when its final File or Run Tab closes successfully.
Final close first tombstones the Session in reducer state, invalidates metadata
and Preview requests, retains cached evidence and the final Tab as non-interactive,
then removes state only for the matching native success. Failure clears the
tombstone and exposes a Session-lifecycle error.

A fresh Session derives its initial SQL draft from that Revision's field list:
every column its query surface exposes is emitted as an explicitly quoted
projection in order, followed by `FROM data`. This avoids wildcard projection
while preserving each column as its own DataFusion identifier. If the target
reports no fields, the draft falls back to a zero-row constant projection.
**Open Latest Revision** still copies the source Session's edited draft instead
of regenerating it. A fresh Paimon Session's draft comes from its logical
fields the same way; Paimon's system columns are deliberately absent from it,
since they are reachable through Physical File Rows and listing them here would
invite reading a file's rows as the table's.

The File Tab routes are `File` and `Query`. `File` contains
Overview, Schema, Row Groups, Row Group, Column Chunk, and physical Page paths
using Parquet's native vocabulary. A Run Tab contains Summary, Plans, Results,
and Arrow. Selecting deeper evidence mutates the owning Tab's Route in place,
while the active Tab's Structural Breadcrumb exposes its route ancestors. The
breadcrumb is not back/forward history and does not assert that route tokens identify the same
native object across Revisions.

Every implemented Parquet structure route can request a bounded current-data
preview. The File Tab continues to own the preview offset, limit, loading, and
error state independently from structure-metadata paging, while the Preview
Tool View projects the one replaceable slot in its current Dock Region.
Starting a Preview request reveals Preview without changing the File Route;
the same slot progresses from loading to a terminal state, a new scope or page
replaces it, and dismissal never exposes Latest Run. The preview remains bound to
the exact File Tab, Session, Revision, route, and typed Parquet scope. It is
neither a Query route nor an Execution Run: it creates no Run ID or Plan
Artifact and does not acquire or replace Latest Run.

A successful query replaces only the initiating Session's Latest Run pointer,
leaves the initiating File Tab in Query, and appends a Run Tab whose
`QueryResult` snapshot cannot be replaced by later Runs. A failed query keeps
the File Tab in Query, preserves the prior successful Run and every open Run
Tab, and reports the attempt error. The global native mutex still permits only
one active query at a time, but it does not make Run evidence shared.

Opening through the picker adds a new Session and File Tab to the active Pane
even when its path or Revision already appears elsewhere. **Open Latest
Revision** asks the
native registry to reread the source Session's stored canonical path and create
another Session and File Tab. The frontend copies the SQL draft and
re-resolves the source File Tab's Route against the new Revision. A physical
Page route falls back to its Column Chunk because Page ordinals and
row-range evidence must be enumerated again in the new Revision. A Paimon
manifest or data-file route falls back all the way to Overview instead, since a
manifest reference names a position in one snapshot's manifest set and the next
snapshot's manifests are different objects — there is no nearest ancestor to
land on that would still show the same evidence. Neither case copies the
Latest Run, inline preview, or any revision-scoped Node Reference.
Ordinary Tab drag moves the existing File or Run Tab without native I/O or
Session recreation. Closing a non-final Tab reference performs no native close; a
final-reference close remains visible until native release succeeds.

The Workspace exposes **Split Right/Down** commands and four directional edge
drop targets rather than requiring users to construct Split Tree nodes. Every
visible Pane is ordinary independent layout: it does not synchronize route,
selection, scrolling, SQL, or Run state and does not create Comparison
Participants or semantic delta evidence. Each nested Split owns its own 10–90
percent ratio and focusable pointer/keyboard separator.

The Parquet inspection presentation is a concrete format-native module, not a
generic storage-object seam. Its interface receives one active File Tab's
projected `InspectorData`, `InspectorUiState`, and scoped actions. The
implementation selects detail context from that Tab's File Route so a
latent Row Group, Column Chunk, or Page selection cannot replace a shallower
route's evidence. It renders only normalized Parquet fields already present in
the frontend contract. Evidence paths are observed/declared context; controls
dispatch in-Tab navigation or File-Tab/Session-scoped evidence actions.

The implemented slice remains local and in memory. It has no semantic
Comparison, linked navigation, detached native editor window, layout persistence, Root or
source persistence, filesystem watcher, directory-backed dataset, remote
source, or second production format Adapter.

The Plan View Module may additionally hold one transient Plan Phase Pair for
the active Run Tab's immutable Run snapshot: its Evidence Overview/Twin Canvas
stage, two distinct Artifact IDs, shared Map/Raw mode, independent
artifact-local selections, and the adjustable split position. It stores no
duplicate Plan evidence and is discarded when the view closes.

Closing a native Window releases only that Window's Root, discovery, Session,
layout, and Run state. All such runtime state disappears when the process
exits; application-wide Connection/Mount settings have a separate durable
owner.

## Workspace discovery and activation sequence

```mermaid
sequenceDiagram
  actor U as User
  participant W as WebView
  participant O as Bound owner WebView
  participant N as Rust backend
  participant F as Filesystem

  U->>W: Open Folder
  W->>N: pick_local_workspace_root()
  N->>U: Native folder dialog
  U-->>N: Selected directory or cancel
  N->>F: reject symlink + canonicalize regular directory
  alt path already owned
    N->>N: focus existing owner Window
    N-->>W: focusedExisting
  else caller Window is blank
    N->>N: bind path behind opaque rootId
    N-->>W: boundCaller + LocalWorkspaceRoot
  else caller Window is occupied
    N->>N: create Window and bind path
    N-->>W: openedWindow + native Window identity
  end
  O->>N: get_window_workspace_root()
  N-->>O: LocalWorkspaceRoot display data + rootId
  O->>N: list_workspace_entries(rootId, no parent/cursor, 100)
  N->>N: start a new Root generation
  N->>F: consume one bounded live directory page
  N-->>O: structural Entry page + generation + optional cursor
  O->>N: recognize_workspace_entries(rootId, generation, 16)
  N->>F: bounded concurrent target probes
  N-->>O: ordered recognition batch
  U->>O: Activate Parquet candidate
  O->>N: activate_workspace_entry(rootId, entryId, focusOrOpen)
  N->>F: revalidate Root, regular file, canonical path, and stamp
  alt exact path + stamp already has an open Session
    N-->>O: existing Session IDs + Source Revision
    O->>O: focus stable matching File Tab
  else no matching open Session
    N->>F: read footer
    N->>N: create Inspection Session
    N-->>O: opened FileOverview
    O->>O: add File Tab to captured target Pane
  end
```

`fresh` activation skips existing-Session focus and always creates a new
Inspection Session and File Tab. The frontend captures the target Pane before the async
request so focus changes cannot redirect completion. Opening to the other
column and dropping an Explorer entry into a Pane always request `fresh`.
Dragging an existing Tab uses a different payload and only changes layout.

A root-level list without Cursor is also the refresh operation. It increments
the Root generation and invalidates all previous Entry and Cursor references;
there is no filesystem watcher. `remove_workspace_root(rootId)` removes only
that Root registry entry and the corresponding frontend discovery projection.
Sessions already created from its entries remain independently open.

## Open-file sequence — historical static-kernel reference

> [!WARNING]
> This per-format picker sequence predates PR #344. The current shell accepts
> a selected local source through generic Host commands and submits a Worker
> Open Job; it does not expose `pick_parquet` or `open_latest_revision` as
> per-format execution commands. The diagram is retained for regression context.

```mermaid
sequenceDiagram
  actor U as User
  participant W as WebView
  participant N as Rust backend
  participant F as Filesystem

  U->>W: Open Parquet
  W->>N: pick_parquet()
  N->>U: Native file dialog
  U-->>N: Selected path or cancel
  N->>F: canonicalize + regular-file metadata
  N->>F: read footer and Parquet metadata
  N->>N: create Session ID + FileOverview + source stamp
  N-->>W: OpenFileResponse with new Session ID
  W->>W: add File Tab to active Pane
  W->>N: get_row_groups(sessionId, 0, 100)
  N-->>W: bounded RowGroupPage
  W->>N: get_column_chunks(sessionId, firstRowGroup, 0, 100)
  N-->>W: bounded ColumnChunkPage
```

Every successful picker choice adds a Session and File Tab; it never replaces
or activates an existing same-path File Tab by inference. The WebView cannot pass an arbitrary
path to a native command. The picker introduces a new path, while
`open_latest_revision(sessionId)` may reuse only the canonical path already
held by an existing native Session. `close_inspection_session(sessionId)`
releases that native state only after its final File or Run Tab reference closes.

Opening Latest creates the native Session first. Only after it succeeds does the
frontend copy the source SQL draft and attempt to resolve the source
presentation route against the new Revision. Failure to resolve a leaf route
falls back to its nearest valid ancestor; a Page route restarts at its Column
Chunk. It never reuses a Page ordinal, preview, or Node Reference from the source
Revision.

## Inline Parquet inspection sequence — historical static-kernel reference

> [!WARNING]
> The command names and post-Open Page-header scan below predate PR #344.
> Current Parquet Open retains its admitted Page inventory; later Preview and
> Page Detail are bounded Worker live-read Jobs over that Session.

```mermaid
sequenceDiagram
  participant W as WebView
  participant N as Rust backend
  participant F as Session-bound Parquet file

  W->>N: get_parquet_pages(sessionId, rowGroup, column, offset, limit)
  N->>N: resolve Session + verify source size and mtime
  N->>F: scan bounded physical Page headers in one Column Chunk
  N->>N: qualify row ranges from Offset Index/header evidence
  N->>N: verify source size and mtime again
  N-->>W: bounded Page inventory + warnings
  W->>N: preview_parquet_data(sessionId, typed scope, offset, limit)
  N->>N: resolve Session + verify source size and mtime
  alt scope has trustworthy logical rows
    N->>F: decode bounded projected rows through Parquet/Arrow reader
    N->>N: apply row, leaf-column, cell, and response-byte limits
    N->>N: verify source size and mtime again
    N-->>W: rows + scope total + semantics + evidence source
  else Page kind or row range is not logically readable
    N-->>W: explicit unavailable evidence + warnings
  end
```

The Page inventory's `ordinal` counts every physical Page encountered in the
Column Chunk byte stream. Its optional `dataPageOrdinal` counts only Data Page
V1/V2 entries and is the coordinate used by Offset Index locations. Dictionary,
Index, and unknown Pages remain part of physical inventory but are not logical
row windows. A Page preview is available only when native evidence proves a
first row and row count. `numValues` is never silently substituted for logical
rows on nested/repeated Data Page V1.

Page Preview and Page Detail deliberately answer different questions. Preview
projects a bounded logical-row window: Column Chunk scope may show physical
Page, Column-Chunk-relative row offset, and Page-relative row offset when
trusted Page ranges prove them; Page scope shows only the Page-relative row
offset. Under ADR-0045, Page Detail can be loaded only by the current physical
Page's explicit Introspect command or Retry. Selecting or rendering the Page,
opening logical Preview, navigating Breadcrumb/Outline, or entering Stored
payload does not dispatch it.
It returns bounded header, stored-payload, codec/decompressed-layout, and
decoded physical-position evidence. It is addressed by structural ordinals,
never by a caller-supplied file offset or byte range. Structural Page Detail
expands inline beneath the Page summary without creating a Route, Tab, Preview,
Query, Run, or Plan. Its decoded positions project through the separate
Physical entries Tool without becoming logical Preview.

The Page stays request-free until its peer Introspect action or Retry is
invoked. Introspect keeps the Page Route, expands matching header, storage, and
stream-layout evidence inline, and reveals matching decoded positions in
Physical entries immediately after Preview. The Page's direct typed Stored
payload child renders the already-retained 64-byte sample as a full Editor page,
appears in Breadcrumb and Outline, and issues no additional native request.
Encoded provenance remains at stream or payload-section level; decoded
positions receive no invented per-entry byte offset or span.
`physicalValueOrdinal` is only the zero-based Page-local occurrence order among
present decoded physical values. Equal decoded values may have different
ordinals; the field is not a Dictionary index, unique-value ID, logical row, or
byte offset. A real Dictionary index requires separate typed decoder evidence
and must not be inferred from the ordinal or decoded value. The parquet-rs
interface spike and possible upstream PR are tracked in
[issue #93](https://github.com/prisena/prisena/issues/93).

This flow submits no Query Worker Job and creates no Run ID, Plan Artifact or
Latest Run mutation. Its Preview/Detail admission is independent of public
Query capacity. Metadata paging and inline-data paging use separate offsets
and completion guards in the owning Inspection Session.

## Query sequence — historical static-kernel reference

> [!WARNING]
> The sequence and single process-wide mutex below describe the pre-cutover
> static host. Current public Query exists only when selected by ADR-0148 and
> runs as a bounded Worker Job under ADR-0142; internal DataFusion use for
> Open does not publish SQL or a Run action.

```mermaid
sequenceDiagram
  participant W as WebView
  participant N as Rust backend
  participant D as DataFusion

  W->>N: run_query(sessionId, sql, previewRows=500)
  N->>N: acquire query mutex
  N->>N: resolve Session + verify source size and mtime
  N->>D: create SessionContext
  N->>D: register Session-bound path as data
  N->>D: plan read-only SQL
  D-->>N: typed logical + physical plans
  N->>N: capture bounded native Plan Artifacts
  N->>N: derive versioned operator projections
  N->>D: execute exact physical plan Arc
  loop Every final output RecordBatch
    D-->>N: RecordBatch
    N->>N: count all rows/batches
    N->>N: retain bounded rows/descriptors
  end
  N->>D: capture terminal metrics from executed Arc
  N->>N: publish executed Artifact + typed Run Metrics
  N-->>W: QueryResult with PlanEvidence, limited collections, and true totals
  W->>W: replace only this Session's Latest Run pointer
  W->>W: append immutable Run Tab at Summary
```

A fresh `SessionContext` is created for every query. The fixed table name is
`data`. `SQLOptions` disables DDL, DML, and statement execution. This is a
read-only restriction, not a general resource or security sandbox.

The current Worker admits at most one unfinished Query per Session and applies
the acknowledged, frozen Job policy to its shared queue and capacity. Query
supports explicit cancellation and drain; a failed Job does not replace the
Session's prior successful Latest Run. The older process-wide mutex model
belongs to the historical static-kernel command table below.

## Native command interface — historical static-kernel reference

> [!WARNING]
> The per-format Tauri commands and command count below predate PR #344 and
> are retained only for regression context. The current shell uses generic
> Worker Job/Session commands; format-specific operations stay in the Worker.

All successful response structs serialize field names as camelCase. Existing
local failures remain strings; remote-capable Session, Bucket Discovery, and
Mounted Root Check failures use bounded typed envelopes. The registered surface
contains 85 entries in the main `tauri::generate_handler!` list, including
safe Connection registry/authority,
Bucket Discovery/Root Check, and native-Window lifecycle/Root commands. Each
Workspace, Session, structure, preview, and query command resolves the invoking
WebviewWindow's Workbench;
the renderer cannot select another Window by sending a Window ID. Only the
query Run gate is shared process-wide for inspection. The independent Generator
runtime also shares one process-wide generation gate.
`open_latest_revision` and
`run_query` dispatch on the existing Session's target kind rather than
assuming one file format; `close_inspection_session` needs no dispatch, since closing
is the same map removal regardless of kind and releasing a table Session's
retained arena/provider inputs happens through `Drop`. The five Parquet structure commands
(`get_row_groups`, `get_column_chunks`, `get_parquet_pages`,
`preview_parquet_data`, `get_parquet_page_detail`) additionally take one optional opaque `fileReference`:
absent, it names a Parquet Session's own file; present, it must be a reference
minted for an admitted Parquet member by that exact Paimon/Iceberg/Delta/Hudi
arena, and any other value is rejected.
The ORC and Avro structure/Preview/Introspect commands use the same optional
File Reference shape but preserve their native subject types. CSV has no
Paimon-family route and therefore accepts no File Reference.
On a Paimon data-file landing page, Preview resolves the file's retained
identity before choosing its format-native command; a missing physical
subroute never implies Parquet. The exact file reference accompanies the read,
and stale identity resolution cannot start a read after navigation. ORC/Avro
member responses remain Physical File Rows, distinct from table-level logical
Preview and from an independent file Target.

`get_quick_look_account` takes the same optional File Reference as the Parquet
structure commands, for the same reason: the picture for a Paimon data file's
Row Groups is the Parquet projection, asked of the table's own Session. Its
frontend contract, strict decoder and Browser Mock derivation landed with
ADR-0087 so that the card and every format's projection are written against one
already-published shape; the projections themselves land per format, and a
Session whose kind has none says so rather than answering an empty account.

Paimon's target Picture composes that retained account as **Revision structure**
(ADR-0129): a common bound Snapshot scopes peer metadata lineage and active-file
distribution, with complete counts in its scope strip. Metadata links join
exact ribbon references to retained typed Account items through
`paimonQuickLookMetadataLinks`; the matching Outline identity can be highlighted
without loading an Editor destination. No per-Manifest-to-Bucket relationship
or new source authority is inferred. The bounded map and column margin consume
immediate hover independently of the virtualized matrix, while the Tab keeps
its existing rested-hover interface.

Every bound that picture lives inside is a limit stated somewhere else, so all
of them are collected here. The layout account — and therefore the matrix — is
drawn only while the Current Revision arena retains the whole layout: at most
20,000 data-file identities, 20,000 partition identities and 20,000 bucket
coordinates (`prisena_model::open_budget`, the `current_revision`
`data_file_identity_references` / `partition_identities` / `bucket_coordinates`
axes). Past any of those the Open budget terminalizes the section rather than
retaining a prefix of it, and the target picture answers `notRetained` with the
axis that overflowed, its attempted count and its limit; the ribbon still
stands, and both cards draw it — the shared card as the ribbon, Paimon's as the
revision map with no scope totals — above the stated reason, because a card with
no picture still says what it holds (ADR-0132). The `all` state has bounds of its own — 2,048 rows, 256 columns, 32,768
cells — and refuses past them the same way, with `rows`, then `columns`, then
`cells`. The **folded** state is bounded instead of refused: more than 24 rows
or 48 columns become at most that many even ranges. A bucket's own file window
is 50 files per page by default, a setting between 10 and 500
(`src/applicationSettings.ts` `evidence.windowRows` and its `SETTING_RANGES`),
which is the same window every bounded collection reader asks in. One exit past
the `all` bounds exists and it is the row filter: a narrowed subject's bounds
are computed on the rows that matched, so a table of more than 2,048 partitions
still reaches one partition through the matrix (ADR-0132).

A **row filter is part of the subject** and never a state of one (ADR-0132).
`QuickLookSubject::Target` carries an optional `rowFilter` of at most 128 UTF-8
bytes, trimmed, refused when it is empty after trimming or over that bound; a
subject with none is byte-identical on the wire in both directions to the one
this contract shipped before filters existed. A narrowed subject therefore has
its own folded/all pair, its own remembered expansion and its own key
(`quickLookKey` length-prefixes the trimmed text), so a picture is never both
elided and partially filtered. The shared projection applies it before folding
and before the bounds: rows whose `label` holds the text case-insensitively
survive with their cells, every column head is kept so the column set is stable
across filters, and the account publishes `rowFilter { text, matched, of }` —
member counts, before anything folded — together with `scale { load, crossings }`,
the whole subject's null-preserving load and the crossings its cells occupy.
Both fields are present only on a narrowed subject, and `evenShare` reads the
scale when it is there, so a narrowed picture's colours, its legend's 1× and its
column lines' ratios are the WHOLE target's and a coordinate keeps its colour as
the list beside it shortens (the owner's decision of 2026-09-12). The bar
lengths stay the drawn account's, because a bar is a share of the heaviest thing
on screen. Every HEAD, on both axes, weighs the cells that survived the filter —
a column the filter keeps but no surviving row crossed reads the empty sum,
zero — because the margins rule is that a head carries no reading of its own;
the strict decoder enforces it for every account that carries a `rowFilter`.
A narrowed account with no rows at all still draws its picture: the controls
row, the head row with the columns the filter kept, one status line where the
rows would be, and the column totals — so the filter input is one element
across the match, no-match and cleared transitions instead of a control that
remounts under the reader's caret. An UNFILTERED subject with nothing to cross
keeps its own "no active data files" reason and no grid. The filter's text is Tab state (`InspectorUiState.quickLookRowFilter`,
keyed by the route's own folded key, set through `setQuickLookRowFilter`), the
narrowed account is Session state, and a Session keeps at most 8 narrowed target
accounts and evicts the oldest — a filter is typed, so unbounded keeping would
grow the map with the reader's keystrokes; an unfiltered subject is never
evicted. The wire is format-neutral, and only Paimon's card offers the control
today.

ADR-0130 adds explicit first-visit metadata navigation. `revealMetadata` resolves
an uncached exact occurrence or Index entry through the one retained window that
holds it — `locate_paimon_account_item` answers which window that is, so the
resolution costs one request rather than one request per window of the
collection — checks its declaring-head key against that retained item, and
caches only that window for Outline. The head-key grammar is minted in one
place on the frontend (`paimonManifestListHeadKey` /
`paimonIndexManifestHeadKey` in `src/workbench/paimonCurrentRevisionState.ts`),
so a native ribbon rename fails a test rather than silently unlinking every
member. A Tab request token plus Route, Revision and close guards reject late
navigation. List heads explicitly browse the existing Manifest or Index
collection; hover starts no search or source reads.

| Command | Input | Output | Ordering and failure behavior |
| --- | --- | --- | --- |
| `pick_local_workspace_root` | None | Tagged `canceled`, `boundCaller { root }`, `focusedExisting { windowId }`, or `openedWindow { windowId, root }`; Root contains `kind`, opaque `rootId`, `displayName`, and `displayPath` | Opens the native folder picker and validates/canonicalizes a regular non-symlink directory. It focuses the existing owner of the same canonical path, binds a truly blank caller, or creates a new native Window for an occupied caller; it never appends a second path to one Window |
| `open_mounted_root` | Committed opaque `mountId` plus `focusOrOpen | newWindow` disposition | Tagged `boundCaller`, `focusedExisting`, or `openedWindow` with a safe Root projection | Resolves endpoint, bucket, prefix, region, and credential only from native registry state; binds no second path to a Window and accepts no renderer object key or target Window |
| `get_window_workspace_root` | None | The invoking Window's Root or `null` | Hydrates a newly created WebView from native Window-owned discovery state; no payload can select another Window |
| `list_workspace_entries` | `rootId`, optional opaque `parentEntryId`, optional opaque `cursor`, optional `limit` | `{ rootId, parentEntryId?, generation, items: [{ structuralKind, recognition, ... }], nextCursor?, truncated }` | A root-level request without Cursor starts a new generation; local and remote adapters consume only one structural page; Cursors are single-use, transactional, and generation/parent/listing-epoch scoped; limit defaults to 100 and clamps to 500 |
| `recognize_workspace_entries` | `rootId`, exact `generation`, optional `limit` | `{ rootId, generation, items, remaining }` | Advances at most 64 published `checking` entries (16 by default), runs at most four format probes concurrently, commits only to the exact current generation, and returns ordered safe recognition updates without paths, keys, revisions, or probe bytes |
| `activate_workspace_entry` | `rootId`, opaque `entryId`, `mode: focusOrOpen | fresh`, correlation-only `openRequestId` | `{ kind: existing, sessionIds, sourceRevision }` or `{ kind: opened, overview }` | Revalidates the authorized Root and entry; an actual Open enters the one foreground Open gate and publishes only after complete capture/final validation/admission. `focusOrOpen` may return an exact existing Session without starting an attempt |
| `remove_workspace_root` | `rootId` | `boolean` | Removes only the Root and its discovery caches; does not close Sessions created from its entries |
| `close_workspace_path` | None | `boolean` | Preferred one-path lifecycle command; releases only the invoking Window's Root/discovery state and preserves its existing Sessions, Tabs, and evidence |
| `pick_parquet` | correlation-only `openRequestId` | `{ canceled, overview }` | Picker dismissal creates no attempt; selection captures and admits a complete Parquet Structure Snapshot as a new Session |
| `pick_orc` | correlation-only `openRequestId` | `{ canceled, overview }` | Selection validates ORC framing and captures one complete admitted ORC-native arena as a new Session |
| `pick_avro` | correlation-only `openRequestId` | `{ canceled, overview }` | Selection validates Avro OCF framing, Schema, Blocks, and repeated sync markers before publishing a new Session; macOS keeps native post-selection validation authoritative instead of relying on a custom UTType filter |
| `pick_csv` | correlation-only `openRequestId` | `{ canceled, overview }` | Selection admits only the fixed `csv-standard-v1` contract and publishes a new Session |
| `pick_paimon_table` | correlation-only `openRequestId` | `{ canceled, overview }` | Picker dismissal creates no attempt; selection captures and admits the exact Snapshot/Schema/Manifest/active-child closure as a new Session |
| `pick_iceberg_metadata_json` | correlation-only `openRequestId` | `{ canceled, overview }` | Two native choices authorize the table root and then one explicit metadata JSON; Prisena never guesses the newest metadata file or asks a catalog, and publishes only the exact selected Snapshot closure |
| `pick_delta_table` | correlation-only `openRequestId` | `{ canceled, overview }` | Authorizes one local table directory, binds the exact current Log Version, and admits its required log/checkpoint/sidecar/data/CDF/DV inventory without accepting a renderer path |
| `pick_hudi_table` | correlation-only `openRequestId` | `{ canceled, overview }` | Authorizes one local table directory, selects one completed Timeline Instant through the format module, and admits its Timeline/File Slice/provider inventory without accepting a renderer path |
| `open_latest_revision` | `sessionId`, correlation-only `openRequestId` | `FileOverview` | Dispatches on target kind and performs a fresh complete Open; it leaves the source Session unchanged |
| `get_open_attempt` | correlation-only `openRequestId` | Constant-size `{ openRequestId, status, progress, failure? }` | Returns only the current/most-recent matching attempt; progress has phases/counters but no source paths or event history |
| `cancel_open_attempt` | correlation-only `openRequestId` | `boolean` | Returns true only when cancellation wins before publication; the main Open stays `canceling` until all work and subjects drain |
| `close_inspection_session` | `sessionId` | `boolean` | Removes only that native Session and reports whether it existed; a table Session also releases its format-native arena, provider inputs, member authorities, and retained local/remote source binding |
| `get_row_groups` | `sessionId`, optional opaque `fileReference`, `offset`, `limit` | `{ status: available, offset, limit, total, items }` | Purely slices retained Open-time structure; performs no stat/open/read and clamps limit to 500 |
| `get_column_chunks` | `sessionId`, optional opaque `fileReference`, `rowGroup`, `offset`, `limit` | `{ status: available, rowGroup, offset, limit, total, items }` | Purely slices retained Open-time structure; performs no stat/open/read and clamps limit to 500 |
| `get_parquet_pages` | `sessionId`, optional opaque `fileReference`, `rowGroup`, `column`, `offset`, `limit` | `{ status: available, rowGroup, column, offset, limit, total, items, warnings }` | Purely slices the complete physical Page inventory captured at Open; performs no Page-header rescan and clamps the returned page to 500 items |
| `preview_parquet_data` | `sessionId`, optional opaque `fileReference`, typed `scope`, `offset`, `limit`; `schemaField` scope carries `fieldPath` of at most 4,096 characters | Tagged `rows` or `unavailable` evidence | Requires an existing unchanged Session and valid Parquet-native scope; returns independently paged rows with scope semantics and limits, or explicitly withholds values when a Page has no trustworthy logical row range |
| `get_parquet_page_detail` | `sessionId`, optional opaque `fileReference`, `rowGroup`, `column`, `page` | Bounded `ParquetPageDetail` header, storage, payload-layout, decoded-position, and warning evidence | Requires an existing unchanged Session and valid physical Page address; returns explicit unavailable decoded detail for unsupported or over-budget content while retaining valid header/storage evidence; accepts no path, file offset, or byte range |
| `get_paimon_current_revision_account` | `sessionId` | Fixed-size Current Revision root with section status, provenance, capability inventory, causal limits, and bounded collection summaries | Projects the Session's immutable retained account with zero source I/O. A non-Paimon or foreign Session is rejected; no caller locator or mutable branch/Snapshot selector exists |
| `get_paimon_account_page` | `sessionId`, closed typed `request` with `offset` and `limit` | One typed Current Revision collection page | Projects the matching namespace from the retained arena with zero source I/O; defaults to 100, caps at 500, and rejects unknown page kinds, cross-namespace references, and invalid subject combinations. A `dataFileIdentities` page under a `bucketCoordinate` parent is ordered by `level` ascending with ties in retained order, applied at page projection for that parent only, so a bucket's file windows walk its LSM in level order; `parent: null` and every other page keep the retained order (ADR-0128, Phase 12) |
| `locate_paimon_account_item` | `sessionId`, closed typed `request` with `kind`, `parent`, the item's own opaque `reference` and `limit` | The one typed Current Revision collection page that holds that reference | Answers with the very page `get_paimon_account_page` answers with at `offset = index - index mod limit` over the same ordered window, the same `page_bounds` clamping (default 100, cap 500) and the same shape, so a caller holding a lineage member's reference rather than an ordinal makes one request instead of one per window (Phase 13). Zero source I/O and nothing newly retained. The reference is the item's own primary reference for its kind (`manifestOccurrenceReference`, `indexEntryReference`, `dataFileIdentityReference`, ...), never a parent or retained-value reference. A collection the Open budget terminalized answers with its terminal page, as every offset of it does; a reference that collection does not hold under that parent is a contextual error naming the collection rather than an empty window, and never echoes the caller's string. Rejects the same invalid kind/parent combinations the page command rejects |
| `get_quick_look_account` | `sessionId`, optional opaque `fileReference`, typed `request` with a `subject` — a `target` optionally carrying a `rowFilter` of at most 128 UTF-8 bytes — and a `detail` of `folded` (the default when the field is absent) or `all` | One bounded Quick Look Account: two axes, their crossed cells, an optional lineage ribbon on a `target` subject, a `rowFilter` and a `scale` on a narrowed one, and a four-state coverage | Projects the retained arena with zero source I/O (ADR-0087). The contract and its folding, bounding and margin arithmetic live in `prisena_model::quick_look`; each format module states its own axes, cells and words. Parquet is implemented: `target` crosses Row Groups with leaf Columns and a cell is one Column Chunk; a target's column heads carry a `parquetColumn` identity — the leaf's ordinal on the axis and its dotted path as the field id — so a column head opens the column's own page, the Schema field page, whose id the Overview mints from that same path (a leaf whose path is empty or longer than the 128-byte label bound publishes no identity, because a shortened path addresses a field that does not exist, and the account states how many columns were left without a destination); `parquetRowGroup` and `parquetColumnChunk` cross Column Chunks with page positions (`dict`, `p0`…) and a cell is one physical Page, and their column heads open nothing because a page position is a position rather than a node; a `target` also carries the footer / column index / offset index / bloom filter lineage. Paimon is implemented: `target` crosses partitions with bucket ids — a bucket head's label is `Bucket {id}` on the wire and its `short` is the bare id, because the shared picture knows no format and a bare `0` cannot be placed once it leaves the grid — and a cell is one Bucket Coordinate flagged `deletionVector` when the DV ledger names one of its active files and carrying `nestedCount` — the distinct LSM levels its active files occupy, a non-additive population the Paimon projection states on its source cell and the shared assembly keeps exactly where it keeps the identity: never on a folded range, never summed across members, never on a coordinate with no address (ADR-0128); `paimonPartition` and `paimonBucket` cross bucket coordinates with the LSM levels their files reached — a classified axis (`columnsNative: false`) whose cell carries a `paimonDataFile` identity only when it holds exactly one file; a `target` carries the snapshot → schema, manifest-list and index-manifest lineage, and answers `notRetained` with the population the Open budget stopped at or `unavailable` with the section's own reason. Every head is the sum of the cells it stands for, so both margins and the grid state one number for each reading; a Row Group's own declared row count and a Bucket Coordinate's own declared aggregate stay on their own pages' facts. A standalone Parquet Session and one admitted Parquet member of a Paimon/Iceberg/Delta/Hudi Session draw the same picture through the same `fileReference` rejection. ORC is implemented: `target` crosses Stripes with the schema's Columns and a cell is one column of one stripe, weighing that column's index and data Streams and carrying an `orcColumn` identity; `orcStripe` and `orcColumn` cross Columns with the Stream kinds that subject wrote — index-section kinds first, then data-section kinds, each group in first-appearance order — and a cell is one Stream, or a sum of the Streams a column wrote twice at one kind, which opens nothing and is noted. Every ORC load states `records: null`, because a column of a stripe declares no row count of its own and a head may not carry a reading its cells lack; the stripe's row count stays a fact of the Stripe's page. A `target` carries the Postscript → File footer → Stripe statistics lineage plus one Stripe-footers head whose members are the stripes. Avro is implemented: `target` crosses Data Blocks in file order — folded into ranges by the shared count rule when the folded state has more of them than it draws, an unfolded row carrying an `avroBlock` identity — with **size bands**, a classified axis (`columnsNative: false`) drawn by the shared band rule in `prisena_model::quick_look` (`size_bands`): band 0 is `[0, 1 KiB)` and band *k* is `[2^(9+k), 2^(10+k))`, occupied bands only, at most eight columns with the smallest merging upward into one `< 2^e` column and its note — the one ladder Avro, Iceberg and Delta all band their leaves on; a cell is one Block, or the Blocks a folded range holds in that band, and it opens only when it is exactly one. A `target` carries the Header → Writer schema lineage. Both formats draw a `complete` folded picture whenever their Session published at all, because ORC and Avro Open reject a population past its budget instead of retaining a prefix of it and a folded axis of any length is drawn rather than refused; an ORC Structure that retained no schema type answers `unavailable`, and a file with no Stripe or no Block is an empty picture rather than a failed one. CSV answers `notApplicable` because it declares no physical substructure. Iceberg, Delta and Hudi are implemented, target subject only, because those three formats have partition listing pages and no per-partition page — so every head and every cell of theirs carries `identity: null` and is a head rather than a drill. Iceberg's `target` crosses the partition tuples of the bound Snapshot's live files (`field=VALUE / field=VALUE`, `NULL` for a null value, `()` unpartitioned, in first-seen manifest-entry order) with **file classes**: the size bands of the live data files, then one `delete files` class when the Snapshot carries any; a data cell weighs bytes, rows and zero deletes, a delete cell weighs bytes and deleted rows with `records: null` and the `deleteFile` flag, and a `target` carries the table metadata → manifest-list lineage whose members are the Snapshot's Manifests with their entry counts. Delta's `target` crosses the partition tuples of the bound Version's active files (the log's own `partitionValues`, verbatim, which under column mapping is the physical column name) with **size bands**; a cell weighs bytes and null-preserving rows, states no delete count, and carries the `deletionVector` flag when a file in it declares one; a `target` carries the `_last_checkpoint` → checkpoints → JSON commits lineage. Hudi's `target` crosses partition paths verbatim with **file roles** — the active File Slice's `base` file, its `log` files, and `previous` for a slice no File Group is standing on; a cell weighs bytes and files and states `records: null`, because a Hudi artifact declares no row count; a `target` carries the Timeline (its Instants as members) → `hoodie.properties` → the packaged metadata table when the frozen closure holds one. The contract's `pendingClean` flag is never drawn: a pending clean names the files it would remove inside a plan the Session does not decode, and the account states that in its notes. All three draw a `complete` folded picture whenever their Session published at all — Iceberg, Delta and Hudi Open all reject a population past its budget rather than retaining a prefix — so `unavailable` is unreachable for them and their only `notRetained` is the `all` state's own bounds, and an inventory with nothing live in it is an empty picture rather than a failed one. A `fileReference` naming an ORC or Avro member of a table Session still meets the Parquet member resolution's own rejection. A `target` subject may carry a `rowFilter`, which narrows WHICH SUBJECT is drawn rather than which state it is in (ADR-0132): the shared assembly applies it before folding and before the bounds — rows whose label holds the text case-insensitively survive with their cells, every column head is kept so the column set is stable across filters — and the account then publishes `rowFilter { text, matched, of }` (member counts, before anything folded) and `scale { load, crossings }` (the whole subject's null-preserving load and the crossings its cells occupy, which is what the frontend's even share divides by, so a narrowed picture is coloured on the whole target). Both fields are absent on an unfiltered subject, which is byte-identical to the account this contract published before filters existed; an empty or over-long filter is a contextual error rather than a picture. Because the bounds are computed on the rows that matched, a filter is also the one exit a table whose whole `all` is refused has. There are exactly two states of detail, and never a third that is both elided and not fully loaded. **Folded** (the Route's ask, and what a request without the field parses as) counts rows past 24 and columns past 48 into at most that many even ranges — `rows:{a}-{b}` / `columns:{a}-{b}` keys, `#a–#b` labels, a `folded` count, the fold note — and a range carries no identity and opens nothing, so a folded axis of any length is drawn rather than refused. **All** (the strip's ask) folds nothing: every source head is a head, every source cell a cell, and every identity arrives as the source gave it, except where two source cells cross at one position. Past 2,048 rows, 256 columns or 32,768 cells the `all` state answers `notRetained` with the axis that overflowed — `rows`, then `columns`, then `cells` — its attempted count and its bound, publishes no axes and no cells, keeps the ribbon, and the folded picture stands. Both states are the same subject, so both carry a target's own lineage, and the account echoes the state that answered. Rejects unknown subject kinds for the Session's format and foreign References |
| `get_paimon_manifests` | `sessionId`, `offset`, `limit` | `{ status: available, offset, limit, total, items }` | Slices the retained selected-snapshot Manifest graph with zero source I/O, even after Snapshot expiration |
| `get_paimon_manifest_entries` | `sessionId`, opaque `manifest`, `offset`, `limit` | `{ status: available, manifest, manifestFileName, offset, limit, total, items, entries }` | Slices complete normalized entry occurrences retained at Open; a terminal artifact disposition remains explicit |
| `get_paimon_retained_value` | `sessionId`, opaque `retainedValueReference`, `offset`, `limit` | Bounded `{ reference, kind, offset, limit, total, bytesBase64 }` | Projects a window from complete native value bytes already retained by this Session; performs no source I/O |
| `get_iceberg_revision_account`, `get_iceberg_account_page`, `get_iceberg_retained_value` | `sessionId` plus the closed typed page/value request where applicable | Iceberg Bound Snapshot root, one bounded native account page, or retained-value window | Purely project the exact Session arena; reject foreign references, unknown page kinds, and mutable Snapshot/catalog selectors |
| `get_delta_revision_account`, `get_delta_account_page`, `get_delta_retained_raw` | `sessionId` plus the closed typed page/raw request where applicable | Delta Bound Version root, one bounded native account page, or retained raw window | Purely project retained log/action/member evidence; reject foreign references, unknown kinds, and a caller-supplied Version/path |
| `get_hudi_revision_account`, `get_hudi_account_page`, `get_hudi_retained_raw` | `sessionId` plus the closed typed page/raw request where applicable | Hudi Bound Instant root, one bounded native account page, or retained raw window | Purely project retained Timeline/File Slice/log evidence; reject foreign references, unknown kinds, and a caller-supplied Instant/path |
| `preview_paimon_file_rows` | `sessionId`, required opaque `fileReference`, `offset`, `limit` | Tagged `rows` or `unavailable` evidence, `rows` labelled `physicalFileRows` | Requires an existing unchanged Session and a `fileReference` minted by this Session's validated walk; reuses the Parquet inline-preview implementation and its limits, only relabelling the semantics |
| `preview_paimon_rows` | `sessionId`, typed table/Partition/Bucket scope with opaque references, `offset`, `limit` | Local logical rows, explicit exact/lower-bound total, bounded columns and cells | ADR-0110/ADR-0112/ADR-0113: stable sequential complete native splits, before/after whole-closure validation on blocking workers that pin the execution gate until actual completion, immediate busy refusal and no Run; default 50/max 100 rows, offset ≤500, ≤64 columns, ≤4,096 characters/cell, ≤2 MiB native response, 30-second async read timeout. Frontend uses shared rows with discriminated position evidence, freezes structured display ancestry at request start, retains at most 256 navigation offsets (not results), and displays “more rows” with stepped paging until exhaustion |
| `open_paimon_data_file_as_target` | `sessionId`, required opaque `fileReference`, correlation-only `openRequestId` | `FileOverview` | Resolves an Open-minted active-file identity, then performs a fresh standalone Parquet Open with independent admission |
| `open_table_member_as_target` | `sessionId`, required opaque `fileReference`, correlation-only `openRequestId` | `FileOverview` | Resolves only a member reference minted by the source table arena, then performs a fresh independent file-target Open through the member's admitted physical format |
| `run_query` | `sessionId`, `sql`, `previewRows` | `QueryResult` including `PlanEvidence` and `queryScanAccountAvailability` | Requires an existing unchanged Session; rejects empty or non-read-only SQL; dispatches on target kind to register the standalone source or exact bound Paimon/Iceberg/Delta/Hudi provider as `data`; serializes execution and clamps retained rows/Plan evidence. The Paimon-specific scan-account field remains conservative and is never inferred from Plan text |
| `new_workbench_window` | None | `{ windowId }` | Creates one empty native Window with a fresh Window-local Workbench and no Root, Session, or Tab state |
| `close_workbench_window` | None | `boolean` | Releases only the invoking Window's Workbench and Root ownership, then closes that native Window; application-wide Connections and Mount records are unchanged |
| `get_connection_registry` | None | Tagged settings availability; `ready` carries only the safe Connection/Mount projection and tombstone counts | Reads the startup-owned registry without resolving a Credential Source or performing network I/O; future, recoverable, damaged, second-process, and unavailable settings remain explicit |
| `recover_connection_registry` | None | Tagged ready registry projection | Runs only from `recoveryRequired`; restores the backup at the same document revision, quarantines the unreadable primary through the settings owner, reconciles cleanup, and exposes no file path or secret |
| `export_connection_settings` | None | Tagged `canceled` or `exported { documentRevision }` | Uses an owner-Window native save picker and exports only the bounded portable non-secret settings representation; the WebView supplies no path and receives no document bytes |
| `import_connection_settings` | `expectedDocumentRevision` | `null` on picker cancellation or `{ changed, registry }` | Uses an owner-Window native open picker, validates the bounded portable representation and optimistic revision, then atomically replaces non-secret settings and invalidates affected Roots/cursors; the WebView supplies no path or bytes |
| `reset_application_settings` | `expectedDocumentRevision` | `{ changed, registry }` | Optimistically and atomically replaces the settings document with the empty V1 registry while preserving cleanup/revocation obligations and invalidating affected Roots/cursors |
| `apply_connection_mutation` | One discriminated non-secret Connection/Mount mutation with expected document and, where needed, Connection Revision | Safe applied/canceled outcome with native identities | Unknown fields are rejected. Vault-static intent opens an owner-Window native sheet, then lets `ConnectionAuthority` own staging, atomic settings commit, compensation, and deferred cleanup; no secret is an IPC field or result |
| `check_connection` | Exact Connection ID/Revision plus bounded correlation request ID | `{ requestId, outcome: { availability, proof: localConstructionOnly } }` | Constructs one fresh Credential Generation from only the selected explicit source; it makes no network request and is not authentication proof |
| `discover_buckets` | Exact Connection ID/Revision, task/request identity, bounded optional filters/page size, optional opaque cursor | Safe capability/page plus opaque next cursor | Performs optional account-level signed discovery. Service continuation stays native and owner-Window/task bound; permission failure never disables manual Mount |
| `resolve_aws_bucket_region` | Exact Connection ID/Revision, bounded bucket, request ID, and owner-Window task ID | Typed resolved/unavailable outcome plus safe Remote Read Summary | Uses only an AWS Regional Connection's exact native authority and HEAD-bucket region proof; the renderer supplies no endpoint or credential, and resolution by itself does not mutate settings |
| `check_mounted_root` | Exact Mount/Connection Revision, task/request identity, optional Root generation | Typed `listObjectsV2` proof | Performs one bucket/prefix-scoped list and admits completion only while the same Window Root generation remains current; it is not a general authentication proof |
| `revoke_previous_connection_revisions` | Connection ID, current Revision, and bounded correlation request ID | Bounded revoked-Revision and affected-active-lease counts | Advances only process-local prior-Revision gates; it performs no settings or remote mutation |

The interface is process-local and has no version negotiation. Any payload
change must update Rust serialization, `src/api/` normalization,
`src/types.ts`, mock data, UI consumers, tests, and this document together.

## Evidence semantics

### Target Revision

The file stamp contains byte length and nanosecond modification time. The
displayed revision hashes canonical path plus that stamp with FNV-1a. It binds
commands to an observed local identity but is not a content hash. A same-size,
same-mtime replacement may not be detected.

An Inspection Session never advances this Revision in place. Overview evidence
and metadata pages already retained in the WebView remain attributable to the
old Revision and may still be browsed. Row Group, Column Chunk, and Page page
requests are pure projections of the native Open-time arena and perform no
source I/O. Preview, Page Detail, Query, Open Latest Revision, and a separate-
target Open remain live: they verify the relevant path stamp and may fail after
mutation. The old Tab and its complete structural evidence are not cleared.
Prisena does not retain a byte snapshot that would make the old path queryable
after mutation.

A Paimon Target Revision instead composes the canonical table directory, the
branch (currently always `main`), the snapshot ID, and the schema ID — for
example, rendered as `main@snapshot-7·schema-2`. It carries no directory
timestamp or size stamp. This is a composite identity, not a hash: a committed Paimon
snapshot is immutable, so the snapshot ID alone is already the commit identity,
and nothing about this Revision is ever a content digest.

Paimon structure and Retained Value routes perform no later source check. A
Snapshot can expire and a Manifest or data path can change without removing
the Session's retained structure. Live reads remain path-based: Physical File
Rows, Page Detail, and separate-target Open validate both the bound Snapshot
and selected child; Query validates roots, artifacts, primary data, sidecars,
active-file Schemas, deletion vectors, and index paths before and after
execution and discards a Run on detected drift. Confirmed invalidation is
latched at the affected native scope. A concurrent writer committing a newer Snapshot does
**not** invalidate the bound Session. **Open Latest Revision** selects a fresh
Snapshot and opens a new Session rather than mutating the existing one. These
witnesses are length/mtime path observations, not a byte snapshot, content
identity, descriptor binding, or guaranteed mutation detector.

The three sibling table formats retain their own revision vocabulary. An
Iceberg Bound Snapshot includes the explicit metadata SHA-256, table UUID,
reference, exact Snapshot/sequence/schema identity, and Manifest-list
location. A Delta Bound Version includes the exact decimal Log Version, log
fingerprint, and table ID. A Hudi Bound Instant includes requested and optional
completion times, action, table/timeline versions, and the retained closure
fingerprint. None is translated into Paimon's branch/Snapshot/Schema tuple, and
none makes the whole Target Revision a content digest. Open Latest performs a
fresh exact selection and publishes a new Session; it never advances an old
arena in place.

### Parquet metadata

- Overview and schema come from the parsed footer.
- Row Group and Column Chunk byte counts retain their distinct Parquet
  semantics.
- Column statistics are debug-formatted and truncated to 256 characters.
- Column Index and Bloom Filter values currently express `NotLoaded` or
  `NotPresent`; their contents are not decoded. Offset Index state may be
  `Loaded` when its declared aggregate size is at most 16 MiB and loading
  succeeds; retained Page locations support Page-row mapping but are not yet a
  dedicated content view.
- Open captures physical Page inventory by scanning compact-Thrift Page headers
  within every declared local Column Chunk range. Later structure paging only
  slices that immutable arena. It reports kind, encoding, physical offset, header
  and compressed/uncompressed byte counts, header value/row/null counts when
  present, and an explicitly sourced row range when one can be proven. It does
  not expose decoded dictionary/index content or raw encoded Page payloads.
- `ordinal` is the zero-based physical position among every scanned Page.
  `dataPageOrdinal` is present only for Data Page V1/V2 and counts only those
  data pages. Neither ordinal is a cross-Revision identity.
- Row-range source is one of retained Offset Index locations, Data Page V2
  header rows, a flat-column Data Page V1 value count, or unknown. Dictionary
  and Index Pages are not rows. A nested/repeated Data Page V1 without usable
  Offset Index evidence remains unmapped rather than treating values as rows.
- External Column Chunk paths produce a warning and are not followed.

### ORC, Avro, and CSV file targets

`prisena-orc`, `prisena-avro`, and `prisena-csv` are peer leaf Modules beside
`prisena-parquet`. They do not call one another and own no Session registry,
source authority, credential, Tauri lifecycle, or Run evidence. `prisena-core`
composes each pure subject with a canonical local path witness, Open Attempt,
Retained Account, Latest Revision lifecycle, and private streaming DataFusion
provider.

- ORC Open retains File, Schema, Stripe, Column, Stream, Row Index coverage,
  and Bloom coverage, plus the Postscript, Footer, and stripe-statistics
  Metadata byte extents it measured while reading them, so the Quick Look
  lineage can state what the trailer weighs without going back to the source.
  Data Streams remain unread until Preview, Query, or one
  exact Stream Introspect. The checked reader handoff comes from the immutable
  ORC/LZO forks recorded by ADR-0067. Presentation reuses the Parquet module's
  deep primitives—TargetHeader, OverviewMetricStrip, StructureLedger,
  VirtualTable, Pager, DrillLink, and the shared Structure Route Frame—while
  keeping Stripe/Column/Stream terms native. Stream Introspect has one
  request-identity state. The Editor retains Stream identity, sample status,
  and index/Bloom counts; the contextual Physical entries Tool presents an
  ORC-specific page of exact `compressedChunk`, `originalChunk`, or
  `uncompressedExtent` framing. Native parsing validates every three-byte
  chunk header and span and never infers decoded bytes for a compressed chunk.
  The direct Stored payload child re-presents only that result's retained
  sample with no second read.
- Avro Open retains exact OCF Header metadata, Writer Schema, and every Data
  Block framing extent and sync marker while skipping complete payloads. The
  synchronous checked Arrow Avro reader is streamed through a bounded channel;
  the producer returns after its first reader error. ADR-0090's audited
  `third_party/arrow-avro` source preserves the checked fork's allocation and
  decompression bounds and correctly assembles fragmented Header/Block sync
  markers. Its async and `object_store` features are disabled. Presentation uses the
  shared Target Header, four-metric strip, Structure Ledger, paged VirtualTable,
  Structure Route Frame, and typed `Block > Stored payload` child while
  preserving Header/Writer Schema/Data Block terminology. Avro Block Detail is
  inline and deliberately has no Physical entries variant.
- CSV owns no embedded structure claim. Open freezes `csv-standard-v1`, exact
  Header fields, all-`Utf8` Schema, row count, BOM evidence, and external record
  ending. Its Overview and Read Contract use the shared metric/ledger grammar
  without inventing Blocks, Pages, Introspect, format metadata, type inference,
  or NULL inference. Preview and Query replay that same interpretation.

The native command surface adds exactly 10 ORC, 7 Avro, and 3 CSV commands.
The format and frontend seams are exhaustive compile-time unions rather than a
runtime plugin registry or universal Structure model. Local and contained-S3
Workspace recognition dispatch to purpose-bound native adapters. Remote ORC
and Avro Open use guarded exact ranges; remote CSV Open uses a bounded 1 MiB
sequential reader and never stages the complete object. Active Paimon ORC and
Avro files mint File References, retain table-owned format arenas, project
native hierarchy and Preview in the Table Tab, and may open independent leaf
Targets from the frozen closure. These paths are implemented development
capability, not remote release acceptance; ADR-0066 and ADR-0071 retain the
remaining family and shipping gates.

`routeForPaimonDataFileIdentity` is the single frontend route-construction seam
for Current Revision rows, Outline/Quick Navigation, Breadcrumb re-entry, and
legacy Manifest activation. Only an active `available` ORC or Avro identity
receives a physical child route; terminal identities never fall through to an
empty Parquet projection. The browser adapter implements the same closed
interfaces with explicit `browserMock` fixtures so Browser Use can exercise the
UI, but it supplies no native evidence claim.

### Paimon structure

One immutable Current Revision arena is now the Paimon Structure owner. It
separates declaring Manifest occurrences, shared decoded artifacts, entry
occurrences, native data identities, pure identity references, and the narrower
File/Paimon Artifact capabilities. Membership is the exact pinned DELETE-set
algorithm with intrinsic metadata/path conflicts; provider agreement is a
separate cross-check and never rewrites that result. Inactive, DELETE-only,
rejected, and conflicting identities never receive File References.

Snapshot and Schema JSON text is the exact file's own authoritative raw
evidence, retained once behind bounded value references rather than copied into
Overview. Every other Paimon structure value — Manifest List/Manifest/Index
entries and `DataFileMeta` — is **decoder output** at the exact pinned revision,
not the Avro file's own bytes. Manifest role, complete native entries,
statistics disposition, changelog role, Index and DV declarations are read
through typed models, never by parsing `Debug` output. Partition `BinaryRow`
evidence remains retained, while the layout account additionally decodes typed
partition field values against the selected Schema and keeps fixed, dynamic,
unaware, and postpone bucket coordinates distinct. All of these routes are
bounded zero-source-I/O projections from the one arena.

A manifest that fails to decode becomes an explicit unavailable state on that
part of the structure rather than failing the whole open, but an undecodable
manifest still disables query for the whole table, because the paths it names
could not be validated. Its partial decoded descendants are discarded; stable
peer artifacts remain inspectable. Because an incomplete Manifest closure
cannot decide an active set, it mints no usable active File References. A
missing, corrupt, unstable, malformed, or over-budget active format child
instead retains that child's terminal unavailable File Reference, discards its
partial format evidence, and disables whole-table Query while stable peers
remain available.
Overview additionally reports the containment outcome and whether Query is
enabled, both decided once at Open; see Security and capability model for the
containment gate itself.

### Iceberg, Delta, and Hudi table structure

Each sibling table module owns one immutable, zero-source-I/O account arena:

- Iceberg pages preserve metadata/Snapshot/schema/spec/sort evidence, Manifest
  occurrences and artifacts, Manifest entries, data/delete identities,
  metrics, typed partition values, retained raw values, provider inventory, and
  exact equality/position-delete qualification.
- Delta pages preserve protocol and table metadata, JSON/checkpoint/sidecar
  artifacts, ordered Action occurrences, active logical files, tombstones,
  CDF and deletion-vector evidence, retained raw values, provider inventory,
  and exact-version capability outcomes.
- Hudi pages preserve table contract and completed-Instant identity, Timeline
  occurrences, Instant metadata, partitions, File Groups, File Slices, base/log
  artifacts, log-block summaries, operations, retained raw values, provider
  inventory, and exact COW/MOR capability outcomes.

Their root/page/raw commands only slice these arenas. Opaque member references
are arena- and Session-scoped; core resolves an admitted physical member
through the existing file-format module and can open it as an independent
Target. Query uses the exact retained revision's qualified provider and fails
closed for unsupported delete, mapping, protocol, table-version, MOR, member,
or inventory semantics. Local implementations receive only native-authorized
roots. Contained-S3 implementations receive only a caller-owned guarded store
over a frozen positive/negative closure. No leaf constructs credentials,
catalogs, default chains, or a second signer.

The frontend's strict Iceberg, Delta, and Hudi decoders reject unknown target,
page, capability, reference, and remote-envelope variants before reducer
state. Their Overview, revision, account, raw, and member pages use the Account
Grid, Breadcrumb, and route-independent Outline, but never translate an
Iceberg Manifest into a Delta Action or Hudi File Slice.

### Inline Parquet data preview

`preview_parquet_data` produces either bounded `rows` evidence or an explicit
`unavailable` result. File, Schema field, and Row Group scopes return logical
rows; a Column Chunk returns values for one leaf column; and a physical Page
returns its column values only for an evidenced logical row range. The response
records those semantics separately from any Page row-range evidence source.
Every retained row carries a parallel `rowGroupOrdinals` entry derived from the
native footer and selected scope; it is structural evidence, not a projected
Parquet data column. A parallel `pageOrdinals` entry records the owning physical
Page only when the selected Page or trustworthy Page row ranges prove it;
`null` means the relationship is unknown, never guessed from a Data Page ordinal
or file offset. A parallel `pageRowOffsets` entry records Page-relative row
position only when the same evidence proves it. Column Chunk scope presents
physical Page, Column-Chunk-relative row offset, and Page-relative row offset;
Page scope omits the redundant Page identity and shows only Page-relative row
offset. The Row Groups collection route presents Row Group evidence as
the first, drillable `RG` column so a mixed window can enter the owning Row
Group. A single Row Group route omits the redundant navigation column. Column
Chunk metadata is presented as one card per physical leaf. Column Chunk and
Page previews use the shared virtual table grammar with sortable structural
row-offset and typed value columns; column identity remains in the Preview
context rail and the value-column header rather than a second embedded card.

A preview defaults to 50 and caps at 100 rows. File/field/Row Group projection
retains at most 64 Parquet leaf columns. Null remains JSON null; every non-null
Arrow value is formatted to a string and truncated at 4,096 Unicode characters.
An approximately 2 MiB response budget may stop retained rows before the
requested limit and sets `byteLimited`; `total` continues to describe the
logical row count of the selected scope. If projected column metadata alone
cannot fit the budget, the command returns unavailable code
`previewMetadataBudgetExceeded` rather than a misleading empty row page. At
most 16 warnings are retained; overflow is summarized instead of silently
dropped. These values are diagnostic and potentially lossy, not a typed export
or the contents of an Execution Run.

A current-data preview has no Run ID, SQL, Plan evidence, batch summaries, or
Run lifecycle. Its state remains with the owning File Tab while the movable
Preview Tool View renders it. Failure, unavailability, replacement, or
dismissal changes only that Preview slot and never displays, removes, or
replaces its Session's Latest Run.

Inline preview at a Paimon data file reuses this exact implementation and its
limits unchanged; only the reported `semantics` differs, labelled
`physicalFileRows` rather than `logicalRows`. **Physical File Rows** are the
rows as one Paimon data file stores them, before merge, delete-marker
application, deletion-vector masking, or schema-evolution mapping, including
Paimon system columns: evidence about the file, not the table's rows. This is
deliberately one preview contract rather than two. Query remains the only
route to the table's merged rows, and system columns never appear there.

### Query result

The backend drains every final output batch. `totalRows` and `totalBatches` are
therefore true totals for the final output stream. They do not count internal
operator batches.

At most 500 rows are retained. Null stays JSON null; every non-null Arrow value
is formatted to a string and truncated at 4,096 Unicode characters. Result
column count and total response bytes are not capped. The result window is a
diagnostic preview, not a typed or lossless export.

### Arrow batch summary

At most 64 final output batches receive descriptors. Each descriptor includes
shape, null count, approximate memory sizes, and deterministic schema/layout
fingerprints. Arrow arrays and buffers remain native.

The current `partition` value is always `0` because the command observes the
single final output stream. It must not be presented as the original execution
partition identity.

### Plans and metrics

One terminal Execution Run contains four DataFusion-native Plan Artifacts:
unoptimized logical, optimized logical, planned physical, and executed
physical. Each Artifact retains bounded native text as authoritative evidence
and records whether that capture is complete or truncated.

Versioned `prisena.operator-graph/1` Plan Projections are derived in Rust from
typed DataFusion `LogicalPlan` and `ExecutionPlan` objects. Presentation never
parses indentation or operator labels to invent topology. Projection node
references are scoped to one Artifact and Projection version; matching paths
do not assert identity across phases or Runs.
The `outputSchema` node attribute is formatted by the Rust projection from the
typed DataFusion/Arrow schema as a bounded tree showing field names, native
types, nested structure, and nullability; the WebView preserves that structure
without parsing Rust `Debug` output.

The planned and executed physical evidence is captured from the same
`Arc<dyn ExecutionPlan>` that is passed to execution. Output is completely
drained before executed-plan metrics are collected. Run Metric names, labels,
partition annotations, values, and units preserve their DataFusion evidence;
the Profile view does not invent unsupported cost percentages.

The WebView renders a compiled Map for a supported operator projection, a
metrics-oriented Profile where actual metrics exist, and virtualized Raw text.
The Map compiles Artifact-local parent/child order, sibling metadata, search
text, and descendant counts in O(nodes + edges) behind the existing
`projection + selected node` presentation interface. Find indexes only
`nativeKind` and `nativeLabel`, then highlights and navigates matching captured
operators without removing or reordering topology; it never copies attributes
or Run Metrics into a second search corpus. Branch folding is enabled only for
a tree or forest. For those projections the Map draws only captured typed
`input` edges, emphasizes the captured root-to-selected-node path, and exposes
that same evidence through an Artifact-local Captured Projection path navigator.
For a non-empty Find query, every matching captured node hidden by folding is
assigned exactly once to its nearest visible collapsed ancestor. The ancestor's
card reports that hidden-match count; a match on the ancestor itself remains a
direct match and is not counted as a descendant match. **Next** and **Previous**
continue to reveal the typed captured path before selecting a hidden result.
When an overwide card places the full badge outside a narrow Map viewport, a
constant-size match marker remains at the card's logical leading edge; wider
containers show the full badge instead of duplicating both indicators.
This summary is derived in the same bounded linear Map derivation and
introduces no new state or interface seam.
The navigator is derived only from those typed captured edges; ancestor
controls reuse the Map's existing reveal and selection behavior. Its rendered
DOM is bounded to at most five node crumbs plus one non-interactive omission
marker even when the captured path reaches the 2,048-node Projection limit.
When Projection completeness is `truncated`, the navigator labels the path as
truncated rather than presenting it as a complete native route.

Connector DOM is limited to the viewport-derived rendered target nodes; folded
descendants therefore produce neither nodes nor connectors. Multi-parent or
cyclic Projections retain search, selection, scale, and virtualized scrolling,
but are flattened into an ARIA listbox and disable ambiguous folding and
connector-tree rendering. They therefore expose neither collapsed-branch nor
hidden-match summaries. Their path navigator explicitly reports that no
canonical parent path is available; it does not select an arbitrary traversal
parent or parse Raw text to invent one. Fit Width is a persistent viewport mode
with an 80% readability floor. When the floor prevents a true fit, horizontal
scrolling remains and the control and live status explicitly report that
limit. The rendered node window is derived from viewport height, row scale,
and overscan rather than a fixed slice, while the selected tree item or list
option remains in the DOM for `aria-activedescendant`.

Every Artifact-local selection source converges on the same vertical and
horizontal node reveal. The View measures the selected rendered node and uses
pure horizontal geometry: when the padded card fits the viewport, nearest
scrolling reveals the complete card; when the card is wider than the padded
viewport, its logical leading edge is aligned to an approximately 14-pixel
gutter so the operator identity remains visible. Selection changes and layout
changes such as scale, fold state, or viewport size may run that reveal again.
The current horizontal scroll offset is not reactive selection state, so
ordinary manual horizontal scrolling does not continuously snap back. The View
does not use `scrollIntoView`, parse Raw evidence, or infer a relation to
another Artifact to perform this positioning.

Collapsed-branch descendant and Find-match counts describe only nodes retained
in the bounded typed Projection. When Projection completeness is `truncated`,
the UI calls those counts captured or retained and never presents them as a
native-plan total. It does not parse authoritative Raw text to fill omitted
nodes or infer missing edges.

Each Map also derives an Artifact-local overview rail from its current visible
operator order, viewport, selected operator, and visible search results. The
rail aggregates visible-search marks into at most 64 bins and adds one
constant-size viewport plus one selected-operator indicator. It does not encode
topology, hot paths, cost, or cross-Artifact alignment.

Each Map node card derives one primary `capturedObservation` preview directly
from that node's bounded `RunMetric[]`. The implementation prefers the first
captured nanoseconds observation, then bytes, then rows, and otherwise the first
captured observation; this is presentation priority only. When a different
captured observation is the first native `output_rows`, the card may expose it
beside the primary preview as a second typed observation. It is not merged with
partitions or inferred as a total. The projection retains both original typed
`RunMetric` values and their capture indexes/count without aggregating, sorting,
or merging observations. The card renders each exact raw value string and unit,
visually digit-grouping plain decimal text without coercing it, plus the primary
scope/partition and the number of still undisplayed observations. Its hover
description retains mode, scope, aggregation, partition, and ordered labels for
both displayed observations. The tree-item accessible name includes their
capture positions/counts, metric names, exact values, units, and
scope/partition, then directs complete qualifiers to the selected-node
Inspector; it does not repeat the potentially long ordered label set on every
keyboard step. Full observations remain in the selected-node Inspector and
Profile. In particular, Map metric values never pass through JavaScript
`Number`, and a partition observation is never presented as an operator total.

The Profile compiles one Artifact's captured Run Metrics into qualified captured
metric sequences. A sequence identity includes native name, unit, mode, scope,
aggregation, partition presence/value, and the ordered label pairs. Matching
identity means equality of the fields retained by the Projection; a truncated
Projection may have lost distinctions that existed in native evidence. It is
Artifact-local syntax, not a cross-node, cross-phase, or cross-engine semantic
equivalence claim. Sequence order follows first capture
in Plan traversal order; observations default to Plan order. Value-descending
order is an explicit user action and is available only for complete,
integer-valued rows, bytes, nanoseconds, or count evidence. It uses `bigint`
comparison so 64-bit evidence is not rounded through JavaScript `Number`.

Relative Profile bars are derived only when a complete qualified sequence contains
at least two non-negative integer observations in one of those quantitative
units. Zero remains zero width; a distinct hairline marks a positive value
below the proportional bar's visible resolution. Incomplete, single-observation, negative,
non-numeric, timestamp, ratio, and native-unit sequences retain exact values
without a relative bar. Bars are relative to the sequence maximum; they are
never a Run-duration share, cost share, sum, average, or cross-key
normalization. Missing operators do not produce zero-valued observations.
Run duration, result rows, and output batches remain contextual summaries only.
The Profile model caches ordered sequences, derives its rendered window from
viewport height, coalesces scroll updates in the View implementation, and
keeps the current option mounted for `aria-activedescendant`.
Virtualization bounds rendered DOM rows, not model memory: the compiled Profile
retains the Projection's bounded observations (at most 2,048 nodes × 64 metrics
under the current capture contract), and has no separate frontend byte budget.

Map search, fold, scale, viewport, selection, overview-rail, and Captured
Projection path navigation state are scoped to one Plan Artifact. In Phase
Pair, A and B therefore remain independent; navigation or scrolling on one side
changes only that Artifact, including automatic selected-node reveal in each
Twin Canvas side. These controls do not create cross-Artifact alignment,
comparison, node identity, or metric delta. Raw remains available as the audit
path when a Projection is absent, rejected, partial, or truncated. Browser Plan
evidence is explicitly marked as mock.

For single-Artifact inspection, the mounted `PopulatedPlanPane` owns two
in-memory maps keyed by Artifact ID and bound to its displayed Run: the last
selected node ID and the last explicitly chosen Map/Profile/Raw representation.
Node reads and writes validate against the Artifact's supported Projection; a
missing or stale entry falls back to a valid declared root and then the first
captured node. Representation reads and writes also validate current
capability; a missing or unavailable entry defaults to Profile when captured
metrics exist, otherwise Map when a non-empty Projection exists, then Raw. The
node selection stays latent in Raw, and both values are restored only when the
user returns to that same Artifact without leaving the Plans destination. No
node label, kind, ordinal, or ID is used to infer correspondence with another
Artifact. A new `runId` remounts the Pane and clears both maps; navigating to a
different Workbench destination unmounts the Plan surface and therefore also
ends this ephemeral state.

Profile keeps the Plan selection unchanged when the focused metric sequence
does not contain an observation for that operator. When its listbox receives
focus, a Profile-local active cursor exposes the first captured option through
`aria-activedescendant` without setting `aria-selected` or changing the
Inspector. Click or explicit keyboard navigation chooses a captured observation
and only then updates the shared Artifact-local node. Map search, folding,
scale, scroll, and Profile metric and sort choices remain view-local and may
reset when their view remounts.

For single-Artifact Map and Profile, `PlanInspectorProjectionContext` publishes
only the current Tab/Run, mode, Artifact, Projection node, and representation
IDs. `SharedTabOutline` validates those IDs against the active Run Tab's exact
immutable `PlanEvidence` and composes the selected-node Inspector below the
default-collapsed structural tree. The central structured Plan grid therefore
retains only Map/Profile content. Raw publishes no active single-node Inspector,
and Phase Pair keeps its independent A/B evidence trays. The bridge stores no
duplicate Artifact, Projection, metric, or native evidence, makes no native
call, and cannot create cross-Artifact identity; it is discarded when the Plan
surface unmounts or the active Tab changes.

### Same-Run Plan Phase Pair

Plan Phase Pair is a frontend-only presentation over the `PlanEvidence`
already returned for one Execution Run. The Evidence Overview enumerates every
captured Plan Artifact and its native phase, Raw completeness, supported
Projection, Run Metric observation count, and execution binding. The user
assigns two distinct Artifacts as A and B before opening the Twin Canvas.

The Twin Canvas renders a shared Map only when both Artifacts expose the
supported `prisena.operator-graph/1` Projection; otherwise it renders their
independently virtualized Raw evidence. Its divider is adjustable, while node
selection and scrolling remain local to each Artifact. Profile is intentionally
not a paired mode because the current contract does not establish comparable
Run Metric scope, partition, aggregation, or timing semantics.

Twin Canvas evidence state is representation-scoped. A Map panel reports its
derived Projection completeness; a Raw panel reports authoritative Raw capture
completeness. The panel badge and surface accessible name identify both the
evidence source and completeness, and a requested Map fails closed to Raw when
either Artifact lacks a non-empty supported Projection. Evidence Overview keeps
Raw and Projection completeness in separate columns rather than collapsing them
into one Artifact-level status.

In paired Map mode, each side composes the same single-Artifact
`PlanNodeInspector` behind an independent collapsible evidence tray. The tray
shows only captured Projection fields for that side: native kind and label,
attributes, exact metric value/unit/mode/scope/aggregation/partition/labels,
and Artifact-scoped node and Artifact references. Projection completeness is
shown separately from Raw capture completeness. A truncated Projection is not
completed by parsing Raw text, and absent observations are not synthesized as
zero. Each side also composes the same bounded Captured Projection path
navigator. Tray expansion, path navigation, Map selection, and scroll remain
Artifact-local.

Side-by-side placement creates no cross-phase Projection Node Reference,
Comparison Alignment, or Derived Comparison Result. Equal native labels,
ordinal paths, visual positions, metric names, and units do not prove operator
identity or metric comparability. Missing observations are unavailable rather
than zero, and Raw remains authoritative for each side.

This behavior creates no backend state and makes no additional native call.
The selected Query Worker Job remains the only source of that Run's Query and
Plan evidence; closing the view or replacing the Latest Run discards the
Phase Pair. Cross-Run and cross-engine Plan
Comparison, persistence, linked navigation, and semantic deltas are deferred.

## Capacity and performance limits

| Limit | Value | Purpose |
| --- | ---: | --- |
| Open Budget schema / default policy | `2` / `open-budget-v2` | One validated policy is frozen per accepted attempt; a native Settings change affects later Opens, not a published Session. V1 is not interpreted as V2 |
| Remote Read Budget schema / policy | `2` / `2` | Every remote Open, live read, Query, or later Physical Detail operation freezes model-owned request/attempt/byte/object/time/concurrency/cache limits; it grants no object authority |
| Retained bytes per Session | 256 MiB | Reject a complete snapshot before publication rather than evicting, refetching, spilling, or retaining a prefix |
| Accounted attempt high-water / metadata source bytes | 512 MiB / 512 MiB | Bound simultaneous retained-plus-temporary reservations and bytes observed while capturing structure |
| Open deadline / blocking tasks / open subjects | 60 seconds / 4 / 4 | Bound one foreground attempt; a dependency call already in progress may delay cancellation drain |
| Process retained bytes / Inspection Sessions | 1 GiB / 32 | Joint process admission under the same gate that publishes Session and Retained Account |
| Parquet subject / footer retained bytes | 192 MiB / 64 MiB | Bound one complete standalone or nested Parquet structure arena and its encoded footer source |
| Parquet Schema fields / Row Groups / Column Chunks | 8,192 / 16,384 / 262,144 | Count admission for a complete subject before it can publish |
| Default native metadata page | 100 items | Stable default for command callers, including Paimon Manifests and Manifest-entries paging, which reuse this contract |
| Maximum native metadata page | 500 items | Bound IPC response size, including Paimon Manifests and Manifest-entries paging |
| Physical Pages retained per standalone Parquet subject / across Paimon Parquet children | 500,000 / 500,000 | Aggregate Open-time Page admission; the former 100,000-per-Column-Chunk lazy-scan cap is removed |
| Decoded Page header | 64 KiB | Bound compact-Thrift header reads for one physical Page |
| Offset Index data per Parquet subject / Session | 16 MiB / 64 MiB declared aggregate | Permit bounded Page-row mapping; larger or failed loads remain explicitly not retained |
| Paimon Manifest occurrences / unique artifacts | 8,192 / 8,192 | Retain every occurrence while decoding a repeated stable artifact once |
| Validated Paimon manifest entries per Session | 20,000 | Bound the complete validated walk; exceeding it rejects the candidate rather than publishing a prefix |
| One / all unique Paimon manifest artifacts | 64 MiB / 128 MiB | Bound ordinary encoded artifact work from observed size; repeated declarations share one decode, but this does not stop a decompression bomb |
| Paimon snapshot / schema JSON bytes retained | 8 MiB each | Bound the complete authoritative exact-root text retained from each untrusted file |
| Paimon Data File identities / active files / File References | 20,000 each | Bound active-set merge and identity-scoped drill-in independently from Manifest occurrence count |
| Paimon retained native values / one projection window | 64 MiB / 64 KiB | Keep complete normalized native entry evidence while bounding one zero-I/O WebView projection; the native Session applies its frozen window when the caller sends zero |
| Current Revision incremental retained bytes / identity references / partition identities / bucket coordinates | 16 MiB / 20,000 / 20,000 / 20,000 | Bound the optional Current Revision explanation independently while retaining or rejecting each section transactionally rather than publishing a prefix |
| Current Revision Index occurrences / DV declarations / Paimon Artifact References | 8,192 / 20,000 / 20,000 | Bound the complete typed ledgers and separate non-File artifact authority; a whole optional section may be terminal `notRetained` |
| Paimon child Row Groups / Column Chunks / Pages | 65,536 / 262,144 / 500,000 | Joint admission across all unique active Parquet child arenas |
| Paimon containment rejections retained | 64 | Bound the rejected-path evidence listed on a violation; further violations are reported as a truncation rather than dropped silently |
| Paimon partition `BinaryRow` hex preview | 32 bytes | Bound the undecoded partition-bytes preview shown per manifest entry |
| Quick Look folded rows / columns per account | 24 / 48 | Consecutive heads beyond fold into ranges; a range stands for any number of members and opens nothing (ADR-0087) |
| Quick Look folded cells per account | 1,152 | The folded picture is exactly its two bounds crossed |
| Quick Look `all` rows / columns per account | 2,048 / 256 | The `all` state folds nothing; an axis past its bound answers `notRetained` and the folded picture stands |
| Quick Look `all` cells per account | 32,768 | Bound one zero-I/O projection and its IPC size |
| Quick Look ribbon heads / members per head | 16 / 12 | Members beyond fold into one chip |
| Quick Look head label / ribbon lead | 128 / 64 UTF-8 bytes | Bound verbatim evidence fields |
| Quick Look row filter | 128 UTF-8 bytes | Verbatim evidence travelling the other way; a needle longer than any label could only match nothing (ADR-0132) |
| Quick Look narrowed accounts per Session | 8 | A filter is typed, so narrowed subjects are capped and the oldest evicted; an unfiltered subject is never evicted (ADR-0132) |
| Default / maximum inline-data preview | 50 / 100 rows | Bound one current-scope read and frontend page; also the Physical File Rows preview at a Paimon data file, which reuses this contract unchanged |
| Inline-preview leaf columns | 64 | Bound wide file, Schema-field, and Row Group projection |
| Schema-field `fieldPath` input | 4,096 characters | Reject an oversized native selection key before schema matching |
| Inline-preview formatted cell | 4,096 characters | Bound one displayed value |
| Inline-preview response accounting | approximately 2 MiB | Stop retained rows early and report `byteLimited`; not a hard serialized IPC ceiling |
| Parquet inspection warnings | 16 per response | Bound repeated Page/preview diagnostics |
| Open local Workspace Roots | 1 | Opening a folder replaces the one already open |
| Default / maximum Workspace entry page | 100 / 500 items | Bound each discovery response and continuation step |
| Raw directory entries inspected per scan | 10,000 | Bound synchronous filesystem enumeration work; exceeding the cap marks the listing truncated |
| Discoverable entries retained per native directory | 5,000 | Bound one sorted directory listing after filtering |
| Cached directory listings per native Root | 256 | Bound lazy directory state retained in one Root generation |
| Cached discovery entries per native Root | 20,000 | Bound opaque Entry records retained in one Root generation |
| Active opaque Cursors per native Root | 1,024 | Bound continuation state; oldest cursors are evicted and every consumed cursor is removed |
| Frontend entries per parent / Root | 500 / 2,000 | Bound the Explorer projection below the larger native safety limits |
| Visible Workspace Panes | No fixed count | Recursive main-window layout; practical usability is viewport- and retained-Session-limited, and empty leaves contract |
| Frontend Row Group page | 100 items | Bound UI state and rendering |
| Frontend Column Chunk page | 100 items | Preserve complete navigation for wide schemas |
| Frontend physical Page page | 100 items | Bound Page inventory state and rendering |
| Retained result rows | 500 | Bound WebView result state |
| Retained batch descriptors | 64 | Bound WebView Arrow evidence |
| Formatted result cell | 4,096 characters | Bound individual JSON values |
| DataFusion Plan Artifacts per Run | 4 | Bound the currently captured native phases |
| Native Raw text per Plan Artifact | 1,048,576 UTF-8 bytes | Bound each authoritative transport capture; truncation remains explicit |
| Projection nodes per Plan Artifact | 2,048 | Bound Map/Profile structure |
| Projection edges per Plan Artifact | 4,096 | Bound graph relationships |
| Plan Map overview search bins | 64 | Bound visible-search navigation marks; viewport and selection each use one constant-size indicator |
| Attributes / Run Metrics per node | 16 / 64 | Bound node detail and profile evidence |
| Metric labels | 16 per Run Metric | Bound native metric dimensions |
| Node kind / node label | 256 / 4,096 UTF-8 bytes | Bound native operator display fields |
| Attribute name / value | 128 / 4,096 UTF-8 bytes | Bound native property fields |
| Run Metric name / value | 256 / 512 UTF-8 bytes | Bound native metric fields |
| Run Metric label name / value | 128 / 512 UTF-8 bytes | Bound native metric dimensions |
| Plan warning collection | 16 per scope | Bound repeated truncation diagnostics |

Workspace discovery pages are retained lazily, while Root refresh discards the
prior generation. A directory scan that cannot inspect or retain its complete
eligible listing returns `truncated: true`; paging does not remove that warning.
The caps bound counts, not the byte size of names, display paths, or one complete
response. There is no watcher and no guarantee that an already returned listing
still matches the filesystem; activation revalidates the selected candidate.

Tables, Map operators, Profile observations, and Raw Plan lines use viewport
virtualization. Inline preview has independent row, projection, cell, and local
response-accounting limits. Structure paging performs no source I/O; Page
inventory scan cost and aggregate admission are paid once during Open. Query work
itself is not bounded by these UI limits: DataFusion still scans, computes, and
drains the complete result. There is currently no query timeout, cancellation,
memory budget, spill budget, scanned-byte budget, or total IPC response-byte
budget. Plan Artifact text, Plan Projections, and inline preview have their own
local capture limits, but complete schema text, SQL, metadata strings,
Workspace display strings, and result width can still exceed the collection
bounds in the table above.

These numbers are defaults, not route constants. `OpenBudgetPolicy` owns them in
`prisena-model`; `Workbench::replace_open_budget_policy` validates and replaces
the policy for future attempts, which is the native seam for a future settings
panel. Each in-progress attempt and published Session keeps its frozen version.
The default process admission allows at most 32 Sessions and 1 GiB of remeasured
retained accounts. The measurement is deterministic policy accounting over the
owned graphs, not allocator-exact RSS, and the recursive Pane layout is not an
additional memory bound.

## Error model

The frontend displays command errors without changing unrelated Sessions. A
failed query attempt remains on the initiating File Tab's Query route, does not
create a stored failed Run, and does not erase that Session's prior successful
Latest Run. A failed or unavailable inline preview remains File-route inspection
state and likewise cannot mutate Latest Run. Backend errors include Session
context for lookup, revision validation, selection, Page-header scanning,
row-range qualification, parsing, registration, planning, execution, and value
formatting failures.

Workspace discovery failures remain scoped to the requested Root collection.
The reducer rejects stale completions by Root, parent, request ID, Cursor, and
generation. A removed Root ignores later completions, and removal never closes
or rewrites Pages or Sessions. Activation failures do not create a Page. An Entry or
Cursor from a prior Root generation is rejected instead of being resolved by a
display path.

Error strings cross the interface as evidence and are not localized. They must
not include credentials or unrelated machine state.

## Security and capability model

The current trust model is one trusted local user. Tauri grants the default core
capability, title-bar start-dragging, and the open dialog only to the exact
`main` label and native-minted `prisena-window-*` labels, not arbitrary
Windows. A local Workspace Root path may enter native state only through
`pick_local_workspace_root`; direct Target paths may enter only through the
generic native file/directory picker. The WebView receives
display strings but can invoke enumeration or activation only with opaque
Root, Entry, Cursor, and Session references owned by its invoking Window.
When scanning a directory or activating a
candidate, native code revalidates that it remains canonical, non-symlinked,
and beneath the authorized Root. The Open Latest action addresses an opaque
Session handle and reacquires only that Session's retained canonical local
source or exact remote Connection Revision/Mount binding before a fresh Worker
Open Job. Page inventory and inline Preview also accept only an opaque
Session ID plus validated structural ordinals or a typed Parquet scope; the
WebView cannot supply byte offsets or a replacement path. There is no arbitrary
WebView path/object-key command, broad filesystem capability, shell command,
watcher, or data-cache persistence interface. Contained S3 access exists only
behind a committed native Connection/Mount and a revision-bound `AccessLease`;
non-secret settings and Keychain credential authority remain native-owned.
The Host's `prisena-core::remote_discovery` reads metadata only, while the
delegated Worker source adapter performs contained object-body reads under
its own read budget and revision checks.

A Paimon table directory enters native state through the generic local source
picker or Explorer acceptance of a directory the Root's verified recognition
catalog classified as a selected table target. The WebView passes only opaque
Root and Entry references; the Host revalidates the authorized source and
delegates its exact scope to the Worker. The Paimon adapter validates and
publishes the bound Snapshot/Schema/Manifest closure inside its Worker Session.
Opening one data file as an independent target accepts only a File Reference
minted by that validated walk and requires its standalone format to be in the
selected build; it never accepts a renderer path. An opened Paimon table's own metadata is untrusted
input in exactly the same sense as a Parquet footer. Reads are confined by
open-time validation over the pinned snapshot — temporal, not physical,
containment, since the dependency itself cannot be confined at the filesystem
layer. The gate's allowlist rules and its known symlink and denial-of-service
exclusions are recorded once in [Security Policy](../../SECURITY.md) rather than
restated here.

Delta and Hudi local directories enter through the generic native source
picker or opaque recognized Workspace entries. Iceberg local Open selects one
explicit metadata JSON through the generic file picker; acceptance binds its
authorized parent and never guesses the newest metadata file. Remote Open starts only from an opaque
entry recognized beneath a committed Mounted Root. The Host creates a
delegated source grant, and the matching Worker adapter supplies contained,
revision-aware storage to `prisena-iceberg`, `prisena-delta` or `prisena-hudi`.
The format leaf receives no Access Lease, Connection, credential or arbitrary
object-key interface. Every unknown read and all mutation methods are denied.

Those containment and stamp checks are path-based, not descriptor-relative.
The filesystem can therefore change between validation and `read_dir` or file
open, including the Open-time Page-inventory scan and later Live Source Reads;
same-size/same-mtime replacement or a change restored before a witness check
can also evade the current `FileStamp`. The
application does not eliminate that TOCTOU race and assumes the trusted local
user is not racing authorized paths. A production implementation must
traverse and open components with descriptor-relative no-follow semantics and
derive containment, type, and stamp from the same opened descriptors. Until
then, race-free Root containment is a release blocker rather than an
implemented guarantee.

Plan Phase Pair only re-renders evidence already held by the WebView. It adds
no Tauri command, filesystem or network access, native retention, or stored Run
state.

The development configuration has `csp: null` and bundling disabled. These are
release blockers, not recommended production settings. See
[Security Policy](../../SECURITY.md).

## Extension discipline

Future features should deepen existing modules or introduce one deliberate seam
when a second production adapter actually exists:

- **Directory datasets:** define source membership, schema reconciliation,
  partition discovery, and revision identity before promoting discovery entries
  into one logical source.
- **Additional remote inspection:** preserve the current native-only contained
  S3 authority and format-owned read seams. Any other protocol or collector
  requires its own authority, revision, containment, budget, threat-model, and
  release decision; it must not widen Host discovery or the Worker's format
  source adapters into a universal storage/plugin interface.
- **Saved Runs:** define an immutable, versioned snapshot bound to a source
  revision and owning Inspection Session before adding storage.
- **Large Plan Artifacts:** introduce paged native-Artifact reading only when
  measured payloads or Run history justify an artifact store and cursor
  protocol.
- **Semantic Plan Comparison:** require fixed Comparison Anchors, evidenced
  node alignments, qualified Run Metric compatibility, and explicit coverage
  before adding cross-Run or cross-engine deltas and linked navigation.
- **Deep Arrow inspection:** keep arrays native and expose paged structural
  descriptors instead of copying full buffers into the WebView.
- **Encoded Parquet Page inspection:** keep dictionary, index, and encoded data
  payload parsing behind the Parquet-native inspection module; do not infer
  logical rows from value counts or generalize a cross-format Page contract.

Do not create empty pass-through layers for hypothetical variants. A new seam
must reduce caller knowledge, concentrate behavior, and be testable through its
interface.

## Known architectural debt

- Tauri is the only maintained full consumer of the Rust kernel. The current
  result types and access patterns therefore satisfy the serialized command
  interface, but are not a promised shell-neutral SDK. A second real consumer
  may demonstrate a need for additional typed accessors; ADR-0039 deliberately
  defers those interface changes until that evidence exists.
- Iceberg and Delta currently depend on exact unreleased upstream revisions,
  and Hudi on an audited vendored snapshot. Their replacement gates, license/
  notice obligations, broader independent-reader checks, signed/entitled native
  credential matrix, notarization, and clean delivered-artifact audit remain
  architectural and release debt; the passing exact Silo and local debug-bundle
  native functional matrices do not close it.
- JavaScript version is `0.0.0` while Rust/Tauri version is `0.1.0`.
- Frontend model and SSR presentation-module tests exist, and the pinned Silo
  CI gate passes its assigned remote subset. A general browser end-to-end or
  automated accessibility CI matrix is not established.
- Query and Open are cancellable Worker Jobs with frozen scheduling, result
  and source-read budgets; the default whole-Query execution timeout is
  absent. Cancellation remains cooperative at Prisena checkpoints: a blocking
  dependency decode may delay drain. No aggregate RSS, disk-use or universal
  local scan-byte limit is proved.
- Retained Accounts are deterministic remeasurements of Prisena-owned graphs,
  not allocator-exact resident-memory measurements. Schema-v3 Settings persist
  the 20 Worker Job defaults, but accepted Jobs keep their frozen policies.
- Workspace discovery has explicit per-Root limits, but no watcher, persisted
  Root configuration, or aggregate byte budget for retained names and display
  paths.
- The gRPC control/bulk lanes and one transferred object have fixed encoded
  bounds; Query results have a finite Job payload limit. These do not form an
  aggregate Host/Worker/WebView memory ceiling across Sessions, source caches
  and rendered copies.
- Inline Preview has bounded result and source policies. Physical Page paging
  is now a zero-I/O slice of the
  Open-time arena, but Page Detail and Preview remain live source reads.
- The build plan assembles an unsigned `.app` with exact receipts, but no
  restrictive CSP, Developer ID signature, notarization, updater, public
  private-reporting address or selected distribution license is established.
- ADR-0090's checked standalone Arrow Avro reader does not establish bounds
  for the pinned Paimon provider's own manifest decoder. Hostile manifest
  decompression/allocation needs a separate provider audit before a release
  claim; a failure can affect other Sessions in the same Worker epoch.
- The Current Revision implementation resolves provider-reported partitioned
  bucket paths and the seven `partitioned_buckets` Parquet identities mint
  proper File References. Active ORC/Avro children also retain native
  structure and matching Preview/Introspect; Paimon-native payload-level
  Physical Artifact Detail remains deferred.

## Related documents

- [Domain glossary](../../CONTEXT.md)
- [Product Map](../PRODUCT_MAP.md)
- [Architecture decision records](../../DESIGN_DECISION.md)
- [Contributing](../../CONTRIBUTING.md)
- [Security Policy](../../SECURITY.md)
- [Format Worker native interface](FORMAT_PLUGIN_NATIVE_INTERFACE.md)
- [Format Worker startup and availability](FORMAT_PLUGIN_STARTUP.md)
- [Format-native frontend registration and live availability](FORMAT_PLUGIN_FRONTEND_INTERFACE.md)
