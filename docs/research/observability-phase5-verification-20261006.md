# Phase5 verification (2026-10-06)

[PR #604](https://github.com/prisena/prisena/pull/604) implements phase5 on
repaired #602/#603. The current measured clean source is
`e2ae3f2d984be999b8d975c856b6085130b4699d`, after the Lead review fixed the Worker
send path that lost warm Recording records ([below](#lead-review-recording-loss-fix-and-re-measurement)).
The sections after it record the first measurement at
`6ad9125b4ff66d994dc114e9a33185f3da2d1280`, unchanged. Native GUI acceptance remains
pending. This record covers completed analysis tools and actual non-GUI experiments.
It makes no performance SLA, causal-overhead, CPU or zero-total-Off-cost claim.

## Lead review: Recording loss fix and re-measurement

The first measurement's two warm Recording runs lost 2 and 4 records. The Lead
review reproduced the loss with the release baseline harness under full CPU load,
traced it to the Worker's producer send path and fixed it in #603 (`b5947c95`):
Job and Query threads had taken the send and socket mutexes with `try_lock`, which
the diagnostic thread holds every 10 ms, so a collision dropped a whole packet. Every
record is now enqueued without a lock, the diagnostic thread alone sends, and a
batch refused by a full peer buffer or the packet budget waits for the next turn.
The defect, its test-first proof and the semantics are recorded in the
[phase4 follow-up](observability-phase4-verification-20261006.md#phase5-warm-recording-loss-follow-up-lead-review-2026-10-06)
and [ADR-0171](../decisions/0171-isolate-bounded-worker-diagnostic-streams.md).
Six loaded full warm Recording baselines (168 recorded Jobs, all 12 cores busy)
then lost nothing.

The fixed source `e2ae3f2d` was rebuilt and hash-bound with `scripts/perf/build-proof.ts`
under the same conditions as below: private release target, opt-level 3, no debug
info, no incremental build, one compile job, locked dependencies and the same
generated fixture (SHA-256 `1ced461f2907b90d12eafdeb290399ff4ad8c73b5834638851e72f209044b05e`).
Worker SHA-256 `38d4a9104db83fb1b8eda764107a7988fc06a44690c3626ab628137c436e8dea`;
spawned harness `c0fcf9fc4762d44f3f7c544a954f1089f48deb1963ddc72f8dc17d07cff7849c`.
All twelve experiments ran once each, sequentially, with warm Recording run twice
as before; none was retried or replaced. The
[re-measured evidence](evidence/observability-p5-20261006-fixed/README.md) indexes
50 files. All 23 sample/capture files revalidate, all 13 saved summaries regenerate
exactly, a same-provenance compare exits 0 and a warm/cold compare is refused (exit 2).
A scan found no path, user name, SQL, label, raw ID or calendar timestamp.

Every capture coverage counter is zero in all five spawned experiments, with no
partial, failed or dropped records, so every Off/On contrast now qualifies:

| Experiment / elapsed metric | Off median / p95 ms | On median / p95 ms | Observed median change |
| --- | ---: | ---: | ---: |
| warm-recording / `warmQueryTerminal` | 9.256583 / 12.639334 | 9.940896 / 12.100583 | +7.393% |
| warm-recording / `warmQueryResult` | 1.316604 / 1.745291 | 1.376979 / 2.016875 | +4.586% |
| warm-recording-repeat / `warmQueryTerminal` | 10.388417 / 12.602750 | 6.610709 / 13.169542 | −36.365% |
| warm-recording-repeat / `warmQueryResult` | 1.330937 / 1.644959 | 1.330417 / 1.700459 | −0.039% |
| warm-watching / `warmQueryTerminal` | 11.710959 / 13.537959 | 12.198355 / 13.284833 | +4.162% |
| warm-watching / `warmQueryResult` | 2.418313 / 2.641209 | 2.455875 / 2.730292 | +1.553% |
| cold-recording / `coldOpenTotal` | 373.130417 / 377.145792 | 373.597563 / 376.736083 | +0.125% |
| cold-watching / `coldOpenTotal` | 364.808292 / 378.634209 | 373.527146 / 378.326000 | +2.390% |

The warm Query terminal time varies more between blocks than between modes. Block
medians span 6.23–12.47 ms in both Off and On blocks, and the repeat's faster On
block is faster than every Off block. These runs therefore show complete capture
coverage and qualified contrasts, but they cannot resolve a capture overhead smaller
than that block-to-block spread, and no overhead figure is claimed from them. The
first measurement's Watching changes (+14.3% terminal, +81.1% result) did not recur
(+4.2%, +1.6%); with this spread neither run attributes a cost to capture.
Process-cold Open totals changed by +0.1% (Recording) and +2.4% (Watching).

The Off microbenchmarks stay at the nanosecond scale. Net medians moved by at most
about 1.6 ns, including code the fix did not touch (Host gates, lane polls, fixed
terminal timing), so those differences reflect code layout and noise. `workerRecord`
keeps the same generation-0 early return; its net median is now 1.523 ns (0.044 ns
before). The V1 stderr sink measured 1,522.125 ns/op net with 768 lines / 146,688
bytes. One-minute load stayed between 1.74 and 3.43 during the runs.

The fixed tree passes rustfmt, warnings-denied workspace Clippy, 764 workspace units
(19 ignored), the Bun suite (1,598 passed), typecheck, the ordinary build, all six
frontend selections, plugin-import/mark/registration checks, `wire:check` (86
schemas), the engine-free Host graph and the full default Worker gate. The six
spawned Worker checks pass, including Seatbelt-confined diagnostics and a real Sort
spill (count 3, 294,181,416 bytes). Native WKWebView/menu/NSSavePanel acceptance is
still pending: the console session was locked throughout this review.

## Preserved evidence and provenance

[Evidence index](evidence/observability-p5-20261006/index.json) hashes every preserved
baseline, summary, sink observation, validated single-JSON capture and
[build proof](evidence/observability-p5-20261006/build-proof.json). These files were
copied byte-for-byte from the completed create-only private runs. Both Recording
Query attempts are retained, including diagnostic loss. Raw producer captures,
compiler invocations, executable paths, command logs and screenshots remain under
private ignored target or `/tmp`; machine paths are not exported here.

All native experiments use the same Worker and matching probe binaries, private
phase5 Cargo target, Rust1.98.1, release opt-level3, debug0, incremental=false and
locked dependencies. Product features are `plugin-parquet,query,generate` with
`--no-default-features`. The build proof checks actual compiler invocations and
transitive `.d` prerequisite source paths; it does not trust directory names or
feature claims from metadata. Targets/comments are not treated as source inputs.
Main-tree/other-worktree source prerequisites are rejected; pinned Cargo/rustup
cache inputs are canonicalized. No concurrent worktree shares this target.

- Worker SHA256: `fac6600ac34842972a336816dcc5bf6921312b2870605d68c995d59a43ec50af`.
- Spawned harness SHA256: `6fa8e4b1699b81810ca9b8d51684a516c688de2cff44c8c26d5d6d733315ae29`.
- Compiler SHA256: `766eda9d8f53afd6fc7f27b3cd2e444dd22afacb5afa710a5625fc8e45b8c941`.
- Owned input digest: `cbf8a6eb6f3b7194ea449bbce741141f28a29ee8ae28d9029702baac8ad123b1`,
  across35 workspace dependency files; each role's invocation and artifact hashes
  are preserved in the build proof.
- Disposable fixture SHA256: `1ced461f2907b90d12eafdeb290399ff4ad8c73b5834638851e72f209044b05e`,
  41,606,740 bytes;128 Int32 columns,96 Row Groups,96,000 rows. The canonical
  tracked fixture was not changed. The private fixed aggregate SQL/result is
  asserted inside the harness and never written into capture/baseline evidence.
- Host configuration uses two engine threads, one Query partition and fixed
  default resource settings. Hashes of the exact workload/configuration accompany
  every experiment. Stderr is disabled except the separate sink condition.
- Numeric hardware: arm64,12 logical cores,103,079,215,104 physical-memory bytes.
  No device name, PID, window label, SQL, path, value or calendar timestamp is
  present in evidence. Background interference is **unavailable**; the numeric
  one-minute load averages below do not establish an idle machine.

## Tools and semantic checks

`scripts/perf/analyze.ts` reads regular UTF-8 files at most16 MiB, preflights
nesting64 and string16 KiB bounds, then validates Rust-generated contracts and
identity/time/unit coherence. Output is at most512 rows/1 MiB. Median and
nearest-rank p95 use eligible observations; p95 is unavailable for n<20. Failed,
canceled, partial, unplaced and unaligned observations remain explicit. Real
spans, accumulated summaries, Event Timing, handler fallback, React render elapsed
and resource counters never share a duration distribution. Exact bytes/counts
and bucketed data cardinality are separate.

Same-file Off/On contrasts require balanced blocks, one capture mode, matching
iteration policy, at least20 eligible samples and complete capture coverage.
Cross-file compare additionally checks schema/source/build/artifacts/runtime/
configuration/fixture/features/profile/frontend and measurement policy. Mixed
normal/profiling, stderr conditions or incompatible provenance are refused.
Malformed input errors are closed and do not echo rejected values. Process
execution bounds output/deadlines/reaping; a deadline failure cannot become a
successful observation even if the child exits0. Native Worker groups remain
owned and reaped by the formal Host lifecycle.

The libtest invocation includes `--quiet` so a test-name prefix cannot hide the
single typed observation line. On the same executable the former argv yielded
zero prefix-matching lines; the quiet argv yields one. Ordinary application
behavior is unaffected.

## Actual Off microbenchmarks

Each series has24 measured batches of100,000 operations with paired empty-loop
controls, alternating order and opaque input barriers. Nominal timer resolution
is unavailable; the observed minimum of1,024 timer pairs was41 ns. Batch averages
below that floor are not evidence of individual-call precision. Net medians retain
signed subtraction and cannot establish total Off cost or a guaranteed bound.

| Producer / metric | Gross median ns/op | Paired control median ns/op | Net median ns/op |
| --- | ---: | ---: | ---: |
| worker / `workerExecutionGate` | 1.425 | 0.287 | 1.140 |
| worker / `workerExecutionSummary` | 2.289 | 0.285 | 1.998 |
| workerTiming / `workerReportTimingDuplicate` | 9.927 | 0.273 | 9.655 |
| nativeHost / `hostCollecting` | 0.553 | 0.275 | 0.271 |
| nativeHost / `hostStarted` | 0.566 | 0.283 | 0.282 |
| nativeHost / `hostObserve` | 1.968 | 0.281 | 1.677 |
| nativeHost / `hostWorkerTiming` | 1.654 | 0.284 | 1.364 |
| nativeHost / `hostWireCounts` | 2.019 | 0.286 | 1.747 |
| hostLane / `laneReadyRead` | 0.729 | 0.538 | 0.238 |
| hostLane / `lanePendingRead` | 0.729 | 0.565 | 0.156 |
| hostLane / `laneReadyWrite` | 0.622 | 0.325 | 0.317 |
| hostLane / `laneVectoredWrite` | 0.546 | 0.318 | 0.230 |
| workerTiming / `workerTimingFirst` | 6.080 | 2.769 | 3.233 |
| workerTiming / `workerTimingDuplicate` | 16.507 | 0.299 | 16.221 |
| workerTiming / `workerTimingSnapshot` | 5.519 | 0.287 | 5.190 |
| workerTiming / `instantNowElapsed` | 37.176 | 0.285 | 36.890 |
| webview / `webviewContext` | 0.897 | 0.587 | 0.318 |
| webview / `webviewCachedContext` | 5.153 | 4.369 | 0.956 |
| webview / `webviewMeasure` | 14.050 | 5.334 | 8.595 |
| webview / `webviewRecord` | 0.922 | 0.698 | 0.231 |
| worker / `workerGeneration` | 1.441 | 0.692 | 0.751 |
| worker / `workerScope` | 1.485 | 0.773 | 0.679 |
| worker / `workerDeferredBegin` | 0.683 | 0.304 | 0.361 |
| worker / `workerRecord` | 0.348 | 0.306 | 0.044 |
| worker / `workerDeferRecord` | 1.929 | 0.307 | 1.629 |
| worker / `workerEndWithoutBegin` | 0.556 | 0.314 | 0.240 |
| worker / `workerStaleScopeDrop` | 4.129 | 3.998 | 0.098 |

Host probes call the production gate/record entry points; lane probes exercise
read/write/vectored polls; Worker probes cover generation, begin/deferred/source
record/end/drop and runtime execution gates. The production JS bundle uses
`__PRISENA_DIAGNOSTICS__=false` under Bun1.4.2, proves no performance-clock read or
record while Off, and is **not WKWebView evidence**. Its binary digest and runtime
are distinct. Fixed terminal timing first/duplicate/snapshot and `Instant`
measurements are listed separately from new gates. Existing Query-account peak
bookkeeping also remains always-on and is not erased by these measurements.

## Actual confined warm Query and process-cold Open

Each invocation uses A1 Off / B1 On / B2 On / A2 Off, two warmups followed by12
measured Jobs per block:24 successful timing samples per condition. A minimum
250-ms start cadence is equal across conditions. Warm Query asserts one Worker
PID/epoch and Session throughout; cold Open uses formal describe/supervisor/
posix_spawn/Seatbelt/Hello/lane startup with a new reaped Worker for every sample.
Process-cold does **not** mean OS cache-cold. No Inspector, development status bar,
React Profiler, GUI or stderr I/O participates in these native probes.

The timing interval ends at the observed terminal/claimed result; cleanup and
capture-tail checking are outside it. Warm On waits for genuine Query Execute and
Finalize plus authoritative Query/cohort reservation summaries. Cold On proves
complete Open Document/Finalize, acknowledges a healthy Host receiver park,
ingests queued tail and retains endpoints until freeze. Worker shutdown follows
that explicit per-Job capture cutoff. Loss or closure inside the interval is kept.
Fourteen measured+warmup Jobs per On block must have distinct, authenticated,
placed complete scopes. Captures preserve bracketed shared-native clock error.

| Experiment / elapsed metric | Off median / p95 ms | On median / p95 ms | Observed median change |
| --- | ---: | ---: | ---: |
| cold-recording / `coldSpawnReady` | 183.939541 / 187.977000 | 184.697021 / 188.667084 | +0.412% |
| cold-recording / `coldOpenTerminal` | 184.256896 / 186.719958 | 184.931916 / 188.272000 | +0.366% |
| cold-recording / `coldOpenClaim` | 0.644896 / 0.726959 | 0.662521 / 0.701666 | +2.733% |
| cold-recording / `coldOpenTotal` | 369.423812 / 373.087083 | 370.712437 / 375.229541 | +0.349% |
| cold-watching / `coldSpawnReady` | 180.768750 / 188.212583 | 185.651583 / 193.987167 | +2.701% |
| cold-watching / `coldOpenTerminal` | 180.310229 / 188.122875 | 185.346125 / 187.388250 | +2.793% |
| cold-watching / `coldOpenClaim` | 0.631229 / 0.723750 | 0.649855 / 0.695500 | +2.951% |
| cold-watching / `coldOpenTotal` | 362.671063 / 375.940542 | 371.412083 / 380.399959 | +2.410% |
| warm-recording / `warmQueryTerminal` | 10.994521 / 11.904041 | 11.006958 / 12.111542 | unavailable: capture loss |
| warm-recording / `warmQueryResult` | 1.336667 / 1.627625 | 1.412396 / 1.764542 | unavailable: capture loss |
| warm-recording-repeat / `warmQueryTerminal` | 11.619604 / 13.609084 | 11.903396 / 13.367291 | unavailable: capture loss |
| warm-recording-repeat / `warmQueryResult` | 1.856625 / 2.579166 | 2.294667 / 2.541042 | unavailable: capture loss |
| warm-watching / `warmQueryTerminal` | 11.132021 / 12.851209 | 12.725979 / 13.604666 | +14.319% |
| warm-watching / `warmQueryResult` | 1.339376 / 2.485000 | 2.426042 / 2.704666 | +81.132% |

The warm Recording attempts both retain24 timing samples per condition, but their
contrasts are **unavailable** because diagnostic coverage is incomplete:

- `warm-recording`: localOverflow=2, partial/unplaced/unaligned=0, max native uncertainty=131 µs
- `warm-recording-repeat`: localOverflow=4, partial/unplaced/unaligned=0, max native uncertainty=119 µs.

The first attempt has one lossy B2 capture; the repeat has loss in both B1/B2.
The two attempts are not pooled and no favorable retry replaces them. Nonblocking
transport/deferred try-lock semantics permit loss; these experiments do not
identify which individual loss source fired. Job outcomes/results remained
successful. The preserved raw timing distributions are descriptive and no
Recording overhead conclusion is drawn from them.

Warm Watching and both cold conditions have all20 coverage counters zero, no
partial/unplaced/unaligned records, and maximum native clock uncertainty of101,
96 and145 µs respectively. Their same-file contrasts qualify under the stated
policy, while observed changes can include uncontrolled background interference.
Cold Open interleaved read/decode observations remain accumulated Summary records
in canonical JSON/report; they intentionally have no fake continuous X spans.
Projection bounds omissions remain separately counted. Actual clocks, records,
traceEvents and capture coverage can be revalidated from every `verified-*.json`.

## V1 stderr terminal state

V1 stderr is retained for compatibility and remains opt-in. It uses the same
closed typed observations without acquiring Job metrics twice. Ordinary runs do
not print performance lines. Serialization/write failures, including BrokenPipe,
are best-effort diagnostics and cannot change a Job.

A separate same-host-binary fresh-process experiment measures24 batches of32
sink operations per condition. Off emits0 lines/0 bytes; On emits768 lines /
146,688 bytes through an actually drained pipe. Gross median Off=1.3125 ns/op;
On=1,541.671875 ns/op (p95=1,757.8125 ns/op), paired-control net On=1,541.015625
ns/op. This includes serialization/write/scheduling/pipe I/O and is not capture
cost. The two stderr modes intentionally cannot qualify as the capture A/B
comparison. Both typed raw observations and sink byte/line counts are preserved.

## Background-load observations

| Experiment | One-minute load before | One-minute load after |
| --- | ---: | ---: |
| cold-recording | 1.438477 | 1.505371 |
| cold-watching | 1.505371 | 2.268555 |
| execution | 1.253906 | 1.253906 |
| host | 1.189453 | 1.189453 |
| lane | 1.189453 | 1.189453 |
| stderr | 1.189453 | 1.189453 |
| timing | 1.253906 | 1.253906 |
| warm-recording | 1.313477 | 1.335449 |
| warm-recording-repeat | 1.525391 | 1.663086 |
| warm-watching | 1.335449 | 1.438477 |
| webview | 1.253906 | 1.253906 |
| worker | 1.189453 | 1.253906 |

The final CLI smoke revalidated23 actual single-JSON sample/capture files and all50
preserved file hashes/byte lengths. All13 saved baseline summaries regenerate
exactly. Same-file Watching comparison exits0; lossy Recording, stderr mismatch
and warm/cold provenance mismatch each exit2 with closed reasons.

## Final applicable gates

The private phase5 target's complete Rust gates bind source`5b97fbaf`; the sole
subsequent code change at`6ad9125b` adds the runner's `--quiet` argument, leaving
all Rust/compiler inputs identical. The final source then rebuilt and hash-bound
all release probes, ran the actual experiments and formal subprocess checks, and
reran the complete Bun suite/normal build/script typecheck. Evidence/docs commits
change neither measured Rust nor JS code. Only reproducible workspace debug
artifacts were cleaned after their complete gates to make release-build room;
source, fixtures, logs and the release proof remain preserved.

| Gate | Result |
| --- | --- |
| rustfmt and warnings-denied workspace Clippy | passed |
| locked workspace units |762 passed,19 ignored |
| complete Bun suite |1598 passed,30,439 assertions,146 files |
| wire write/check |86 Rust schemas; generated TS types/validators agree |
| ordinary and explicit profiling builds | passed; final output restored to normal, no Mock recordings |
| frontend selection | all six selections passed |
| registration, plugin imports, semantic marks | passed |
| engine-free Host graph | passed on both macOS architectures |
| full default Worker feature/selection/unit/Clippy gate | passed |
| strict perf-script TypeScript check | passed |
| opt-in native V1 units using final release proof |10 passed,2 benchmark probes ignored |
| formal spawned Worker checks using same final Worker/harness |6 passed;5.71s |
| real supervised Ready/directory contention check |1 passed;0.20s |
| Browser Mock light/dark/system1080×700 and960×640, system-dark |70 checks passed; screenshots inspected |

Focused semantic regressions include malformed/oversize/depth/string/schema/null/
partial/small-sample inputs; provenance/profile/runtime/iteration/mode mismatch;
exact versus cardinality bucket64; preserved native uncertainty bounds; rejected
calendar numerics; foreign `.d` inputs/aliases; deadline/escaped descendant/output
failure; and the real clock-proof ordering regression. The formal spawned test
retains FD202 confinement, same-PID/epoch Off/On Query continuity, healthy parking,
shutdown reaping, actual Sort spill_count3 /294,181,416 bytes, exact physical Arc,
Worker final-JSON X/C projection and conservative native clock uncertainty. No
parent is confined; no integration target or CI is added.

The seven #603 repairs remain independently reviewable at`685d00d6`, test
follow-ups`717be921`/`215cac47`; the new ordering repair is`8acd716a` on #603 and
merged into phase5. The three #602 accuracy repairs remain at`2c3e95ca` /docs
`51b99204`. #601's five repairs were independently confirmed Closed by Lead.
Two read-only Standards/Spec reviewers found no remaining code/evidence/docs
blocker. They independently verified all50 indexed payload bytes/hashes,
13 regenerated summaries, artifact/compiler/source prerequisites,24-sample
balanced arms and honest loss/refusal outcomes. The privacy review scanned
59 private JSON files and39,422 decoded strings without sentinel matches.
Neither reviewer reran Cargo or changed code. Lead independent review of the
final source/evidence remains required.

## Remaining acceptance

Native WKWebView Status Bar/Help menu, multi-Workspace/Editor lifecycle, actual
NSSavePanel save/cancel/failure/0600/temporary-file cleanup, normal/profiling GUI
and full local acceptance are still **pending** while the desktop is locked.
No repeated lock polling was performed. Browser Mock, in-process microbenchmarks
and real confined subprocess probes do not replace these GUI checks. Instruments,
samply and optional tracing experiments are optional follow-ups, not required
implementation phases. All implementation phases now have code and non-GUI
evidence; the complete observability task is not closed until Lead review/squash
and actual native GUI acceptance finish.
