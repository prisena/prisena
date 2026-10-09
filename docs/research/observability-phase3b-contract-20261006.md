# Phase 3b WebView observations, 2026-10-06

Implemented extension of [ADR-0170](../decisions/0170-record-data-free-performance-captures-through-the-host.md)
and the [phase 2 capture contract](observability-phase2-contract-20261006.md), stacked
on phase 2. This is not native GUI acceptance. It adds no command, permission, package,
upload, HUD or Job authority. Phases 4 and 5 remain separate.

## Collection and definitions

`WebviewPerformance` owns one foreground collector per document. All observers, six
window/document listeners, its one heartbeat timer, at most one 250-ms resize
debounce timer and at most one refresh rAF exist
only during an enabled capture lifetime. Off, generation replacement and disposal
release them synchronously. Blur, hidden, pagehide and resume invalidate queued
callbacks before taking another diagnostic clock reading; resume primes a fresh
100-ms deadline. Resize/focus/visibility are closed instants, at most eight per second.
Occlusion is unavailable: focus/visibility do not prove whether another window covers
the document.

Event Timing feature detection checks `PerformanceObserver.supportedEntryTypes`,
then calls `observe({type: 'event', durationThreshold: 16})`. Failure/absence is
unavailable. Only click/pointer/mouse, keydown/keyup and input/beforeinput map to closed
pointer/keyboard/other categories. No key, target, selector, text, interaction ID or
input value is read. Total duration must be at least 16 ms and an 8-ms multiple;
processing/start timestamps must be finite, ordered and inside this capture's local
monotonic interval. At most 64 entries are examined per callback and 16 valid events
per second produce two summaries each: total Event Timing duration and input delay.
The total is a summary anchored at observer receipt, not a manufactured continuous
span. [Event Timing specification](https://www.w3.org/TR/event-timing/).

Registered Tab/Tool/Document/Execute/Cancel/Open handlers separately observe synchronous
handler elapsed time. Only a same-realm Event (and same-window UIEvent when present)
whose positive timestamp falls within the local clock's preceding 60 seconds supplies
the timestamp-to-handler fallback. Epoch-valued, zero, future and foreign-realm
stamps supply no input-delay sample. The two input sources are separate distributions;
neither is INP. Twenty accepted actions per second use closed action codes. One latest
feedback correlation reuses phase 2's eight-slot/10-second actual commit and frame
opportunity probes; actual Workbench content layout acknowledges local Tool state
updates. Business returns, promises and thrown errors are preserved.

The 10-Hz heartbeat reports `mainThreadDelayLowerBound`, the nonnegative delay beyond
its 100-ms deadline. Gaps of 1 second or more, or clock reversal, are discarded as
`suspendedGap`; hidden/unfocused intervals never become stall samples. This conservative
lower bound is not LongTask counts or CPU time. Refresh estimation retains sixteen
visible/focused rAF timestamp intervals in [1,100] ms and reports their median in microseconds;
it stops after at most 65 callbacks if no estimate can be established. This is an
observed frame-opportunity interval, not an advertised or verified display refresh rate.
The 2026-10-09 follow-up invalidates the old estimate on backgrounding or resize,
and starts a fresh bounded sample after foreground restoration or 250 ms without
another resize. These triggers do not detect every same-size cross-screen move.
Off retains the last completed environment reading for the final capture flush
while canceling all collection resources; queued callbacks cannot revive it.

## Real React callbacks and build flavor

Only `PRISENA_REACT_PROFILING=1` replaces `react-dom/client` with the already locked
`react-dom/profiling` renderer. Normal builds remain unchanged and report React render
unavailable. Five fixed regions wrap actual Workbench, Document, ResultGrid, Tool view
content and Editor projection subtrees. Actual/base elapsed and mount/update/nested-update
phase come from real `<Profiler onRender>` callbacks. Base is an estimate; neither value
is CPU or commit duration. `commitTime` is an observation anchor.

Callbacks resolve the current capture lifetime, including when only a descendant
renders. React's genuine `startTime` must follow the current enabled-period monotonic
anchor; a render started Off or in an old generation cannot write the new capture.
Per-instance commit/phase dedup and a per-realm 100-callback/second budget bound output
(two summaries per accepted callback). Off performs no diagnostic callback clock read.
[React Profiler semantics](https://react.dev/reference/react/Profiler).

`frontend-selection:check` verifies six bundle selections, including the explicit
profiling production renderer and absence of a mixed production renderer. Manifest
`frontendBuild` is normal/profiling/mixed/unavailable; mixed captures cannot be treated
as either baseline. Profiling overhead is an explicit experiment; normal acceptance
and performance baselines use the normal renderer.

## Editor projection and authority

The existing opener owns native authority. WKWebView popup IPC is routed through the
opener, and phase 2 checks the actual caller and registered owner-to-Editor native
label directory before accepting a presentation. Children gain no command or authority.
Generated `PerformanceEditorProjectionV1` is a diagnostic correlation beside, not
inside, the retained Workbench props: capture generation, bounded connection incarnation
and sequence. Export identities are still remapped by the Host.

Owner construction starts immediately before the real `project(entry.id)` call.
Changed snapshots preserve withdrawal-before-target delivery. Owner send starts
immediately before the actual registered listener call. Child receipt starts on delivery;
its actual layout effect consumes the matching retained snapshot once and records the
local receipt-to-commit span. The original first-Tab `didRender` acknowledgement remains
independent and executes even when diagnostics fail. Owner and child clocks are never
subtracted. Cross-realm placement uses phase 2's client-send/Host-receive/Host-send/
client-receive calibration and explicit uncertainty; unaligned clocks stay separate.

Owner correlations retain at most eight entries, with weak snapshot references and
10-second timers. A child retains one pending correlation. Capture invalidation,
reconnect/disconnect, close, reload or timeout releases pending work. Old timer callbacks,
wrong windows/snapshots/generations, duplicate/stale receipts and StrictMode commits cannot
consume a replacement. No unobserved start is reconstructed from a terminal duration.

## Environment, missing evidence and report bounds

Explicit Record/Watch start takes one bounded native NSProcessInfo snapshot: chip-family/
architecture closed enums (arm64 Apple Silicon; Intel/Rosetta identification currently
unavailable), core counts [1,1024], physical memory [1,JS-safe integer maximum], closed
thermal state and low-power flag. Exact chip model and AC/battery source remain unavailable;
a low-power flag does not establish either. Native numeric OS version remains phase 2's
field. No machine name, arbitrary OS description, hostname, actual PID, label or calendar
time is read into the export. No OS sampling occurs for each record or while Off.

Each authenticated bounded clock entry retains normal/profiling build, Event Timing
availability, occlusion unavailable and optional observed refresh interval [1000,1000000]
microseconds. These capability facts survive rolling record expiry and empty Watching
snapshots, with dense exported window/clock IDs. Invalid environment claims close only
the diagnostic endpoint under the existing phase 2 policy; Jobs keep running.

`retained*` samples retain their existing logical ownership/count/encoded-byte meanings.
They are proxies, not a physical WebContent memory measurement. Preview, summary and
manifest explain this, the input sources, heartbeat lower bound, React elapsed/estimate,
local projection boundaries and observed refresh interval. Reports separate Event Timing
categories, fallback/handler actions and React region/phase codes. Preview remains
512 report rows and 16 KiB/120 summary lines, reserving space for omitted/missing notices;
the generated preview reply decoder has an explicit 256-KiB byte ceiling (previously
128 KiB) to fit the same 512 rows with their new closed category/region/phase codes;
this does not enlarge report or summary counts. JSON stays at most 16 MiB. Worker starts, CPU, queue reasons, accountable memory peaks,
spill/in-progress evidence are still unavailable pending phase 4, and fixed Worker
terminal timings still run when Host/WebView capture is Off.

## Added stage classification

All stages below are WebView-only; counts remain phase 2 structuralExact policy. Rust
owns the closed stages/codes, classification and generated schemas/TypeScript.

| Stages | Kind / priority | Meaning |
| --- | --- | --- |
| eventTimingDuration / eventTimingInputDelay | summary / bulk | Quantized API total / local processing-start delay, closed category |
| inputHandlerDelay | summary / bulk | Local registered-handler fallback, separate closed action |
| actionHandler | span / bulk | Real synchronous handler entry/exit |
| mainThreadDelayLowerBound / refreshInterval | summary / bulk | Foreground deadline delay / observed interval estimate |
| reactRenderActual / reactRenderBase | summary / bulk | Real callback elapsed/estimate; closed region and phase |
| eventTimingSupport / windowOcclusionSupport / refreshIntervalSupport / reactRenderSupport | instant / bulk | API/build/estimate availability |
| windowResize / windowFocus / windowVisibility / heartbeatGapDiscarded | instant / bulk | Closed transition or discarded suspension gap |
| editorProjectionBuild / editorProjectionSend / editorProjectionCommit | span / essential | Real local construction / delivery / receipt-to-layout boundaries |
| editorProjectionReceived / editorProjectionExpired | instant / essential | Local receipt / bounded owner expiry |

## Integrated phase 2 repair and cold Editor startup

The phase 2 blocking repairs at `dee21aed` are preserved in this stack: explicit
native/JS window targets, owner-allocated Editor callbacks, immutable local clock
axes, one-time loss accounting, checked probe/control timing and a unique one-second
all-realm Watching drain at a fixed cutoff. Capability/normal-vs-profiling facts
remain present in empty or expired-record snapshots; snapshot finals do not erase
them. The unchanged preview ceiling is 512 rows /256 KiB and the summary remains
120 lines /16 KiB.

An authenticated child connection receives the owner's existing generated cached
capture state synchronously before the retained initial projection. This enables
the child's genuine first receive/commit without delaying delivery or performing
a new command. The native owner adapter supplies the cache, and unknown child
windows cannot reach the hook. Startup prepares a fresh realm nonce and recording
subscription before applying that state, calibration or measurement. Listener
registration/native refresh then proceeds asynchronously; an unchanged generation
preserves early records, whereas Off/replacement/dispose retires the lifetime.
Diagnostic startup failure still delivers the projection and preserves the original
business `didRender` acknowledgement. The normal first-Tab and withdrawal rules do
not change; native GUI acceptance remains pending.

## Accuracy follow-up: action identity and coverage units

UI action attempts use `ui:<128-bit random incarnation>:<nonwrapping sequence>`.
The private incarnation is minted only on the first enabled observation, survives
Off/On, and changes for a new WebView/collector incarnation or sequence exhaustion.
Entropy failure skips diagnostics without changing the handler result. Host
export de-identifies the entire key to a dense ordinal; no raw prefix/realm/label
is exported. Editor projection keys deliberately remain shared by their owner and
child, preserving authenticated correlation instead of blanket realm namespacing.

Event Timing examines at most 64 entries per observer batch. An inspected eligible
entry refused by the 16-entry/second budget contributes two dropped **records**.
Unexamined entries contribute `skippedEntries`, with unknown eligibility and record
count; unsupported/invalid inspected entries contribute neither. Thus 100 eligible
click entries yield 32 kept records, 96 dropped records and 36 uninspected entries.
These units are never added together.

Each segment carries a cumulative `skippedEntries` total for its authenticated
realm/capture generation. Host high-water accounting follows sequence duplicate
checks and precedes rate refusal, so repeated totals, failed receipts and reloads
do not double count. A new realm or generation starts at zero. Regression of a new
sequence closes that diagnostic realm only. Totals are bounded to 2^53−1;
`skippedEntriesSaturated` explicitly labels the exported count a lower bound at
saturation. The context-owned log accounts loss in both normal and DEV collectors;
loss-only changes schedule empty typed segments without introducing text data.

Preview and exported manifest coverage additionally expose `reportOmittedRows`
(total eligible aggregated groups minus the 512 retained report rows) and
`summaryOmittedRows` (groups absent from the summary text). These count groups/rows,
not records. `exportOmitted` continues to count export records and
`projectionOmitted` trace events. Summary text remains at most 120 lines/16 KiB,
preview at most 256 KiB and the single JSON at most 16 MiB. Repeated encode preserves
those computed counts; the final JSON carries report omissions even though it does
not embed the summary text.
