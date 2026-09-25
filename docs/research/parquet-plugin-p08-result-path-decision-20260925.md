# P08 Query result path: measured deferral, 2026-09-25

**Decision:** P08 is **deferred**. The plan allows this outcome: P08 exists
only if P02/P06/P07 measurements show material result transfer/decode cost.
The measurements below show no such cost at the configured Parquet result
capacity, so no Arrow IPC, binary bridge, background decoding or
partitioning change is made. This is a documented optimization decision. It
is not an unperformed acceptance test.

P09's native matrix still has to capture one stage that was not measured
here: the WKWebView side of the result bridge at capacity. If that stage is
material, reopen P08 with the evidence.

## The effective capacity is 2 MiB

Every Parquet operation declares a 2 MiB maximum response, and the Worker
runtime enforces it before the Settings value `resultPayloadMib` (default
8 MiB). Under the default policy, a Query result of about 2.27 MB fails with
`resultTooLarge`, while one of 2,096,413 bytes succeeds. The near-capacity
case is therefore 2 MiB. The mismatch with the Settings range, and the
rejection of every Parquet Job when `resultPayloadMib` is set to 1, are filed
for triage as [#498](https://github.com/prisena/prisena/issues/498). Nothing
here changes that behavior.

## Evidence

**Existing native P02 samples.** These come from the 96,000-row × 128-column
full-width Query (n=1). It had a 623,698-byte private result: 500 retained
rows and 64 of 96 batch summaries. Each duration is from its own realm's
clock ([raw records](parquet-plugin-p02-20260924/native-stages.csv),
Query job 44).

| Stage | ms |
| --- | ---: |
| Worker finalization | 1.4 |
| Host fetch/reassembly/validation | 19.2 |
| WebView result bridge round trip (includes the Host fetch) | 37 |
| WebView JSON parse | 3 |
| Plugin decode | 1 |
| Acknowledgement | 3 |
| WebView Query start → terminal Job reading | 1,397 |

The result path was about 44 ms against about 1.4 s of execution and Job
observation. For the 21 aggregate Queries, the whole result path was about
10 ms, while the WebView's 150 ms Job-poll cadence alone exceeds it.

**New near-capacity samples.** These use one warm-up plus 20 pooled samples,
at release profile, on an Apple M4 Pro with macOS 27.0 and rustc 1.94.0.

- **Harness:** the ignored
  `measure_near_capacity_query_result_path` test drives the real Worker
  runtime and Host gRPC control/bulk lanes over local sockets, without the
  Tauri bridge.
- **Query:** it cross-joins the Region fixture four ways, yielding 500
  retained rows of four 880-character cells. The resulting private payload is
  2,096,3xx–2,096,5xx bytes, 99.97% of the cap. 280,536 bytes of it (13%) is
  plan evidence.
- **Raw data:** [native samples](parquet-plugin-p08-20260925/native-result-path-samples.txt).

| Native stage (n=20) | Median ms | p95 ms |
| --- | ---: | ---: |
| Worker adapter execution, including result encoding | 8.230 | 8.410 |
| Worker finalization/validation | 5.574 | 5.636 |
| Host fetch/reassembly/validation | 21.995 | 22.443 |
| Host acknowledgement | 0.258 | 0.294 |

The same payload was then decoded exactly as the WebView does after the
bridge returns its JSON string:

- `JSON.parse`;
- the default plugin's private decoder;
- Run-page admission.

This ran under Bun 1.4.0, which uses JavaScriptCore, the engine family
WKWebView uses. It is a proxy, not a WKWebView measurement
([samples](parquet-plugin-p08-20260925/frontend-decode-samples.txt)).

| Frontend stage (n=20) | Median ms | p95 ms |
| --- | ---: | ---: |
| JSON parse | 0.751 | 0.828 |
| Plugin decode | 0.221 | 0.951 |
| Page admission | 0.005 | 0.029 |
| Total, warm | 0.994 | 1.788 |

The first, cold decode took 9.6 ms.

## Why the cost is not material

At capacity, the measured Worker, Host and frontend stages total about 30 ms.
That is below the fixed 150 ms Job-poll cadence every Query already pays, and
well below the P02 full-width Query's execution time.

The WKWebView side of the bridge is the one unmeasured stage. Scaling P02's
bridge share linearly to 2 MiB (37 − 19 ms at 624 KB) suggests tens of
milliseconds. That is an extrapolation, not a measurement.

If a later native measurement does show material cost, the first candidate is
the 13% of each payload that is plan evidence, currently decoded with every
Run. Deferring non-visible evidence is cheaper than changing the transport.

## Reproduce

```sh
PRISENA_P08_CELL_CHARACTERS=880 PRISENA_P08_SAMPLES=20 \
  PRISENA_P08_PAYLOAD=/tmp/p08-payload.json \
  cargo test --locked --release -p prisena-default-worker --no-default-features \
  --features format-parquet,query,generate-parquet --test parquet_worker \
  measure_near_capacity -- --ignored --nocapture
bun run scripts/measure-query-result-decode.ts /tmp/p08-payload.json 20
```

The synthetic payload contains only repeated letters and fixture identity. It
is not committed.

## Follow-up: the 8 MiB capacity after #498, 2026-09-25

[#498](https://github.com/prisena/prisena/issues/498) made `resultPayloadMib`
govern Query results, as ADR-0142 intended:

- Query operations now declare the 64 MiB contract ceiling.
- Each Job's allowance is the smaller of its declaration and its frozen
  setting.

The default near-capacity case is therefore 8 MiB, not 2 MiB. The same harness
ran again on the same machine at release profile, with 3,930-character cells
and one warm-up plus 20 pooled samples. The private payload was
8,381,376–8,381,661 bytes, 99.9% of the cap
([native samples](parquet-plugin-p08-20260925/native-result-path-samples-8mib.txt),
[frontend samples](parquet-plugin-p08-20260925/frontend-decode-samples-8mib.txt)).

| Native stage (n=20) | Median ms | p95 ms |
| --- | ---: | ---: |
| Worker adapter execution, including result encoding | 8.380 | 9.132 |
| Worker finalization/validation | 15.474 | 16.010 |
| Host fetch/reassembly/validation | 53.185 | 57.181 |
| Host acknowledgement | 0.168 | 0.190 |

| Frontend stage, Bun proxy (n=20) | Median ms | p95 ms |
| --- | ---: | ---: |
| JSON parse | 1.671 | 3.067 |
| Plugin decode | 0.284 | 0.412 |
| Page admission | 0.011 | 0.022 |
| Total, warm | 1.955 | 3.586 |

The first, cold decode took 7.4 ms. The harness's submit-to-terminal time
stayed at about 255 ms for both payload sizes. It reflects the harness's own
polling, not payload size.

**Conclusion.** The measured stages total about 79 ms median. That is still
below the fixed 150 ms Job-poll cadence, so P08 stays deferred on measured
evidence.

**The bridge is the open question.** The WKWebView bridge share scales with
size, and scaling P02's share linearly (18 ms at 624 KB) suggests about 240 ms
at 8 MiB. If a native measurement confirms that, it is material. This is an
extrapolation, not a measurement. P09's native matrix must measure the bridge
at the configured capacity.

**What to reopen with.** At this size, plan evidence is only about 3% of the
payload; the retained rows dominate. The earlier first candidate, deferring
plan evidence, therefore no longer applies at capacity. If P08 reopens, the
bridge transport of the rows is the target.

## Native 8 MiB follow-up, 2026-09-26

The [P09 local native report](parquet-plugin-p09-native-acceptance-20260926.md)
measured one warm-up plus 20 real WKWebView Queries at 8,381,358–8,381,666
private-result bytes. `resultBridge`, which includes Host fetch and the Tauri
return path, had a 63 ms median and 67 ms p95. Host fetch alone had a 45.9 ms
median; the paired difference was 16.4 ms median, but includes command and
JavaScript overhead and is not a pure bridge measurement. The earlier 240 ms
bridge-only linear extrapolation was therefore not confirmed. P08 stays
deferred; any new optimization needs a measured bottleneck and agreed budget.
