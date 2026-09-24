# P02 local Parquet plugin diagnostics acceptance, 2026-09-24

**Status:** The default, statically compiled Parquet development application
has a reproducible local baseline for [#425](https://github.com/prisena/prisena/issues/425).
This is the P03 pre-migration reference, not a release SLA or distribution
acceptance. The individual receipts and raw observations are preserved in
[diagnostics V1](plugin-performance-diagnostics-v1.md); measurements from
different builds are never pooled into a before/after speedup claim.

## Fixed product and capture boundary

The tested product selects one complete `parquet` plugin with Open, metadata
and data Preview, Query and Parquet Generate. One app-scoped RPC Worker serves
multiple independent Sessions; no application-wide task permit or automatic
Job replay was introduced. The main native fixture is the 41,606,740-byte,
96,000-row × 128-column Parquet file with SHA-256
`1ced461f2907b90d12eafdeb290399ff4ad8c73b5834638851e72f209044b05e`.
The earlier 6,000-row fixture and its functional readback remain in the
[#410 report](parquet-plugin-native-acceptance-20260923.md).

The machine was Mac16,8, Apple M4 Pro, 24 GiB RAM, macOS 27.0 build 26A428.
The first wide-fixture capture recorded a 1200 × 768 native window with
system appearance; later runs reused the saved window geometry but did not
independently timestamp or capture every pixel. A read-only local settings
snapshot at this acceptance had schema V5, document revision 40, no
`workerJobs` overrides (source defaults therefore apply) and
`parquetPushdownFilters: true`. This work made no settings or credential changes for
the performance trials. The source code, build profile and fixture identity
for each phase are bound by its dated application receipt. All measurements
are development-profile native builds; release-profile and signing gates are
later work.

## Acceptance evidence

| Requirement | Verified evidence |
| --- | --- |
| Safe, bounded, opt-in records | WebView, Host and Worker producers use a fixed allowlist, 2,048-record process cap and explicit startup opt-in. Secret/path/SQL/value sentinels and invalid epoch IDs are rejected by frontend and native tests. Untraced B1/B2 lifetimes emitted zero records. [Contract and raw evidence](plugin-performance-diagnostics-v1.md). |
| One real Operation/Job across realms | Open, Preview and Query observations carry safe attempt/Job IDs; attached Session operations also carry the exact Worker epoch. Cold Open omits unknown epoch until Session attachment. Process-local monotonic durations are not subtracted across realms. [Epoch sample](parquet-plugin-p02-20260924/epoch-correlation.json). |
| Segmented native latency and bytes | Host admission/dispatch, Worker execution/finalization, actual cumulative control/bulk socket bytes, Host fetch/reassembly, Tauri result bridge, bounded JSON/plugin decoding, state publication and committed content/frame opportunities are recorded. Socket totals are process/lane counters, not per-Job bytes under overlap. [Phase report](plugin-performance-diagnostics-v1.md). |
| First feedback and cancellation | Query and Open Latest loading content reached an observed frame before terminal work. Fast local Preview loading states were superseded before a frame, then data content framed. Five long read-only Queries separated accepted Cancel control from terminal drain and displayed a canceled-state frame; no canceled Run published. A later count returned 96,000 on the same Session. [Feedback and cancel sections](plugin-performance-diagnostics-v1.md#native-canceled-state-first-frame-2026-09-24). |
| Native frame API and resources | WKWebView advertised animation frames but no Long Task entry type. All 64 scoped Job samples had valid callback intervals; none exceeded 35 ms during those Jobs. One uniquely created/reaped WebContent was attributed to the app; with 12 File Tabs and a full-width Run, Host/WebContent/Worker lifetime physical peaks were 56.0/414.1/651.0 MiB. [Resource sample](parquet-plugin-p02-20260924/resource-baseline.json). |
| Instrumentation overhead | Same executable, fixture, SQL and one warm-up per lifetime in A/B/B/A order; 20 warm Queries each. Internal pre-fetch Query median was 164 ms with trace on and off. The traced click-to-AX median was 11.5 ms higher, which cannot be causally assigned to diagnostics because AX traversal and automation are included. [80 raw pairs](parquet-plugin-p02-20260924/trace-overhead-ui-samples.json). |
| Publication, isolation and cleanup | Existing immutable Run, producer binding, explicit retry and per-plugin capacity tests remained green. An old-owner probe expires without publishing under a new epoch; normal Quit reaped Host, WebContent and Worker. No successful Run was created by five canceled Queries. |

The first P02 traced wide-fixture run obtained five independent cold picker
Opens (median 4,003 ms; nearest-rank p95 4,596 ms), 20 warm Opens and 20
warm aggregate Queries. Later receipts added 20 warm observations for File
publication, Preview paging and Query final frames, plus the 12-Tab/full-width
resource workload. The app's `QueryResult.durationMs` stops before Fetch,
decode and React commit; Computer Use click-to-AX numbers include input
delivery and accessibility traversal. A second animation-frame callback is a
paint opportunity, not a pixel or compositor timestamp. At n=20, nearest-rank
p95 is the second largest observation; neither it nor five cancellation
samples is a release tail guarantee.

The final epoch-qualified candidate passed 1,979 frontend tests, typecheck,
production build, locked native Rust diagnostic tests, rustfmt, Clippy with
warnings denied, the default native app build and `prisena:verify`, plus a
real WKWebView Open/Preview/Query/normal-Quit check. Related GitHub Actions
jobs could not start because of the repository billing/spending limit; they
are not counted as passing CI. The local native evidence is the gate used for
this P02 handoff.

## P03 and later boundaries

P03 may now change frontend Session/Tab ownership against this retained
baseline, comparing the same fixture, product selection, build profile and
operation definitions rather than mixing dated receipts. P06 will prove two
genuinely independent Parquet implementations executing at once. P07/P08
must agree a numerical regression budget before accepting an optimization;
the earlier investigation triggers are not release SLAs. P09 retains
multi-owner/Editor Window, release-profile, light/dark/reduced-motion, crash,
distribution and final native acceptance. Dynamic plugin installation and
frontend process isolation remain separate design decisions.
