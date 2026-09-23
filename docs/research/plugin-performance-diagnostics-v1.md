# Plugin performance diagnostics V1: WebView and native Host slices

**Status:** P02 implementation slices, 2026-09-24. This is a safe, opt-in
WebView Query, native Host and Worker timing contract. It is not the P02 native
baseline or a release performance acceptance report. Track the complete task in
[#425](https://github.com/prisena/prisena/issues/425) and the
[execution plan](../PARQUET_PLUGIN_INTERFACE_AND_PERFORMANCE_PLAN.md).

## Record contract

`src/api/pluginPerformance.ts` retains at most 2,048 records in one realm.
Collection is off by default and disabling it clears the records. A record
contains only the fixed schema version, realm, operation, stage, bounded local
duration, optional provider/attempt/Job identities, byte/call counts, outcome
and fixed safe code. Unknown fields, unsafe identifiers, source paths, SQL,
data values and raw exceptions are not admitted. The log copies and freezes
accepted fields so its caller cannot rewrite an earlier observation. A dropped
counter exposes ring-buffer truncation.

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

The native Host additionally emits `nativeDispatch` for Query admission,
`nativePoll` for the final poll path after credential resolution,
`nativeFetch` for the complete Host fetch/reassembly/validation path, and
`nativeCancel` for cancellation. These are local Host command durations and
are not pure Worker compute or pure gRPC transfer durations. `nativeFetch`
records the admitted private result's byte count; this is payload size, not
HTTP/2 wire bytes. Native records include a validated public Job handle when
one is available.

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
diagnostic fields ride in `SubmissionSnapshot` but do not change Job state,
publication, authority or the frontend's public Job reading. The Host logs
each terminal Worker stage once under the same explicit trace mode, after
validating its public Job correlation. `workerFinalize` also reports the
private result payload byte count. Neither stage is a pure DataFusion engine
time or a count of protobuf/HTTP2 wire bytes. Adapter panic or lost process
may leave Worker timing unavailable; it is not reported as zero.

The actual `runQuery` path passes a context only when the local log was
explicitly enabled. Without a context, the stage helper neither samples the
clock nor retains a record. Existing `QueryResult.durationMs` still stops
before Fetch/decode/ack; it has not been redefined as end-to-end latency.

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

The next P02 work must obtain repeated native samples with exact build/fixture
identity. It must separately identify the associated
WebContent process, frame/interaction measurements and instrumentation
overhead. The current record does not claim any of those missing measurements.
