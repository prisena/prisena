# Format Plugin frontend and composition history, archived 2026-09-26

This archive preserves the two interface documents immediately before their
2026-09-26 reconciliation. Its checkpoints, design sketches, counts and future
tenses describe earlier source states; they are not current implementation
instructions or fresh acceptance claims. In particular, later P09 and SDK gates
supersede the intermediate Parquet ownership and native-acceptance status here.

Current contracts: [composition](../FORMAT_PLUGIN_COMPOSITION.md),
[frontend registration and availability](../FORMAT_PLUGIN_FRONTEND_INTERFACE.md),
and the [same-build SDK](../FORMAT_PLUGIN_SDK.md). Exact tested artifacts remain
in the original dated reports linked below.


## Format Plugin composition

> **SDK completion, 2026-09-26:** [ADR-0154](../decisions/0154-narrow-complete-plugin-authoring-and-contract-identities.md)
> is implemented through the [same-build authoring entry](../FORMAT_PLUGIN_SDK.md),
> declaration-only public identity, plugin-private wire schemas and strict
> plugin-owned conformance drivers. All four complete plugins use it, including
> the independent all-capability `parquet-auditor`. The [SDK acceptance report](../research/parquet-plugin-sdk-acceptance-20260926.md)
> records four exact ordinary builds, automated/native gates and retention
> measurements. S06 is deferred; native delivered-result retention is unchanged.
> P09 below remains dated evidence, not the receipt for this SDK source.

> **Current Parquet plugin state (map [#422](https://github.com/prisena/prisena/issues/422), P01–P09, 2026-09-26).**
> Each selected Parquet plugin is a statically compiled frontend/backend pair.
> It has its own package, native adapter source and application-wide process.
>
> - **Scoped state.** The Workbench mints Session- and Tab-scoped contexts. A
>   complete plugin owns its File, Session and Tab state and its private File
>   routes in Workbench-owned slots.
> - **Private Runs.** Each successful Run is published as a common envelope
>   plus a private result. Only the producer renders its pages, Result Tool,
>   Evidence and Outline detail. Admission follows the Session's frozen
>   producer and target kind.
> - **Independent second plugins.** The non-shipping `parquet-basic`
>   (Open-only) and `parquet-verifier` (Open/Query/Generate) plugins implement
>   the seam independently. The capability-driven package conformance lane and
>   the insertion/removal gate exercise them.
>   ADR-0154 adds `parquet-auditor` with its own Metadata/Data Preview implementation.
> - **Deferred pages.** The Plans and Generate pages load from deferred chunks.
> - **Named legacy adapters.** Development formats and table-owned Parquet
>   children keep them, as do producer-less Browser Mock and test Sessions.
>   The [P09 cleanup record](../research/parquet-plugin-p09-migration-cleanup-20260925.md)
>   lists the removed migration paths and why each remaining one stays.
>
> P08 was deferred on measured evidence. P09's
> [local native WKWebView and performance matrix](../research/parquet-plugin-p09-native-acceptance-20260926.md)
> passed with exact default/A+B receipts. Distribution, remote-release and
> an agreed performance SLA remain separate gates. The dated checkpoints
> below are implementation history.

> **Accepted follow-up, 2026-09-22:**
> [ADR-0151](../decisions/0151-select-complete-format-plugins-with-isolated-processes.md)
> replaces this document's destination assumptions of one Default Format Worker,
> one frontend owner per format, shared Run presentation and hidden omitted
> capability entries. The new destination is complete plugins with distinct
> plugin/format identities, one process per plugin, explicit unavailable
> capability entries and frozen bindings across default changes. The
> [Parquet plugin refactor](../PARQUET_PLUGIN_REFACTOR.md) is the scoped
> implementation record. Its statically compiled two-plugin runtime and a
> focused local macOS acceptance are implemented and recorded in
> [the #410 report](../research/parquet-plugin-native-acceptance-20260923.md).
> Quantitative release performance, distribution signing/notarization and
> migration of the other formats remain separate gates.

> **P03 scoped-lifetime slice (#444):** the owner Workbench now mints narrow
> Session/Tab frontend leases, validates their exact producer/epoch on every
> check, and aborts them when an accepted Workspace transition closes or
> invalidates the scope. Standalone Parquet Preview rejects a late completion
> through that lease before publishing. Other Parquet Session I/O still uses
> the temporary global `FormatSessionIORuntime` in the early migration slices.
> The final P03 scoped port and owner-unmount cleanup are recorded in
> [the lifetime seam record](../research/parquet-plugin-p03-lifetime-seam.md).
> The owner cleanup and complete Parquet data Preview read now use that seam;
> the latter receives one bound native read instead of a raw API import.
> Standalone structural windows and explicit Page Detail also hold exact
> Session/Tab leases while their native reads are in flight.
> Row Groups now fetches its own first window if fast navigation outruns the
> initial Open reading.
> The Parquet structure adapter now reads only Host-projected Session evidence
> and its exact File Tab, with producer and epoch checks at each read.
> Complete Parquet I/O receives a scoped port without a global Workspace
> getter/dispatcher; the Host accepts only exact Session/Tab evidence actions.
> Structure and Page Detail native reads also use that Host-bound port; the
> complete structure module has no raw inspector API import.
> The complete Parquet module no longer exposes a raw format-operation
> dispatcher; legacy development modules retain theirs.
> A focused native detached Editor owner-ingress check is recorded in
> [the P03 Editor report](../research/parquet-plugin-p03-editor-acceptance-20260924.md).
> The complete Parquet module and structural reader now have no direct
> Workbench Workspace-state import; public legacy types remain for P04.
> [P03's local acceptance](../research/parquet-plugin-p03-acceptance-20260924.md)
> records the completed scoped runtime gate and its explicit P04/P09 limits.

> **P04 evidence-contract slice (#455):** the complete Parquet reader now names
> its own bounded Session and File-Tab evidence snapshots and structural event
> grammar. The Host projects only those fields, while table-owned Parquet
> children still use their development-format adapter. Workbench storage,
> reducers, private File routes and Preview remain P04 migration work; this
> contract slice does not claim private state ownership yet.
> The next P04 slice puts physical Page Detail request, terminal and dismiss
> transitions in the Parquet module while the owner Workbench continues to
> hold the File-Tab slot and enforce its Session identity. The same transition
> serves table-owned Parquet children without changing their producer binding.
> Default Parquet data Preview now uses a plugin-owned request transition,
> selected by the generated Provider Identity. The Workbench still owns the
> File-Tab slot and common admission; other providers retain their existing
> adapter until their own Preview models are migrated.
> A producer-qualified, Workbench-owned private File-Tab slot now retains the
> default Parquet Page Detail content. The shared `pageDetail` field stays empty
> for that producer; the plugin projects its content through the existing
> File/Tool and Editor-window bindings. Table-owned children and development
> formats continue to use the legacy field during P04 migration. The generated
> plugin registration is the state type-erasure seam; the legacy table-child
> transition stays in a named Workbench adapter. The selected-bundle matrix
> confirms other format packages do not retain standalone Parquet state code.
> The focused default-package and native File/Tool check is in
> [the P04 private-slot report](../research/parquet-plugin-p04-file-slot-acceptance-20260924.md).
> Preview content and navigation offsets now live in that same plugin-private
> File-Tab slot for the default Parquet producer. The current focused native
> acceptance is in [the Preview-slot report](../research/parquet-plugin-p04-preview-slot-acceptance-20260924.md).
> The default Parquet Quick Look account now lives in a separate
> producer-qualified, owner-held Session slot. The compiled plugin owns its
> Revision/request transition and bounded filter retention; its local
> checkpoint is [the Session-slot report](../research/parquet-plugin-p04-session-slot-acceptance-20260924.md).
> Structural Session readers now use one owner-side projection while their
> existing legacy fields remain authoritative; see
> [the P04 structural read seam](../research/parquet-plugin-p04-structural-read-seam.md)
> for the table-child boundary and next migration step.
> The standalone default Parquet Row Group window now has one private Session
> owner while table-owned children retain the shared window. The local build
> checkpoint and pending native gate are recorded in
> [the P04 Row Group report](../research/parquet-plugin-p04-row-group-window-20260924.md).
> The standalone Column Chunk window and Outline column paths now follow
> that same private Session ownership; see
> [the P04 Column Chunk report](../research/parquet-plugin-p04-column-window-20260924.md).
> The physical Page route window and four-window Outline cache now follow
> the same private owner; see
> [the P04 Page report](../research/parquet-plugin-p04-page-window-20260924.md).
> Default Parquet structural request admission and terminal transitions now
> live beside those private windows. Other table formats keep their own
> development adapter; see [the P04 request report](../research/parquet-plugin-p04-structural-requests-20260924.md)
> for local gates and remaining native checks.
> One bounded, Provider-qualified standalone Parquet private File key now
> permits a compiled plugin page without a new Host page variant; the
> non-shipping Open-only adapter proves the route and renderer. See
> [the P04 private-route report](../research/parquet-plugin-p04-private-file-route-20260924.md).
> The non-shipping Open-only plugin now publishes and decodes a separate
> minimum source/Revision payload through its own native adapter factory;
> [the P04 minimum Open report](../research/parquet-plugin-p04-minimal-open-20260924.md)
> records its real readback, package receipts and remaining cost/native gates.
> The retained Basic Session no longer synthesizes structural metadata:
> [the P04 Open evidence model](../research/parquet-plugin-p04-open-evidence-model-20260924.md)
> separates minimum and full Parquet Overviews without changing table children.
> Default Parquet File-Tab Quick Look posture now uses the same private Tab
> slot as Preview and Page Detail; [the P04 Tab-interaction report](../research/parquet-plugin-p04-tab-interaction-20260924.md)
> records owner isolation, package verification and the pending native gate.
> The global Workspace/dispatch Session I/O contract has moved out of the
> complete-plugin interface and into the seven development formats' named
> adapter. See [the P04 legacy I/O seam](../research/parquet-plugin-p04-legacy-io-seam.md);
> [the P04 projection boundary](../research/parquet-plugin-p04-projection-boundary-20260924.md)
> removes the public data/Section Workspace-state import and keeps the V1
> development projections on their named legacy methods.
> [The exact Parquet projection](../research/parquet-plugin-p04-exact-projection-20260924.md)
> also removes foreign legacy metadata from the runtime value delivered to a
> complete plugin while preserving bounded projection identity.
> [The Paimon-only package checkpoint](../research/parquet-plugin-p04-paimon-without-standalone-20260924.md)
> builds and verifies a development application with private Parquet child
> Functions but without a standalone Parquet plugin.
> [The P04 second-process native checkpoint](../research/parquet-plugin-p04-second-process-native-acceptance-20260925.md)
> records local Open recovery, producer-qualified File/Tool navigation and
> the same-fixture WKWebView timing comparison against P02.
> **P05 producer checkpoint (#479):** each successful Run now retains its own
> frozen Worker producer for Run page and Result Tool presentation. See
> [the P05 Run producer report](../research/parquet-plugin-p05-run-producer-20260925.md);
> private result/page ownership remains staged work.
> [The P05 Tab-snapshot report](../research/parquet-plugin-p05-tab-snapshot-20260925.md)
> moves Run page and Result Tool reads from Session data to the active Run Tab
> without retaining a second copy of its result.
> [The P05 private-route checkpoint](../research/parquet-plugin-p05-private-run-routes-20260925.md)
> gives complete Query plugins bounded, producer-qualified Run page addresses;
> the per-result evidence model remains P05 work.
> [The P05 offered-page checkpoint](../research/parquet-plugin-p05-offered-pages-20260925.md)
> freezes the actual page subset with each Run and removes links to absent
> Plan/Arrow evidence; the private result payload is still pending.
> [The P05 private-envelope checkpoint](../research/parquet-plugin-p05-private-envelope-20260925.md)
> now retains a common Run envelope plus one opaque decoded plugin result;
> temporary legacy UI projection is the remaining P05 migration seam.
> #485–#487 then moved Run pages, the Result Tool, Evidence and Outline
> detail to the producing plugin. [P05's acceptance record](../research/parquet-plugin-p05-acceptance-20260925.md)
> closes the remaining admission gaps: a complete producer publishes only its
> own snapshot with its exact offered pages, and the full Parquet decoder
> checks the restated statement and Revision. A lost Session's Run Tab also
> stays readable. The native WKWebView check was waived by the owner and
> remains unmeasured.
> **P06 independence checkpoint (#488):** the non-shipping `parquet-verifier`
> and Open-only `parquet-basic` plugins are separate frontend models. Each
> also has its own native adapter source compiled only into its own package.
> They share plugin-neutral Worker glue with the default adapter, but no
> Session, DTO, route or renderer. The import gate carries no alias allowance.
> The real A+B package conformance is capability-driven:
> - it holds a verifier Query while A runs, then cancels or fails only that Job;
> - it crashes and restarts each plugin independently.
>
> See [the P06 acceptance record](../research/parquet-plugin-p06-acceptance-20260925.md).
> Its native WKWebView check was also waived and remains unmeasured.
> **P07 deferred-page checkpoint (#492):** the Plans page and the Generate Tab
> page load from their own chunks after the first paint. Declarations,
> admission and pending content stay synchronous, and a failed chunk is a
> local, explicitly retryable failure. The initial JS chunk shrinks by 81 kB
> minified (21 kB gzip) in both the default and A+B builds. See
> [the P07 record](../research/parquet-plugin-p07-lazy-pages-20260925.md); native
> startup and first-use samples were waived and are unmeasured.

> **Accepted design; implementation in progress.**
> [ADR-0150](../decisions/0150-assemble-complete-format-frontend-modules-at-build-time.md)
> records the 2026-09-21 decision. This document specifies the destination and
> implementation gates. Current runtime behavior remains described by the
> [frontend](../FORMAT_PLUGIN_FRONTEND_INTERFACE.md),
> [native](../FORMAT_PLUGIN_NATIVE_INTERFACE.md),
> [startup](../FORMAT_PLUGIN_STARTUP.md) and
> [build](../APPLICATION_BUILD_PLAN.md) interfaces. V1 source manifests generate
> selection, frontend imports and Welcome/Open dispatch. All eight selected
> formats now own File rendering, typed Session-data projection, navigation,
> full Outline and Breadcrumbs through their module; shared Workbench callers
> require those contributions instead of choosing a second format renderer.
> Parquet, ORC, Avro and CSV own their standalone read implementations.
> Delta/Hudi also own retained root/page/raw reads and member read plans, with
> exact Function admission and Session/Revision fences. They use the common
> scoped Parquet hydration service independently of standalone Parquet selection.
> Paimon and Iceberg still enter host hydration through temporary typed adapters.
> Shared typed state/actions, some legacy policy switches, native/Browser Mock
> adapters and private-child composition remain migration work.
> All six Rust writers have independently selected Generator option contributions.
> The shared typed draft still retains inactive option slots. Thirteen selected-bundle
> profiles include Delta-only and Hudi-only inspection with private Parquet views.
> Native acceptance, unknown-format extension proof and V4 composition receipts
> remain incomplete. The default supported product is still Parquet only.

### Outcome and scope

#### Parquet extension and native checkpoint (#410)

Adding and then removing a previously absent, Open-only Parquet plugin in a
disposable checkout now requires only its declared frontend/backend source,
ordinary build inputs and generated registration. The exact default emitted
JS/CSS/SVG asset inventory returns after removal. The staged A+B app passed
independent process, default switch, unavailable-capability, Window ownership,
failure/retry and Generator readback checks. A wide-file native Query first
exposed DataFusion's legitimate same-file scan splits being refused by the
guarded Parquet reader; strict in-bounds split admission fixes that regression.
The [native acceptance report](../research/parquet-plugin-native-acceptance-20260923.md)
separates application wall observations from engine timings and records the
still-unmeasured frontend frames, RPC bytes and peak resources.

#### Parquet loading checkpoint (#407)

The plugin contract requires Open loading content and, when declared, data
Preview, Query and Generate loading content. The shared Workbench retains
request correlation, cancel controls, theme and local error boundaries. A
selected Open and accepted Generation Request mount their producer's content;
the producer of a File Tab supplies its data Preview and Query loading content.
Parquet metadata routes own their bounded pending sections inside the File
contribution. Native Query Job readings are scoped to one attempt and show
only observed state, phase and counters. The Worker cancellation token also
interrupts compute after file reads. #410 records the subsequent extension
and focused native performance checks.

For Parquet Query only, the Worker enables DataFusion's bounded Join output
batches and inserts DataFusion's `CooperativeExec` around CrossJoin operators.
This gives an in-memory build-side consumer yield points without creating a
new partial Run or a separately rebuilt physical plan. Other development-format
Query configurations are unchanged. The cancel-drain Worker-loss fallback
remains the safe boundary if another operator still fails to cooperate; it is
not a successful Session recovery.

#### Parquet frontend ownership checkpoint (#406)

The selected Parquet plugin now supplies File, Preview, Run Result and Generate
presentation plus its private Query-result decoder. Shared callers look up the
Session or accepted generation producer for typed data projection, actions,
read plans, Section/Breadcrumb/Outline navigation and Tool rendering. The
complete-plugin validator requires these methods before activation. Existing
Parquet-backed table children still reuse bounded shared evidence state, and
the Workbench retains generic Tab/Job ownership. The final insert/remove and
native performance gates remain in #410.

#### Parquet capability checkpoint (2026-09-22, #403)

Parquet now uses `prisena-format-plugin-source-v2`: separate `id` and
`formatId`, an exact compiled frontend profile, a native adapter factory and
provider identity, and the five independently declared capability groups.
Open is required. Metadata Preview, Data Preview, Query and Generate are
optional. The source validator binds their exact Function sets; the frontend
registry requires each declared group's decoder and renderer, plus Generate
options. Validation does not invoke plugin code. Source/profile contradictions,
duplicate identities and incomplete contributions fail before activation.

`plugins.generated.ts` and `plugin_factories.generated.rs` are generated from
those declarations. The native catalog and build plan filter Functions by the
same source declaration, so compiling an engine feature cannot invent an
optional capability. The frontend also refuses native dispatch for an absent
capability. File, Preview and Run presentation and native response decoding
select the Session producer's contributions. The current Parquet private
evidence contract remains typed and shared; the later #406 checkpoint supplies
producer-bound state/actions and adapters while retaining bounded shared
lifecycle state.

The V1 build configuration temporarily maps a same-named source plugin to its
format selection. Other seven formats retain V1 declarations and composition.
Additional V2 Parquet declarations can coexist and generate their entry points;
packaging/selecting their independent processes is #404. The current product
still packages one full Parquet plugin. Persisted default selection and visible
disabled capability entries are #405. These explicit migration adapters do not
establish the final insert/remove or dual-plugin acceptance claim.

Normal `format-plugins:check` compares all six generated artifacts and fails on
drift; only the explicit `write` command updates tracked output. It never edits
Cargo manifests or lockfiles. Rustfmt from the pinned toolchain formats the
generated native factory table.

Prisena remains a macOS data engineering application whose default product
supports Parquet inspection, read-only SQL and Parquet generation. Other
formats remain under development. Completing this interface does not enable
them by default or add a runtime plugin installer.

For an existing format, changing `build-configs/<name>.json` is sufficient to
select its complete supported contribution. For a new format, a contributor
supplies its native adapter, frontend implementation, tests and one source
declaration. Build composition makes its entry points and pages available
without editing hand-written shared Workbench code.

"Insert a plugin" therefore means adding repository-owned source and rebuilding
the application. The plugin supplies its own frontend behavior; a Worker
Function catalog cannot manufacture a format-native user interface.

### Current gaps

| Current module | Format knowledge still shared | Destination owner |
| --- | --- | --- |
| `src/formats/frontend/types.ts`, `registry.ts` | Descriptor/dispatch/route-only interface; imports are now generated from manifests | Complete module interface and generated composition |
| `WorkspaceWelcome.tsx`, native Open menu construction | Welcome/Open dispatch now consumes declarations; the native menu still has its historical fixed commands | Declarative Open contributions throughout native menu construction |
| `SessionRoute.tsx`, `inspectionNavigationModel.ts`, `PaneNavigation.tsx` | Page selection, Outline, Breadcrumb and format-specific navigation | Owning Format Frontend Module |
| `src/types.ts`, `App.tsx`, `workspaceSelectors.ts`, `workspaceBindings.ts` | Hand-written route/data/action unions, format projection and binding comparison | Plugin-owned types/projections; generated typed dispatch |
| `useInspectionSessionIO.ts`, `src/api/index.ts`, `nativeInspectorApi.ts` | Format loaders, subject mapping, private decoders and Mock selection | Plugin adapters over common Job/retained-projection interfaces |
| `activeTabTools.ts`, `PhysicalEntriesToolView.tsx` | Native format resolution and Tool renderer selection | Plugin Tool contribution projected through the existing fixed Tool identities |
| `src/generator/`, `src/i18n/`, global format stylesheet imports | Writer lists/options, format copy and assets | Plugin-local options, messages and styles; shared controls/tokens remain |
| Vite, Worker assembly and contract/build rosters | Vite/selection/frontend rosters are generated; the Rust contract and Worker assembly still repeat ownership | One source manifest per plugin plus deterministic generation |

The current source-manifest generator validates closed fields, safe paths,
exact Function ownership, feature/capability agreement and generated-file
drift. The existing Parquet bundle gate demonstrates selected implementation pruning,
including an explicit allowance for a shared literal provenance identifier.
It does not prove the extension promise above. Moving only `SessionRoute` or
generating only a menu would leave the other gaps intact.

### Module ownership

| Module | Interface | Owns |
| --- | --- | --- |
| Format source catalog | Validated Plugin Source Manifests | Registration facts and declared dependency roles |
| Application build orchestrator | Resolved selected composition | Validation, generated assembly, source closure, cache identities, receipts and staging |
| Format Frontend Module | Typed binding/presentation adapter | Its data, routes, state transitions, decoders, loaders, views, navigation and optional writer options |
| Shared frontend runtime | Scoped operation, state and lifecycle interfaces | Job/retained-read transport, correlation, cancellation and commit eligibility |
| Workbench | Common Window/Workspace/Tab/Tool bindings | Ownership, arrangement, active projections, focus, theme, settings and immutable Run presentation |
| Native Host and Worker runtime | Existing authority and Job interfaces | Source/output grants, Session/Job lifetime, admission and process supervision |
| Format reader/writer and Worker adapter | Existing format-native interfaces | Parsing, retained evidence, revision/containment checks, Query provider and generated output |

```mermaid
flowchart TD
    M[Repository plugin manifests] --> G[Validate and generate catalog]
    C[Explicit build configuration] --> R[Resolve public and private contributions]
    G --> R
    R --> F[Selected static frontend imports]
    R --> W[Selected Rust Worker assembly]
    F --> B[Generic Workbench mounting interface]
    W --> I[Verified inventory and Worker declaration]
    I --> D[Live Format Capability Directory]
    D --> B
```

The complete managed catalog remains a vocabulary. Public selection, private
dependencies, live Worker Callability and exact source applicability stay
distinct. A declaration is neither a source grant nor proof that a Worker is
currently callable.

### Plugin source declaration

The proposed source layout separates registration from implementation:

```text
plugins/formats/<id>/plugin.json                one source declaration
src/formats/<id>/                              frontend module, types, views, Mock and assets
crates/prisena-default-worker/src/formats/<id>/ Worker adapter and source composition
crates/prisena-<id>/                            shell-free format reader/evidence implementation
crates/prisena-generator/                      existing writer implementations where applicable
```

This is one logical contribution, not a requirement to place Rust and
TypeScript in one physical package. Existing reader/query/generator crates
keep their accepted seams. Repeated transport code stays private to its
existing runtime; no new public plugin crate is required for each format.

The manifest uses a closed `prisena-format-plugin-source-v1` schema. These
groups are required unless marked optional:

| Group | Required meaning |
| --- | --- |
| `schemaVersion`, `id`, `targetKind` | Version and unique stable format/Inspection Target identities; preserve existing public names |
| `native` | Worker-local module/factory entry, inspection feature and reader dependency closure; optional Query and writer entries/features |
| `frontend` | Public module entry, types entry and private child-presentation entry when provided; named local message/style/asset roots |
| `functions` | Full semantic Function ownership, existing capability classes, build groups and prerequisite edges |
| `profiles` | References to exact private evidence/settings/result/frontend profile definitions and their semantic revisions; digests are generated |
| `open` | Namespaced label/icon references, deterministic display order, picker intent and fixed recognition declarations |
| `privateDependencies` | Explicit reader, child-presentation or writer dependencies, separated by the contribution that needs them |

Optional Query and Generate contributions are absent when not implemented.
The manifest does not give every format a fictitious Preview or Introspect
Function. Existing per-format capability outcomes remain authoritative.

Discovery is a build-authoring operation over non-ignored regular files at
the exact `plugins/formats/<id>/plugin.json` layout. It is sorted by ID,
rejects symlinks/unsafe paths and uses the existing 1 MiB source-JSON bound.
Implementation/profile paths must be repository-relative, non-ignored and
inside the declared source roots. The source manifest includes non-ignored
untracked additions before compilation, as it does today. No network lookup,
`node_modules` discovery, PATH search, plugin code execution or arbitrary
script hook participates in plan resolution.

Reject unknown schema fields, duplicate IDs/target kinds/Functions, missing
entries, invalid symbols, cycles, unresolved profile references, unsupported
picker/source kinds and conflicts with existing catalog ownership. Existing
wire-ID grammars and catalog/directory count and byte bounds continue to
apply. Generated symbol/path escaping is structural; manifest strings cannot
inject TypeScript, Rust or shell fragments.

The allowed build format/writer IDs come from this validated catalog instead
of separate hand-written lists. The public build-selection schema remains
`formats`, `query`, and `generate`; generation still requires its own selected
Inspection format. `query: true` includes the Query contribution of each
selected format that declares one; a format without Query exposes
`notProvided`, while `query: false` omits all public Query contributions.
Explicitly selecting an undeclared Generate writer fails resolution. All
eight existing formats retain their current Query declarations; this optional
Query rule covers future plugins without inventing a Function for them.
An unselected plugin does not become public just because
its manifest exists. Supporting a new authority or operation class is outside
this extension schema and requires its own common-contract decision.

### Complete frontend interface

The following is a design sketch, not a new exported API or executable sample:

```ts
defineFormatFrontend<ParquetContract>({
  descriptor: generatedParquetDescriptor,
  open: parquetOpenContribution,
  session: parquetSessionAdapter,
  file: parquetFilePresentation,
  generator: parquetGeneratorContribution,
  browserMock: parquetBrowserAdapter,
});
```

The interface has six cohesive groups:

| Group | Contract |
| --- | --- |
| `descriptor` | Generated identity, Function/profile references and selected capabilities; no second manually authored roster |
| `open` | Binds the declared picker command to generic Workbench Open; does not receive an arbitrary-path/native-invoke escape hatch |
| `session` | Initializes/reduces/projects typed format state; decodes private evidence; plans and performs scoped reads; normalizes routes for a fresh Revision |
| `file` | Binds one File Tab to its format renderer, bounded lazy navigation, Breadcrumb, route actions and fixed Tool content |
| `generator` | Optional format-local draft/defaults, option controls, validation and typed writer intent; shared runtime owns execution/publication |
| `browserMock` | An explicit adapter for the same operation and state interfaces, with typed illustrative fixtures and no native I/O |

Workbench obtains a binding by target kind from the generated registry. It
mounts the supplied file view and projects its navigation/Tool contributions;
it never branches on `parquet`, `paimon` or another format to select them.
Binding, rendering, hover and capability inspection perform no source read or
Worker startup. Explicit navigation/loading and user actions invoke the
module's scoped effect adapter through the common scheduler.

Query/Run are shared roots. A plugin supplies its declared Query Function,
exact Session target binding, completion schema and source-applicability
projection. Shared Query orchestration chooses the verified implementation
and existing engine profiles; the plugin does not create another SQL editor,
execute through a second transport or mutate delivered Runs. Query-off removes
public Query/Run creation while retaining private engine dependencies where
required. New engine profiles remain a separate extension decision.

#### Types and state ownership

Keep format-native DTOs, File Routes, effect inputs and state types in their
format module. Generate typed maps and discriminated union/dispatcher glue
from the declarations and exported type entries. `defineFormatFrontend`
checks that renderer, reducer, decoder and operation adapter belong to the
same contract. Shared `src/types.ts` re-exports generated compositions and
retains common ownership contracts; it does not manually add a member per
new format. Do not replace type relationships with `any`, unchecked casts or
one generic `Record<string, unknown>` evidence state.

The existing owning Workspace still holds Session and Tab collections. Plugin
state is a typed slice in those collections, reduced and projected by its
module; it is not an unrelated global store or a native Session owner.
The common Session envelope keeps the bound Revision, SQL draft, Latest
successful Run pointer and lifetime references. Plugin Session slices hold
bounded format evidence and its loading state. File-Tab slices hold the format
route and replaceable Preview/Detail presentation state at their existing
scopes. Format-specific
comparison/memoization lives with the adapter. Successful Run snapshots stay
Workbench-owned and immutable.

The shared runtime continues to mint request identities and check owner
Window, Session, target Revision, Worker epoch, Tab identity and replacement
generation before committing a completion. Plugins supply private subject
keys and validate native references; they cannot suppress the generic checks.
Changing a route, closing a Tab, loss/reopen or cancellation invalidates the
same pending work as today. Moving a Tab between Panes/Editor Windows keeps
its model and creates no source reread. Final File/Run reference release still
drives the native Session release exactly once.

Detached Editor realms load their own static module/React bindings and live
capability store. The existing owner-realm presentation/action bridge remains
the authority for Workspace mutations; do not create a second Session loader
or duplicate Job when a view mounts in an Editor Window. Store identity is
not shared across realms. Existing lost-File and retained-Run behavior from
ADR-0145 remains mandatory.

#### Operations, actions and errors

Split the shared native client into a generic operation runtime and
format-owned typed adapters. Wire payloads enter as `unknown`; each plugin
must validate the exact compiled profile before returning typed data. Its
operation interface is restricted to declared Function/profile pairs and the
current opaque Session/source binding. The runtime routes retained projection
synchronously and live reads/Query/Generate through the existing Job lanes.
No plugin imports raw Tauri `invoke` or handles credentials/file authority.

The live directory still determines Callability. Compiled but temporarily
unavailable Functions retain the shared explanation/retry behavior; omitted
Functions have no public contribution. Keep `function`, `notProvided`,
`notApplicable` and `unresolved` separate from source failures and Worker loss.
Native admission remains authoritative after every frontend check.

Unknown/mismatched declarations or modules fail composition/admission. A
malformed private response fails its operation without publishing partial
evidence. A format render failure is contained by the File/Tool presentation
error surface; the ordinary Workbench remains mounted. None selects another
format, parser, Worker or legacy frontend as a fallback.

#### Navigation, Tools and assets

Open contributions populate Welcome, Open menus and Quick Access from the
same resolved declarations. Native menu construction consumes generated
engine-free command metadata and invokes the existing authorized picker
workflow; it does not gain per-format native handlers. User paths stay behind
native source acceptance. Existing request hints, Opening Tab placement,
cancellation/drain and exact completion replacement are unchanged.

A plugin projects a bounded/lazy navigation tree and Breadcrumb items with
typed routes. These projections describe labels, stable IDs, actions and
coverage; they do not standardize the format's physical hierarchy. Query,
Revision and immutable Run roots remain common.

Tool Dock still owns its six fixed identities and all placement, focus,
visibility, alignment and maximize rules. The file module contributes content
and eligibility for Evidence, Preview and applicable Physical entries. It
cannot create another Tool ID. Preview never falls back to Query output, and
Page/Stream Introspect remains explicit. Run Result belongs only to a Run Tab.

Format messages, semantic-mark references, CSS and fixtures follow the module
import closure. Only common primitives/tokens remain globally imported. The
existing Semantic Mark compiler owns authored marks and attribution; plugin
metadata references its typed identities instead of copying SVG/icon tables.
Typed message-key composition is generated. Unselected format styles, locale
payloads, Mock fixtures and lazy chunks must not be pulled in by an all-format
barrel. Full contract IDs and deliberately shared primitives may remain.

### Private table children and writers

Public frontend entries are separate from reusable private evidence entries.
A table module declares and imports only the child presentation/reader roles
it needs. Child use never evaluates a standalone plugin entry or registers
an independent picker, menu, Query target or generator.

For Paimon-only inspection, retain its Parquet/ORC/Avro child readers/views and
the `paimon.child.*` Function identities, while standalone child targets stay
absent. The table module owns member identity, route and source binding and
resolves the admitted child format before dispatch. Iceberg follows its own
child ownership; Delta/Hudi keep their Parquet-only child closure. A physical
child Preview remains file evidence and never claims merged logical table rows.

Delta generation may privately need a Parquet writer. That dependency neither
selects standalone Parquet generation nor restores Parquet Open. Role-specific
edges are resolved independently for Inspection and Generate; disabling a
writer removes its unique implementation closure without removing readers
still required by an admitted table. Shared dependency bytes are not counted
as proof that an omitted public format remains available.

### Generation and build proof

Extend the existing `format-plugins:write` / `format-plugins:check` authoring
flow instead of adding a second catalog authority. The destination workflow is:

1. Parse all source manifests with the engine-free generator. Cross-check
   identities, paths, Functions, profiles and private dependency roles.
2. Generate tracked full-catalog/identity types, frontend type composition,
   native recognition/Open metadata and Worker assembly declarations. Generate
   only explicitly owned Cargo feature/optional-dependency regions; leave
   hand-written package policy intact. Generation is deterministic and performs
   no dependency fetch or lockfile rewrite.
3. A normal build checks these tracked outputs for drift before compiling the
   selected Worker. It never updates them silently. The generator can bootstrap
   using checked-in outputs; manifest parsing cannot require loading the new
   plugin or compiling its format implementation. Capture the closed source
   snapshot before materializing selection-specific output or invoking compilers.
4. Resolve the unchanged build-selection grammar against the validated full
   catalog. Produce a canonical selected composition with separate public
   contributions, private readers/presentations/writers and assets.
5. Materialize selection-specific static frontend imports and Rust assembly
   inputs into an isolated build generation. Vite aliases its composition
   import to this exact generation; no glob imports all plugin implementations.
   Public feature guards remain at generated assembly points, not throughout
   hand-written Workbench modules.
6. Recheck the frozen inputs, compile the selected frontend/Worker, cross-check
   the Worker declaration and native directory profiles against the exact
   frontend composition, and activate using existing atomic staging.

The same resolver supplies native development, application builds and ordinary
browser builds. Browser builds use the tracked default when no planner handoff
exists; they cannot reconstruct a different roster in `vite.config.ts`.
Application packaging includes only the selected platform and implementation
closure. A missing frontend entry fails the build even if its Worker compiles.

`ApplicationBuildPlanV4` and `ApplicationBuildReceiptV4` must bind the source
catalog digest, generator/interface identity and canonical selected
composition digest alongside the existing configuration, source, profile and
artifact identities. The source closure includes manifests, referenced native
and frontend modules, profiles, messages, styles and assets. Generated output
is separately hashed and recomputed from frozen inputs; it cannot become an
untracked mutable input after source capture. Preserve the existing source-race
checks and worktree mutation lock. Wrong-version/mismatched receipts require a
rebuild and cannot activate stale output.

Cache topology includes selected native features/dependencies and frontend
composition. An implementation edit invalidates its role's source inputs;
registration/profile changes invalidate every affected catalog/admission
participant. A private Worker edit must not cause Host/frontend compilation.
Do not claim that changing global catalog identities avoids Host rebuilds.
Do not claim that public Query-off removes DataFusion.

Adding a new native crate still involves Cargo dependency declarations and
the root `Cargo.lock`, reviewed under current pin/vendor policy. The source
manifest and generator automate composition; they never select versions,
execute install scripts or turn a runtime folder into a trusted package.

### Migration sequence

Every checkpoint keeps one active implementation per target and one native
Worker. Temporary source adapters may call existing implementations, but must
not add runtime fallback, migration cohorts or a second registry authority.

| Step | Deliverable | Required proof before continuing |
| --- | --- | --- |
| 1. Declare and generate | Encode the eight existing contributions; produce catalog, types and composition from one source | Existing Function/profile/recognition semantics match; drift and malformed-declaration failures; Parquet default unchanged |
| 2. Establish the frontend seam | Introduce typed session/file adapters and common scoped runtime; route all selected targets through one registry with explicit source adapters | Full frontend regression; no duplicate Session owner; old direct paths cannot be a runtime fallback |
| 3. Complete Parquet | Move its state, loaders, routes, pages, navigation, Tools, copy and generator options behind the module | Default bundle, real Open/Preview/Introspect/Query/Generate and generated-output readback; unchanged Run and cancellation behavior |
| 4. Prove structural variation | Migrate ORC and Paimon development variants, including private Parquet/ORC/Avro children | No universal evidence DTO; child-only versus standalone selection; exact source/profile and private writer checks |
| 5. Finish ownership | Migrate Avro/CSV/Iceberg/Delta/Hudi and remove remaining shared switches, rosters and source adapters | Existing selected development matrices; no forbidden format imports or format-specific state fields in hand-written shared modules |
| 6. Prove extension and exclusion | Insert/remove an unknown synthetic format in a disposable test checkout; assemble both selected and omitted variants | No hand-written shared code changes; real operation/lifecycle and bundle/dependency/receipt checks |

The standalone Parquet File renderer, page-local helpers, Session data,
Preview/Quick Look admission and reading, structure/Page Detail request
execution, initialization, Outline/Quick Navigation and Breadcrumbs have
crossed the Step 3 module seam. Common lifecycle and table-child authority stay
host-owned. Parquet action binding, fixed Tool capability, Quick Access route
labels and its initial Query draft now cross too. The separately selected
Parquet Generator contribution owns defaults, fields, labels, notes and
cross-field validation. Its bounded full-Outline projection, lazy loads,
capability pruning and ancestor expansion now cross the module seam too. A
fresh native Generate/output-readback gate keeps Step 3 acceptance incomplete.
Step 3 is a Parquet milestone, not completion of the architectural change.
Deleting branches without exercising explicit non-default configurations is
not acceptable. Existing reader/containment/provider tests remain; replace
obsolete adapter-plumbing tests only after equivalent behavioral tests cross
the new interface.

Step 5 now has its first Avro checkpoint. Shared Workbench code asks the
selected Avro module for File presentation, Session data, Preview/Quick Look,
Block Detail admission, Quick Navigation, full Outline and Breadcrumbs; a
missing hook fails closed instead of falling back to a second Avro path. The
Avro-only bundle profile and both Paimon-only profiles jointly prove the public
versus private-child boundary for these presentation sources. A subsequent Avro
checkpoint moves standalone request orchestration and typed action binding
through the same module. Header, Schema, Blocks, Quick Look, Preview and Block
Detail each stop before native I/O when their Function is not requestable;
Quick Access labels, Tool admission and the default Query draft also come from
the module. Paimon and Iceberg retain their separately admitted private Avro
child paths. Avro's generated Generator contribution now owns its complete
option surface and is checked in a separate selected build. Its module now
also maps legacy Sections, SQL completion and Quick Look nodes to Outline ids.
The generic Breadcrumb root and Physical entries checks no longer name Avro;
the remaining occurrences either fail closed when a required hook is absent,
compose the selected module, or belong to a table's private child adapter.

CSV then completes the same Step 5 ownership set without a table-child seam.
Its module owns both File pages and every standalone policy surface, while its
generated Generator contribution owns line-ending and quote-style options.
The CSV-only inspect and generate profiles exclude every other standalone
format module and writer. This is development-variant evidence only; the
default application still selects Parquet.

Iceberg's first Step 5 checkpoint moves the whole File presentation and typed
Session-data projection behind its module without delegating member semantics
to standalone child modules. The selected Iceberg bundle keeps private
Parquet/ORC/Avro views and only the shared Avro Breadcrumb vocabulary it uses;
standalone child frontend entries and unrelated table formats remain absent.
The second checkpoint moves Iceberg's retained-account navigation tree, lazy
Outline request mapping, stable ancestors and complete member Breadcrumbs into
the same module without flattening any child hierarchy.
The third checkpoint makes that module the sole Iceberg Session-I/O and action
entry and gives it every table/member capability projection. The host still
executes the established revision and member-fenced requests behind a temporary
typed adapter; this is an explicit migration boundary rather than a fallback.
The generated Iceberg writer contribution then completes its option ownership
through a non-registering Parquet options helper shared with the standalone
Parquet contribution. Iceberg-only generation retains that helper and excludes
the standalone Parquet Generator contribution.
Delta generation now uses the same composition rule with an independent option
object and contribution identity; this completes its writer-option ownership
without registering standalone Parquet.

The Delta/Hudi frontend checkpoint moves both formats' File renderers,
typed data, navigation, full Outline, Breadcrumbs, Section/Quick Access/SQL
policy and action binding into their modules. Those modules own retained
root/page/raw requests and the route read plan. The common runtime supplies
lifecycle dispatch, request coordination and private Parquet hydration under
the table's Function identity. Delta CDF occurrences retain their actual
`delta.log` transport owner; Hudi keeps Timeline, Layout, Artifacts and Raw
Values distinct. Disabled actions issue no reads; navigation ends the departed
route's read chain while valid same-Revision evidence may remain cached.
Closing a Session rejects pending publications. Delta-only and Hudi-only
bundles exclude every other standalone frontend entry while keeping private
Parquet views. This removes the last shared File-render/data/navigation/
Outline/Breadcrumb fallback implementations, not the remaining shared typed
state, action composition or native transport adapters.

Paimon's generated Generator contribution completes the six selected writer
option entries. It owns file and buffer sizes, bucket count (including the
`-1` append mode), compression, metadata statistics, defaults and copy, and the
256 MiB combined bucket-buffer bound. The existing Paimon inspect/generate
bundle profiles prove it appears only with Generate selected. The native
writer, option wire shape and publication lifecycle are unchanged; inactive
all-format draft defaults/fields remain part of the shared typed-state migration.

### Acceptance matrix

| Scenario | Required observation |
| --- | --- |
| Parquet default | Only Parquet Open/inspection/Query/Generate contributions; source graph, bundle, inventory and native UI agree |
| New test format | Add plugin files/manifest, normal dependencies and an explicit test build selection; generate and run without editing shared Workbench source |
| Remove test format | Its entries, public Functions and unique Rust/JS/CSS/assets/Mock chunks disappear; generic Workbench still works |
| Paimon-only | Native table and private child routes work; standalone child targets remain absent |
| Delta Generate without public Parquet | Generated output uses its private writer; no standalone Parquet Open or Generate appears |
| Query-off / Generate-empty | Omitted public actions are absent and issue zero native calls; selected inspection remains functional |
| Format without a Query contribution, global Query on | Inspection works; Query is `notProvided`, with no fabricated Function, SQL entry or format-specific engine-profile load |
| Missing entry/profile, duplicate owner, dependency cycle or stale generated output | Build/admission fails before active-tree replacement; previous valid artifact remains intact |
| Private decoder failure or stale completion | No partial evidence publication or update to a newer Tab/Revision/Worker epoch |
| Move Tab / detached Editor / multiple File Tabs | No reread, duplicate request or new Session; independent Tab routes/Preview and common Session lifetime remain |
| Worker loss/retry | Lost File state and preserved immutable Runs; generic explanation/retry; no automatic Session resurrection |
| Generation cancel/loss/publication | Existing drain, create-only output, disposition and Open/Reveal rules; no accidental retry or cleanup of published output |
| Native/browser distinction | Browser Mock remains labelled and source-free; native picker/Open/Query/Generate and output readback have their own evidence |

The synthetic plugin exists only in a disposable test checkout populated by
the harness; it is never added to the shipping catalog/default configuration.
The extension test compares hand-written shared paths before/after and allows
only declared plugin files, build/dependency declarations and generated files
to differ. An import-dependency gate rejects plugin implementation imports
from shared Workbench modules except the generated composition/interface.

Run type checking, frontend regressions, selected-bundle/dependency gates,
locked Rust/Clippy checks relevant to changed interfaces, native startup and
the required-size light/dark presentation matrix. Extend the current module
audit to CSS/assets/lazy chunks and prove emitted implementations, rather than
searching a minified bundle for format names. Verify fresh application receipts
on both supported macOS target lanes before claiming that cross-target gate.

No performance percentage, aggregate memory bound, new format support claim,
signed credential UX or distribution acceptance follows from these checks.

### Implementation handoff

The sequence and matrix above are the implementation contract. Exact method
spellings and generated file placement may follow repository conventions,
provided ownership, typing, authority, determinism and no-shared-edit
acceptance stay intact. New Function meanings, source/output authority,
Tool identities, engine types, dynamic frontend loading or public third-party
packages require a new decision rather than an exception inside a plugin.

The current foundation changes build authoring and generic Open presentation,
while default capabilities, dependency pins and native protocols remain
unchanged. It does not satisfy the complete extension gate; claim only the
implemented checkpoints whose tests are reported with the change.


## Format-native frontend registration and live availability

> **Current Parquet plugin interface (map #422, 2026-09-25):** complete Parquet
> plugins register per Plugin Identity. They receive Host-minted Session- and
> Tab-scoped contexts, own private File/Session/Tab state and a private Run
> result, and load their Plans and Generate pages from deferred chunks.
> [Format Plugin composition](../FORMAT_PLUGIN_COMPOSITION.md) describes the
> current seam. The checkpoint notes below that call these later tasks are
> dated history. P09's [local native acceptance](../research/parquet-plugin-p09-native-acceptance-20260926.md)
> now covers File/Run/Tool, lazy first use and one-shot failure/Retry; its
> fault-injected bundle is explicitly separate from the ordinary candidate.

> **Provider-routing checkpoint (ADR-0151 / #402):** the live directory retains
> multiple Parquet providers and exposes provider-scoped capability projections.
> File/Run content, Tool admission, Session I/O and Query use the producing
> Worker's binding and epoch, independently of a new-request selection. Bare
> lookup is unavailable when ambiguous; it never selects another healthy
> provider. The native client accepts an explicit provider for a new Open and
> validates private Run identity against the Host-verified `workerJobId`, while
> assigning the public Run the collision-free Host Job handle. The frontend
> module registry is still format-keyed: separate complete plugin renderers,
> optional capability composition and persisted defaults remain later tasks.

> **Accepted next design, partially implemented:**
> [ADR-0150](../decisions/0150-assemble-complete-format-frontend-modules-at-build-time.md)
> and [Format Plugin composition](../FORMAT_PLUGIN_COMPOSITION.md) extend the
> current descriptor/route interface into complete typed frontend modules and
> generated build composition. Source manifests now generate selection,
> bundled module imports and Welcome/Open registration. All eight selected
> formats own File render/data/navigation/Outline/Breadcrumb projections;
> Delta/Hudi also own retained reads and member read plans. Shared typed state,
> action composition, some policy switches and Paimon/Iceberg host hydration
> remain in migration. The implemented live directory and native
> operation behavior described below remain the baseline; the extension
> acceptance gate has not passed.

> **Default product:** Parquet inspection, Query and generation are enabled.
> Other formats are under development and excluded from default registrations
> ([ADR-0149](../decisions/0149-focus-the-default-product-on-parquet.md)). Ordinary
> browser previews read the same default configuration as the native build;
> the full managed catalog remains the development contract vocabulary.

> [!IMPORTANT]
> **Native directory and frontend implemented; product cutover landed on
> 2026-09-20 by [#322](https://github.com/prisena/prisena/issues/322).** The
> single featureless host publishes the bounded full-read directory,
> application-wide revision event and exact-revision retry command described
> below. The frontend generates its managed catalog from the Rust
> contract (`src-tauri/resources/format-plugins/formatPluginStartup.generated.ts`),
> cross-checks only build-selected modules under `src/formats/frontend/`, decodes
> the directory strictly, keeps one observable store per realm, derives Function
> Callability, publishes the Status Bar Worker Availability Summary/panel with
> Retry, and marks Sessions lost on epoch loss with same-slot Reopen.
> `src/api/nativeInspectorApi.ts` is the Worker Job protocol client behind
> `src/api/index.ts`, with the Job primitives in `src/api/formatOperation.ts`
> and generation delegated through `src/api/generatorApi.ts`: reads are routed
> by capability class from the live directory, `retainedProjection` Functions
> call the synchronous `project_retained_format_evidence` command and
> `liveRead`/`engineExecution` Functions run as Jobs. No `embeddedMigration`
> path or per-format native bridge remains; the Browser Mock branches in
> `src/api/index.ts` exercise selected states through the same decoder and store.

Read this document when changing Function/profile registration, route/action
projection, live Worker availability, multi-realm updates, lost Session/Run
presentation or Generator Function UI. Read [startup](../FORMAT_PLUGIN_STARTUP.md)
for native states/retry and [the native interface](../FORMAT_PLUGIN_NATIVE_INTERFACE.md)
for authority and Job behavior.

### One compiled Frontend Format Registry

The Vite/React application statically imports one `FormatFrontendModule` for
each selected public target kind and its required private child evidence
modules. Query and Generate presentation follow the same build selection.
Workers send data and exact profile identities, never executable
frontend code. The registry owns:

- semantic Function IDs and one frontend owner per Function;
- target-kind/module ownership and format-native Route/action mappings;
- prerequisite graph and honest child-format resolution;
- strict private result/evidence decoders;
- Query engine result, Plan/projection and SQL editor profiles; and
- Browser Mock adapters using the same public interfaces.

Generate the Function/owner/prerequisite/profile catalog from one canonical
source and cross-check every imported module. Reject unknown, duplicate,
missing, misowned, cyclic or identity-mismatched values. Several qualified
Query implementations may reference one semantic Function without becoming
duplicate frontend owners.

Format modules retain their native DTOs, routes, Outline/Breadcrumb, Preview,
Introspect/Detail, Quick Look, declared Generator and copy semantics. ORC and
Hudi have no Generate Function under ADR-0147. Shared Workbench
code does not introduce a universal Structure/evidence/plan DTO. Every native
payload begins as `unknown` and passes the exact compiled decoder selected by
the verified profile identity.

The implemented source declaration foundation lives under
`plugins/formats/`. The generator validates exact Function ownership, Cargo
feature conventions, target/Open metadata and a real named frontend export.
It owns `src/buildSelection.ts`, the selected import module
`src/formats/frontend/bundled.generated.ts`, and the startup/source catalog.
Vite, the Generator format order, Welcome target rows, Workspace candidate
mapping and generic picker lifecycle consume those outputs. The standalone
Parquet File renderer now mounts through the Registry's optional `renderFile`
interface. Its Session data, Preview/Quick Look admission and reading,
module-created structure/Page Detail reader, initialization, Outline/Quick
Navigation and Breadcrumbs use the same module. Its action binding, fixed Tool
capability, Quick Access route labels and initial Query draft use that module
too. A separately generated Parquet Generator entry owns its selected defaults,
fields, labels, notes and cross-field validation. Bounded full-Outline expansion
and ancestor/capability policy are module-owned too. Paimon private-child and
all other format pages/Generator contributions have not yet crossed the
complete module interface.

The `frontend-selection:check` build gate compiles the default Parquet frontend
and Paimon-only inspection/generation development profiles, then inspects
Rollup's rendered module graph. Unselected implementation roots must contribute
zero bytes, with an explicit literal-only provenance exception. Paimon and its
private ORC/Avro child views must remain, while their standalone frontend
modules stay absent.
The Browser Mock's initial Parquet Tab and Run exist only when those public
capabilities are selected. The full managed catalog remains vocabulary, not
proof that an unselected implementation entered the bundle.

The 2026-09-20 [cutover PR #344](https://github.com/prisena/prisena/pull/344)
passed 1,849 frontend tests and the required-size light/dark four-alignment
Browser Mock matrix. [PR #356](https://github.com/prisena/prisena/pull/356)
passed 1,853 frontend tests and the two reduced Rollup profiles. Those checks
are not a fresh real WKWebView picker/Open/Query/Generate/loss/retry pass;
the [dated native gate record](../FORMAT_PLUGIN_NATIVE_INTERFACE.md#implementation-and-acceptance)
keeps them separate.

### Native Format Capability Directory

The application registry publishes one bounded full directory containing:

- schema, process Availability Stream ID and monotonic Revision;
- root installation/contract outcome and safe diagnostics;
- trusted Worker Entry References, status, State Revision, launch/recovery
  state and optional current Epoch Reference; and
- verified qualified Function/operation/target/engine/source-binding/settings/
  result/evidence/editor profile references.

The directory contains at most 32 Workers, 512 Function implementations,
64 diagnostics and 1 MiB encoded JSON. It contains no executable paths, raw
native errors, credentials, endpoints, object locations, process IDs, cache or
Cargo feature state.

The frontend strictly cross-validates the directory against the compiled
registry. A rejected/unverified manifest cannot donate a name, Function,
recognizer or profile. A root/global failure makes known Functions unavailable;
it does not fabricate a static selection or erase host-owned UI.

### One observable store per realm

Each main and detached Editor realm constructs its own immutable decoded store.
Consumers use one small interface:

```ts
interface FormatCapabilityStore {
  getSnapshot(): FormatCapabilitySnapshot;
  subscribe(listener: () => void): () => void;
  capability(functionId: FormatFunctionId): CapabilityProjection;
  projectRoute(route: FileRoute): FormatFrontendRouteProjection;
  projectQuery(targetKind: TargetKind): FormatNativeActionProjection<"query">;
}
```

The actual TypeScript spelling may follow repository conventions; callers must
not learn event/revision/Worker-table mechanics. React integrates through one
observable-store hook. Do not mutate an old Context value, install listeners in
individual routes/Tools or default native call sites to a bundled-all registry.

Every realm:

1. installs the application-wide revision listener;
2. reads the complete authoritative directory;
3. applies only a valid newer Revision from its current Stream;
4. coalesces notifications into one read until it reaches the highest signalled
   Revision; and
5. unsubscribes at realm close.

Events contain only Stream/Revision invalidation. Duplicate/older values are
ignored; gaps, malformed data or identity/reference mismatch trigger bounded
full reread. Realm focus/visibility and a typed native failure carrying a newer
Revision also trigger one coalesced read. There is no permanent polling loop.

If resync fails, keep the last valid declarations for explanation but overlay a
synchronization fault that makes all Functions unavailable. Never keep stale
ready Callability or fall back to compiled Functions. Native dispatch remains
authoritative regardless of frontend state.

Bootstrap validates the compiled registry, mounts the ordinary Workbench with a
syncing directory and starts this subscription. Native root/package/Worker
failure never replaces Connections/Settings/Workspace with a full-screen
blocked page. A corrupt compiled registry may retain a dedicated build-defect
failure because route meanings themselves cannot then be trusted.

### Capability and action projection

Remove production `available/notSelected`. A real Function projection contains
its semantic ID, selected qualified implementation/profile references and
derived Function Callability. Worker status is stored once and referenced by
Functions rather than duplicated into every entry.

| Worker/directory state | Callability |
| --- | --- |
| Realm syncing | Visible, unavailable; “Checking format support.” |
| `checking` | Requestable; activation creates a bounded request that joins verification/startup. |
| `notStarted` | Requestable; label “Starts on use”; activation begins lazy start. |
| `starting` | Requestable; activation joins the existing attempt. |
| `ready` | Requestable; native Job/source admission still decides. |
| `failed` | Visible, unavailable; activation opens the shared explanation/retry row. |
| `stopping` | Visible, unavailable with no new request/retry. |
| Root/protocol/sync failure | Known Functions visible and unavailable under one safe explanation. |

Unavailable actions remain keyboard-focusable with `aria-disabled`; activation
opens explanation and issues no operation. Checking/unstarted/starting actions
retain their own request/Tab/cancel state. Rendering, hover, status inspection
and recognition never start a Worker.

Keep the action meanings:

- `function`: this format/route has a real Function ID and current Callability;
- `notProvided`: no honest format-native Function counterpart exists and no
  synthetic ID is created;
- `notApplicable`: the current route has no such action;
- `unresolved`: retained child-format context must resolve before choosing a
  Function.

Source applicability is another input. A ready Function can remain disabled by
this exact Session/Revision; a failed Worker does not turn source corruption
into a liveness reason. Preserve both facts and let native code recheck each.
Queue capacity, credentials and policy are also native outcomes, not live
catalog states.

### Status Bar availability and retry

Every Workspace/Editor Window Status Bar contains one persistent Worker
Availability Summary. Ready is quiet; unstarted says on-demand; checking/
starting shows activity without percentage/ETA; failures report affected
Worker/format count; root/sync failure leads with installation/protocol state.

Activation opens one anchored non-modal panel listing trusted entries in fixed
inventory order. Each row shows status, affected format/Function count, safe
diagnostic and cleanup/recovery state. Long Function lists are collapsed and
bounded by format. Updates preserve focus by Entry Reference. Use polite live
announcements for normal state and an alert when a previously requestable Worker
fails.

Retry appears only for `failed/retryable`. Cleanup-pending shows a disabled
control; repair/restart-required gives guidance. The native command receives an
opaque Entry Reference and exact Entry State Revision and rechecks/coalesces the
request. Healthy/unstarted/checking/starting/stopping Workers expose no restart.

Do not add a management Activity, modal, dismissible global error or per-format
recovery implementation. Contextual unavailable actions and lost File Tabs
focus the same Worker row.

### Session epoch loss and Reopen

Every Session Presentation Record includes a safe Worker Presentation Binding
with opaque Entry/Epoch References. It helps the frontend correlate loss; it is
not the native Host Session Handle or renderer-selected route.

When the directory proves that exact epoch is no longer ready/current, the
Workspace owner atomically transitions every matching Session to lost:

- invalidate pending metadata/Outline/Preview/Detail/Query completions and
  reject old-epoch replies;
- retain source identity, SQL, route intent, Overview/Quick Look and the bounded
  current page as labelled last-delivered evidence;
- disable old node/cursor/File Reference/navigation actions and show missing
  Worker-only data explicitly;
- preserve every delivered Run Tab as a complete immutable host snapshot; and
- change a current resource report to `lastReported`, preserve `notReported`,
  and never fabricate zero/current use.

The owner Workspace reducer publishes the resulting Tab/Session state to its
Editor Windows through the existing owner projection. Editor realms also
observe global Worker status directly, but do not run a second Workspace
reducer or mutate Sessions themselves.

The File lost-state page links the global Worker row while failed. Once explicit
Retry has moved the Worker into a requestable state, Reopen may wait for lazy
startup and replace that File Tab in the same slot. Preserve SQL and only route
intent validated against the new Session. Copy no old Latest Run, Preview,
Detail, report or native references. Older Run Tabs remain bound to their old
evidence. Worker retry alone restores no Session.

### Query and Run presentation

Query projects the implementation selected for the Session's target and
Inspection owner; another ready provider cannot mask owner failure. The editor
uses the exact registered engine profile for hints/quoting/completion, while
the Worker enforces read-only SQL and source/Revision rules. Syntax assistance
never authorizes SQL or translates a draft automatically.

Every delivered Run retains Target/Engine Binding, Worker/operation, observed
engine version or unavailability, frozen settings and result/evidence coverage
independently of optional Plan data. Raw, Map, Profile and metrics support are
separate. A successful Query may honestly lack optional Plan evidence.

Same-execution metrics cannot come from a separate Explain. PlanOnly evidence
is labelled; Raw text is never parsed to invent topology. Once delivered, the
complete bounded Run snapshot remains navigable after Worker loss without a
native call. Any untransferred optional data remains unavailable.

### Generation presentation

The Generator offers only the selected Rust writer contributions. The default
offers Parquet; explicit development configurations may also select Avro,
CSV, Paimon, Iceberg and Delta. ORC and Hudi remain development format frontend
modules for inspection and Query, without Generator choices.

Generate Function Callability uses the same directory. One Window may own one
unfinished Generation Request; its Tab appears at host acceptance before a
Worker Job ID and follows request/startup/queue/Job progress. Job progress is
owner-correlated and never enters the global directory.

The Tab retains frozen profile/output intent, latest bounded progress and
terminal output disposition: `notPublished`, `published` or `unknown`. Worker
loss ends a nonterminal Tab with `workerLost`; Retry Worker never regenerates.
New batch creates a fresh request, name and grant.

A received current Published Generation Binding supplies opaque Open and Reveal
actions even if the Worker later fails. A newer accepted batch replaces that
native binding; older Tabs keep immutable readings and explicitly disabled
doors. Closing a Tab does not cancel or delete; Window close releases the
binding and requests background Job cancellation. Published files are never
deleted through frontend result lifecycle.

### Browser Mock

The Browser Mock uses the same generated registry, directory/event decoder,
observable store and action projections. The ordinary fixture may start ready.
Deterministic tests cover every Worker state, root/sync failure, retry cleanup,
fresh epoch, old completion rejection, lost File/retained Run, Generation
disposition and revision/listen/read races.

Browser-only snapshots keep the visible Browser Mock label. They prove no
package verification, process start/loss/reap, credential/output authority or
native Window propagation.

### Required implementation gates

- All eight generated modules/profiles and exact Function/target/prerequisite/
  implementation identities; strict unknown/duplicate/missing/cycle/bounds
  failures at correct scope.
- One observable store with subscribe-before-read, revision/Stream ordering,
  coalesced resync, focus fallback and clean teardown in every main/Editor realm.
- Every Callability/action/source combination, lazy-start request ownership,
  offline recognition and no frontend authorization bypass.
- Status summary/panel/retry at normal/minimum sizes, four Panel Alignments,
  light/dark, keyboard/focus/ARIA/live announcements and clean console.
- Real multi-Window package/start/loss/retry, stale Entry State Revision and
  new-epoch behavior; root failure keeps host-owned UI usable.
- Atomic multi-Session loss, pending request guards, last-delivered/lastReported,
  immutable Run navigation and exact same-slot Reopen.
- Generation request/Job/loss/result-binding states separately from directory
  availability.
- Browser Mock matrices separated from native acceptance.

The implementation chain must remove the old one-shot Ready/Blocked decoder,
global `commands_are_ready`, production bundled-registry defaults and
`available/notSelected` paths. Historical tests may remain only when labelled
and unable to drive production behavior.

Prisena remains a local macOS inspection application under development. This interface adds no
runtime remote frontend, extension marketplace, external engine, automatic
Session recovery, telemetry or distribution acceptance.
