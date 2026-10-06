# Plugin performance diagnostics V1: WebView and native Host slices

**Status:** P02 implementation and local native baseline, 2026-09-24. This is
the safe, opt-in WebView, native Host and Worker timing contract. The
[acceptance index](parquet-plugin-p02-acceptance-20260924.md) states exactly
what the baseline proves; it is not a release performance SLA. Track the task in
[#425](https://github.com/prisena/prisena/issues/425) and the
[execution plan](PARQUET_PLUGIN_INTERFACE_AND_PERFORMANCE_PLAN.md).

> Stage names since ADR-0155 phase P7 (2026-09-28): the per-poll `jobRead` and `nativePoll` below are now `jobEvents` (one record per Job: its Channel event count and WebView handling time) and `nativeWatch` (one record per Job: dispatch to terminal reading and the batched readings that covered it); the rest of this record is unchanged.

> Worker phase timing addition (2026-10-06): optional fixed terminal fields now emit `workerOpenSource`, `workerOpenRead`, `workerOpenDecode`, `workerOpenCapture`, `workerOpenDocument`, `workerQueryQueueWait`, `workerQueryPlan`, `workerQueryExecute`, `workerQueryEncode` and `workerQueryMetrics`, once per present stage per Job. Their local monotonic, coarse wall-time semantics and unavailable-field rules are defined in [Jobs and events](../PLUGINS.md#jobs-and-events). Existing `workerExecute`/`workerFinalize`, opt-in emission and the historical baseline below are unchanged; these are not engine CPU measurements or a new performance baseline.

> WebView decode/grid addition (2026-10-06): V1 adds `envelopeParse`, `envelopeValidate`, `pluginValidate`, `pluginModel`, `tabularDecode`, `gridFirstVisible`, `scrollGesture` and `scrollGestureFrameGapMax`. Decode subdivisions preserve `pluginDecode` as the total and the existing refusal order; a grid observation requires a real visible-row DOM commit, and scroll gestures emit bounded aggregates without offsets or content. Scope, byte/batch counts, expiry and unavailable-frame semantics are defined in [Shutdown and diagnostics](../PLUGINS.md#shutdown-and-diagnostics). The historical baseline below remains unchanged; these additions have no new native GUI acceptance or release performance baseline.

## Record contract

`src/api/pluginPerformance.ts` retains at most 2,048 records in one realm.
Collection is off by default and disabling it clears the records. A record
contains only the fixed schema version, realm, operation, stage, bounded local
duration, optional provider/attempt/Job identities, byte/call counts, outcome
and fixed safe code. Unknown fields, unsafe identifiers, source paths, SQL,
data values and raw exceptions are not admitted. The log copies and freezes
accepted fields so its caller cannot rewrite an earlier observation. A dropped
counter exposes ring-buffer truncation.

Records may include an optional `epochReference` from an already attached,
trusted Worker binding. It follows the same short safe-identifier grammar as
provider/attempt/Job references. Query, Preview, File publication and Open
Latest feedback carry that exact epoch; a first cold Open cannot name one
before the Worker has started, so its early records omit it. The provider
identity names the complete selected plugin. The final application receipt
is bound in the local capture/report envelope: its hash is calculated after
the app bundle is assembled and cannot be embedded in that same bundle
without a circular hash.

The V1 source contract permits `webview`, `nativeHost` and `worker` realm
labels. All three now produce bounded observations. All `durationMs`
values are measured within one realm from its monotonic clock; absolute
timestamps from different processes must not be subtracted. The callback
interface can be injected into an operation or omitted without changing its
Job state or result. A failed diagnostic sink cannot fail a Job.

| Query stage | Current WebView measurement |
| --- | --- |
| `dispatch` | Start of frontend dispatch callback to its Host response; includes transport and any waiting before that response |
| `jobRead` | One lookup or poll round trip; `calls = 1` for each observation |
| `firstJobReading` | Start of dispatch to the first native Job reading received by the WebView; not first painted feedback |
| `terminalObserved` | Start of dispatch to a terminal Job reading, including polling delay; not Worker execution time |
| `resultBridge` | Frontend request through return from `fetch_format_job_result`; includes native fetching/reassembly and the bridge; not a pure RPC time |
| `jsonDecode` | Parse of the bounded private JSON string after the existing size validation |
| `pluginDecode` | Producing plugin's private payload decoder; a decoder failure still discards the result |
| `ack` | Acknowledgement round trip after successful decode |
| `cancel` | The active Query's cancellation control round trip, separately from Job drain |
| `cancelControl` | Query cancellation intent through native control acknowledgement, including a wait for its Job handle if necessary |
| `cancelDrain` | Query cancellation intent through terminal Job observation and result discard or final settlement; records canceled versus too-late/failed without claiming an accepted control is a drained Job |
| `cancelFeedbackCommit` | Host-owned Cancel intent through the actual Query loading page's canceled-state React commit |
| `firstCancelFeedbackFrame` | Cancel intent through a second visible frame callback while the canceled-state loading page remains mounted |
| `statePublish` | Synchronous reducer admission of the decoded immutable Run; does not include React commit |
| `renderCommit` | Frontend Query start through the actual Run Summary's layout effect after React commit |
| `firstFrameOpportunity` | Frontend Query start through a second animation-frame callback while that Run Summary remains mounted and the document is visible; at least one paint opportunity has passed, but GPU presentation is not proven |
| `renderProbeExpired` | Bounded probe ended before a visible frame opportunity; a fixed safe code distinguishes timeout, route change, unavailable frame API, rejected publication and capacity eviction |
| `feedbackCommit` | Accepted Query, Open Latest or Preview start through its actual loading content's React layout effect |
| `firstFeedbackFrame` | Accepted request start through a second visible animation-frame callback while that loading content remains mounted |
| `frameApiSupport` | At one opt-in Job start, records whether this WebView advertises animation frames and the Long Task entry type; it does not claim any Long Task was observed |
| `frameGapMax` | Largest local animation-frame callback interval from Job dispatch through the terminal reading, with callback count; hidden, unsupported and no-frame cases are failed observations, not zero delay |

The native Host additionally emits `nativeDispatch` for Query admission,
`nativePoll` for the final poll path after credential resolution,
`nativeFetch` for the complete Host fetch/reassembly/validation path, and
`nativeCancel` for cancellation. These are local Host command durations and
are not pure Worker compute or pure gRPC transfer durations. `nativeFetch`
records the admitted private result's byte count; this is payload size, not
HTTP/2 wire bytes. Native records include a validated public Job handle when
one is available.

Query cancellation now retains one WebView-local monotonic intent timestamp.
The existing `cancel` stage measures only the native control round trip;
`cancelControl` includes any wait to learn the exact Job ID and ends at the
control disposition. `cancelDrain` ends only when `runQuery` has settled and
released or refused publication. A too-late control is a fixed failed
disposition, never a successful cancellation. Repeated Cancel calls do not
duplicate the control observation. Best-effort export can split these stages
across batches while their safe attempt and Job IDs keep correlation intact.

The Workbench separately arms a `cancel-feedback:<attemptId>` render probe
before `run/cancel-requested`. The existing Query loading page then measures
when its Host-owned Cancel control becomes disabled and cancellation status
commits and reaches a frame opportunity. A terminal result or refused control
can replace that state before a frame; the probe records a fixed expiry rather
than claiming visible cancel feedback. This UI reading is independent of both
control acknowledgement and Job drain.

The Host additionally wraps both inherited Unix streams at the tonic/HTTP2
transport seam. It counts successfully read and written bytes on the control
and bulk lanes, including vectored writes, only while the explicit native
trace mode is enabled; ordinary connections skip the byte atomics. The
terminal Job observation logs
`controlReadTotal`, `controlWrittenTotal`, `bulkReadTotal` and
`bulkWrittenTotal` once with the owning plugin process identity. These are
cumulative user-space socket byte counters, including handshake and traffic
from every Job sharing that plugin process. A delta between two samples is a
lane/process interval, not an exact per-Job allocation when jobs overlap.
The counters exclude kernel bookkeeping outside the inherited socket stream.

The Worker reports `workerExecute` for the adapter call, including its own
reading/execution and preparation of the private result, and `workerFinalize`
for the runtime's result validation/publication bookkeeping. Its optional
diagnostic fields ride in `JobSnapshot` but do not change Job state,
publication, authority or the frontend's public Job reading. The Host logs
each terminal Worker stage once under the same explicit trace mode, after
validating its public Job correlation. `workerFinalize` also reports the
private result payload byte count. Neither stage is a pure DataFusion engine
time or a count of protobuf/HTTP2 wire bytes. Adapter panic or lost process
may leave Worker timing unavailable; it is not reported as zero.

The actual `runQuery`, Parquet Open and standalone Parquet data Preview paths
pass a context only when the local log was explicitly enabled. Without a
context, the stage helper neither samples the clock nor retains a record.
Open uses its existing `openRequestId` as the safe attempt correlation.
Workbench Preview passes its bounded request ID through the typed Parquet
frontend read input and API as a diagnostic-only field; direct callers without
one receive an opaque `preview-read` attempt. Unsafe caller IDs are rejected
and replaced with a minted safe ID. Neither form grants read authority. Both
operations use the same Job ID through dispatch, polling, fetch, decode and
acknowledgement.
Their trace flushes on success or failure, outside result publication. Other
format frontend paths and Parquet child reads receive no new WebView context;
the generic Host dispatch below can still observe their Jobs. Existing
`QueryResult.durationMs` still stops before Fetch/decode/ack; it has not been
redefined as end-to-end latency.

The generic native Host dispatch now records `nativeDispatch` from command
entry through plugin availability/startup, Job preparation and accepted
submission. An Opening target is labelled `open`; other generic Jobs retain
the `job` operation label. The Host does not parse or log the private payload.
These durations are Host-local and include queueing/startup when they occur;
they are not pure RPC transport times. Existing Worker timings and cumulative
lane byte counters correlate by the accepted Job handle.

The scoped frame sampler runs only in an explicitly traced native WebView
while `runFormatJob` dispatches and follows an Open, Preview or Query Job. It
samples `requestAnimationFrame` callbacks on that WebView's main thread and
emits one maximum observed interval plus the callback count when the Job
settles. It does not sample the later result Fetch, decoder or React commit;
those retain their separate stage and frame-opportunity readings below. A
backgrounded document, unavailable API or Job shorter than one frame yields
a fixed failed reason, never a smoothness claim. `PerformanceObserver` support
is detected from `supportedEntryTypes`; Long Task entries are not collected
by this sampler. Frame intervals can include scheduler/compositor effects as
well as JavaScript work, so they are not pure React execution time.

The shared frontend publication probe is armed before the `run/succeeded`,
Parquet `session/opened` or Parquet `preview/loaded` reducer transition so an
immediate React commit cannot be missed. A Query looks up its actual Job ID.
An Open looks up the new Session ID locally but emits only its existing
`openRequestId` attempt correlation; the Session ID is never mislabeled as a
Job ID. A Preview looks up its request ID, the same safe attempt passed to the
plugin backend read. The diagnostic-only map holds at most eight opaque keys
and no Run, File or Preview payload. The actual Run Summary, File content or
loaded Preview Tool View layout effect records the commit; two
animation-frame callbacks record the first subsequent frame opportunity. It
tolerates React StrictMode's development setup/cleanup/setup sequence without
counting the same commit twice. Leaving the route, losing visibility or
waiting ten seconds expires the probe rather than inventing a paint time. A
best-effort native flush follows the frame or expiry and cannot alter File,
Preview or Run publication. These observations use only WebView monotonic durations and
do not imply a direct screen-pixel or compositor timestamp.

An accepted Query separately arms a `feedback:<attemptId>` probe before
`run/started`. Its actual loading page records `feedbackCommit` and
`firstFeedbackFrame`; the immutable Run result keeps its distinct Job-keyed
render probe. If an admission is refused or a fast result replaces the loading
page before a frame, the feedback probe expires with a fixed reason instead
of inventing visible feedback. Neither probe retains SQL or result values.

An `Open Latest` on a Parquet File similarly arms its producer-qualified
feedback probe before the Workbench admits the Opening Tab. The actual Open
progress page commits it; a native picker Open is excluded from this timing
because its system sheet can cover the WebView. A standalone Parquet Preview
arms its request-keyed probe before `preview/started`; the shared Preview Tool
commits only the plugin's real loading state. A fast result may supersede that
state before any loading frame, which is recorded as canceled evidence rather
than a displayed animation. Completed File and Preview content keep their
separate result probes.

## Native opt-in and export

The native process enables tracing only when it starts with
`PRISENA_TRACE_PLUGIN_PERF` in its environment. It prints prefixed JSON lines
to inherited stderr, so a local developer can redirect that process's stderr
into a protected task-owned report. No diagnostic file path or authority is
accepted from the WebView. The native producer and WebView snapshot share a
2,048-line process cap; reaching it emits one `truncated` marker. The WebView
snapshot command accepts at most 2 MiB and rejects unknown fields, wrong
realm, invalid identifiers, excessive counts and source/SQL/payload text
before reserializing any line. A rejected batch prints none of the caller's
text.

The ordinary native frontend reads the mode once during bootstrap. After a
Query settles, it sends the local bounded snapshot in a best-effort, separate
command and clears its buffer. A failed upload does not change a Query result.
The bootstrap mode read can race an unusually early Query, and an application
exit before a best-effort upload finishes can omit WebView events; the eventual
native baseline must detect incomplete samples instead of counting them as
successful measurements.

## Verification and next slice

Focused tests exercise a complete fake Job lifecycle and unchanged
Fetch/decode/ack/discard outcomes. They verify the stage sequence, actual
private-byte count, buffer eviction, disable/clear, fixed failure code and
absence of sentinel SQL/path/error text. The P02a candidate passed 1,961
Bun tests, frontend typecheck and the production build. The main JS asset
increased from approximately 1,764.64 kB to 1,769.16 kB before gzip; this
is an artifact observation, not a measured latency or memory change.

The new optional Worker field changes the exact private protocol descriptor.
Its SHA-256 `6fd6e651737067718a71355a383756cfa1e83936c803abeb74e288c9f6b14092`
was generated with the repository's [reference protoc 33.4](https://github.com/protocolbuffers/protobuf/releases/tag/v33.4)
and replaces the earlier pinned descriptor digest. All selected native
packages must rebuild together under the existing exact startup identity.

The [dated native checkpoint](parquet-plugin-p02-native-baseline-20260924.md)
contains pre-probe samples with exact build/fixture identity. P02 must still
identify the associated WebContent process, measure meaningful resource peaks,
distinguish first feedback and actual pixel
presentation from frame opportunities, separate cancel feedback/drain, and quantify
instrumentation overhead. The pre-probe record does not claim those missing
measurements.

## Native Run publication and frame probe, 2026-09-24

The default Parquet-only development application built from this P02 candidate
passed `prisena:verify` with receipt
`cf8bb5e43af4523fa795f9dad6604b7ae537746773e7f67e8e1f617e70372b76`.
On the same M4 Pro/macOS 27.0 machine and the 96,000-row × 128-column fixture
from the [baseline](parquet-plugin-p02-native-baseline-20260924.md), a real
WKWebView completed 21 sequential aggregate Queries and displayed each new
immutable Run. The fixture SHA-256 was
`1ced461f2907b90d12eafdeb290399ff4ad8c73b5834638851e72f209044b05e`.
Each Run was closed before the next Query. The [raw UI samples](parquet-plugin-p02-20260924/render-probe-ui-samples.json)
and [481 sanitized native records](parquet-plugin-p02-20260924/render-probe-stages.csv)
contain no opaque Job IDs, paths, SQL or result values.

| Observation (each duration uses its realm's local clock) | n | Median ms | Nearest-rank p95 ms |
| --- | ---: | ---: | ---: |
| Worker adapter execution | 21 | 37.583 | 49.109 |
| WebView Query start → terminal Job reading | 21 | 163 | 166 |
| WebView synchronous Run state publication | 21 | 0 | 0 |
| WebView Query start → committed Run Summary | 21 | 178 | 181 |
| WebView Query start → second visible frame callback | 21 | 197 | 207 |
| Computer Use click → AX-confirmed Run | 20 warm | 1,414 | 1,440 |

All 21 Queries emitted `statePublish`, `renderCommit` and
`firstFrameOpportunity` under their matching Job correlation; none emitted
`renderProbeExpired`. A rounded zero for synchronous publication is timer
resolution, not proof of no work. The two animation-frame callbacks prove
WKWebView exposed `requestAnimationFrame` and that a frame opportunity passed
with the Summary mounted and document visible; they do not measure screen
pixels or compositor presentation. The roughly 1.2 s difference to the AX
endpoint is consistent with automation delivery/traversal overhead but cannot
be assigned to that overhead alone without a controlled native input/paint
trace. Long-task API availability remains unverified. This checkpoint is not a
release latency budget and does not close P02.

## Native Open and data Preview phases, 2026-09-24

The default Parquet-only development application passed `prisena:verify` with
receipt `14dd4c3421e20f2d73d3ed48d0af5ae468315a0d5de8d69dcf49b74c4b159dc0`.
It used the same 96,000-row × 128-column fixture and M4 Pro/macOS 27.0
machine as the earlier P02 checkpoints. One picker Open, 20 independent
`Open Latest` Sessions, one first 50-row Preview and 21 subsequent 50-row
Preview windows completed in native WKWebView. Each extra Open Tab was closed
before the next sample; the one original File Session stayed live. The
[raw UI timings](parquet-plugin-p02-20260924/open-preview-ui-samples.json)
and [1,193 sanitized phase records](parquet-plugin-p02-20260924/open-preview-stages.csv)
remove opaque identifiers and source content. Every accepted Job had one
matching Open or Preview WebView phase chain, Host dispatch, Worker execution
and cumulative control/bulk counter set; no trace truncation occurred.

| Operation and local phase | n | Median ms | Nearest-rank p95 ms |
| --- | ---: | ---: | ---: |
| Cold Open Host dispatch, including plugin startup | 1 | 552.059 | 552.059 |
| Cold Open Worker adapter execution | 1 | 1,669.971 | 1,669.971 |
| Cold Open WebView dispatch → terminal Job reading | 1 | 2,240 | 2,240 |
| Cold picker Open → AX-confirmed File | 1 | 4,102 | 4,102 |
| Warm Open Host dispatch | 20 | 1.428 | 1.861 |
| Warm Open Worker adapter execution | 20 | 1,561.638 | 1,572.033 |
| Warm Open WebView dispatch → terminal reading | 20 | 1,686 | 1,691 |
| Warm Open Latest → AX-confirmed File | 20 | 3,295.5 | 3,367 |
| First Preview Worker adapter execution | 1 | 10.585 | 10.585 |
| First Preview WebView dispatch → terminal reading | 1 | 37 | 37 |
| First Preview click → AX-confirmed 0–49 window | 1 | 2,287 | 2,287 |
| Preview paging Worker adapter execution | 21 | 7.889 | 9.578 |
| Preview paging WebView dispatch → terminal reading | 21 | 31 | 34 |
| Preview next-window click → AX-confirmed data | 20 | 2,303 | 3,068 |

The Preview UI sample count is one below the completed paging Job count: the
measurement assertion rejected the successfully loaded 1,000–1,049 label
because it had a thousands separator, then sampled the next successful page
turn. The missing UI duration is not silently treated as a fast result. The
single cold Open and first Preview have no useful p95 tail estimate. AX wall
time includes automation delivery and traversal of the wide Overview/Preview
accessibility trees. It cannot be assigned to React render or Worker work by
subtraction. Open/Preview state publication, first frame, associated
WebContent resources and cancellation feedback/drain remain P02 work.

## Native Parquet File publication and frame probe, 2026-09-24

The default development application passed `prisena:verify` with receipt
`68da2a529619ada2321e748fdad427b19c7ae574149f26984f8d277327279e38`.
One cold picker Open and 20 sequential warm `Open Latest` operations used the
same 96,000-row × 128-column fixture on the same M4 Pro/macOS 27.0 machine.
Each extra File Tab was closed before the next Open; the original File Session
remained live. The [raw UI timings](parquet-plugin-p02-20260924/open-render-ui-samples.json)
and [884 sanitized phase records](parquet-plugin-p02-20260924/open-render-stages.csv)
retain the observations without paths, SQL, data values or opaque identities.

| Phase or AX endpoint | n | Median ms | Nearest-rank p95 ms |
| --- | ---: | ---: | ---: |
| Cold Host dispatch, including plugin startup | 1 | 546.573 | 546.573 |
| Cold Worker adapter execution | 1 | 1,690.122 | 1,690.122 |
| Cold WebView dispatch → terminal Job reading | 1 | 2,387 | 2,387 |
| Cold File state publication → committed content | 1 | 25 | 25 |
| Cold File state publication → second visible frame callback | 1 | 49 | 49 |
| Cold picker Open → AX-confirmed File | 1 | 3,635 | 3,635 |
| Warm Worker adapter execution | 20 | 1,571.576 | 1,626.121 |
| Warm WebView dispatch → terminal Job reading | 20 | 1,685 | 1,689 |
| Warm File state publication → committed content | 20 | 7 | 8 |
| Warm File state publication → second visible frame callback | 20 | 73 | 79 |
| Warm Open Latest → AX-confirmed File | 20 | 3,274 | 3,353 |

All 21 Opens emitted `statePublish`, `renderCommit` and
`firstFrameOpportunity` under their existing Open attempt ID, with no
`renderProbeExpired` record. The Session ID was only a local lookup key and
was never labelled or exported as a Job ID. The File content commit is a real
React layout-effect observation; the second animation-frame callback marks a
visible frame opportunity, not a compositor pixel timestamp. The much longer
AX endpoint includes automation delivery and traversal of the wide Overview
tree, so subtracting these numbers does not establish pure accessibility or
paint cost. One cold sample provides no tail estimate. Preview publication
and frame timing, WebContent/resource peaks, scoped frame gaps and cancel
feedback/drain still need P02 evidence.

## Native Parquet Preview publication and frame probe, 2026-09-24

Changing `src/formats/frontend/parquet.ts` changed its source-bound frontend
profile SHA-256 from `09da72898b6b6766eaca89ff25cd8b3a16965cef1232e8ee3fbece08483512a8`
to `b2118a96a02c65f8e84e41c0c2c954ecf88d40ee86cdc5183b64047ef93e72ef`.
Both complete Parquet source declarations and the generated startup/registry
files were updated by `format-plugins:write`; `format-plugins:check` and the
native package verifier passed. The default application's exact receipt is
`f2e0484ed78a45f2eebfdd2cb086c44ae320da18cfbc42ca351d4e0eed385c8e`.

On the same wide fixture and M4 Pro/macOS 27.0 machine, WKWebView opened one
File and rendered its first 50-row Preview plus 20 successive 50-row windows.
All 21 `preview-1` through `preview-21` attempts joined their WebView Job
readings to `statePublish`, `renderCommit` and `firstFrameOpportunity` under
the exact same safe ID. None expired. The Preview reached rows 1,000–1,049
without creating another File or Run Tab. The
[raw UI timings](parquet-plugin-p02-20260924/preview-render-ui-samples.json)
and [464 sanitized phase records](parquet-plugin-p02-20260924/preview-render-stages.csv)
remove opaque identities and source content.

| Operation and local phase | n | Median ms | Nearest-rank p95 ms |
| --- | ---: | ---: | ---: |
| First Preview Worker adapter execution | 1 | 10.964 | 10.964 |
| First Preview WebView dispatch → terminal reading | 1 | 48 | 48 |
| First Preview publication → committed Tool content | 1 | 31 | 31 |
| First Preview publication → second visible frame callback | 1 | 52 | 52 |
| First Preview click → AX-confirmed data | 1 | 2,301 | 2,301 |
| Preview paging Worker adapter execution | 20 | 6.454 | 8.772 |
| Preview paging WebView dispatch → terminal reading | 20 | 31 | 34 |
| Preview paging publication → committed Tool content | 20 | 27 | 28 |
| Preview paging publication → second visible frame callback | 20 | 43 | 46 |
| Preview paging click → AX-confirmed data | 20 | 2,299.5 | 2,984 |

The one first Preview has no tail estimate. The frame callback shows a
visible opportunity after the real loaded Tool View committed; it does not
timestamp GPU presentation. AX wall observations include automation delivery
and traversal of a wide 64-column retained data grid. The remaining gap
cannot be assigned to AX or rendering by subtraction. P02 still needs scoped
frame-gap/interaction evidence, associated WebContent and sampled resource
peaks, cancellation feedback/drain, and a controlled diagnostic-overhead
comparison before it becomes a complete native performance baseline.

## Scoped WKWebView frame intervals, 2026-09-24

The default Parquet-only development app passed `prisena:verify` with receipt
`abd6155410ec8853e191a77ba5c95fda5910da619eec37b71a68f26e3eb15c98`.
The same wide fixture and M4 Pro/macOS 27.0 machine served two sequential
native processes of that exact binary: one performed a cold Open, 21 Preview
reads and 21 aggregate Queries; the other performed a cold Open and 20 warm
`Open Latest` operations. Splitting processes kept each bounded native trace
below its 2,048-record cap. Both exited normally. The
[raw UI timings](parquet-plugin-p02-20260924/frame-intervals-ui-samples.json)
and [1,934 sanitized stage records](parquet-plugin-p02-20260924/frame-intervals-stages.csv)
preserve the separate process ordinals without paths, SQL, data values or
opaque Job IDs.

All 64 Jobs advertised `requestAnimationFrame` and did **not** advertise the
`longtask` PerformanceObserver entry type in this WKWebView. All 64 produced a
valid `frameGapMax` observation; none reported `noFrames`, a hidden document
or trace truncation. Long Task absence is an API-support finding, not a claim
that no long JavaScript task ran.

| Warm operation | Valid Jobs | Median of each Job's largest frame gap | Nearest-rank p95 | Median callbacks per Job | Click → AX median |
| --- | ---: | ---: | ---: | ---: | ---: |
| Open Latest | 20 | 23.5 ms | 35 ms | 100 | 3,334 ms |
| Preview next 50 rows | 20 | 25 ms | 30 ms | 1 | 2,293.5 ms |
| Aggregate Query | 20 | 22.5 ms | 30 ms | 10 | 1,398.5 ms |

The two cold Opens had maximum callback intervals of 20 and 18 ms. Across
all 64 measured Jobs, the largest observed interval was 35 ms on this
fixture. A Preview Job often finished within one animation callback, so its
per-Job maximum has especially limited sampling resolution. The sampler ends
when a Job reaches terminal reading: it excludes result Fetch/decode, React
publication, subsequent frames, UI Tab switches and the AX traversal that
dominates the separate click-to-AX endpoint. These samples therefore support
only the narrow conclusion that no greater-than-35 ms callback gap was
observed *during these Jobs*. They do not prove smooth input feedback or
first painted pixels. P02 still needs associated WebContent and reliable
resource peaks, first-feedback/interaction timing, cancellation feedback and
drain, and a controlled opt-in instrumentation overhead comparison.

## Native Query loading feedback, 2026-09-24

The default Parquet-only development app passed `prisena:verify` with receipt
`e71768c03aa9d7c0894a464a03596f9273ea109604f6d708aae7c4e95d1fd4c4`.
On the same wide fixture and M4 Pro/macOS 27.0 machine, one File Session ran
21 sequential `COUNT(*)`/`SUM(c000)` Queries. Each new immutable Run was
confirmed and closed before the next Query. The
[raw UI timings](parquet-plugin-p02-20260924/query-feedback-ui-samples.json)
and [594 sanitized phase records](parquet-plugin-p02-20260924/query-feedback-stages.csv)
contain no source path, SQL text, data value or opaque Job identity.

All 21 attempts committed the real File-Tab loading page and reached a
visible second frame callback before their terminal Job reading, then
committed the final Run and reached its separate frame callback. No feedback
or result probe expired. The first loading status remains an actual
plugin-owned pending view with Host-owned cancellation; the probe measures
its React commit and frame opportunity, not a pixel capture.

| WebView-local phase or AX endpoint | n | Median ms | Nearest-rank p95 ms |
| --- | ---: | ---: | ---: |
| First Query → loading page commit | 1 | 7 | 7 |
| First Query → loading page frame opportunity | 1 | 41 | 41 |
| Warm Query → loading page commit | 20 | 3 | 4 |
| Warm Query → loading page frame opportunity | 20 | 34 | 38 |
| Warm Query → terminal Job reading | 20 | 164 | 166 |
| Warm Query → committed final Run | 20 | 179 | 183 |
| Warm Query → final Run frame opportunity | 20 | 202 | 207 |
| Warm Query click → AX-confirmed Run | 20 | 1,433 | 1,438 |

The loading frame preceded the final Run frame in every observed attempt;
this establishes a real opportunity for interim feedback on this fixture.
One cold/first Query has no meaningful tail estimate. AX time includes
automation delivery and traversal, and neither animation-frame callback is
an exact compositor presentation timestamp. Open and Preview first-feedback
timing, cancellation control-to-drain, associated WebContent and resource
peaks, and a controlled trace-overhead comparison remain P02 work.

## Native Open Latest and Preview loading feedback, 2026-09-24

The default Parquet-only development app passed `prisena:verify` with receipt
`f5c5cd4c2c33e10506dd736612e37b2c7e1c5e555dafc1eae47ec15fe15b193f`.
On the same wide fixture and M4 Pro/macOS 27.0 machine, a picker Open set up
one File Session, followed by 20 independent `Open Latest` operations and 21
Preview reads (the first 50-row window plus 20 page turns). Every extra File
Tab was closed before the next Open; the Preview reached rows 1,000–1,049.
The [raw UI timings](parquet-plugin-p02-20260924/open-preview-feedback-ui-samples.json)
and [1,472 sanitized phase records](parquet-plugin-p02-20260924/open-preview-feedback-stages.csv)
contain no source path, SQL, data value or opaque Job ID. No trace was
truncated. The native picker setup is excluded from the loading-feedback
statistics because its system sheet can cover the WebView.

| Local phase or AX endpoint | n | Median ms | Nearest-rank p95 ms |
| --- | ---: | ---: | ---: |
| Open Latest → loading page commit | 20 | 12 | 15 |
| Open Latest → loading page frame opportunity | 20 | 43.5 | 54 |
| Open Latest → terminal Job reading | 20 | 1,684 | 1,688 |
| Open Latest publication → final File frame opportunity | 20 | 71.5 | 74 |
| Open Latest click → AX-confirmed File | 20 | 3,333.5 | 3,358 |
| Preview → loading content commit | 21 | 20 | 23 |
| Preview → loading content superseded before frame | 21 | 40 | 42 |
| Preview → terminal Job reading | 21 | 30 | 33 |
| Preview publication → loaded Tool frame opportunity | 21 | 44 | 52 |
| Preview page-turn click → AX-confirmed data | 20 | 2,308.5 | 2,333 |

All 20 `Open Latest` attempts produced both loading feedback stages before
their Job completed and then reached a final File frame. The 21 Preview
attempts committed the plugin loading content, but **none** had a loading
frame before the result replaced it; all emitted the fixed
`feedbackSuperseded` disposition and then reached the loaded Preview frame.
This correctly describes a fast read, not a broken loading animation or a
claim that users saw a spinner. It also suggests a later UI optimization:
avoid spending render work on a loading state that cannot paint before a
quick Preview result. These are callback opportunities, not pixel timestamps;
the separate AX endpoint still includes automation and wide-grid traversal.
Cancellation feedback/drain, associated WebContent and resource peaks, and
controlled diagnostic overhead remain open P02 gates.

## Native Query cancellation control and drain, 2026-09-24

The default Parquet-only development app passed `prisena:verify` with receipt
`ce27f0583e9175a873c409f5d7bb2e92cf31f4aa8bf35dbd2437fbfb34de9633`.
On the same wide fixture and M4 Pro/macOS 27.0 machine, five read-only
three-table aggregate Queries reached the real Worker-running loading state
before the Host Cancel control was activated. Each control request was
accepted; each Job subsequently reached an actual canceled terminal state.
No canceled attempt published a Run. A later ordinary one-table count on the
same Session returned 96,000 in one captured result row while the Parquet
Worker remained ready. The [raw UI timings](parquet-plugin-p02-20260924/cancel-drain-ui-samples.json)
and [758 sanitized phase records](parquet-plugin-p02-20260924/cancel-drain-stages.csv)
exclude SQL, source paths, data values and opaque Job identities.

| Cancellation observation | n | Median ms | Nearest-rank p95 ms |
| --- | ---: | ---: | ---: |
| Native cancel transport round trip | 5 | 2 | 5 |
| Intent → accepted control disposition | 5 | 3 | 7 |
| Intent → terminal Query settlement/drain | 5 | 702 | 1,805 |
| Cancel click → AX-confirmed canceled state | 5 | 1,933 | 3,004 |

Control acknowledgement is deliberately not called completion. The drain
reading includes native polling cadence and safe result disposition as well
as Worker cancellation; it is not pure Worker teardown time. The five
queries had different time in compute before Cancel, so their p95 is an
investigation value with one-sample tail resolution, not a release target.
AX timing separately includes automation delivery and accessibility traversal.
The canceled UI state's own first visible frame, Open/Generate cancellation,
associated WebContent/resource peaks and controlled tracing overhead remain
P02 follow-ups.

## Native canceled-state first frame, 2026-09-24

The default Parquet-only development app passed `prisena:verify` with receipt
`f6944c21bdd5674e69053cf30aeab5da64a85dea65f31066f7e1e07604691d6c`.
Five read-only three-table aggregate Queries reached Worker-running status on
the same wide fixture and M4 Pro/macOS 27.0 machine before the Host Cancel
control was activated. Every attempt committed the Query loading page's
cancel-requested state, reached a second visible frame callback, received
control acknowledgement and then reached canceled terminal settlement. None
published a Run. A subsequent one-table count on the same Session returned
96,000 in one captured row with the Worker ready. The
[raw UI timings](parquet-plugin-p02-20260924/cancel-feedback-ui-samples.json)
and [744 sanitized phase records](parquet-plugin-p02-20260924/cancel-feedback-stages.csv)
retain no source paths, SQL text, values or opaque Job IDs.

| WebView-local cancel phase or AX endpoint | n | Median ms | Nearest-rank p95 ms |
| --- | ---: | ---: | ---: |
| Cancel intent → canceled-state React commit | 5 | 2 | 2 |
| Cancel intent → canceled-state frame opportunity | 5 | 17 | 25 |
| Cancel intent → accepted control disposition | 5 | 3 | 4 |
| Cancel intent → terminal Query drain | 5 | 644 | 1,583 |
| Cancel click → AX-confirmed canceled state | 5 | 1,862 | 2,786 |

The prompt acknowledgment and canceled-state frame both preceded actual
drain in all five attempts. They are separate guarantees: the user can read
that cancellation is underway while the Worker finishes stopping. The frame
callback is not a pixel timestamp, and AX time includes automation and tree
traversal. The sample sizes and variable pre-cancel compute time do not set a
release latency budget. Open/Generate cancellation, associated WebContent
and resource peaks, and controlled tracing overhead remain P02 work.

## Host, WebContent and Parquet Worker resources, 2026-09-24

The exact default native app was the already verified receipt
`f6944c21bdd5674e69053cf30aeab5da64a85dea65f31066f7e1e07604691d6c`
on Mac16,8 (M4 Pro, 24 GiB) with macOS 27.0 build 26A428 and the fixed wide
fixture. Before launch, 21 WebKit WebContent processes existed; this app
launch produced exactly one new WebContent PID (78669) beside its Host PID
(78659). Opening the first Parquet file started Worker PID 79499 as a direct
Host child. Normal Quit ended all three, and the set of new WebContent PIDs
relative to the pre-launch inventory returned to empty. macOS gives this XPC
WebContent process PPID 1, so the unique create/reap lifecycle is the
attribution evidence; no explicit OS ownership token was available without
root `launchctl procinfo`.

One local 96,000-row × 128-column file was opened, previewed, then opened as
12 independent File Sessions/Tabs in the shared Parquet Worker. A full-width
read-only Query drained 96,000 output rows while retaining 500 result rows
and 64 of 96 Arrow batches; two File↔Run switch pairs followed. The
[stage footprint observations](parquet-plugin-p02-20260924/resource-baseline.json)
come from macOS `footprint --noCategories --format bytes` after each phase.
The [150 role-labelled RSS/CPU samples](parquet-plugin-p02-20260924/resource-query-samples.csv)
span 17.1 seconds around the full-width Query and Tab switches at an intended
100 ms cadence. They contain no source paths or raw process command lines.

| Stage | Host current / lifetime peak | WebContent current / lifetime peak | Worker current / lifetime peak |
| --- | ---: | ---: | ---: |
| Welcome, before plugin use | 40.3 / 47.5 MiB | 96.0 / 189.8 MiB | — |
| First wide File open | 47.6 / 49.8 MiB | 219.1 / 274.0 MiB | 58.0 / 58.1 MiB |
| First bounded Preview | 48.6 / 49.8 MiB | 271.4 / 373.8 MiB | 59.4 / 59.5 MiB |
| Seven File Tabs | 48.9 / 50.3 MiB | 306.4 / 373.8 MiB | 297.7 / 297.8 MiB |
| Twelve File Tabs | 49.3 / 50.7 MiB | 289.2 / 414.1 MiB | 497.0 / 497.1 MiB |
| Full-width Run and switches | 54.4 / 56.0 MiB | 220.5 / 414.1 MiB | 515.0 / 651.0 MiB |

From the first to twelfth wide Session, Worker current physical footprint
rose by an average of about 39.9 MiB per additional Session. That is one
fixture-specific scaling observation, not a generic per-file charge or proof
of a leak. The Worker's 651.0 MiB lifetime peak includes the full Query; the
WebContent and Host peaks were 414.1 and 56.0 MiB. These per-process peaks
need not coincide, so their sum is **not** a measured application peak.
During the 150-sample interval, `ps` reported maximum CPU percentages of
97.9% Worker, 65.2% WebContent and 13.6% Host; maximum RSS was 539.5,
346.8 and 129.4 MiB respectively. `ps` CPU is an interval/reporting value,
and RSS differs from physical footprint under macOS sharing and compression.
This establishes process attribution and a meaningful candidate resource
baseline, while a release budget and controlled tracing overhead remain
unagreed P02 gates.

## Same-binary diagnostic opt-in comparison, 2026-09-24

Four independent native lifetimes used the exact default app receipt
`f6944c21bdd5674e69053cf30aeab5da64a85dea65f31066f7e1e07604691d6c`
and the same Host executable SHA-256
`13d3f6e04013f919d5d9f50c9e73ef33de1f73b3312543f35595346a12554841`.
They alternated trace enabled/disabled in A1/B1/B2/A2 order. Each lifetime
opened the same local wide fixture into one File Session, ran one aggregate
Query warm-up, then ran the same read-only count/sum Query 20 times, closing
each newly completed Run before the next. No settings, plugin selection or SQL
were edited between lifetimes; the same saved window geometry was reused. The
[80 raw paired UI observations](parquet-plugin-p02-20260924/trace-overhead-ui-samples.json)
record both the app's displayed `QueryResult.durationMs` and the separate
Computer Use click-to-AX endpoint. The two traced lifetimes emitted 592 and
590 bounded diagnostic records with no truncation; the two untraced lifetimes
emitted **zero** diagnostic records.

| Lifetime | Trace | Warm Queries | App Query duration median / p95 | Click→AX median / p95 |
| --- | --- | ---: | ---: | ---: |
| A1 | on | 20 | 164 / 169 ms | 1,430 / 1,454 ms |
| B1 | off | 20 | 164 / 167 ms | 1,417.5 / 1,434 ms |
| B2 | off | 20 | 165 / 167 ms | 1,419.5 / 1,436 ms |
| A2 | on | 20 | 164 / 169 ms | 1,430 / 1,438 ms |
| Pooled A | on | 40 | 164 / 169 ms | 1,430 / 1,443 ms |
| Pooled B | off | 40 | 164 / 167 ms | 1,418.5 / 1,436 ms |

The internal Query duration stops at terminal Job observation, before result
Fetch, JSON/plugin decode, acknowledgement and React publication. Its median
was unchanged at the displayed 1 ms resolution; traced p95 was 2 ms higher
in this experiment. The traced click-to-AX median was 11.5 ms higher, about
0.8% of that endpoint, but the endpoint includes automation delivery and
accessibility traversal. Two process lifetimes per mode do not isolate a
causal 11.5 ms trace cost or bound memory overhead. The comparison rules out
an obvious large warm Query regression on this fixture and confirms that the
off-by-default mode emitted no diagnostic records. It cannot prove zero
overhead, generalize to cold Open/Generate or establish a release SLA.

Together with the dated cold/warm Open, bounded Preview, full-width Query,
feedback, cancellation and process-resource observations above, this is a
reproducible local P02 diagnostic baseline before P03 changes frontend state
ownership. A numerical release regression budget, broader dual-plugin
execution and distribution remain separate acceptance work.

## Exact Worker epoch in bounded records, 2026-09-24

The default native app passed `prisena:verify` with receipt
`d6e413f57c96a47c255da882a66b8f48157eef43710a67636f5ba46a569e2d56`.
On the fixed wide fixture, a cold Open created the first Session; `Open
Latest` created a second one; standalone data Preview and a completed count
Query used the retained producer. The
[142 sanitized records](parquet-plugin-p02-20260924/epoch-correlation-stages.csv)
replace the opaque epoch with one local ordinal, while the
[report envelope](parquet-plugin-p02-20260924/epoch-correlation.json)
binds the sample to the exact application receipt and fixture hash.

Early cold/Open-Latest Job readings have no epoch field because their
selected Worker is not yet attached to that Open result. All File-publication
readings carried the one observed attached epoch. Every WebView data Preview
record (15/15) and Query record (16/16) carried that same epoch, with no
trace truncation. Normal Quit reaped the app. A focused probe test separately
unmounts an old owner/epoch while a new one is pending; the old probe expires
and cannot publish a frame under the new epoch. This field is diagnostic
correlation only; native source, Session and Worker epoch admission remains
the authority.
