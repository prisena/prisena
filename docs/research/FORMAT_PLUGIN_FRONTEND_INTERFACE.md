# Frontend plugin registration and live availability

> **Archived 2026-09-28 under [ADR-0155](../decisions/0155-simplify-to-one-format-generic-plugin-path.md); superseded by [docs/PLUGINS.md](../PLUGINS.md).** This page is a historical record of the plugin contracts before that consolidation, not a current instruction. Only its relative links were rewritten for this location.

Every selected plugin registers by plugin identity from its generated
declaration through one [authoring entry](FORMAT_PLUGIN_SDK.md),
`defineDocumentPlugin`, and is presented through the generic
[Inspection Document](FORMAT_PLUGIN_SDK.md#the-inspection-document) path: its
Worker's document is drawn by the one Document renderer, its optional frontend
module adds only custom block renderers and SQL defaults, and every Run is
presented by the shared Run pages. The Workbench keeps one typed Document state
for every plugin. Several plugins of one format may coexist; existing Sessions
and Runs always use their frozen producer.

The default product selects the full `parquet` plugin; the `csv` plugin is an
explicit development selection. They are the only declared
plugins, so the multi-plugin rules below are unit-tested with synthetic
declarations.
[Composition](FORMAT_PLUGIN_COMPOSITION.md) defines ownership and the remaining
scope.

Read this document when changing registration, route/action projection, live
Worker availability, multi-realm updates, lost Session/Run presentation or
Generator UI. Read [startup](FORMAT_PLUGIN_STARTUP.md) for native states and
retry and [the native interface](FORMAT_PLUGIN_NATIVE_INTERFACE.md) for
source/output authority and Jobs. Dated implementation checkpoints are
preserved in the [frontend/composition history](format-plugin-frontend-composition-history-20260926.md).

## One compiled plugin registry

The build-selected plugin declarations come from
`src/formats/frontend/manifests.generated.ts` through the generated
`src/buildSelection.ts` (`SELECTED_PLUGIN_MANIFESTS`, `BUILT_PLUGIN_IDS`,
`BUILT_FORMAT_IDS`, `BUILT_TARGET_KINDS`, `BUILD_QUERY`, `BUILD_GENERATE`).
Target kinds, format identities and Function identities are types derived
from those declarations; no hand-written union, map or switch enumerates
formats. `plugins.generated.ts` statically imports each selected plugin's
frontend module and Generator options, when it names them, and registers the
plugin through `defineDocumentPlugin` (`src/formats/frontend/documentPlugin.ts`)
as a `FormatFrontendModule`: its descriptor, its Generate contribution, its
block renderers and, when it declares Query, its SQL defaults.

The registry owns:

- qualified plugin/provider ownership of each declared Function;
- target-kind module selection by producer or default;
- each producer's custom block renderers, namespaced `<formatId>.<name>`; and
- SQL defaults and completion per producer.

`registry.ts` stores the modules per target kind and selects by producer.
Plugins may share a target kind and Function IDs; duplicate plugin or provider
identities fail. Registration validates each module against its declaration:
its Functions must equal the declaration's (after Query/Generate pruning) and
follow the capability rules, its renderers must be functions of its own block
kinds, and its SQL defaults and Generator options must exist exactly when it
declares Query and Generate. Validation invokes no plugin renderer; Workers
supply data, never executable frontend code.

Without a producer, a target kind uses its only compiled module, otherwise the
Settings default for its format; an unresolved default is
`pluginDefaultsUnresolved` and a default that is not compiled is
`pluginDefaultNotSelected`. Existing Session and Run content, Tools, reads and
Query always resolve through the exact producer and epoch. The Browser Mock
uses the resolved Settings default, otherwise the selected declaration with
the lowest `open.order` for the format.

Wire payloads enter as `unknown` and pass the strict Document, rows and Run
decoders; a custom block's payload reaches only its producer's renderer, which
decodes it itself. The document carries format-native evidence as the plugin
states it; the Workbench adds no universal Structure or Plan DTO.

The `frontend-selection:check` gate inspects Rollup's emitted module graph for
the default and development profiles. Unselected implementation roots
contribute zero bytes, with explicit shared-literal exceptions, and a
Browser Mock seeded Tab or Run appears only when its public capabilities are
selected.

## Native Format Capability Directory

The application registry publishes one bounded full directory
(`prisena-format-capability-directory-v2`) containing:

- the process Availability Stream ID and monotonic Revision;
- the root status and safe diagnostics;
- one entry per described plugin: Entry Reference, plugin identity, status,
  State Revision, recovery state, optional current Epoch Reference, the
  declared Functions and, for an admitted plugin, its provider, format and
  verified Functions; and
- the qualified implementations: Entry Reference, provider, operation key,
  Function, operation class and operation contract version.

The directory contains at most 32 Workers, 512 Function implementations, 64
diagnostics and 1 MiB of encoded JSON, and no executable paths, raw native
errors, credentials, endpoints, object locations, process IDs or Cargo feature
state. It carries no contract fingerprint: the Host and the frontend come from
one build.

The frontend decodes it strictly and admits each entry against the compiled
declarations: an entry for a plugin this frontend does not compile, Functions
that are not that plugin's, or an implementation whose class does not match its
Function (`<format>.query` is an engine execution, `<format>.generate` a
generation, everything else an inspection class) is rejected at its own scope.
A root failure makes known Functions unavailable; it never fabricates a static
selection or erases host-owned UI.

## One observable store per realm

Each main and detached Editor realm constructs its own immutable decoded store.
`FormatCapabilityStore` in `src/formats/frontend/store.ts` exposes
`getSnapshot`/`subscribe`, `start`/`stop`, coalesced `refresh`, exact-revision
`retryWorker` and `setDefaultPlugins`. A snapshot contains phase, admitted
directory, synchronization fault, derived capabilities and the retrying entry.
Consumers ask the capability facade for provider-scoped Function, action and
route projections; they do not interpret Worker tables or event revisions.

React integrates through one observable-store hook. Do not mutate an old
Context value, install listeners in individual routes or Tools, or default
native call sites to a bundled-all registry. Default changes refresh
new-request projections without rebinding an existing Session, accepted Job or
Run.

Every realm:

1. installs the application-wide revision listener;
2. reads the complete authoritative directory;
3. applies only a valid newer Revision from its current Stream;
4. coalesces notifications into one read until it reaches the highest
   signalled Revision; and
5. unsubscribes at realm close.

Events contain only Stream/Revision invalidation. Duplicate or older values
are ignored; gaps, malformed data or reference mismatch trigger a bounded full
reread. Realm focus/visibility and a typed native failure carrying a newer
Revision also trigger one coalesced read. There is no permanent polling loop.

If resync fails, keep the last valid declarations for explanation but overlay
a synchronization fault that makes all Functions unavailable. Never keep stale
ready Callability or fall back to compiled Functions. Native dispatch remains
authoritative regardless of frontend state.

Bootstrap validates the compiled registry, mounts the ordinary Workbench with a
syncing directory and starts this subscription. Native root or Worker failure
never replaces Connections/Settings/Workspace with a full-screen blocked page;
a corrupt compiled registry may keep a dedicated build-defect failure because
route meanings themselves cannot then be trusted.

## Capability and action projection

A Function projection contains its ID, the selected qualified implementation
and derived Function Callability. Worker status is stored once and referenced
by Functions rather than duplicated into every entry.

| Worker/directory state | Callability |
| --- | --- |
| Realm syncing | Visible, unavailable; “Checking format support.” |
| `notStarted` | Requestable; label “Starts on use”; activation begins lazy start. |
| `starting` | Requestable; activation joins the existing attempt. |
| `ready` | Requestable; native Job/source admission still decides. |
| `failed` | Visible, unavailable; activation opens the shared explanation/retry row. |
| `stopping` | Visible, unavailable with no new request or retry. |
| Root/protocol/sync failure | Known Functions visible and unavailable under one safe explanation. |

Unavailable actions remain keyboard-focusable with `aria-disabled`; activation
opens explanation and issues no operation. Unstarted and starting actions
retain their own request/Tab/cancel state. Rendering, hover, status inspection
and recognition never start a Worker.

Keep the action meanings:

- `function`: this route has a real Function ID and current Callability;
- `notProvided`: no honest format-native Function counterpart exists and no
  synthetic ID is created;
- `notApplicable`: the current route has no such action;
- `unresolved`: retained child context must resolve before choosing a
  Function.

Source applicability is another input. A ready Function can remain disabled
for this exact Session/Revision, and a failed Worker does not turn source
corruption into a liveness reason. Queue capacity, credentials and policy are
native outcomes, not catalog states.

## Worker Jobs and results

`src/api/formatOperation.ts` is the one Job client; nothing in it names a
format ([native delivery](FORMAT_PLUGIN_NATIVE_INTERFACE.md#delivery-to-the-webview)).
`runFormatJob(dispatch, ports)` makes one Channel per dispatch
(`tauriJobChannel`, a Tauri `Channel`; a test supplies a plain object with
`onmessage` through `ports.channel`), hands it to the dispatch
(`dispatchFormatOperation`, `dispatchFormatQuery` or
`dispatchFormatGeneration`, whose private request is a nested JSON object
within the 64 MiB bound) and follows the events the Host pushes:

- every event passes the generated `FormatJobEvent` validator, then the order
  rules a schema cannot state: `submitted` exactly once and before any event
  naming its Job, every later event naming that Job (or no Job, for a
  submission the Host resolved without one), and `completed` never above
  `total`;
- `submitted` reaches `ports.onJob(jobId, submissionSequence)`, and every
  `progress` and terminal event reaches `ports.onReading` as one
  `FormatJobReading` (state, phase, counters, failure code), which the
  Opening, Query and Generation observers read;
- `completed` resolves `{jobId, reading}`; `failed` and `canceled` reject with
  a `FormatJobFailure` carrying the Host's code and subject; an invalid event
  rejects without guessing an outcome.

Events may arrive before the dispatch reply. A reply that names no Job and is
not `uncertain` rejects at once; an `uncertain` one waits for the Host to name
the Job or end the stream, so the client never looks a submission up.
Cancellation calls `cancelFormatJob` once the Job is named and
`cancelFormatSubmission` for an uncertain dispatch before then; the outcome is
the Job's own terminal event. There is no timer, wait port or polling loop.

`claimFormatJobResult` (JSON) and `claimFormatJobBinaryResult` (tabular
frames) fetch one framed raw response (`fetch_format_job_result` with its
`payloadKind`), split it with `splitFramedResponse`, prove the envelope with
its generated validator, check the kind and the exact payload length, parse a
JSON payload once from its UTF-8 bytes (a binary payload stays a view of the
same `ArrayBuffer` for `tabularPayload.ts`), run the caller's decoder and then
acknowledge, or discard what the decoder refused.
`projectRetainedFormatEvidence` reads a retained projection through the same
framing. Opt-in plugin performance records count a Job's reads as one
`jobEvents` record (the number of events and the WebView time spent handling
them) beside `firstJobReading` and `terminalObserved`; the native side records
one `nativeWatch` record per watched Job.

## Opening sources

The Welcome page, Command Center and the native File menu's Open File offer
one Open entry per format that a selected plugin presents, with or without a
frontend module, drawn from that format's first plugin by `open.order` (its
declared label, hint, icon and start copy). The API facade's generic
`pickLocalOpenSource(openRequestId, targetKind, picker, presentingWindow?)`
maps the target kind to its format and asks the native picker for that
declared dialog; the Host recognizes the picked source with the plugin's
declared recognition and accepts it by the target's shape. The native
`resolve_new_plugin_operation` command chooses the plugin for new independent
work on a format with the same default rule as the registry.

## Inspection Documents

Every plugin's Open result decodes into a `DocumentOverview`: the common
identity plus the validated document. The document is the producer's whole
File presentation; the Workbench adds no format branch for it.

- A projected page, a deferred page's descriptor and an outline listing are
  Session evidence; `document/page-*`, `document/descriptor-recorded` and
  `document/outline-*` transitions reach the one Document state
  (`src/workbench/documentState.ts`), fenced by request id and bounded (128
  deferred pages, 4,096 listed nodes per Session).
- A `rows` window and the Preview window are File-Tab evidence;
  `document/rows-*` and `document/preview-*` keep the previous window visible
  until the next replaces it, at most eight inline windows per Tab. The
  Preview window is page-local: navigating to another page clears it.
- `src/workbench/useInspectionSessionIO.ts` admits a read only for its own
  live Session, through the Session's producer and epoch, and only for one of
  that producer's declared, requestable Functions. Navigation projects only a
  page whose `load` is a retained projection; a live read runs only from the
  reader's explicit action and waits while the Session's Query runs. A rows
  read serves one of the Session's own File Tabs, and a custom block's
  projection admits only a retained projection.
  Session loss drops in-flight readings and keeps delivered pages and windows
  as last-delivered evidence without read actions.
- The native API resolves a document's `OperationRef` only to a Function of
  the Session's own format with the class its directory states: a page or
  custom-block projection admits a retained projection, and a page the reader
  opened may be a live read; a window must be a live read. The Host's
  authority checks still apply.
- A block's `tool` places it: the Evidence Tool restates `evidence` blocks,
  the fixed Preview Tool reads the page's `preview` rows and `rows` links, and
  the Physical entries Tool, offered while the page has any, draws `physical`
  blocks. A read the producer cannot serve now is explained where it would be
  offered.
- A custom block draws only through its producer's renderer, which receives
  the payload, a stable `blockKey`, liveness and the Session's scoped
  `project`, `rows` and `openLink`, and keeps its UI state as React state.

## Status Bar availability and retry

Every Workspace/Editor Window Status Bar contains one persistent Worker
Availability Summary. Ready is quiet; unstarted says on-demand; starting shows
activity without percentage or ETA; failures report the affected Worker and
format count; root or sync failure leads with installation/protocol state.

Activation opens one anchored non-modal panel listing entries in directory
order. Each row shows status, affected format/Function count, safe diagnostic
and cleanup/recovery state. Long Function lists are collapsed and bounded by
format. Updates preserve focus by Entry Reference. Use polite live
announcements for normal state and an alert when a previously requestable
Worker fails.

Retry appears only for `failed/retryable`. Cleanup-pending shows a disabled
control; repair/restart-required gives guidance. The native command receives an
opaque Entry Reference and exact Entry State Revision and rechecks/coalesces
the request. Healthy, unstarted, starting and stopping Workers expose no
restart. Do not add a management Activity, modal, dismissible global error or
per-format recovery implementation.

## Session epoch loss and Reopen

Every Session Presentation Record includes a safe Worker Presentation Binding
with opaque Entry and Epoch References. It correlates loss; it is not the
native Session handle or a renderer-selected route.

When the directory proves that exact epoch is no longer ready/current, the
owner Workspace atomically transitions every matching Session to lost:

- invalidate pending page, Outline, rows, Preview and Query completions and
  reject old-epoch replies;
- retain source identity, SQL, route intent and every delivered page and
  window as labelled last-delivered evidence;
- disable read, paging, link and navigation actions and show missing
  Worker-only data explicitly;
- preserve every delivered Run Tab as a complete immutable host snapshot; and
- change a current resource report to `lastReported`, preserve `notReported`,
  and never fabricate zero or current use.

The owner Workspace reducer publishes the resulting state to its Editor
Windows through the existing owner projection; Editor realms observe global
Worker status directly but run no second Workspace reducer.

The File lost-state page links the global Worker row while failed. Once
explicit Retry has made the Worker requestable, Reopen may wait for lazy
startup and replace that File Tab in the same slot with the same producer.
Preserve SQL and only route intent validated against the new Session. Copy no
old Latest Run, projected page, window, report or native references. Worker
retry alone restores no Session.

## Query and Run presentation

Query projects the implementation selected for the Session's target and
producer; another ready provider cannot mask owner failure. The editor uses
the registered engine profile for hints, quoting and completion, while the
Worker enforces read-only SQL and source/Revision rules. Syntax assistance
never authorizes SQL or translates a draft.

A Run is the one shared `QueryRun`: the common immutable envelope plus a framed
result (JSON header and an Arrow IPC stream) decoded by the shared
`src/api/tabularPayload.ts` and rendered by the shared Summary, Plans, Results
(`ArrowGrid`) and Arrow pages. Plugins contribute only their SQL defaults and
completion fields; no plugin defines a private Run result type or Run page.
The envelope retains the target and engine binding, Worker/operation, observed
engine version or unavailability, frozen settings and result/evidence coverage
independently of optional Plan data; `src/workbench/runPages.ts` derives the
pages a Run offers from that coverage.

Raw, Map, Profile and metrics support are separate. A successful Query may
honestly lack optional Plan evidence. Same-execution metrics cannot come from
a separate Explain; PlanOnly evidence is labelled and Raw text is never parsed
to invent topology. A delivered Run snapshot remains navigable after Worker
loss without a native call or live Session lease. Workbench references and
Host delivered-result retention are separate owners.

## Generation presentation

The Generator offers one contribution per format with a selected Generate
plugin; the default offers Parquet. Generate Function Callability uses the
same directory. One Window may own one unfinished Generation Request; its Tab
appears at host acceptance before a Worker Job ID and follows
request/startup/queue/Job progress, which never enters the global directory.

The Tab retains frozen profile/output intent, latest bounded progress and
terminal output disposition: `notPublished`, `published` or `unknown`. Worker
loss ends a nonterminal Tab with `workerLost`; Retry Worker never regenerates.
A received current Published Generation Binding supplies opaque Open and
Reveal actions even if the Worker later fails; the Host opens a generated
output by its declared shape. Closing a Tab does not cancel or delete; Window
close releases the binding and requests background Job cancellation.
Published files are never deleted through frontend result lifecycle.

## Browser Mock

The Browser Mock uses the same generated registry, directory decoder,
observable store and action projections. Every plugin's Open, pages, outline
listings, custom-block projections, first `rows` windows and one Query Run
are replayed from recorded Worker responses under
`test-data/mock/documents/<plugin-id>/` through the native decoders, and its
directory states each Function's recorded class, so a live read waits for the
same explicit action; later windows are slices of the recorded one and say so. Deterministic tests cover every
Worker state, root/sync failure, retry cleanup, fresh epoch, old completion
rejection, lost File/retained Run, Generation disposition and
revision/listen/read races. Browser-only snapshots keep the visible Browser
Mock label and prove no process start/loss/reap, credential/output authority
or native Window propagation.

## Required regression gates

- Registry validation against the declarations: identities, Functions,
  capability rules and implementations, with failures at the correct scope.
- Directory decode and admission: unknown fields, codes, plugins and Functions,
  class/Function agreement and bounds.
- SDK types (no private page, route, state or Run contribution), forbidden
  imports and wrong-producer/Job/Revision negatives.
- One observable store with subscribe-before-read, revision/Stream ordering,
  coalesced resync, focus fallback and clean teardown in every realm.
- Every Callability/action/source combination, default-plugin resolution,
  lazy-start request ownership and no frontend authorization bypass.
- Status summary/panel/retry at normal/minimum sizes, light/dark,
  keyboard/focus/ARIA/live announcements and clean console.
- Real multi-Window start/loss/retry, stale Entry State Revision and new-epoch
  behavior, natively.
- Atomic multi-Session loss, pending request guards, last-delivered and
  `lastReported` state, immutable Run navigation and same-slot Reopen.
- Generation request/Job/loss/result-binding states separately from directory
  availability.
- The Job client: terminal resolution, progress fan-out, event order,
  uncertain dispatch, cancellation and framed-response splitting and
  validation (`tests/format-operation-api.test.ts`), and the native data
  layer over the Channel-emulating host fake
  (`tests/native-inspector-api.test.ts`, `tests/nativeHostFake.ts`).
- Inspection Document decoding and bounds, renderer states, navigation,
  Tool placement, Session I/O and Browser Mock replay against the recorded
  fixtures (`tests/inspection-document.test.tsx`,
  `tests/inspection-session-io.test.ts`, `tests/active-tab-tools.test.ts`).
- Browser Mock matrices kept separate from native acceptance.

These gates preserve the current local macOS interface. Local Parquet
acceptance does not extend to signing/notarization, remote release,
independent plugin distribution or an agreed performance/memory budget. No
automatic Session recovery or runtime frontend installation is added.
