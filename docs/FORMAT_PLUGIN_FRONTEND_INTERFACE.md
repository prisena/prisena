# Format-native frontend registration and live availability

> **Current Parquet plugin interface (map #422, 2026-09-25):** complete Parquet
> plugins register per Plugin Identity. They receive Host-minted Session- and
> Tab-scoped contexts, own private File/Session/Tab state and a private Run
> result, and load their Plans and Generate pages from deferred chunks.
> [Format Plugin composition](FORMAT_PLUGIN_COMPOSITION.md) describes the
> current seam. The checkpoint notes below that call these later tasks are
> dated history. P09's [local native acceptance](research/parquet-plugin-p09-native-acceptance-20260926.md)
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
> [ADR-0150](decisions/0150-assemble-complete-format-frontend-modules-at-build-time.md)
> and [Format Plugin composition](FORMAT_PLUGIN_COMPOSITION.md) extend the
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
> ([ADR-0149](decisions/0149-focus-the-default-product-on-parquet.md)). Ordinary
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
presentation or Generator Function UI. Read [startup](FORMAT_PLUGIN_STARTUP.md)
for native states/retry and [the native interface](FORMAT_PLUGIN_NATIVE_INTERFACE.md)
for authority and Job behavior.

## One compiled Frontend Format Registry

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
the [dated native gate record](FORMAT_PLUGIN_NATIVE_INTERFACE.md#implementation-and-acceptance)
keeps them separate.

## Native Format Capability Directory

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

## One observable store per realm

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

## Capability and action projection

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

## Status Bar availability and retry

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

## Session epoch loss and Reopen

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

## Query and Run presentation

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

## Generation presentation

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

## Browser Mock

The Browser Mock uses the same generated registry, directory/event decoder,
observable store and action projections. The ordinary fixture may start ready.
Deterministic tests cover every Worker state, root/sync failure, retry cleanup,
fresh epoch, old completion rejection, lost File/retained Run, Generation
disposition and revision/listen/read races.

Browser-only snapshots keep the visible Browser Mock label. They prove no
package verification, process start/loss/reap, credential/output authority or
native Window propagation.

## Required implementation gates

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
