# Format Worker native interface

> **Current Parquet plugin packages (map #422, 2026-09-25):** each selected
> Parquet plugin compiles only its own adapter source into its own package and
> process:
>
> - `parquet_adapter.rs` for the default plugin;
> - `parquet_basic_adapter.rs` for the non-shipping Open-only plugin;
> - `parquet_verifier_adapter.rs` for the non-shipping verifier.
>
> Plugin-neutral Worker glue lives in `parquet_plugin_support.rs`. A Job's
> result allowance is the smaller of its operation's declared maximum and its
> frozen `resultPayloadMib`. Query operations declare the 64 MiB contract
> ceiling and every other operation 2 MiB
> ([#498](https://github.com/prisena/prisena/issues/498)). The checkpoints
> below are dated history. P09's [local native matrix](research/parquet-plugin-p09-native-acceptance-20260926.md)
> covers the final default/A+B packages, independent process failure/retry,
> simultaneous Jobs and bounded readback; distribution remains separate.

> **Parquet process checkpoint (#404):** the application build now gives each
> selected Parquet plugin its own immutable package identity and backend
> process, compiled from the generated factory table. The existing Host owns
> one shared registry across Windows; each plugin separately owns scheduling,
> retained state and its resource limits. Source/output authority, owner
> checks, complete publication and exact epoch fences are unchanged. Legacy
> development formats retain their aggregate Worker. Default settings and
> complete frontend ownership are still subsequent ADR-0151 work.

Worker Job settings retain the common committed document revision, but each
registered plugin independently acknowledges it. Dispatch checks only that
producer's acknowledged revision and exact epoch. Control acknowledgements run
independently, and registration performs no RPC while holding the application
registry lock. A failed or slow plugin can leave the aggregate Settings notice
pending without blocking another plugin that has acknowledged the revision.

> **Provider-routing checkpoint (ADR-0151 / #402):** the native Host can admit
> explicitly selected Parquet providers with overlapping private operation,
> Job, Session and Run identities. A validated inventory selection is frozen
> before source acceptance and lazy startup. Session-derived operations retain
> their original provider and exact live epoch. Public Job/Run handles are
> Host-owned; Worker Job IDs remain private RPC/evidence identities. The Tauri
> result envelope exposes a bounded `workerJobId` only to correlate its strictly
> decoded private evidence; it is never accepted as dispatch authority.
> Worker response correlation violations fence that connection, while an invalid
> caller receipt is rejected without stopping a healthy Worker. Production
> packaging still contains one Default Worker; independent plugin packages,
> capability manifests and default-selection UI remain later ADR-0151 work.

> [!IMPORTANT]
> **Accepted target, implemented and cut over on 2026-09-20 by
> [#322](https://github.com/prisena/prisena/issues/322).** ADR-0139 through
> ADR-0146 define this interface. The single featureless host
> (`crates/prisena-core/src/host.rs`) owns the independent per-entry
> supervisor, bounded capability-directory read/retry commands, the
> application-wide revision event and the generic Job/Session/generation
> command surface; every per-format Tauri command, `embeddedMigration`
> provider and static dispatch path is gone. The Worker uses the exact
> Protobuf descriptor identity and two bounded tonic/prost gRPC connections
> over inherited Unix streams; the non-shipping lifecycle adapter exercises the
> bounded asynchronous Job scheduler, cancellation, result store and owner
> release, and the build-selected production adapters of `prisena-default-worker` ship
> on that runtime. The lifecycle adapter owns a complete retained Session
> arena, enforces its frozen Open Budget, reports scoped retention, and
> projects bounded Overview/Structure/Outline pages without source reads. The
> host exposes only Window-owned opaque Session handles, combines strict
> private decode acceptance with idempotent receipt/attachment, retains
> File/Run references, and releases the Worker Session in the background after
> the last reference.
> Session Query resolves through that Session's Inspection owner, freezes
> a declaration-validated engine settings snapshot in the gRPC Job, and
> validates a bounded immutable Run envelope before attachment. When public
> Query is selected, the Default Format Worker executes DataFusion against its
> Session provider, fully drains results and reports independent native plan
> and metric outcomes. DataFusion may remain an internal Open dependency when
> public Query is absent.
> Generate carries one native-path create-only grant into a Worker-owned
> mode-0700 staging transaction, reports an honest publication disposition and
> returns a bounded relative-path envelope. The host installs one current
> Window binding before receipt and resolves its opaque Open/Reveal actions
> after Worker loss. The non-shipping lifecycle adapter proves all eight fake
> output shapes and sequential direct fake ORC/Hudi helpers as dated foundation
> evidence. [ADR-0147](decisions/0147-retire-non-rust-orc-and-hudi-generation.md)
> retires the production ORC/Hudi Generate Functions and helper closures;
> the default build includes only Parquet inspection, Query and the Parquet
> writer under [ADR-0149](decisions/0149-focus-the-default-product-on-parquet.md).
> Other format adapters and writers remain explicit development selections.
> The host and runtime implement exact local/remote source grants,
> post-capacity credential request/supply, expiry/read gates and correlated
> Connection Revision revocation with epoch failure on a missing
> acknowledgement; the host's own remote surface is engine-free S3 discovery
> (ADR-0140), and object bodies are read only by the Worker.
> `prisena-default-worker` owns one executable and exact internal format-feature
> closures selected by [ADR-0148](decisions/0148-select-first-party-format-capabilities-at-build-time.md),
> with Query and each Rust writer selected independently. Internal DataFusion
> may remain for Open when public Query is disabled. Catalog validation occurs
> before Hello; the built package is the one provider of each selected format.
> The frontend capability store and availability presentation are implemented.
> Signing, notarization and remote release acceptance are not claimed; the
> dated routing evidence and limits are below.

Read this document when changing the host/Worker contract, catalog, Sessions,
Jobs, Query, generation, source/output authority, Worker loss or native
teardown. Read [Format Worker startup](FORMAT_PLUGIN_STARTUP.md) for package
admission and process lifecycle, [frontend registration](FORMAT_PLUGIN_FRONTEND_INTERFACE.md)
for presentation, and [Application Settings](APPLICATION_SETTINGS.md) for the
configurable Job policy.

## Target modules and seams

| Module | Interface or seam | Responsibility |
| --- | --- | --- |
| Tauri shell | Window-derived commands and native picker/credential-vault/Finder adapters | Own Windows, native presentation and OS integrations; contain no format, engine, writer or helper implementation. |
| `prisena-core` host | Window/Workspace registries and generic Worker dispatch | Own Connections, Settings, discovery, opaque Session/Job/output bindings and bounded display records. |
| Format Plugin contract | Protobuf descriptors, catalog schemas and exact identities | Own common native messages, fixed safety bounds and semantic revisions. |
| Format Plugin host | Package admission, supervision and the two gRPC connections | Own Worker Availability, epochs, process groups, request routing and failure fencing. |
| Format Worker runtime | Common Worker-side Job/Session/authority machinery | Own bounded scheduling, result retention, cancellation/drain and adapter dispatch without format semantics. |
| `prisena-default-worker` | Build-selected inspection adapters, Query and Rust writer features in one production binary | Own Inspection Sessions, private engine dependencies, Preview/Introspect and selected Generate implementations. |

The host never owns a format arena, provider, query engine, writer, helper pipe
or universal Structure DTO. Private format evidence remains bounded JSON
decoded by its matching compiled frontend adapter. Common Protobuf messages
carry only identity, lifecycle, authority, policy and bounded payload envelopes.

## Selected package and fixed process contract

The [Application Build Plan](decisions/0144-build-one-default-format-worker-with-the-application.md)
stages one platform-matched production Worker Package with the configured
inspection formats, Query and Rust Generate Functions, plus the matching
frontend. There is no runtime directory scan, format selection,
`embeddedMigration` provider or host fallback.
A later engine is a separate Worker package under a separate decision.

The implemented default package exposes no format adapter to the host. Its
private catalog rejects duplicate format or Inspection ownership, unresolved or
cyclic prerequisites, wrong private-profile kind/digest, common operation-
catalog mismatch, a Function without a callable operation, divergence from the
selected public Function closure and an incomplete selected closure before
Hello. A canonical digest over every private target, prerequisite, operation
and request/result/settings/evidence/editor/frontend profile identity is one of
the exact compiled-private-role values in the startup Request/Hello. The
`all-formats` remains an alias for the eight inspection features;
Paimon and Iceberg privately include Parquet/ORC/Avro, while Delta and Hudi
privately include Parquet. `bun run default-worker:check` checks those closures,
every isolated library, the production binary graph and absence of core, Tauri
or host dependencies. The Application Build Plan can stage a validated smaller
application configuration.

The host verifies the inventory, manifest, exact declared tree, platform,
executable mode/size/digest, catalogs, schemas and contract identities before a
Worker may run. Verification identifies the selected bytes; it is not an OS
sandbox and does not replace signing/notarization.

Use tonic/prost gRPC over two private inherited connected Unix streams:

- one control connection for Hello, admission, state, cancel/revoke, receipt,
  release, policy and shutdown;
- one bulk connection for bounded private input/result/projection chunks;
- no TCP port, socket-path listener, service discovery or runtime reconnect;
- one exact lane handshake binding package, catalog, contract, Worker Epoch,
  bootstrap correlation and lane identity; and
- loss of either required connection fences the epoch and retires both.

The connectors supply their inherited streams once. A new process always gets
a new epoch and connections. A library reconnect cannot attach replacement
bytes to an old epoch. Method deadlines are control/transfer budgets, not Job
execution state.

`run_native_worker_process` is the package-neutral executable boundary. Before
reading a startup Request it validates the compiled catalog, an empty ambient
environment, `/` as the working directory, the exact three distinct inherited
AF_UNIX stream descriptors and absence of any other open descriptor across the
process descriptor table. It then requires the exact artifact/catalog/format/
Function/private-role/build-group/nonce/epoch Request, echoes only that identity
as Hello, and reports Stopped only after the gRPC runtime has drained. A default
Worker adapter never reimplements this process protocol.

## Operation catalog

The immutable artifact-bound catalog declares, for each qualified operation:

- Worker and private operation identity;
- semantic Function ID and Job or retained-projection mode;
- accepted target kinds and unique Inspection ownership where applicable;
- Query engine, execution locus and source-binding requirements;
- owner/Session prerequisites and source/output authority needs;
- exact private request/result/settings/evidence/editor profile identities;
- fixed message maxima, cancellation/terminal semantics and supported Job
  policy ranges.

Semantic Function IDs remain stable product vocabulary. Operation keys are
qualified by Worker. Several future Query implementations may reference one
Function, but the current Session route selects only its Inspection owner and
never falls back by inventory order or failure.

The default Worker's internal router records the private adapter that published
each Session. Every Session-bound Job and retained projection must resolve both
its operation and Session to that same adapter instance. Session release,
Session-owner release and process-owner release remove the matching route; an
operation from a sibling adapter is a typed failure rather than a fallback.

Catalog values and validation semantics contribute to the exact operation
contract identity together with the common Protobuf descriptor set, RPC
streaming modes, lane/bootstrap rules, state/receipt/retirement semantics,
fixed wire/buffer policy, settings schema and target platform/SDK. Applied setting
values are Job snapshots, not artifact/contract identities.

Unknown common Protobuf wire fields may be ignored according to Protobuf rules.
Required presence, oneof choice, enum support, identity, ownership, length and
authority values are explicitly validated; unsupported authority never defaults
into permission. Private JSON remains strict. Common identity violations fence
the connection; valid calls with invalid parameters receive typed failures.

## Delegated source authority

The host authorizes a canonical local file, a table root, or a table root plus
explicit metadata file. A Session keeps that resolved location and its exact
Connection Revision, Credential Binding and Mount relationship for its lifetime.
The Worker receives the path/location and enforces all existing read-only,
containment, positive/negative object-closure and format-native Revision rules.
Copied paths and credentials are not technically retractable.

Each remote reading Job reserves Worker capacity, then asks the host for a
fresh Credential Generation through the Session's original binding. Correlate
the envelope by Worker epoch, Job, source reference, Connection Revision and
readiness nonce. The Worker has no ambient/default credential resolver and no
environment/profile fallback. Late, duplicate, expired, revoked or reordered
credentials cannot authorize work.

The native registry first reserves the exact retained binding, then releases
its application mutex before awaiting native credential-vault I/O.
That reservation delays credential cleanup without delaying Connection
revocation; a resolver completion after revocation is rejected.

Vault lock is a separate, reversible admission decision (ADR-0152). It prevents
subsequent vault reads; a Job or host operation that already acquired a Generation
continues. Password/mode changes and reset likewise do not cancel running Jobs.
Queued work without a Generation can receive credential-unavailable/locked.
Never implement soft lock by revoking a Connection Revision, and never send the
master password or vault encryption key to a Worker. Explicit native operations
may present the owner-Window unlock sheet before submission; Worker polling never
opens a password prompt. Local and anonymous operations do not need vault unlock.

Connection revocation immediately fences host dispatch and late reading-job
results. The Worker acknowledges only after installing the exact revision's
read fence. Missing acknowledgement within the configured control deadline
fails the Worker epoch. Retained zero-source-I/O structure may remain readable
after acknowledged revocation; the fence does not claim to recall copied
secrets or already-sent service requests.

The common implementation is split across four narrow owners. The Protobuf
contract defines bounded source, credential and revocation records;
`prisena-core` keeps Window/Open/Session correlations and exact retained remote
bindings; `prisena-format-plugin-host::WorkerConnection` owns finite control RPCs
and epoch failure; and `prisena-format-worker-runtime` exposes only the decoded
read-attempt/completion gates to adapters. Tauri resolves credentials from the
retained native binding and drains Connection mutation fences to all selected
Workbenches. Production adapters must use these gates around every cache lookup,
request and retry before their Session cutover.

## Worker-owned Inspection Sessions

Open is a Worker Job. Complete capture, required validation, final Revision
witness/closure checks and a complete format-native Retained Account precede
the Worker-local Session Publication Point. Every supported reachable subject
has retained evidence or a terminal typed availability. Failed/canceled Opens
publish no Session.

The Worker mints the Session ID inside its epoch and owns its arena, source
state, provider and engine context. The host stores one Window-owned Host
Session Handle resolving Worker, epoch and Session plus bounded presentation
state. The renderer never chooses a Worker or routes by display path.

Host Session Attachment is result delivery, not publication permission:

1. Worker publishes and returns its Session identity plus a bounded private
   overview in the Open Job Result.
2. Host checks common correlation, ownership, epoch and bytes; the compiled
   format adapter strictly decodes private display evidence.
3. Host reserves one opaque handle for the exact live destination, then combines
   idempotent receipt and attachment behind pre/post ownership checks. An
   uncertain receipt retries with the same reservation.
4. Closed owner, absent destination or private decode failure discards/releases
   only this new Session. Receipt, attachment, close and expiry races settle at
   most one attachment.

There is no PreparedCandidate/CommitCandidate/AbortCandidate protocol, host
resource ledger or candidate commit. The Worker enforces its supported local
limits and reports the applied policy and scope-labelled use. Reports are not
RSS or independently verified host accounting.

The last File/Run Tab reference removes the host handle immediately and sends
idempotent background release. Slow ordinary release alone does not kill the
shared Worker. Epoch loss invalidates every dependent handle; explicit Reopen
creates a new Session in the same File slot with only accepted draft/navigation
intent.

## Asynchronous Worker Jobs

Open, Query, Generate, Preview and Introspect use the common Job interface.
Retained Overview/Structure/Outline projections are bounded zero-source-I/O
calls with separate capacity and no Job. Explorer recognition and native
Settings/Connection management remain host operations.

| Job state | Meaning |
| --- | --- |
| `queued` | Accepted with bounded parameters and terminal/result reservations; no adapter/source/credential work. |
| `awaitingCredentials` | Execution/result capacity is reserved and the fresh host credential response is pending. |
| `running` | Execution and its operation/source budgets have started. |
| `canceling` | Cancellation is installed; execution capacity remains occupied while work drains. |
| `succeeded`, `failed`, `canceled` | Immutable terminal outcome after adapter/helper/request work has drained. |

The common gRPC interface provides Hello and WatchLane on both lanes. The
control lane provides SubmitJob, LookupSubmission, RetireSubmissions, PollJobs,
SupplyCredentials, CancelJob, AcknowledgeResult, DiscardResult,
ReleaseSession/Owner, RevokeConnectionRevision, ApplyAdmissionPolicy and
its scope-labelled resource report, and Shutdown. The bulk lane provides
StageInput, FetchResult and ProjectRetained.
Generated method spellings may differ; these meanings, lanes and correlations
may not.

A stable monotonic submission identity plus immutable-envelope digest makes
Submit retryable after an uncertain RPC result. Duplicate identity returns the
same Job/disposition; changed bytes violate the protocol. Cancel can fence an
uncertain submission. A bounded unretired window and contiguous retirement
watermark reject old late submits without permanent tombstones or a 4,096-job
epoch exhaustion rule.

Progress is one constant-size latest snapshot, coalesced no faster than 250 ms,
with terminal/urgent control independent from progress. Do not accumulate an
event history. Input and result transfer use exact declared totals, bounded
chunks and aggregate buffering; compression cannot evade decoded-size limits.

## Scheduling, settings and results

The complete configurable defaults, timing classes and cross-field behavior
live in [Application Settings](APPLICATION_SETTINGS.md) and
[ADR-0142](decisions/0142-run-worker-operations-as-asynchronous-jobs.md).
Every accepted Job freezes a Job Policy Snapshot. Shared admission changes
affect later admission and drain down without canceling, evicting or resizing
accepted work; each RPC keeps its starting deadline.

The Worker schedules the oldest eligible Job under its class, Session and
resource capacities. One Session has at most one unfinished Query; one Window
has at most one unfinished Generation Request. Credential wait and cancel drain
keep their reserved execution slots. Control and retained projection capacity
remain independent.

The typed in-memory defaults admit four concurrent retained projections, retain
at most 4,096 unretired submission/fence identities and expire unclaimed staged
input after 30 seconds. A poll carries at most 256 Job IDs. Progress phase text
is bounded to 64 ASCII bytes, and failure code/subject text to 96 ASCII bytes;
invalid adapter text is replaced rather than truncated. Durable settings for
the configurable values land in the Settings issue.

Post-retirement result receipt reconciliation uses a separate bounded set of
at most 4,096 lightweight records. A record carries no result bytes and is
reaped after the 35-second transfer-plus-control allowance.

Normal process shutdown first allows the default 30-second Job cancel drain
plus the 5-second control acknowledgement allowance. Only after that phase does
the separate 2-second startup-protocol stop/reap grace begin.

Terminal execution outcome is separate from result availability
(`available`, `claimed`, `discarded`, `expired`). Fetch is repeatable while
retained. The host stores the complete bounded result and any handle
responsibility before idempotent receipt. Expiry never renews on poll/fetch and
only grants a bounded in-progress transfer/receipt allowance.

An unclaimed Open expiry releases its already-published orphan Session. A
claimed Session follows Tab references. Delivered Query Runs remain bounded,
immutable host snapshots after Worker loss. Generation result expiry never
deletes a filesystem output.

## Query contract

The P02 diagnostic extension adds an optional Worker execution/finalization
duration and retained private-result byte count to the exact gRPC
`SubmissionSnapshot`. The Host may print those bounded values under an
explicit local trace mode, but they are not Job status, source authority,
publication evidence or a frontend result field. The descriptor identity and
all selected packages change together; no compatibility fallback accepts an
older Worker. See [plugin performance diagnostics V1](research/plugin-performance-diagnostics-v1.md)
for stage meanings and outstanding native measurements.
The Host's inherited control and bulk Unix streams additionally count actual
HTTP2 transport bytes by direction. Their cumulative totals belong to one
plugin process, even when concurrent Jobs share its lanes; no Job-level byte
attribution or application-wide resource permit follows from the counters.

DataFusion lives only in the Default Format Worker. The executing Worker owns
read-only SQL admission, registers the exact Session provider as `data`, fully
drains execution, performs final format-native Revision validation and captures
real totals/terminal metrics. The host stores no provider or engine context.

Every Run records Target Binding, qualified Query implementation, Worker/epoch,
engine identity, observed runtime version or explicit unavailability, execution
locus, applied frozen engine/Job settings and result/evidence coverage even if
no Plan exists. Client SDK version is not engine evidence.

Raw, Map, Profile and metrics availability are independent. Optional missing
Plan evidence does not fail an otherwise complete Query. Same-execution metrics
remain distinct from a separate PlanOnly Explain; presentation never parses Raw
text to invent topology. Private engine evidence uses exact compiled profiles,
not a universal operator DTO.

The fixed frontend can validate bounded declared engine setting schemas while
the Worker is stopped. The Worker applies them and performs semantic/source
validation. No arbitrary engine key/SQL `SET` passthrough or host engine parser
is admitted.

## Worker-owned generation

Issue #311 implements this section's common contract, runtime and host
foundation. `DelegatedOutputAuthority` is native-only and carries the exact
parent bytes and directory identity; Generate Jobs expose bounded progress and
`notPublished`/`published`/`unknown`; the Worker runtime owns identity-safe
staging cleanup and a no-replace publication claim; and the host validates the
bounded result before installing its current binding. Tauri owns the picker,
Finder command and conversion of an opaque output reference into an ordinary
fresh Open source. The default lifecycle adapter is deliberately non-shipping:
its historical fake writers and self-hosted fake helpers proved the common
publication path, but do not represent the current six-writer composition.

The host turns an opaque local Root/picker selection into Delegated Output
Authority for exactly one normal child name under a canonical parent. The
Worker opens/revalidates that parent, creates an exclusive hidden mode-0700
staging child, runs all selected writers, validates the exact complete output
set and publishes once by same-parent no-replace rename. Output authority grants
no opened-table write or remote credential access.

The six retained writers execute inside the Rust Worker and obey the generic
Job cancellation, drain, bounded result and publication rules. ORC/Hudi
generation and their former one-shot C++/JVM children are absent. The historical
helper protocol and fake-helper gates do not establish current capability.

Cancellation/owner release and publication compete at one Worker-local claim.
An accepted fence prevents later rename; a winning no-replace rename makes the
directory user-owned forever. Terminal output disposition is `notPublished`,
`published` or `unknown`; loss during a possible rename never triggers automatic
retry, adoption, overwrite or deletion. Forced loss can leave a hidden staging
directory and no new epoch scans for it.

A successful bounded result returns safe relative outputs. The host derives
paths under the original grant, stores one current Published Generation Binding
per Window before receipt, and supplies Finder Reveal/fresh ordinary Open. A
new batch replaces that binding; old Tabs keep immutable readings with disabled
actions. A received binding can survive Worker loss and never owns filesystem
deletion.

## Cancellation, owner loss and teardown

Explicit Cancel acknowledges only after installing the operation/publication
fence, then occupies capacity until complete drain. Credential timeout fails
only its Job. Missing cancel/revoke acknowledgement or enforced cancel drain
fails the Worker epoch and supervisor cleanup affects its other Sessions.

Tab/Window owner release removes host authority immediately and asks for
background cleanup. Slow ordinary release alone is not a Worker-kill trigger.
For generation it also fences later publication once received; an already
published tree remains. Normal application quit stops admission, applies each
Generate Job's cancel-drain budget, then begins the separate Worker shutdown
grace. Forced termination remains capable of leaving unpublished staging.

Unexpected Worker/required-connection loss fences the epoch, jobs and handles.
The host never fabricates `canceled`. Already-delivered immutable Runs and a
current received Published Generation Binding remain; Worker-only data becomes
unavailable. Manual retry revalidates the same fixed package, waits for old
process-group reap and starts a fresh epoch without replaying Jobs or Sessions.

## Fixed safety bounds

The contract keeps finite fixed parser/wire bounds independently from Settings,
including 64 KiB control messages, 256 KiB bulk chunks, bounded concurrent
streams/buffers, at most 64 MiB and 4,096 chunks per transferred object, 32
Worker entries, 512 Functions, 64 diagnostics and a 1 MiB frontend
capability-directory projection. Credential components retain their 8 KiB
access-key, 16 KiB secret and 32 KiB token ceilings. Format decoders, generation
profiles and cleanup retain their own documented safety
ceilings.

Configurable capacity/result/deadline values remain finite, typed and within
verified catalog-supported ranges. Invalid combinations reject without
clamping. A configurable payload increase uses bounded chunking and cannot
raise hidden parser/wire ceilings.

The implemented schema-v3 `workerJobs` section carries all 20 registered
values. `nextJob` values enter the immutable submission envelope before
readiness/queue wait; `nextAdmission` values become callable only after an
exact revision acknowledgement and reductions drain without resizing accepted
work; `nextCall` values are copied once when each control or bulk exchange
starts. The same artifact-bound catalog identity validates stored values,
host requests, Worker application and frontend controls while a Worker is
stopped. Query and Generate execution timeouts default to none.

The catalog identity covers class/call applicability and its cross-field
constraints. Native request acceptance can mint a connection-independent
policy token containing the Settings Document Revision, common Job/result
limits and the current Open/Evidence read policy; a later Worker connection may
submit that older accepted token only after acknowledging an equal or newer
admission revision. Result fetch, completion and receipt carry their own call
snapshot so an acknowledged settings edit cannot shorten an exchange already
in progress. Shutdown derives its wait from accepted Jobs' frozen cancel-drain
budgets plus the acknowledged control deadline.

## Implementation and acceptance

The implemented Worker seams cover exact dual-lane/epoch admission, package
and protocol faults, source/credential/revocation, Session publication and
receipt/expiry, cross-Window scheduling and cancellation, selected Query and
Generate, frontend availability/retry and owner/process teardown. Evidence
for a build or Browser Mock does not imply a native acceptance pass.

The [Application Worker Cutover](decisions/0144-build-one-default-format-worker-with-the-application.md)
happened once, on 2026-09-20 by
[#322](https://github.com/prisena/prisena/issues/322), after all eight
adapters landed. It removed `compatibility-all`, `selected-worker`, static
direct dispatch, `embeddedMigration` and host format/engine/writer/helper
dependencies in the same product switch. No shipping format mixes providers
or falls back to static execution; rollback is an exact source revert plus a
rebuilt prior artifact/receipt through the build plan, never an in-process
fallback.

| Dated evidence | What passed | Limit |
| --- | --- | --- |
| [Cutover PR #344](https://github.com/prisena/prisena/pull/344), merged as `cfc058d86664e585b28075a3fcdc2aef885c9e4c` on 2026-09-20 | 760 Rust tests (4 ignored), 1,849 frontend tests, fmt/Clippy/typecheck/build, engine-free Host graph on both macOS targets, dev-profile prepared receipt `d4ab74e6…`, release-profile prepared receipt `b7be43c7…`, arm64 application receipt `9dc91173…`, and the required-size light/dark four-alignment Browser Mock matrix. Its pinned Silo CI gate passed. | The author could not run Docker locally; the CI result is separate from that local environment. The then-bundled ORC/Hudi helpers were retired later by #353. |
| [Cleanup PR #353](https://github.com/prisena/prisena/pull/353), 2026-09-20 | Removed production C++ ORC/JVM Hudi generation while retaining their Rust inspection and Query routes; six Rust writers remained. | Older fake/helper lifecycle tests are historical only. |
| [Build-selection PR #355](https://github.com/prisena/prisena/pull/355) and [frontend-pruning PR #356](https://github.com/prisena/prisena/pull/356), 2026-09-20 | Default and Paimon-only development-profile `.app` builds and exact receipts, final default `prisena:verify`, 1,853 frontend tests, selected-format Rollup module audit, and #355's pinned Silo CI gate passed. | Paimon-only Inspect and Generate bundles prove selected frontend roots; they are not a full native interaction matrix. |
| Focused current multi-owner and availability checks, 2026-09-20 ([test-fixture PR #357](https://github.com/prisena/prisena/pull/357), merge `90c5d36b0f055421e1bf7432c196ef8b0505420f`) | The complete `availability_supervisor` target passed 9/9 after aligning its fixture with current selected Functions; `parquet_worker::public_worker_keeps_windows_independent_and_rejects_revision_drift` passed 1/1 with `format-parquet,query,generate-parquet`. | These prove the tested Worker owner/revision isolation and supervisor recovery, not native multi-Window focus, picker or teardown behavior. |
| [Parquet Preview PR #361](https://github.com/prisena/prisena/pull/361), 2026-09-20 | Random-access/local preview parity passed for File, Page, Column Chunk and Schema Field scopes; 62 Parquet, 7 Worker and 31 frontend tests passed. A rebuilt, verified arm64 release app (application receipt `359004a9e6efe4141904ca1668ff9eab84f68fe8f053fbaea4efec61c683ef3a`) showed 128 rows under one `vendor_id` column in native WKWebView for `prisena-demo.parquet` Data Page #1, after the prior row-width mismatch. | Focused Parquet Preview path only; other format routes and the full native interaction matrix are not established by this check. |
| [Worker retry PR #362](https://github.com/prisena/prisena/pull/362), 2026-09-20 | 87 core tests passed. A verified local arm64 release integration build containing #361 and #362 (application receipt `cfa309e6be1eace7b4ae5c9d7ac69fccc08c0640f778d39e4816268c99a33271`) passed two native Worker-termination/Retry cycles: lost-Tab Reopen succeeded; ordinary Open succeeded as the first request after another Retry; the prior Session remained lost until explicit Reopen. | The integration build is focused native evidence, not a complete close/retry/quit matrix or a distribution artifact. |
| Paimon inspection-only native smoke, 2026-09-20 | `build-configs/paimon-inspect-only.json` produced verified arm64 application receipt `0d29b64536138650e289c0c25cdb3369a5752ac43a118942879011431e6e4bca`. The inventory selected only Paimon and 20 Paimon-owned Functions, including private Parquet/ORC/Avro child readers; the frontend module audit retained Paimon and its child views while removing unselected standalone format roots. Native WKWebView opened `append_only` and previewed five logical rows; nested Parquet, ORC and Avro files exposed native structure and physical-row Preview. Two real Windows owned distinct Roots and Sessions with one unchanged Worker PID/epoch: selecting Window A's Root from B focused A, closing B left A's Preview callable, and application quit reaped the Worker. | This build still exposed a disabled Parquet `Open File…` menu action and ambiguous Query wording; those findings need a fixed-bundle recheck. The smoke does not cover the full interaction matrix or distribution. |
| Paimon inspection-only entrypoint recheck, 2026-09-20 | The corrected arm64 release app (application receipt `ae023451c4380d37ba4f5f8c465e6dd0489ae08b566bd3003362256665297204`) passed `prisena:verify`. In native WKWebView, the File menu omitted unselected Parquet `Open File…`, Settings omitted Query Engine and returned no result for the Query-only `queryConcurrency` or Generate-only `generateConcurrency` controls while retaining `openConcurrency`, and `append_only` opened with five logical Preview rows. Bound Revision separately showed an eligible table Query provider and public Query omitted from this build. The earlier corrected receipt `dc72b3d8…` also showed that `⌘O` created no picker or error Tab. | This focused recheck does not repeat the full child-format or two-Window matrix on the final artifact; those paths were exercised on the preceding pre-fix receipt. It is neither an x86_64 nor a signed/distribution acceptance. |
| Default composition regression, 2026-09-20 | The restored all-format arm64 release app (application receipt `92bf45d3137466a4b7d6366e07ae368c093abbf6e3297bd6e2124fb04f46a054`) passed `prisena:verify`. Native WKWebView listed eight inspection targets and Generator, retained Parquet `Open File…` in the File menu, and displayed the Query Engine Settings domain. | This is a focused entrypoint check, not a repeat of every format, Query or Generate interaction on the restored artifact. |
| Default local cutover path, 2026-09-21 | On the same `92bf45d3…` arm64 release receipt, native folder and file pickers bound `test-data` and opened Parquet; Explorer independently opened CSV and ORC. All three exposed format-native structure and real Preview rows. Parquet Query returned 6,000 for `COUNT(*)` and 1 for `MIN(vendor_id)`; the old Run retained its SQL/result, with readable Raw Plan and Arrow batch. Generator published a five-row REGION Parquet file in a fresh `/private/tmp` tree, while an SF1 LINEITEM batch was canceled during preparation with no published child. Closing a CSV Tab, a Run Tab and a second Window left the first Window's ORC Stripe Preview callable on the same Worker PID/epoch. Terminating only that Worker made File Sessions lost but kept the delivered Run readable; explicit Retry started epoch 2, same-slot Reopen restored the Parquet File Tab and its SQL draft, and ordinary Open succeeded. Normal application Quit reaped the Worker. | The Published outputs table clipped its inline Open column at ordinary 1204px and zoomed 1396px widths, so the published REGION file was opened and previewed through the native File picker instead. This path does not cover every format, startup-phase fault, theme/alignment, x86_64 or distribution gate. |
| Published output Open repair, 2026-09-21 | The corrected default arm64 release app (application receipt `9dfe91d5edece0405984446343e09278834c99942ae29a931283ec9a70ca1763`) passed `prisena:verify`. At the ordinary 1204px native window width, the Published outputs Open button was visible inside its card; clicking `Open region · Parquet` created a new File Tab for the published file, whose five declared rows and `0–4 of 5` Preview were readable. Normal Quit reaped the app and Worker. | This is a focused correction of the clipping seen on `92bf45d3…`, not a replay of that receipt's entire cutover path or the minimum-size/theme/fault matrix. |
| Additional local format routes, 2026-09-21 | On the same `9dfe91d5…` arm64 receipt, native pickers opened a standalone Avro OCF file (one Header, one Block, one Preview row), Paimon `append_only` (Snapshot 2 and five logical Preview rows), Delta `table-with-dv-small` (Version 1, one active file, one Deletion Vector and ten physical file rows), Iceberg `native-v2` metadata JSON (Snapshot 41 and three physical file rows), and Hudi V6 COPY_ON_WRITE from an isolated extraction of the tracked archive (latest completed Instant, two `id IN (1, 4)` Query rows and four physical base-file rows). | Delta/Iceberg/Hudi physical file Preview reused a Paimon-specific note, and Hudi File Group/Slice listing rows advertised no-op Open actions. These findings need a corrected-bundle recheck. This pass is not an all-format or minimum-size/theme acceptance on one artifact. |
| Table child presentation recheck, 2026-09-21 | The corrected default arm64 release app (application receipt `e3febeb48abf4a74319d1974d1cb46a7c59ced4ff9ce9bd3a58c11f0b6ee85e8`) passed `prisena:verify`. Native Delta active Parquet Preview still returned ten physical rows but now described file rows without Paimon terminology. Hudi File Groups and File Slices showed their retained identities without a no-op Open; the real Active Base Files link still reached Parquet Row Groups and a four-row physical Preview with the generic note. Paimon child Parquet Preview retained its format-specific system-column explanation. Normal Quit reaped the Worker. | This focused native recheck covers Delta, Hudi and Paimon presentation. Iceberg's same generic copy is covered by the shared rendering regression, not a repeated native Iceberg Open on this receipt; minimum-size/theme/fault and distribution gates remain separate. |
| Forced narrow macOS tile, 2026-09-21 | On the same verified `e3febeb4…` arm64 app, Window → Move & Resize → Left produced an observed 768×845 window. Worker status opened before and after lazy start, showing eight selected formats and the ready epoch. A new REGION Parquet batch published in a disposable `/private/tmp` tree; its visibly rendered inline Open control created an independent five-row File Tab, whose Preview returned `0–4 of 5`. A Query in that Session returned `COUNT(*) = 5`. A native picker then opened `prisena-demo.parquet`; Row Group 0 → `vendor_id` Column Chunk 0 → physical Page #1 Preview reported one `vendor_id` column and `0–49 of 128` Page rows without a row-width error. The window returned to its previous size, normal Quit reaped the Worker, and the disposable output was removed. | macOS tiling forced the width below Tauri's configured 1080px minimum while height remained above its 700px minimum; this is a 768×845 stress check, not exact-minimum acceptance. Computer Use AX clicks on some visible table cells reported `cannotClickOffscreenElement`; pointer coordinates activated them. Keyboard/VoiceOver reachability, clean console, light/dark and four-alignment native matrices remain unproved. |

The [source-revert and rebuilt-artifact rollback record](research/application-worker-cutover-rollback-20260920.md)
compares the pre-cutover artifact with a cold rollback. Its one non-identical
`Assets.car` is an unchanged `actool` reproducibility limit, not proof of a
Worker byte drift. The dated arm64 checks above cover the local
picker/Open/Query/Generate/cancel/close/retry/quit path and the repaired
Published-output Open, but do not make a complete all-format, startup-fault,
minimum-size/theme/alignment or accessibility matrix on one final artifact.
There is no x86_64 application receipt or signed/notarized or remote-release
acceptance.

Browser Mock and isolated gRPC tests are supporting evidence only. Earlier
helper tests are historical and do not prove current ORC/Hudi generation.
Prisena remains a local macOS inspection application under development; signing, notarization and
remote/distribution acceptance remain separate and unclaimed.
