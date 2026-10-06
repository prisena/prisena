# Performance capture contract, 2026-10-06

Status: implemented on `claude/observability-p2-runtime`, [draft #601](https://github.com/prisena/prisena/pull/601),
stacked on #600/#599; [automated and presentation evidence](observability-phase2-verification-20261006.md)
is recorded against initial implementation `7d26b550` and runtime lifetime fix `777138b2`. Native
WKWebView/menu/save-panel acceptance remains pending while the desktop is locked.
This replaces the two unresolved product variants in the initial draft with the
owner's **R1+W / structuralExact** choices. ADR-0170 lands in this first implementation PR.

## Authority and privacy

Ordinary debug and release builds expose the Status Bar Performance dialog and
Help ▸ Performance: Record Performance (60 Seconds), Record Until Jobs Finish,
Stop Performance Recording, Watch Performance (Keep 30 Seconds), Save Last 30
Seconds. The focused native presentation resolves through EditorWindowDirectory
 to its Workspace owner. One Host capture is active at a time. Other owners'
records are counted as out of scope; they cannot control, preview or export the
capture. Owner destruction discards its active capture and Frozen snapshot.
A bounded 64-owner pending-start registry invalidates command/menu starts under
the same lock as committing them; an awaited settings read cannot resurrect a
destroyed owner. Stop cancels its pending start; latest same-owner start wins.
Editor probes/segments are authenticated against the actual native directory;
Native Editor destruction closes its registered diagnostic realm without discarding
retained evidence or inventing an invalid/missing-final count.
Editor observation itself remains phase 3b work and is never fabricated here.

Default collection is Off. No new permission, network endpoint, upload, CI,
tracing subscriber, general logger or integration-test target is introduced.
The environment opt-in `PRISENA_TRACE_PLUGIN_PERF` still enables the bounded V1
stderr channel, independently of a capture. Worker fixed terminal timing remains
always enabled; Off does not claim zero Worker timing cost.

Export accepts only closed vocabulary, numeric settings and dense ordinals.
No source path, filename, SQL, value, raw error, raw correlation identity,
window label, real PID or calendar timestamp enters the exported bytes or summary.
Trusted build ID/version and declared plugin IDs are manifest identities.
Failure codes are the Rust `PluginPerformanceCode` enum. Unknown terminal failure
codes and safe-looking frontend failures become `otherFailure`; raw errors never enter records.
Structural/object/transport counters are exact. Native structural counters remain exact up to 2⁵³−1, including cumulative
lane totals beyond V1's 1-GiB cap; a larger number is omitted and counted invalid,
never rounded. Legacy V1 stderr and WebView ingress retain their existing limits.
Exact data cardinalities are removed and the policy exports only `floor(log2(n))+1` (zero bucket 0).
The current stage set has no data cardinality field. New stages require an
explicit exhaustive classification and count class.

## State and lifetime

Active state is Off, Watching, Recording or Stopping; **Frozen is independent**.

- Record replaces the same owner's Frozen and Watching, increments generation, snapshots numeric
  settings/build/plugin environment, starts a 60-second window.
- The optional extension follows only Jobs accepted by this owner after capture
  begins and strictly before the 60-second deadline. Later Jobs cannot extend it.
  After 60 seconds the last eligible settlement stops it, with an absolute
  600-second cap. No eligible Job means the ordinary 60-second cutoff.
- Stop/deadline enters Stopping with the actual cutoff and separately observed
  drain start. Owner flush is requested; all authenticated live realms must
  final-flush, close, or time out after one second. A delayed maintenance tick
  cannot move the 60/600-second cutoff. Pre-stop final markers do not satisfy drain.
- Watching retains records ending within the last 30 seconds, releasing both
  source and bulk occupancy as records expire. Unaligned WebView observations
  use Host receipt time and increment `unalignedWindow`; this limitation is explicit.
  Save Last 30 Seconds creates/replaces Frozen and leaves Watching running. Watching
  may coexist with another owner's Frozen snapshot, but Record and Save Last 30
  Seconds cannot replace it until expiry, discard or destruction of its owner.
- Frozen expires after 600 seconds. Expiry/discard/canceled export does not stop
  Watching. A new recording or owner close removes Frozen. Export never renews TTL.
- Frozen records are shared immutable storage; one native export may run at a
  time, preventing repeated panels/export allocations. Cancel preserves the snapshot.

The manifest gives actual mode, endReason, duration, extension status and eligible
Job counts, rather than only configured upper bounds. Current unavailable fields
include Worker starts/in-progress stages, CPU time, memory peaks and queue reasons.
Phases 3b/4/5 remain outstanding, including accountable memory/spill and queue reasons.

## Generated command and event boundary

Rust owns all requests/replies; `bun run wire:write` produces the schemas and TS
validators. Command inputs use **raw Uint8Array UTF-8 JSON**, never JSON text
inside JSON. Native code checks actual body bytes before DTO deserialization:

| Command | Raw input maximum | Authority / output |
| --- | --- | --- |
| `performance_capture_state` | no body | caller's state/token view |
| `control_performance_capture` | 512 B | generated closed action, caller owner |
| `performance_clock_probe` | 1 KiB | generation + realm instance + authenticated presentation |
| `submit_performance_segment` | 64 KiB | generated segment, receipt with exact accepted/dropped count |
| `preview_performance_capture` | 128 B | caller-bound random 128-bit token |
| `export_performance_capture` | 128 B | token only; saved/canceled/failed/expired |

Changed and flush events are generated `PerformanceCaptureStateView` and
`PerformanceCaptureFlushV1`. Native emission and JS listening both explicitly
select the WebviewWindow label; owner views/tokens are never broadcast. An Editor
allocates its two diagnostic event callbacks in the owner realm that supplies its
inherited IPC transport. The authenticated host connection forwards only to the
same live child/connection; disconnect/reconnect/close retires listeners and stale
async registration. Input IDs use bounded deserializers: ≤96 ASCII
bytes, realm nonce exactly 16 hex characters, capture token exactly 32 hex.
Lists retain at most 256 records and eight clock proofs per segment. Schema
bounds alone do not enforce allocations: the raw body limit plus string/list
visitors enforce the input bound. Tauri's already-parsed JSON-body path is rejected;
no claim is made that our code limits framework allocations for that unsupported path.

One malformed trusted segment closes that presentation realm's diagnostic ingress
until a new capture generation. Oversized/unparseable bodies cannot identify a
trusted realm, so close the caller owner's segment/probe endpoint (including
its registered diagnostic realms). Control, preview, export and Jobs remain
usable. The closed-owner registry is capped at 64; if it saturates, diagnostic
ingress fails closed globally until a new capture generation. This bounded
saturation fallback never closes any business endpoint. Another owner starting
a capture preserves unrelated stderr registrations and closure state. Invalid diagnostics never fence a connection or alter Job/result/ack state.
Generation-zero stderr segments also require registration, deduplication, rate
admission and closed-endpoint checks. A new capture generation resets bounded
capture-local identity, dedup, rate and closure state; unrelated stderr owners retain
their registrations and closures. Reload requires a new clock registration;
retired nonces cannot resurrect and reload cannot refill token buckets.

## Limits and placement

| Resource | Bound |
| --- | --- |
| All stored active + Frozen records | 40,000 |
| Watching active records | 20,000 |
| Host / Worker source records | 10,000 each |
| Each WebView source / total WebViews | 8,000 / 20,000 |
| Bulk occupancy | at most half each source quota |
| WebView submission rate | burst 4, refill 1 segment/s |
| Host / Worker records | burst 1,000, refill 200/s each |
| Clock probes | burst 8, refill 1/s per presentation |
| Live presentations / retired nonces | 64 / 64 per generation |
| Window / attempt / Job / epoch / provider identity maps | 16 / 4096 / 4096 / 64 / 16 |
| Eligible Job set / Worker dedup keys | 4096 / 10,000 |
| Clock proof tickets | eight per realm |
| Export / summary / report | 16 MiB / 16 KiB and 120 lines / 512 rows |

Tables and rates are bounded even under churn; identity exhaustion produces ordinal
zero plus `identityOverflow` until the next generation. Watching frees occupancy
and Worker dedup keys as old records expire. At freeze, IDs are densely remapped
by occurrence (owner window ordinal 1); plugin provider/epoch mappings retain only
ordinals. Fixed record arenas have an asserted ≤8-MiB conversion budget; this is
not a whole-app/export-memory ceiling. Identity tables and export projections have
separate explicit capacities above.

Four timestamps are **client-send, Host-receive, Host-send, client-receive**.
The Host authenticates its timestamp pair with a bounded ticket. The offset
interval is `[Host-send − client-receive, Host-receive − client-send]`; use its
midpoint and half-width +500 µs uncertainty. Only uncertainty ≤5 ms aligns a
WebView. Probe at start, every 30 seconds and on resume; choose the narrowest valid
proof. Probe receipt may precede a concurrent generation change: checked subtraction
rejects stale receipt/send offsets before changing the realm, without panic/poison.
Control cutoffs are sampled under the generation lock. Duration stays ≤one hour;
schema offsets are bounded at ±9×10¹² ms, but that bound is not placement authority.
Without a clock proof, runtime end offsets must lie between −5 ms and actual Host
generation elapsed +5 ms; batching latency may vary. Every freeze mode rebases
these local axes independently, preserving each observation's original axis even
when a later proof aligns the realm. No submitted numeric calendar value is
exported merely because it fits the schema. Off schedules no opt-in
recording probe, submission timer or frame loop. Off/generation changes synchronously
cancel existing scroll/Job-frame samplers and all pending grid/result/feedback render
probes, even without a new scroll or callback. Context lifetime signals are non-reusable;
cleanup reads no diagnostic clock/geometry and initiates no flush. Queued old frames
and expiry timers cannot sample or consume a new period's probes. Unchanged enabled
state/generation preserves aggregation. A retained Frozen
snapshot keeps the native 100-ms TTL-maintenance timer active; explicit stderr and
development-status presentation probes newly started while capture is already Off
have independent enablement, but the next capture transition retires those probes too.

Uncalibrated WebViews have independent synthetic pid 3 clock ordinals, including
reloads. Aligned WebView pid 2 shares the Host pid 1 relative axis. These are
synthetic identifiers. Worker terminal durations have **no observed start** and
remain `unplaced`; they never become guessed `X` events. `beforeCapture` spans
are retained in records/report but omitted from trace. Watching rebases the shared
axis to its actual rolling window and each unaligned clock independently in both
Recording and Watching; negative pre-capture starts stay negative and are omitted
from complete trace spans.

Save Last 30 Seconds fixes a Host cutoff under the generation lock. It snapshots
up to 64 owner/registered Editor target labels and live realm incarnations, emits
a unique generated `snapshotSequence`, and waits at most one second for final
segments after pending/in-flight drains. Both native-menu and WebView controls use
this same Host path. Unknown target incarnations can register during that drain;
a reloaded known incarnation or an old snapshot final cannot acknowledge it.
Aligned records ending by the cutoff enter this Frozen window; post-cutoff records
remain only in active Watching. Unaligned timing uses receipt and reports
`unalignedWindow`, so a late uncalibrated tail cannot claim precise placement.
The existing bounded arena holds the cutoff window until drain completes, then
releases rolling occupancy. Missing/timeout participants increment `missingFinal`;
Watching continues independently and Frozen TTL starts at completion.

Host refusal is counted once by its actual rate/quota/cutoff coverage. Trusted
receipt `droppedRecords` is not returned as client overflow. The client reports
only unsent records or records without a trustworthy transport receipt, preserving
previous local-loss declarations across repeated transport failures. Valid local
loss metadata is counted after deduplication and before rate refusal, including
a rate-limited snapshot final; replay cannot recount it.

## Exhaustive stages

`plugin_performance_stage_profile` is the authoritative exhaustive table; its unit
test walks every generated enum variant. Adding a stage without classifying it
fails compilation. All current bytes/calls are structural counts.

| Group | Kind / class / realm |
| --- | --- |
| dispatch/resultBridge/cancel | essential WebView span; counterparts nativeDispatch/nativeFetch/nativeCancel |
| pluginValidate | essential WebView span inside pluginDecode |
| pluginModel/tabularDecode | essential WebView **summary**, disjoint scopes inside pluginDecode |
| jobEvents/frameGapMax/scrollGestureFrameGapMax | bulk WebView summary |
| frameApiSupport | bulk WebView instant |
| all eleven retained* stages | bulk WebView sample, logical proxy counts |
| controlReadTotal/controlWrittenTotal/bulkReadTotal/bulkWrittenTotal | bulk Host sample |
| nativeDispatch/nativeWatch/nativeFetch/nativeCancel/vaultWait | essential Host span |
| workerExecute/workerFinalize/workerQueryQueueWait | essential Worker duration without placed start |
| five workerOpen* and workerQueryPlan/Execute/Encode/Metrics | essential Worker duration, conceptual workerExecute parent |
| firstJobReading/terminalObserved/envelopeParse/envelopeValidate/jsonDecode/pluginDecode/gridFirstVisible/scrollGesture/ack/cancelControl/cancelDrain/statePublish/renderCommit/firstFrameOpportunity/renderProbeExpired/feedbackCommit/firstFeedbackFrame/cancelFeedbackCommit/firstCancelFeedbackFrame | essential WebView spans |
| truncated | rejected capture stage; V1 stderr marker only |

## Preview, projection and saving

Observed duration statistics exclude failed/canceled observations, which have their
own counts. Median uses the middle observed value(s), integer µs; p95 uses nearest
rank only with n≥20. Vault waiting is split only for the same dense Job/window,
never inferred from overlapping times. Summary states durations are observed
boundaries, not CPU time. UI prefetches it for user-gesture clipboard writing.
Reports page at 40 rows; no unbounded table or raw error text is rendered.

Trace `X` contains real placed spans only. Strictly nested intervals share a lane;
crossing intervals use separate lanes (64 lanes/axis, omission counted). Samples
produce `C` with actual numeric `args.value`; summaries remain records only.
`M` names are closed synthetic process names. The single JSON contains
`traceEvents` and `prisena {manifest,report,records}`. Counting serialization
chooses manifest/report, essential records/trace, then bulk records/trace; bounded
serialization never writes more than 16 MiB. Every trace record refers to a retained
canonical seq; omissions are explicit.

Only the native NSSavePanel chooses a destination. WebView supplies no path.
Retain the chosen parent descriptor, create an exclusive no-follow 0600 temporary
file there, write/sync, then atomically rename the selected leaf. Cleanup unlinks
the candidate on every write/sync/rename failure. Revalidate owner/token after
panel return and before write. A target symlink is replaced without following it;
a selected directory fails without leftover temporary files. Diagnostics expose
only a closed outcome, never a raw I/O error.

## Verification

Unit tests cover state/deadline/drain, independent Watching/Frozen TTL, ownership,
reload/rates/closure, clocks and unplaced Worker evidence, quotas/eviction, actual
list/string bounds, closed codes, cardinality policy, report/projection/export
limits, full-byte sentinel scans and native 0600/no-follow/failure cleanup.
Bun tests cover generated raw segments, four timestamps, stale state/context,
one shared pending drain under sustained observations,
Off cleanup, generation-isolated splitting/final flush, failure accounting and token-only canceled save.
Browser fixtures prove presentation only. The native checklist is
[Local Acceptance step 9](../LOCAL_ACCEPTANCE.md#native-smoke); it is not yet signed off.

## Phase 3b implemented extension

The [phase 3b contract](observability-phase3b-contract-20261006.md) adds all remaining
WebView stages to the same exhaustive Rust classification. It defines input sources,
100-ms heartbeat lower bounds, window/refresh facts, five actual profiling regions and
Editor local-start/commit correlation. Segment environment uses closed enums and bounded
numbers, authenticated to its registered clock; capability/build metadata survives an
empty rolling snapshot. Preview/report/summary remain 512 rows, 16 KiB and 120 lines with
reserved missing/omitted notices. Ordinary builds retain unavailable React render,
physical WebContent memory, occlusion and unsupported environment evidence. No command,
permission, native authority or business Job result changes.

## Phase4 extension (2026-10-06)

The [phase4 contract](observability-phase4-contract-20261006.md) classifies every
new native/Worker stage and updates read/decode plus aggregate planning as summaries.
The same generated recorder/export commands carry resources and explicit partial
coverage; independent private FD202 does not reuse the Job/descriptor protocol.
