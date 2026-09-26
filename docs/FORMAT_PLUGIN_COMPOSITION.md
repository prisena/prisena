# Format Plugin composition

Prisena selects repository-owned plugins at build time. Each selected complete
Parquet plugin pairs a statically compiled frontend with its own native package,
adapter and application-wide Worker process. The shared Workbench owns windows,
Tabs, authority and lifecycle; the plugin owns its bounded format behavior and
presentation. Changing a contribution requires rebuilding the application.

[ADR-0151](decisions/0151-select-complete-format-plugins-with-isolated-processes.md),
[ADR-0153](decisions/0153-keep-frontend-plugin-state-in-workbench-owned-slots.md)
and [ADR-0154](decisions/0154-narrow-complete-plugin-authoring-and-contract-identities.md)
define the implemented Parquet contract. Use the [SDK guide](FORMAT_PLUGIN_SDK.md)
for authoring, [frontend interface](FORMAT_PLUGIN_FRONTEND_INTERFACE.md) for
registration and live availability, [native interface](FORMAT_PLUGIN_NATIVE_INTERFACE.md)
for source/output authority and Jobs, [startup](FORMAT_PLUGIN_STARTUP.md) for
verification/recovery, and [build plan](APPLICATION_BUILD_PLAN.md) for exact
package selection, caching and receipts.

## Supported composition and remaining scope

The default product is Parquet inspection, read-only SQL and Parquet generation.
`build-configs/default.json` selects only the full `parquet` plugin. Native and
ordinary browser builds resolve the same default configuration.

| Complete plugin | Declared capabilities | Selection |
| --- | --- | --- |
| `parquet` | Open, Metadata Preview, Data Preview, Query, Generate | Default |
| `parquet-basic` | Open | Development only |
| `parquet-verifier` | Open, Query, Generate | Development only |
| `parquet-auditor` | All five capability groups | Development only |

All four use the same-build SDK. Basic, verifier and auditor have independent
native adapters and private result models; they do not borrow the default
plugin's private implementation. Open is mandatory. Missing optional
capabilities stay visible and explained, and issue no native call.

ORC, Avro, CSV, Paimon, Iceberg, Delta and Hudi remain development formats under
[ADR-0150](decisions/0150-assemble-complete-format-frontend-modules-at-build-time.md).
They retain V1 source declarations, the aggregate development Worker and named
legacy frontend adapters. Their File renderers, typed Session-data projections,
navigation, full Outline and Breadcrumbs are module-owned. Standalone ORC,
Avro and CSV own their reads; Delta/Hudi own retained reads and member read plans.
Paimon/Iceberg still use typed adapters over Host-owned hydration. Shared typed
state/actions, some policy switches, native/Browser Mock adapters and private
child composition remain unfinished for those formats. Six Rust writers have
independently selected option contributions; the shared Generator draft still
contains inactive writer slots.

Adding/removing another Parquet plugin has been exercised in a disposable
checkout, including native preparation and restoration of the exact default
frontend artifacts. This is not an unknown-format extension proof. The
all-format no-shared-edit extension gate and final native composition proof for
the development formats remain pending. Dynamic installation, independent
plugin version compatibility, new Tool identities and global task scheduling
are outside this contract.

## Ownership and selection

| Owner | Responsibility |
| --- | --- |
| Plugin source manifest | Plugin/format identity, capability and Function declarations, frontend/native entries and profile references |
| Build orchestrator | Validated selection, generated assembly, closed source inputs, package/application receipts and atomic staging |
| Complete plugin frontend | Private Session/File state and transitions, routes, bounded decoders, File/Run views, navigation and declared loading/Tool content |
| Workbench | Window/Session/Tab ownership, storage slots, scoped contexts, active projections, layout, focus, theme and immutable Run references |
| Native Host | Source/output authority, accepted producer bindings, Job/Session handles, process supervision and result delivery |
| Plugin Worker | Parsing, bounded evidence and live reads, Query execution, generation, admission and per-plugin resource/concurrency limits |

```mermaid
flowchart TD
    M[Repository plugin manifests] --> G[Validate and generate declarations]
    C[Explicit build configuration] --> R[Resolve selected composition]
    G --> R
    R --> F[Static frontend imports]
    R --> W[Per-plugin native packages]
    F --> B[Shared Workbench and scoped slots]
    W --> D[Verified live capability directory]
    D --> B
    B --> H[Native Host and bound Jobs]
    H --> A[Plugin A Worker]
    H --> Z[Plugin B Worker]
```

`pluginId` names an implementation; `formatId` names its data format. Multiple
plugins can provide `parquetFile` and the same semantic Function IDs, qualified
by their producer. An ambiguous lookup does not choose another healthy plugin.
Declaration inspection, rendering and hover neither start a Worker nor read a
source. The live capability directory determines requestability; native
admission remains authoritative.

Schema-V5 settings persist one whole-plugin Parquet default. It applies to new
independent Open and Generate requests. Accepted Jobs, Sessions and Runs keep
their producer and frozen policy; Open Latest and explicit Reopen follow the
source Session's producer. Changing the default cannot splice capabilities
from another plugin into an existing Session. A missing default or unavailable
producer is explained rather than silently replaced.

One selected plugin has one application-wide, lazily started Worker shared by
owner Windows. Different plugins have independent processes and admission.
Frontend modules share the Workbench/WebView execution environment; this is
backend process isolation, not a frontend sandbox.

## Source declarations and contract identities

The actual contribution layout is:

```text
plugins/formats/<plugin-id>/plugin.json       closed registration declaration
plugins/formats/<plugin-id>/wire-contract.json private request/result schemas
plugins/formats/<plugin-id>/tests/conformance.rs plugin-owned test driver
src/formats/frontend/<module>.ts[x]          frontend definition and capabilities
crates/prisena-default-worker/src/<adapter>.rs native adapter and factory
```

Reader, Query and Generator implementations may use the existing shell-free
crates. Logical plugin ownership does not require duplicating those crates or
placing TypeScript and Rust in one physical package.

Complete Parquet declarations use `prisena-format-plugin-source-v2`: separate
`id`/`formatId`, native factory/provider identity, exact frontend profile,
capability groups and Function sets. Generated registration owns descriptors
and capability rosters; authors do not repeat them in the frontend definition.
The seven development formats retain V1 declarations. V2 build selection uses
`plugins` for complete Parquet implementations alongside legacy `formats`,
`query` and `generate`; the accepted V1 compatibility mapping resolves the
`parquet` format to the same-named plugin. An undeclared Generate selection fails.
Public Query-off does not remove an engine dependency needed internally by Open.

Manifest discovery accepts sorted, non-ignored regular files at the fixed
repository layout, with closed fields, safe paths and bounded JSON. Missing
entries, malformed or duplicate identities, misowned Functions, unsupported
capability/profile combinations and stale generated output fail validation.
Plan resolution does not execute plugin JavaScript or arbitrary install hooks.
It does not discover runtime folders or fetch a plugin over the network.

Three identities have separate purposes:

- `frontend.parquet.v2` fingerprints the reachable public SDK declaration closure
  and explicit semantics. Renderer bodies and comments do not define this public
  contract. Generated startup artifact literals are normalized to avoid self-hash.
- Each plugin's canonical `wire-contract.json` and semantic revisions bind its
  private `.schema2` profiles. Shared engine/settings/evidence/target profiles
  retain their own identities. Schema shape alone does not prove compatibility.
- Exact source, package and V4 application receipts bind the selected
  implementation and artifact bytes. An implementation-only edit can require a
  rebuild even when the public/private contract identities stay unchanged.

`bun run format-plugins:write` emits the declaration snapshot, derives frontend
bindings, validates the prospective declaration set and updates owned generated
files. `format-plugins:check` and normal planning reject drift; they do not repair
it or accept mixed builds. Generation does not choose dependency versions or
rewrite `Cargo.lock`. Native dependency changes still follow the repository's
pin/vendor policy and ordinary Cargo declarations.

## Complete frontend interface

`src/formats/frontend/completePlugin.ts` is the documented authoring entry.
`defineCompleteFrontend<SessionState, FileState>` associates optional state
creation/transitions with their own types. `definePluginQuery<Result>` associates
bounded decoding, retained-result validation, offered pages and renderers with
one private Run type. `definePluginCapabilities` checks declared contribution
sets; build-selected manifest validation remains authoritative.

The SDK groups optional behavior by File/navigation, Metadata, Data Preview and
Query. A source-only File view receives a bounded source summary, route and
navigation; a metadata-bearing view receives its bounded presentation input.
Framework defaults admit Overview and express absent capabilities. A minimum
plugin supplies no fabricated metadata arrays or empty asynchronous loader.

The internal `completePluginAdapter.ts` mounts heterogeneous definitions through
one type-erasure boundary. It does not copy state or create another owner.
Plugins cannot import it, global Workspace state/dispatch or raw native APIs.
Compiler-negative fixtures and the import-boundary gate enforce that seam.
Values crossing native or realm boundaries still need bounded runtime validation.

### State, routes and lifetime

Workbench owns Session/File-Tab collections and the private slots within them.
Plugins create and transition their private values. The common envelope retains
source Revision, producer, SQL draft, Latest successful Run and lifetime
references. Private Session state holds bounded evidence; File-Tab state holds
independent route, Preview, Quick Look posture and physical-detail state.

Host-minted Session/Tab contexts bind exact owner, producer, epoch and identity.
Scoped I/O supplies an already-bound operation, not a global Workspace getter or
an arbitrary Function/native-invoke escape hatch. Structural and explicit Page
Detail reads commit only through the matching live scope; replacement,
navigation, close, loss and owner teardown reject stale publications.

Private File routes are producer-qualified bounded keys admitted by their
plugin. Workbench owns Tab identity and navigation lifetime. Moving a Tab between
Panes or into an Editor Window retains the model without rereading its source or
creating another Session. Editor realms keep their own static bindings and live
capability stores; Workspace mutation remains in the owner through its existing
projection/action bridge. Current same-origin Editor projections share the
owner's WebContent process and do not imply a full payload copy.

Final Workbench reference retirement releases the native Session logically once;
transport retries remain idempotent. Delivered native results have a different
owner: the Host currently retains their snapshots until owner teardown. Zero
Workbench reference/lease counters therefore do not mean zero native result
bytes. SDK S06 introduced no disposer or eviction; changing this lifetime remains
a separate decision, with measured costs in the SDK acceptance report.

### Private Runs and presentation

A successful complete-plugin Query publishes one immutable common Run envelope
plus a bounded private result. The envelope preserves producer, Job/source
identity, settings and execution/coverage facts. Only that producer decodes and
renders its page list, Run Result, Evidence and Outline detail. Shared Results,
Plans and Arrow are optional reusable presentation modules. Verifier/auditor
can offer only their own Summary/Rows without synthesizing Plan or Arrow data.

Run presentation needs no live Session lease and remains readable after Worker
or Session loss. Closing the Latest Run's Tab may leave the same result held by
its Session; replacing Latest or retiring the last Workbench reference removes
that ownership. A later Query never mutates an earlier Run. Malformed,
wrong-producer or mismatched Job/Revision payloads fail before publication.

The shared Workbench retains loading correlation, cancellation, theme and local
error boundaries; plugins supply their declared loading and result content.
Default Parquet Plans and the Generate page load from deferred chunks. A chunk
failure remains local to the view, with display Retry rather than Query replay.

Tool Dock still owns six fixed Tool identities and their placement/focus/layout.
Plugins contribute content and eligibility for Evidence, Preview and applicable
Physical entries. Run Result belongs to a Run Tab; Preview does not substitute
Query output; physical Introspect remains an explicit operation. Unselected
implementation roots and unique lazy/assets/styles must disappear from the
emitted bundle, with documented shared-literal exceptions only.

## Named legacy boundaries and private children

The following paths remain intentional and must not be removed as dead SDK
migration code:

- Development formats use the legacy module/state/transport adapters described
  above, with their existing selected-format regression coverage.
- Table-owned Parquet children retain subject-keyed structural windows and
  private child renderers. Their parent table owns member identity, source and
  Function binding; they never become a standalone Parquet plugin Session.
- Producer-less Browser Mock/test Sessions retain shared structural windows and
  shared-result Runs. Native complete-plugin Open must attach a producer;
  `admitRunPublication` refuses a shared-result Run from a complete producer.
- Shared-result Summary/Plans/Query Scan Account/Results/Arrow pages serve those
  legacy Sessions. Grouped Worker test runtimes remain test-only and do not ship
  in a plugin package.

Paimon/Iceberg private Parquet/ORC/Avro children and Delta/Hudi private Parquet
children do not register standalone Open, Query targets or Generator choices.
They keep their admitted parent Function identities and exact Revision fences.
A child's physical Preview is file evidence, not merged logical table rows.
Private writer dependencies are also independent: Delta generation can use a
Parquet writer while standalone Parquet Open/Generate remain unselected.

The [P09 cleanup record](research/parquet-plugin-p09-migration-cleanup-20260925.md)
explains the removed paths and retained adapters at that checkpoint; its old
contract hashes are historical, superseded by the SDK identity rules above.

## Verification and acceptance

The [SDK acceptance report](research/parquet-plugin-sdk-acceptance-20260926.md)
binds the four rebuilt candidates to their exact receipts and records the
S00–S05/S07 automated/native gates and evidence-based S06 deferral. The earlier
[P09 native report](research/parquet-plugin-p09-native-acceptance-20260926.md)
records its own exact candidates, including the separate fault-injected Plan
bundle. Receipts and timing/resource samples from different reports must not be
substituted for one another.

Relevant gates cover typed SDK misuse, import boundaries, generated drift,
selected frontend bundles, native Host dependency isolation, private wire/schema
negatives and real two-plugin package authority/lifetime/failure scenarios.
Plugin-owned conformance drivers provide valid requests and executable oracles
for every declared capability; missing oracles fail. Generate readback uses an
independent DuckDB reader in addition to producer reopen. The insertion/removal
gate can include an uncommitted working tree without mutating the caller.

Twenty selected frontend profiles cover default and development compositions;
they are bundle-exclusion evidence, not native support acceptance for all formats.
Browser Mock likewise remains presentation evidence. Local Parquet acceptance
establishes no signing, notarization, remote-release, constant-memory guarantee
or release performance budget.

The superseded design sketch, migration sequence and dated checkpoints are
preserved in the [frontend/composition history](research/format-plugin-frontend-composition-history-20260926.md).
They are history, not additional current requirements.
