# Format-native frontend registration and live availability

Complete Parquet plugins register by Plugin Identity, with generated declarations
and the typed [same-build SDK](FORMAT_PLUGIN_SDK.md). Each plugin receives
Host-minted Session/Tab contexts and owns private state, File routes and Run
presentation inside Workbench-owned slots. Multiple providers for the same
format coexist; existing Sessions and Runs always use their frozen producer.

The default product enables the full Parquet plugin. Basic, verifier and auditor
are explicit development selections. The seven other formats remain development
contributions with named legacy adapters. [Composition](FORMAT_PLUGIN_COMPOSITION.md)
defines that ownership and its remaining scope; unknown-format extension and
complete native composition for those formats remain pending.

Read this document when changing Function/profile registration, route/action
projection, live Worker availability, multi-realm updates, lost Session/Run
presentation or Generator UI. Read [startup](FORMAT_PLUGIN_STARTUP.md) for native
states/retry and [the native interface](FORMAT_PLUGIN_NATIVE_INTERFACE.md) for
source/output authority and Jobs. Exact local gates are recorded in the
[SDK acceptance report](research/parquet-plugin-sdk-acceptance-20260926.md) and
[earlier P09 report](research/parquet-plugin-p09-native-acceptance-20260926.md).
Dated implementation checkpoints are preserved in the
[frontend/composition history](research/format-plugin-frontend-composition-history-20260926.md).

## One compiled Frontend Format Registry

The application statically imports the selected complete plugins, development
format modules and required private child presentations. Generated descriptors
carry manifest identity, Function/profile references and selected capabilities.
Complete Parquet definitions use `completePlugin.ts`; the internal mounting
adapter lowers them to `FormatFrontendModule` without creating another state
owner. Legacy modules remain explicitly separate.

The registry owns:

- qualified plugin/provider ownership of each declared semantic Function;
- target-kind/module selection and admitted format-native/private routes;
- prerequisite and child-format resolution;
- strict private result/evidence decoders;
- Query engine, SQL editor and optional result presentation profiles; and
- explicit Browser Mock adapters.

`registry.ts` stores a list of modules per target kind, then selects by producer.
Complete plugins may share `parquetFile` and semantic Function IDs; duplicate
plugin/provider identities and duplicate ownership within one plugin fail.
A legacy format still has one module owner. Ambiguous bare lookup cannot pick
another ready provider. Existing Session/Run content, Tools, reads and Query
resolve through the exact producer/epoch; only new independent Open/Generate
uses the persisted whole-plugin default.

Registration cross-checks manifests, imported implementations and the managed
catalog. Unknown, missing, misowned, cyclic, identity-mismatched or incomplete
capability contributions fail before activation. Validation does not invoke a
plugin decoder or renderer. Workers supply data and exact profiles, never
executable frontend code.

`plugins/formats/` supplies source declarations; generated build selection,
`bundled.generated.ts`, `plugins.generated.ts` and startup catalog bindings
keep native/frontend assembly aligned. Vite, Welcome/Open dispatch, Workspace
candidate mapping and authorized picker lifecycle consume that selection.
All four complete Parquet plugins implement the narrow SDK. All eight format
modules own File rendering, data projection, navigation, Outline and Breadcrumbs;
other-format state/transport and table-child migration remains bounded as
specified in the composition document. Six Rust writers have independently
selected option contributions; ORC/Hudi have no Generate under ADR-0147.

Wire payloads enter as `unknown` and pass the exact producer's bounded decoder.
The Workbench preserves common identity/lifetime envelopes without replacing
format-native evidence with one universal Structure or Plan DTO. Public
`frontend.parquet.v2`, each plugin's private `.schema2` profiles and exact build
receipts have separate inputs; see the SDK identity rules.

The `frontend-selection:check` gate inspects Rollup's emitted module graph for
20 default/development profiles, including optional Parquet capabilities and
private table children. Unselected implementation roots contribute zero bytes,
with explicit shared-literal exceptions. A private child view does not register
its standalone format. Browser Mock's seeded Parquet Tab/Run appears only when
those public capabilities are selected. The full managed catalog is vocabulary,
not proof of an implementation in the selected bundle.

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
The actual `FormatCapabilityStore` in `src/formats/frontend/store.ts` exposes
`getSnapshot`/`subscribe`, `start`/`stop`, coalesced `refresh`, exact-revision
`retryWorker`, and `setDefaultPlugins`. A snapshot contains phase, admitted
directory, synchronization fault, derived capabilities and the retrying entry.
Consumers ask the capability facade for provider-scoped Function/action/route
projections; they do not interpret Worker tables or event revisions themselves.

React integrates through one observable-store hook. Do not mutate an old Context
value, install listeners in individual routes/Tools or default native call sites
to a bundled-all registry. Default changes refresh new-request projections
without rebinding an existing Session, accepted Job or Run.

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

Production uses live Callability rather than the retired `available/notSelected`
selection model. A real Function projection contains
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

A complete-plugin Run contains a common immutable envelope and one private
result, decoded and rendered only by its producer. `definePluginQuery<Result>`
associates decoding, retained-result validation and page/Result Tool/Evidence
rendering with that private type. The envelope retains Target/Engine Binding,
Worker/operation, observed engine version or unavailability, frozen settings and
result/evidence coverage independently of optional Plan data. Its page list is
plugin-owned: verifier/auditor offer Summary/Rows without Plan or Arrow. Shared
Results/Plans/Arrow remain optional reusable modules; fixed shared-result pages
remain only for development formats and producer-less Mock/test Sessions.

Raw, Map, Profile and metrics support are separate. A successful Query may
honestly lack optional Plan evidence. Default Parquet's Plan page is deferred;
chunk failure is contained in that Run view and display Retry does not rerun SQL.

Same-execution metrics cannot come from a separate Explain. PlanOnly evidence
is labelled; Raw text is never parsed to invent topology. Once delivered, the
complete bounded Run snapshot remains navigable after Worker loss without a
native call or live Session lease. Any untransferred optional data remains
unavailable. Workbench Latest/Tab references and Host delivered-result retention
are separate owners: closing the last Workbench reference does not evict the
Host's owner-lived snapshot. The SDK adds bounded ownership diagnostics, not a
native result eviction policy.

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
actions even if the Worker later fails. Validating and attaching a newer
successful generation result replaces that native binding before its receipt;
merely accepting, queueing, failing or canceling a newer request does not.
Older Tabs keep immutable readings and expose actions only while their matching
binding is current. The frontend also limits actions to its current controller
request, so starting a later batch disables older Tabs' actions without implying
that the older native publication was already removed.
Closing a Tab does not cancel or delete; Window close releases the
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

## Required regression gates

- Selected complete-plugin and development modules/profiles, exact qualified
  Function/target/prerequisite/implementation identities and capability sets;
  strict unknown/duplicate/missing/cycle/bounds failures at the correct scope.
- Associated SDK state/Run types, forbidden imports, bounded private decoding,
  wrong-producer/Job/Revision negatives and plugin-owned conformance oracles.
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

The old one-shot Ready/Blocked and production `available/notSelected` model is
retired. Do not reintroduce static readiness or bundled-all defaults as recovery.
Native retained projections use `project_retained_format_evidence`; live reads,
Query and Generate use Worker Jobs. There is no `embeddedMigration` runtime path
or per-format native command fallback. Browser Mock remains an explicit test
adapter through the same directory decoder/store.

These gates preserve the current local macOS interface. Local Parquet acceptance
does not extend to development-format support, signing/notarization,
remote-release, independent plugin distribution or an agreed performance/memory
budget. No automatic Session recovery or runtime frontend installation is added.
