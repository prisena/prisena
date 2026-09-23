# Plugin performance diagnostics V1: WebView Query slice

**Status:** P02 implementation slice, 2026-09-23. This is a safe, opt-in
WebView timing contract and Query-path probe. It is not the P02 native baseline
or a release performance acceptance report. Track the complete task in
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
labels. Only the WebView produces events in this slice. All `durationMs`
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

The actual `runQuery` path passes a context only when the local log was
explicitly enabled. Without a context, the stage helper neither samples the
clock nor retains a record. Existing `QueryResult.durationMs` still stops
before Fetch/decode/ack; it has not been redefined as end-to-end latency.

## Verification and next slice

Focused tests exercise a complete fake Job lifecycle and unchanged
Fetch/decode/ack/discard outcomes. They verify the stage sequence, actual
private-byte count, buffer eviction, disable/clear, fixed failure code and
absence of sentinel SQL/path/error text. The P02a candidate passed 1,961
Bun tests, frontend typecheck and the production build. The main JS asset
increased from approximately 1,764.64 kB to 1,769.16 kB before gzip; this
is an artifact observation, not a measured latency or memory change.

The next P02 PR connects an explicit native developer opt-in and safe export,
records Host/Worker timings and actual RPC bytes, then obtains repeated native
samples with exact build/fixture identity. It must separately identify the
associated WebContent process, frame/interaction measurements and instrumentation
overhead. The current record does not claim any of those missing measurements.
