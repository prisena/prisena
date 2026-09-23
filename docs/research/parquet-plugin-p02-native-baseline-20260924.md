# Parquet P02 native baseline checkpoint, 2026-09-24

This is a **partial** native baseline for [#425](https://github.com/prisena/prisena/issues/425), captured before the P03 frontend-runtime migration. It validates the new opt-in Worker, Host, WebView and socket diagnostics against a real Parquet application. It does **not** close P02 or establish a release performance budget: paint/frame delay, associated WebContent resources, true peak footprint, and several Open/Preview phases still need direct measurement.

## Fixed candidate and method

The application was the default Parquet-only development build from source `61af39d` (same source tree as merged `b5b1e69`, PR #429), built and verified through the Application Build Plan for `macos-aarch64`. The application receipt is `2e37bf43a7e9d826a0efe5153b1980a5e357217c93a32c226303cf4a194b48c6`. The selected configuration was `build-configs/default.json`: one complete `parquet` plugin, Query and Parquet Generate. The machine was Mac16,8, Apple M4 Pro (12 CPU cores), 24 GiB RAM, macOS 27.0 build 26A428. The native window was 1200 × 768 with system appearance (dark during the captured interaction). No application-wide task permit was added.

The local wide fixture has 96,000 rows, 128 `Int32` columns and 41,606,740 bytes. Its SHA-256 is `1ced461f2907b90d12eafdeb290399ff4ad8c73b5834638851e72f209044b05e`; [the earlier acceptance report](parquet-plugin-native-acceptance-20260923.md) records its generation and independent count/sum validation. `Open Latest` created a fresh Session and File Tab; each sampled extra Tab was closed before the next Open. Query used `COUNT(*)` and `SUM(c000)`, produced one immutable Run, and closed that new Run before the next sample. The full-width `SELECT *` Run was measured separately. All operations were local and sequential.

Two native launches used the **same binary**: one with `PRISENA_TRACE_PLUGIN_PERF=1`, one without. Four additional traced process starts gave five independent traced cold Opens in total. The traced run had 34 Open Jobs, one Preview Job, 21 aggregate Query Jobs and one full-width Query Job across those process starts. A diagnostic record contains no path, SQL, data value or raw error. [Sanitized UI samples](parquet-plugin-p02-20260924/ui-samples.json) and [all 1,092 sanitized stage records](parquet-plugin-p02-20260924/native-stages.csv) retain the raw observations; the latter replace opaque Job/attempt IDs with local ordinals and remove plugin IDs. All native trace records matched the allowlisted schema. The original machine log stayed in a mode-0700 temporary directory and was not committed.

## User-visible observations

The wall-clock endpoint is a Computer Use click through the first accessibility state showing a usable File or completed Run. It includes automation delivery and AX traversal, so it is **not** an application-only render duration. Median and nearest-rank p95 are in milliseconds. At n=20, p95 is the second-largest sample; at n=5, it is the maximum.

| Scenario | Trace mode | n | Median | p95 | Range |
| --- | --- | ---: | ---: | ---: | ---: |
| Cold picker Open → usable File | on | 5 | 4,003 | 4,596 | 3,991–4,596 |
| Warm Open Latest → usable File | on | 20 | 2,964 | 3,065 | 2,887–3,068 |
| Warm aggregate Run → completed Run | on | 20 | 1,450.5 | 1,481 | 1,392–1,482 |
| Cold picker Open → usable File | off | 1 | 4,097 | 4,097 | 4,097 |
| Warm Open Latest → usable File | off | 20 | 3,313 | 3,347 | 3,244–3,381 |
| Warm aggregate Run → completed Run | off | 20 | 1,400 | 1,452 | 1,370–1,454 |

The first traced 50-row Preview took 2,315 ms by the same AX endpoint (n=1). The full-width Query drained 96,000 rows while retaining 500 result rows and 64 of 96 Arrow batches; its Run displayed 1.40 s of engine/Job duration and took 3,313 ms click-to-AX (n=1). With 12 Tabs open, the wide retained result scrolled to different visible rows in 2,096 ms click/scroll-to-AX (n=1); alternating one-row and wide Run Tab switches were approximately 2.4–2.6 s and 1.8–1.9 s by AX in five pairs. These Tab/scroll numbers are investigation leads, not UI-thread latency or a regression verdict.

Turning diagnostics off did not move both scenarios in the same direction: the untraced warm Open median was **349 ms higher**, while the untraced aggregate Query median was **50.5 ms lower**. Different process/cache/Tab/UI states and AX traversal prevent attributing either difference to instrumentation. This is an overhead *sanity check*, not a quantified trace-overhead bound. A controlled within-process toggle or native signpost/profiler run is still needed.

## Correlated phase observations

For the 21 traced aggregate Query Jobs, matching `jobId` joins observations without subtracting clocks from different processes. Each entry below is a local duration or round trip, not an additive decomposition of the click-to-AX wall time.

| Stage | n | Median ms | p95 ms | What it includes |
| --- | ---: | ---: | ---: | --- |
| Worker adapter `workerExecute` | 21 | 39.828 | 51.489 | Read/execute/private-result preparation |
| Worker `workerFinalize` | 21 | 0.452 | 0.531 | Result validation/publication bookkeeping |
| Host `nativeDispatch` | 21 | 1.731 | 2.388 | Query admission command |
| Host `nativeFetch` | 21 | 3.876 | 4.792 | Host fetch/reassembly/validation, not pure RPC |
| WebView `firstJobReading` | 21 | 12 | 14 | Dispatch to first native reading, not first painted feedback |
| WebView `terminalObserved` | 21 | 165 | 168 | Dispatch to terminal reading, including 150 ms polling cadence |
| WebView `resultBridge` | 21 | 8 | 10 | Request through returned result envelope |
| WebView `jsonDecode` | 21 | 0 | 1 | Rounded local timer; zero is not proof of no work |
| WebView `pluginDecode` | 21 | 0 | 1 | Plugin normalization under the same timer |
| WebView `ack` | 21 | 2 | 3 | Claimed-result acknowledgement |

The 34 Open Jobs had a Worker `workerExecute` median of 1,573.076 ms and p95 of 1,687.225 ms; the single Preview Job was about 12.565 ms at that stage. The five cold Open Worker executions were about 1.68 s each. This makes Open execution a real part of the 4.0–4.6 s cold wall observation, while the remaining time is not yet allocated to Host admission, process startup, WebView publication/render and AX overhead. The aggregate Query's roughly 40 ms Worker stage likewise does not explain a 1.45 s click-to-AX endpoint.

The Host recorded one control/bulk byte-counter set for each of the 57 Jobs. At the end of the first traced process lifetime (53 Jobs), the cumulative counters were control read/write 433,960/237,642 bytes and bulk read/write 4,215,138/91,267 bytes. These are actual user-space inherited-socket bytes, including handshake and all Jobs on the shared plugin process; they are **not** per-Job payload sizes or pure gRPC transfer time. The byte counters reset on each of the four later cold process starts.

One point sample after repeated work showed Host/Worker RSS around 123,424/67,168 KiB. A separate 120-sample resource attempt around the full Run returned Host 100,048–100,064 KiB and Worker 54,144 KiB, with no credible compute peak; sampling and macOS memory compression make it unsuitable as a peak measurement. The associated WebContent process could not be identified reliably among system WebKit processes from the available process listing, so no WebContent or total footprint is claimed.

## P02 work still required

The current WebView trace stops after decode/ack and records neither reducer publication nor a committed/painted usable Run. Open and Preview have Worker/socket records but no full WebView/Host phase chain. The current `firstJobReading` is before paint. WKWebView long-task API availability and animation-frame intervals have not been checked; absence of a record is not a zero-delay result. Cancellation control is instrumented, but user feedback and drain are not separated by a native timing sample. A supported profiler or scoped render probe must measure these phases, identify associated WebContent, and capture meaningful resource peaks before P02 closes or P03 uses this as a complete regression baseline. The old [#410 responsiveness observations](parquet-plugin-native-acceptance-20260923.md) remain historical comparisons, not substitutes for these missing measures.

GitHub Actions for related PRs did not start because of the repository's billing/spending limit; the locally locked Rust/frontend/host-graph/build/verify gates reported in PR #429 and this exact receipt establish the local candidate, but do not turn the absent CI jobs into passes.
