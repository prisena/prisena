# ADR-0143: Route Query by target kind and capability

> **Frontend availability follow-up accepted in
> [ADR-0145](0145-derive-frontend-capability-availability-from-live-worker-state.md).**
> The compiled registry keeps one semantic frontend owner while the live
> directory selects the current qualified implementation and its profiles.
> Callability is never aggregated across Query providers; native route/source
> eligibility and Run evidence rules below remain.

> **Packaging follow-up accepted in
> [ADR-0144](0144-build-one-default-format-worker-with-the-application.md).**
> The build packages one Rust Worker with DataFusion and selected adapters.
> [ADR-0149](0149-focus-the-default-product-on-parquet.md) selects only Parquet
> by default; other formats are under development.
> [ADR-0148](0148-select-first-party-format-capabilities-at-build-time.md)
> permits explicit development selections and can omit public Query while retaining
> DataFusion for internal Open paths. A future engine uses another Worker
> binary rather than an engine feature in this one. Query ownership and
> evidence rules below remain.

- **Status:** Accepted on 2026-09-16 after the owner confirmed all five
  recommendations. The common Query routing, settings snapshot and immutable
  Run-envelope foundation was implemented on 2026-09-17 by #310. Production
  adapters, live frontend profiles and application routing landed on
  2026-09-20 in [#344](https://github.com/prisena/prisena/pull/344). Its
  automated and required-size Browser Mock gates passed; real native WKWebView
  Query routing remained unverified. [#355](https://github.com/prisena/prisena/pull/355)
  verified default and public-Query-off build variants, and
  [#356](https://github.com/prisena/prisena/pull/356) audited reduced frontend
  bundles. Neither claims a DataFusion-free Query-off binary or signed delivery.
- **Decision ticket:** [Decide engine-neutral query routing by target
  kind](https://github.com/prisena/prisena/issues/294)
- **Map:** [Chart the redirect to a request-and-display host and fully executing
  Format Workers](https://github.com/prisena/prisena/issues/288)
- **Uses:** [ADR-0140](0140-delegate-session-source-authority-to-format-workers.md),
  [ADR-0141](0141-own-inspection-sessions-in-format-workers.md),
  [ADR-0142](0142-run-worker-operations-as-asynchronous-jobs.md) and
  [Research Spark Connect from Rust as the reference replaceable
  engine](https://github.com/prisena/prisena/issues/290).
- **Partially supersedes:** ADR-0136's one-provider-per-format rule and
  ADR-0134/0136's package-local Query/Open prerequisite interpretation. Preserve ADR-0007's native evidence/provenance rules and
  its refusal to make every engine imitate DataFusion's Plan phases.

## Accepted scope inherited from the map

- A format has one Inspection owner; Query is routed by target kind and
  capability, normally to that owner. The accepted implementation scope uses one default
  Worker with DataFusion and the eight formats. Adding Spark or another engine
  is outside this map; its contract reservation is in scope.
- DataFusion belongs to the default Worker's implementation. The native host
  contains no DataFusion engine, provider, parser or execution context.
- Sessions/arenas belong to their Worker Epoch. A host handle cannot be passed
  to a different Worker as though that Worker owned the same Session.
- Preserve read-only SQL, the Session's exact format-native Revision contract,
  bounded host/WebView results, full Query execution, immutable delivered Runs,
  fresh job-bound credentials, cancel/drain and the configurable Job policies.
- Host Window/Tab/Workspace ownership, Connections/Keychain and one compiled
  frontend bundle remain. Recognition is separate from Query execution.

## Implemented foundation

Issue #310 implements the engine-neutral portion of this decision in the
common contract, Worker runtime, host and selected-worker command path:

- operation catalogs declare unique Inspection target ownership separately
  from repeatable, Worker-qualified Query implementations; Query-only build
  groups no longer acquire an Inspect closure, and `namedSource` cannot satisfy
  the current Session route;
- a Session Query resolves through its Inspection owner, freezes the exact
  Worker epoch, operation, Job policy and typed engine settings, and cannot be
  taken over by another healthy Query declaration after owner failure;
- gRPC carries the validated settings snapshot into the Job and returns a
  bounded common Run envelope with target, Worker, engine/version/locus,
  policy, settings, result coverage and independent evidence outcomes;
- the Worker runtime checks the envelope against the accepted declaration and
  payload before publication, while the host rechecks correlation before
  attaching one immutable delivered Run; and
- `prisena-query` fully drains the executed physical plan while independently
  bounding retained rows, cells, batch summaries and plan artifacts.

The non-shipping default-worker lifecycle adapter proves the DataFusion path:
it registers the Session provider as `data`, applies the five current typed
settings, enforces read-only SQL, observes engine options, captures native
plans and terminal metrics from the same execution, and performs final
Revision validation. This is foundation evidence only. The production eight
format adapters and default application cutover remain in the following
implementation issues.

## Baseline facts at the decision

At baseline `3ef5c9e`, global admission rejects every repeated format owner and
then separately rejects repeated Function IDs; it does not distinguish
Inspection ownership from Query provision. See
[admission](../../crates/prisena-format-plugin-host/src/admission.rs#L1547).
Query requires the corresponding Open function in the same provider, and
[build selection](../../crates/prisena-format-plugin-build/src/plan.rs#L86)
expands Query to that format's Inspect build group.

The current [operation declaration](../../crates/prisena-format-plugin-contract/src/operation.rs#L116)
has Function ID, class, private schemas, bounds and grants, but no independent
accepted-target-kind or engine dimension. The
[selected host](../../crates/prisena-core/src/selected_worker.rs#L564)
uses globally unique operation keys and requires a Session Query's route to
use the original Session's Worker group. Merely relaxing duplicate-format
admission would therefore not introduce a second engine seam.

Compatibility core still creates the DataFusion context, registers `data`,
applies `SQLOptions` and performs format-native before/after source checks in
[query_run](../../crates/prisena-core/src/query_run.rs#L249) and its adapters.
[prisena-query](../../crates/prisena-query/src/lib.rs#L365) executes one physical
Plan object, drains all rows and extracts terminal metrics from that object.
The current Run has no independent engine binding: producer namespace/version
appears in its Plan bundle. The
[frontend Plan decoder](../../src/api/decode.ts#L3079) requires available Raw
and cannot express every metrics-only outcome admitted by the glossary.

Existing engine settings are stable, unpartitioned Prisena keys mapped into
DataFusion by [query_engine_config](../../crates/prisena-core/src/query_engine_config.rs#L29).
The [SQL editor](../../src/components/sql-editor/SessionCodeMirrorEditor.tsx#L56)
uses StandardSQL hints and fixed relation `data`; it has no engine-profile
input. Editor highlighting is not engine validation or a read-only guard.

Spark is evidence for where those assumptions vary. Its driver executes
unresolved plans remotely and streams Arrow batches to the client
([official overview](https://spark.apache.org/docs/4.0.0/spark-connect-overview.html)).
Its versioned protocol separates `AnalyzePlan.Explain` from `ExecutePlan`,
whose responses carry operation identity and metrics; input-file inventory is
best effort ([base protocol](https://raw.githubusercontent.com/apache/spark/v4.0.0/sql/connect/common/src/main/protobuf/spark/connect/base.proto)).
Reads can name paths or tables
([relation protocol](https://raw.githubusercontent.com/apache/spark/v4.0.0/sql/connect/common/src/main/protobuf/spark/connect/relations.proto)).
Those facts do not prove that another Worker can reproduce an Inspection
Session's frozen object/Revision closure, or that a cluster can access a local
path. That limitation is an inference from the protocol and Prisena's contract.
The earlier research ticket owns client/version and credential findings; this
ADR selects no Spark client dependency or remote acceptance claim.

## Decision

### Keep semantic Function IDs; qualify Query implementations

Keep public Function IDs such as `parquet.query` as product
capabilities. Distinguish implementations by admitted Worker identity and
private operation key, not by inventing `spark.parquet.query` as another
product capability. A Query declaration adds accepted target kinds, engine
identity, source-binding requirements and private settings/result identities.

The Inspection owner remains unique, including ownership of that format's
Open/structure/recognition presentation. Several future Workers may declare the
same Query capability without claiming its Inspection ownership. Public
Function definitions remain exact; multiple implementations do not redefine
the capability. Keep one frontend owner for each public Function's product
presentation; engine evidence/editor profiles vary through their registered
schema/profile identities, not duplicate copies of a format's frontend module.
Operation keys are Worker-qualified rather than globally unique, and Query-only declarations do not inherit a package-local Inspect
build prerequisite merely because a same-named format exists elsewhere.

The new single-Worker dispatch resolves the Session's target kind and capability to its
Inspection owner's matching Query declaration, then freezes Worker/epoch/
operation/catalog identity for the Job. Capability availability and that
Session's source/Revision eligibility are both required. Missing support or
Worker failure is explicit; do not choose another engine by inventory order or
retry elsewhere. Cross-Worker query execution and an engine picker do not
become implemented by admitting a richer catalog.

### Record engine provenance independently on every Run

Use a small common Run envelope with separate Query provider and engine
identity, actual engine version or explicit version unavailability, execution
location, applied policy/settings identity and the original target binding.
The Worker reports the execution engine, which is distinct from a client SDK's
version or an Inspection format. DataFusion reports its pinned engine version;
a future remote adapter must not pass off its client version as server evidence.

Store this envelope with the immutable Run even if no Plan artifact exists.
The native host validates correlation, schema and bounds and leaves private
engine evidence to its matching frontend adapter. Worker restart or later
settings changes never rewrite historical Run provenance.

### Declare engine-native evidence capabilities

Declare bounded Raw, Map, Profile and metrics support independently,
with explicit unavailable/not-retained outcomes. A successfully completed Query
may have results and metrics without a Raw Plan or topology when its engine
cannot provide them. Absence of an optional Plan view must not become a failed
Query or an invented empty Plan. Mandatory completion/result evidence and
ADR-0142's byte limits still apply.

Keep same-execution metrics separate from another `AnalyzePlan`/Explain call.
A separate analysis may supply a `PlanOnly` artifact, never proof of the executed
Plan instance. Do not automatically run another analysis or parse Raw text to
fill missing topology. DataFusion keeps its existing native phases and genuine
same-execution evidence. Common host routing introduces no universal operator
DTO or native EngineAdapter trait; engine-private schemas and registered
frontend evidence adapters carry the variation.

### Let the owning engine define settings and editor support

Preserve the existing DataFusion setting keys and defaults while moving their
engine application into the default Worker. Common Job settings
remain shared under ADR-0142; engine-private settings bind only to their
registered engine/schema and never silently transfer to another engine.

Use bounded, typed catalog declarations for supported settings and matching
first-party frontend profiles for descriptions, syntax hints and completion.
The host stores validated non-secret configuration and forwards its frozen Job
snapshot. Worker execution performs semantic validation and applies only
supported values. Preserve typed rejection/default/reset behavior; offer no
arbitrary engine configuration or SQL `SET` passthrough. The declarative settings validation interface below keeps the host engine-free
and allows Settings to operate from verified declarations when a Worker is
stopped.

SQL syntax assistance follows a registered engine profile in the single frontend
bundle. A Worker cannot send executable editor code. The default keeps `data`
and existing SQL draft behavior; no automatic dialect translation or transfer
of an old Run occurs. Read-only SQL admission and source/Revision checks belong
to the executing Worker and cannot be replaced by editor hints or a host regex.

### Reserve remote compute separately from source-reading authority

Reserve an execution-location distinction and a name-only source
binding distinct from the default Worker's Session-bound byte-reading authority.
A compute endpoint belongs to a separate Connection kind, not an Inspection
Target kind. Its host-brokered channel token is distinct from object-store
credentials, bound to the selected compute Connection Revision and Job; the
Spark server's data access must not be inferred from the client's S3 grant.

A name/path grant alone cannot satisfy current Session Query's exact-Revision
requirement. Such a provider is ineligible for that route until it supplies an
explicitly admitted equivalent binding and validation mechanism. Do not move
arenas, providers, opaque Session references or storage keys to simulate that
proof; do not upload a local file or create a cluster-visible mapping implicitly.

Future cross-Worker bindings must have their own owner, epoch and release
lifetime and must preserve truthful source provenance. Named-source query UX,
compute-credential provisioning and real Spark execution belong to a later
external-engine effort. No auto-fallback or weaken-the-Revision option is added
here. Existing Job complete-drain, bounds and cancellation requirements still
apply to a remote adapter; its private use of Interrupt/reattach is not an
exception to those requirements.

## Catalog and routing interface

The common catalog separates **Inspection Owner**, **Query Implementation** and
**Query Engine**. Inspection ownership is a unique mapping from each admitted
format to its Worker; all of that format’s declared target kinds resolve to
the same owner. An implementation is a qualified operation
supplied by a Worker; an engine names the execution technology it uses. Several
Worker packages can use the same engine without sharing Sessions or liveness.

| Declaration field | Meaning and validation |
| --- | --- |
| `workerId`, operation catalog identity | Come from the verified inventory/artifact and are confirmed by that epoch's Hello. |
| `inspectionTargetKinds` | The target kinds for which this Worker owns inspection; may be empty for a future Query-only Worker. Two owners for the same kind remain invalid. |
| `functionId` | One exact public product capability; several Query implementations may refer to it without redefining it. |
| `operationKey` | Private to the named Worker; must be unique within its catalog. The host indexes the pair, not an unqualified global string. |
| `acceptedTargetKinds` | Explicit, closed target kinds compatible with that public capability; references to unknown or incompatible kinds reject the declaration. |
| `engineId` | Stable namespaced execution-engine identity with bounded display metadata; not a format ID, Worker ID or client version. The host has no DataFusion/Spark dispatch enum. |
| `executionLocus` | `workerProcess` or reserved `computeEndpoint`; this reports where execution occurs, not where the data resides. |
| `sourceBindingKinds` | Supported binding requirements, including the initial destination's `ownedSessionRevision` and reserved `namedSource`. Claiming a binding kind does not prove any particular source is eligible. |
| `settingsSchemaId`, settings descriptors | Exact engine-owned private schema plus bounded declarative types/defaults/constraints, consumed by common host validation. |
| `requestSchemaId`, `resultSchemaId` | Exact private schemas within the common Job/Run envelopes and ADR-0142's byte bounds. |
| `editorProfileId`, evidence profile identities | Known profiles in the one compiled frontend; unavailable optional evidence is distinct from a missing required result decoder. |
| Job policy/support declarations | ADR-0142's Query class, whole-job timeout support, cancellation, result policy, accounting scope and supported settings; no second scheduler or source proxy. |

All names, lists, schemas, metadata and diagnostic strings obey the common
contract's finite bounds. All new fields and their validation/meaning enter
the startup/operation/frontend contract identities that consume them, while
actual applied settings remain runtime snapshots. A Worker cannot change its
catalog in place to redirect an already-accepted Job.

The destination default Worker supplies the following product-level mappings;
these are accepted new declarations, not a claim that the current two-format
startup catalog already implements them:

| Target kind | Query Function ID | Default implementation |
| --- | --- | --- |
| `parquetFile` | `parquet.query` | Inspection owner's DataFusion Query operation |
| `orcFile` | `orc.query` | Inspection owner's DataFusion Query operation |
| `avroFile` | `avro.query` | Inspection owner's DataFusion Query operation |
| `csvFile` | `csv.query` | Inspection owner's DataFusion Query operation |
| `paimonTable` | `paimon.query` | Inspection owner's DataFusion Query operation |
| `icebergTable` | `iceberg.query` | Inspection owner's DataFusion Query operation |
| `deltaTable` | `delta.query` | Inspection owner's DataFusion Query operation |
| `hudiTable` | `hudi.query` | Inspection owner's DataFusion Query operation |

Query's prerequisite becomes an eligible source/Session binding, rather than a
blanket requirement that every Query package also provide Inspect. Session
Query still requires an opened, live, exact-Revision Session; removing the
package closure does not remove that runtime condition. Query-only packages
cannot provide recognition/Open/Structure or replace the format's frontend
owner merely by naming its format. Packaging uses these role declarations;
[Decide worker packaging and the build model after the redirect](https://github.com/prisena/prisena/issues/296)
will finalize the binary/resource layout.

### Admission and dispatch

1. Validate the inventory's unique Inspection owners, Query declarations,
   public Function semantics and all required private/frontend identities.
   Reject overlapping defaults within an owner's matching target/capability
   route; do not pick the first operation in a list. Errors follow per-Worker
   availability, not whole-application failure or hidden fallback.
2. Derive the invoking Window and Host Session Handle from native ownership.
   Resolve its Worker, epoch, Session and retained target kind. The renderer
   cannot select an arbitrary Worker, source path or another Window's Session.
3. Resolve `(target kind, Function ID)` to that Inspection owner's unique Query
   implementation, then validate the binding requirement, current Worker
   availability, Session live-read eligibility and supported policy. An extra
   Query provider's readiness cannot make the owner's failed Session usable.
4. At native request acceptance, freeze the qualified route and Job Policy
   Snapshot. Worker acceptance enforces the existing one-unfinished-Query rule
   and reserves capacity. Resolve fresh credentials only at execution readiness
   under the Session's original binding, as ADR-0140/0142 require.
5. The Worker admits read-only SQL, binds `data` to that Session's exact provider
   and executes under its source/read/Revision rules. Complete drain and final
   validation precede successful Run evidence. Selecting Query must not bypass
   a disabled capability due to an incomplete/conflicting source closure.
6. Accept a result only for the exact request, Window, Session, qualified Query
   implementation, epoch and schema. Store its bounded immutable Run and update
   only the owning Session's Latest Run through ADR-0142's receipt lifecycle.

| Situation | Outcome |
| --- | --- |
| Inspection owner has no matching Query implementation | Query is not provided for this route; no engine substitution. |
| Owner is starting, failed or stopping | Apply that Worker's availability rules; failed Session handles remain invalid. |
| Another Worker declares the same Query Function | Declaration may be valid; current Session dispatch still selects its Inspection owner. |
| Only `namedSource` is supported | Ineligible for current Session Query; a name alone does not establish its Revision. |
| Required private schema/profile is unknown or mismatched | Reject the declaration/call at its existing admission scope; never guess a decoder. |
| Optional Raw/projection/metric evidence is unsupported or not retained | Keep an honest successful result when mandatory evidence is complete; show that precise evidence outcome. |
| Explicit schema/source/policy validation fails | Typed operation failure; no alternate engine, changed settings or silent replay. |
| Common owner/epoch/correlation is forged or stale | Reject/fence under the common protocol; do not attach the result or release an unrelated Session. |

The frontend receives safe route/provenance/availability projections, never
native handles or authority that can override this routing. The detailed live
availability presentation remains with
[Decide frontend availability derived from live worker catalogs](https://github.com/prisena/prisena/issues/297).

## Immutable Run engine envelope

Every successful Run retains the following bounded common facts independently
of optional Plan artifacts:

- Its Run/Job correlation, original Session/Target Binding and Query
  implementation identity, including Worker Epoch and catalog/operation key.
  The target's native Revision details remain private; no universal Snapshot
  or Manifest representation is introduced.
- `engineId` and actual runtime version (`available` with an observed version,
  or explicit `unavailable` with a safe reason). Adapter/package identity is
  separate. Missing optional version evidence never means an inferred version.
- Execution locus and, for the future compute case, safe Connection Revision
  provenance; no endpoint credential, token, header or source locator leaks
  into a common display record.
- The applicable settings schema, frozen non-secret engine options and common
  Job Policy Snapshot identity/revision, plus applied/not-applicable policy
  outcomes. A mutable Settings Document Revision alone is insufficient to
  reconstruct historical Run options after the document changes.
- Required result/completion coverage and each evidence artifact's native
  schema, availability and execution binding. Metrics-only evidence retains
  its own native payload/provenance without inventing a textual Plan artifact.

All of this shares the Job's aggregate retained-result bound; it is not a
second unlimited envelope. The host verifies that the result matches the
accepted declaration and snapshot, not whether a remote engine's internal
telemetry is independently true. Required malformed evidence fails that Run;
missing optional evidence has an explicit outcome. Existing delivered Runs
remain interpretable through their captured profile/schema and settings even
when the Worker later fails or another engine is selected in a future effort.

## Declarative engine settings and the SQL editor

The Worker package owns the settings schema and its bounded descriptors.
Descriptors use a closed vocabulary of typed boolean, integer, nullable and
enum fields, registered defaults, ranges, scope/applicability and supported
cross-field constraints. The host's common validator understands these
constraints without importing an engine or branching on an engine's native
option name. Unknown constraint forms or incompatible schema identities make
a declaration unsupported; no arbitrary code, expression evaluator or generic
engine-key passthrough is loaded from a catalog.

Use the verified descriptors for durable Settings commit validation while the
Worker is stopped. Unknown/unverified support follows ADR-0142's explicit
unresolved state, preserves the saved document and blocks dependent dispatch.
A default/reset/import must use the same exact schema and constraints; a live
Worker is not required just to open or edit Settings. Semantic constraints
that depend on the actual source or remote engine remain Worker Job admission
checks and return explicit applicability/failure without silently clamping a
stored value.

Keep the existing `queryEngine` keys bound to the default DataFusion engine
schema. The host stores these stable public settings; only the default Worker's
adapter converts them to DataFusion options. A future second engine receives
its own declared settings identity; copying DataFusion values into it by name
is forbidden. Any durable multi-engine namespace migration belongs to that
engine's later implementation and must be lossless and explicit. This design
does not add a configurable SQL dialect, enable recursive CTEs or relax other
fixed correctness/read-only rules.

The current full engine-options inventory also moves out of the host's engine
implementation. The package may supply versioned declared metadata; a live
Worker can report bounded current engine observations. Distinguish declaration,
last observation and current applied Job evidence; never show a stale report as
fresh or run a new Query just to populate Settings. No settings inventory may
expose secrets or become an arbitrary remote configuration command.

The engine's registered frontend profile owns hint grammar, identifier quoting,
SQL draft helpers and bounded schema-completion projection. The default profile
preserves existing `data` drafts and editor behavior. Profiles are compiled and
identity-checked with the single frontend; catalog data does not execute editor
code. Syntax assistance does not authorize SQL, discover additional tables,
change the target binding or automatically translate a user's draft.

## Scope of the future compute reservation

The source-binding and execution-location fields above reserve the variation
that Spark research demonstrated. They do not provide runnable cross-Worker
Session routing. Before a real external engine can be admitted, its separate
effort must specify source accessibility/Revision guarantees, its own execution
binding and release, compute Connection schema/credential-source provisioning,
settings persistence and explicit engine-selection UX. Those implementation
and UI decisions are outside this map's single-Worker scope.

A compute-channel grant must eventually be native-only, bounded and correlated
with its owning Window/Job/Worker Epoch and exact compute Connection Revision,
with purpose, expiry/revocation and cleanup independent from data-source
credentials. Reserve these meanings rather than reusing the S3 secret envelope
or introducing a compute endpoint as a file/table Target. That future flow
requires explicit compute/data authorization; neither a local file picker nor
knowledge of a URI grants cluster access or permission to upload source data.

The external adapter must prove the applicable Job contract: complete result
drain, bounded host results, no duplicate execution during stream reattachment,
explicit cancel acknowledgement and terminal drain, and accurate policy scope.
Killing a local wrapper is not proof that remote cluster work stopped. A
source-byte budget that the adapter cannot enforce cannot be reported as
applied, and a requirement it cannot honor keeps the route ineligible. This
reservation selects no Rust Spark client version, new dependency, running
cluster, bearer-token provider or remote release capability.

## Consequences, alternatives and implementation gates

Semantic Function IDs let the frontend keep a stable product vocabulary while
Worker-qualified implementation identities make the engine seam explicit.
This replaces the global single-provider assumption without turning the host
into an engine or moving Session state between processes. The retained engine
envelope and native evidence profiles add bounded metadata and validation work.

Rejected alternatives are engine-prefixed product Function IDs, first-match or
failure-driven engine selection, importing DataFusion merely for host SQL or
settings validation, transferring a Session/provider to a second process, and
forcing every engine into DataFusion's four Plan phases. Keeping only engine
identity inside Plan evidence would also lose provenance precisely when Plans
are unavailable.

Implementation must verify:

- Unique Inspection ownership alongside multiple declarations of the same
  Query capability; Query-only packages without an Inspect build closure;
  Worker-qualified keys, unknown targets, overlapping defaults and mismatched
  public/private/frontend identities.
- Window/target/Session/epoch spoofing and stale completions; a healthy second
  declaration never masks a failed owner or bypasses source eligibility;
  declared `namedSource` stays unusable for current Session Query.
- Every default target-kind mapping, unchanged read-only SQL and provider
  registration as `data`, complete drain and all final format-native Revision
  checks. A changed source still prevents successful Run publication.
- Engine provenance without Plans; truthful Raw-only, metrics-only, PlanOnly,
  unavailable and not-retained evidence; no implicit Explain or Raw parsing;
  immutable old Runs across settings edits and Worker loss.
- Offline catalog-based settings validation, range/cross-field rejection,
  reset/import/schema preservation, Job snapshot correlation, current versus
  stale engine inventory, exact editor-profile admission and no engine-specific
  execution or validation dependency in the host.
- Bounded catalog/Run/settings payloads and generated contract-identity drift
  checks, with actual default-Worker/host and frontend integration gates.

[Archive superseded decisions and revise the glossary](https://github.com/prisena/prisena/issues/299)
owns the full coordinated documentation rewrite.
[Hand off the implementation chain that replaces #269 and #273 to #283](https://github.com/prisena/prisena/issues/300)
must carry the engine-free host, role-aware catalog, default routes, evidence,
settings/editor and negative declaration tests into the replacement chain.
A test Query declaration does not establish a production second engine.
Revisit cross-Worker execution or generic engine abstractions only with the
separately authorized external-engine effort and its demonstrated requirements.
