# Format plugin composition

Prisena selects repository-owned plugins at build time
([ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md)).
Every selected plugin is compiled into the one Worker binary behind its
`plugin-<id>` feature, runs in its own application-wide Worker process and is
statically registered in the Workbench: through its frontend module, or,
without one, through the generic Inspection Document path.
The shared Workbench owns windows, Tabs, authority and lifecycle; the plugin
owns its bounded format behavior and presentation. Changing a plugin requires
rebuilding the application.

Use the [plugin authoring guide](FORMAT_PLUGIN_SDK.md) for the declaration,
adapter and frontend SDK, [the frontend interface](FORMAT_PLUGIN_FRONTEND_INTERFACE.md)
for registration and live availability, [the native interface](FORMAT_PLUGIN_NATIVE_INTERFACE.md)
for source/output authority and Jobs, [startup](FORMAT_PLUGIN_STARTUP.md) for
description, Hello and recovery, and [Building Prisena](BUILD.md) for
selection and the build identity.
[ADR-0153](decisions/0153-keep-frontend-plugin-state-in-workbench-owned-slots.md)
keeps plugin frontend state in Workbench-owned slots.

## Supported composition and remaining scope

The default product is Parquet inspection, read-only SQL and Parquet
generation. `build-configs/default.json` selects only the full `parquet`
plugin; native and ordinary browser builds resolve the same configuration.

| Plugin | Declared capabilities | Selection |
| --- | --- | --- |
| `parquet` | Open, Metadata Preview, Data Preview, Query, Generate | Default (`default.json`; `parquet-development.json` adds the Query test controls) |
| `csv` | Open, Metadata Preview, Data Preview, Query; no frontend module | Development only (`csv-development.json`) |

These are the only two declarations. `parquet` owns the `parquet` format and
`parquetFile` target with its own adapter, private Open/metadata models and
frontend module. `csv` owns the `csv` format and `csvFile` target; its adapter
returns an Inspection Document and the Workbench presents it with no CSV
frontend code. Query is not private to either: a plugin that declares it
supplies only a DataFusion table provider for its Session, the Worker runtime
executes the SQL, and every Run uses the shared presentation. Open is
mandatory. Missing optional capabilities stay visible and explained and issue
no native call. Capability subsets and several plugins of one format are
exercised by unit tests with synthetic declarations and by the disposable
`csv-probe` extension procedure recorded in `docs/SIMPLIFICATION_PLAN.md`,
not by extra repository plugins.

The path is format-generic: a new format adds a declaration, an adapter and
one feature line, and nothing that exists names Parquet or CSV in order to
admit it. A plugin without a frontend module publishes an
[Inspection Document](FORMAT_PLUGIN_SDK.md#document-plugins): outline, pages
of typed blocks, deferred pages and `rows` windows, drawn by the one Document
renderer. CSV is that path's first plugin; Parquet keeps its bespoke pages.
Dynamic installation, independent plugin versioning, new Tool identities and
global task scheduling are outside this contract.

## Ownership and selection

| Owner | Responsibility |
| --- | --- |
| Plugin declaration | Plugin, format and target identity, shape, capabilities, public Functions, recognition, Open presentation and entry points |
| Generator (`scripts/format-plugins.ts`) | Validation of all declarations and the generated frontend facts, registration, build-selection constants and Worker factory table |
| Build selection | The selected plugins and Query/Generate, as Vite defines and Worker Cargo features |
| Plugin frontend | Private Session/File state and transitions, routes, bounded Open/metadata decoders, File views, SQL defaults and completion, navigation and declared loading/Tool content |
| Document path (`documentPlugin.ts`, `src/components/document/`) | The same contributions for every plugin without a frontend module, derived from its Inspection Document: the strict decoder, outline, breadcrumbs, the Document renderer, deferred pages and `rows` windows in the producer's slots, and Query defaults |
| Workbench | Window/Session/Tab ownership, storage slots, scoped contexts, active projections, layout, focus, theme, immutable Run references, the one Arrow grid and the shared Run pages |
| Native Host | Worker description and admission, recognition, source/output authority, producer bindings, Job/Session handles, process supervision and result delivery (tabular frames pass through as raw bytes) |
| Plugin Worker adapter | Parsing, bounded evidence and live reads, the Session's DataFusion table provider, generation, the operation catalog and per-plugin resource/concurrency limits |
| Worker Query runtime | One shared executor for every plugin's Query: `SessionContext`, read-only SQL guard, frozen settings, bounds, cancellation and Arrow IPC result frames |

```mermaid
flowchart TD
    M[plugins/formats/*/plugin.json] --> G[scripts/format-plugins.ts]
    C[build-configs/*.json] --> S[Vite defines and Cargo features]
    G --> F[Frontend facts and registration]
    G --> W[Worker factory table]
    S --> F
    S --> W
    W --> D["--describe: plugins, targets, recognition, catalogs"]
    D --> H[Native Host admission and capability directory]
    F --> B[Shared Workbench and scoped slots]
    H --> B
    H --> A[Plugin A Worker process]
    H --> Z[Plugin B Worker process]
```

`pluginId` names an implementation; `formatId` names its data format. Several
plugins can provide one target and the same Function IDs, qualified by their
producer (`prisena.plugin.<id>.v1`); the repository currently declares one
plugin per format. An ambiguous lookup never chooses another healthy plugin.
Declaration inspection, rendering and hover neither start a Worker nor read a
source; the live capability directory determines requestability and native
admission stays authoritative.

New independent Open and Generate work for a format uses its only compiled
plugin, otherwise the whole-plugin default. The schema-V5 Settings Document
stores that default for Parquet (`pluginDefaults.parquet`); a missing or
unavailable default is explained rather than silently replaced. Accepted Jobs,
Sessions and Runs keep their producer and frozen policy; Open Latest and
explicit Reopen follow the source Session's producer. Changing the default
cannot splice capabilities from another plugin into an existing Session.

One selected plugin has one application-wide, lazily started Worker process
shared by owner Windows; different plugins have independent processes and
admission. Frontend modules share the Workbench/WebView execution environment:
this is backend process isolation, not a frontend sandbox.

## Declarations and generated assembly

The contribution layout is:

```text
plugins/formats/<plugin-id>/plugin.json        the closed declaration
crates/prisena-default-worker/src/<adapter>.rs  the adapter and its factory
src/formats/frontend/<module>.ts[x]             optional frontend definition and capabilities
src/formats/generator/<module>.ts               optional Generator options (needs a frontend)
```

Reader, Query and Generator implementations may use the shell-free leaf
crates; logical plugin ownership does not require duplicating those crates or
placing TypeScript and Rust in one package.

Declarations use `prisena-format-plugin-source-v3`: a separate `id` and
`formatId`, the Inspection `targetKind` and its `targetShape`, capabilities,
Functions, recognition, Open presentation and entry points. Discovery accepts
only real directories and regular files at the fixed layout, bounded JSON,
closed fields and safe paths; malformed or duplicate identities, misowned
Functions, capability/Function disagreement, missing entries or exports and
stale generated output fail. Nothing executes plugin JavaScript, runs install
hooks, discovers runtime folders or fetches plugins.

The generator renders all outputs from the declarations alone; the build
configuration enters only through Vite defines and Cargo features, so the
tracked outputs never churn with the selected build. Generation does not
choose dependency versions or rewrite `Cargo.lock`; native dependency changes
follow the repository's pin policy and ordinary Cargo declarations.

The build identity is the only identity. The Host admits a Worker description
and every Hello only with its own `BUILD_ID` and protocol version; there is no
declaration fingerprint, per-plugin wire profile digest or build receipt.
Private payloads carry the `schemaVersion` strings their producer's decoder
checks.

## Frontend composition

`src/formats/frontend/completePlugin.ts` is the documented authoring entry.
A plugin without a frontend module is registered by
`defineDocumentPlugin(declaration)` instead, which builds the same definition
from the document path and is mounted through the same adapter.
`defineCompleteFrontend<SessionState, FileState>` associates optional state
creation and transitions with their own types; `definePluginCapabilities`
checks declared contribution sets, and Query contributes nothing beyond the
frontend's SQL defaults and completion. Generated registration attaches each plugin's
declaration through `definePlugin(pluginDeclaration(...), ...)`, and the
registry validates every module against its declaration before activation.

The internal `completePluginAdapter.ts` mounts heterogeneous definitions
through one type-erasure boundary without copying state or creating another
owner. Plugins cannot import it, global Workspace state or dispatch, or raw
native APIs; compiler-negative fixtures and the import-boundary gate enforce
that seam. Values crossing native or realm boundaries still need bounded
runtime validation.

### State, routes and lifetime

The Workbench owns Session and File-Tab collections and the private slots
within them; plugins create and transition their private values. The common
envelope retains source Revision, producer, SQL draft, Latest successful Run
and lifetime references. Private Session state holds bounded evidence;
File-Tab state holds independent route, Preview, Quick Look posture and
physical-detail state.

Host-minted Session/Tab contexts bind exact owner, producer, epoch and
identity. Scoped I/O supplies an already-bound operation, not a global
Workspace getter or an arbitrary Function or native-invoke escape hatch.
Structural and explicit Page Detail reads commit only through the matching
live scope; replacement, navigation, close, loss and owner teardown reject
stale publications.

Private File routes are producer-qualified bounded keys admitted by their
plugin. The Workbench owns Tab identity and navigation lifetime. Moving a Tab
between Panes or into an Editor Window retains the model without rereading its
source or creating another Session. Editor realms keep their own static
bindings and live capability stores; Workspace mutation stays in the owner
through its projection and action bridge.

Final Workbench reference retirement releases the native Session logically
once; transport retries stay idempotent. Delivered native results have a
different owner: the Host retains their snapshots until owner teardown, so
zero Workbench reference counters do not mean zero native result bytes.

### Runs and presentation

A successful Query publishes one immutable common Run envelope
(`QueryRunEnvelopeV1`) plus one binary frame: a closed JSON header followed by
the retained rows as an Arrow IPC stream (see the
[native interface](FORMAT_PLUGIN_NATIVE_INTERFACE.md#tabular-result-frames)).
The envelope preserves producer, Job and source identity, settings and
execution/coverage facts. The shared decoder in `src/api/tabularPayload.ts`
refuses malformed frames and a frame for another Job, statement or source
Revision before publication, then builds one immutable `QueryRun`. Every
plugin's Run is presented by the same Summary, Plans, Arrow and Results pages,
the same Run Result Tool (one virtualized Arrow grid) and the same Evidence and
Outline projections; a Run offers Plans and Arrow only when its own evidence
retained them. A Run is admitted only for its Session's frozen producer, and
only when that producer declares Query. Run presentation needs no live Session
lease and remains readable after Worker or Session loss; a later Query never
mutates an earlier Run.

The Workbench retains loading correlation, cancellation, theme and local error
boundaries; plugins supply their declared loading and result content. The
default Parquet Plans and Generate page load from deferred chunks, and a chunk
failure stays local to its view with display Retry rather than Query replay.

The Tool Dock owns six fixed Tool identities and their placement, focus and
layout. Plugins contribute content and eligibility for Evidence, Preview and
applicable Physical entries. Run Result belongs to a Run Tab; Preview does not
substitute Query output; physical Introspect stays an explicit operation.
Unselected implementation roots and their unique lazy chunks, assets and
styles disappear from the emitted bundle.

Data Preview windows travel as the same kind of binary frame and render in the
same Arrow grid; a plugin with data Preview supplies only its window
presentation. Producer-less Browser Mock and test Sessions keep producer-less
Runs; native plugin Open always attaches a producer, and a Run tagged with
another producer is refused.

## Verification

Automated gates cover the declaration rules and generated drift
(`format-plugins:check`), typed SDK misuse, import boundaries, selected
frontend bundles, native Host dependency isolation, the Worker feature surface
and per-selection builds (`default-worker:check`), and the Host's description
admission, recognition and Hello checks as unit tests. The Worker crate's
`host_query_tests.rs` drives the real Parquet adapter through the Host API
(Workbench, Worker connection and an in-process gRPC runtime) to check Query
and Preview frames end to end without UI, including the Query hold/fail
controls when `query-test-controls` is compiled; its `csv_documents` module
does the same for the CSV plugin's document, deferred page, `rows` window,
Query and revision refusals. The Browser Mock replays frames and documents
recorded from that real Worker (`test-data/mock/*.bin` and
`test-data/mock/documents/`) and remains presentation evidence only.

The earlier [SDK acceptance report](research/parquet-plugin-sdk-acceptance-20260926.md)
and [P09 native report](research/parquet-plugin-p09-native-acceptance-20260926.md)
record native acceptance of the Parquet plugins for their recorded builds,
before ADR-0155; behavior they covered is rechecked natively after each phase
that changes bridge or backend behavior. Local acceptance establishes no
signing, notarization, remote release, constant-memory guarantee or release
performance budget.
