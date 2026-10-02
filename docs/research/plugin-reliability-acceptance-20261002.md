# Plugin reliability phase 1 verification, 2026-10-02

This records the first slice of the [implementation plan](plugin-reliability-plan-20261002.md):
Document block state, plugin native-import checks and known-Job observation
timeout recovery. Later retention, diagnostics, authoring and performance
phases remain planned. All times are Asia/Shanghai.

## Source and environment

- Base: `495c8098149d45ef60fe0667f6edaca24b223199`, with the uncommitted phase-1
  changes in Document state/rendering, import checks, Host operation cancellation,
  core recovery and `src-tauri/src/job_events.rs`, their regression tests and
  documentation. No commit or push was made.
- macOS 27.0.1, arm64; pinned Rust 1.98.1 and Bun 1.4.2.
- Native Host built from the final implementation with an isolated identifier
  `app.prisena.plugin-reliability-smoke-20261002` and development URL
  `http://127.0.0.1:1436/`. The temporary locally ad-hoc-signed app was
  `/private/tmp/prisena-plugin-reliability-rboq9y39/Prisena Reliability Smoke.app`.
- Adjacent real Worker built with `build-configs/parquet-development.json`:
  plugin `parquet`, Query/Generate and deterministic Query test controls.
  `--describe` reported build `15c1cc453649130d`, protocol `prisena-worker-protocol-v2`.
- The copied native Host SHA-256 was
  `afc1abd22ae85429dca3f8448ed3b51adb3380b622dbde626258647df9ab5566`;
  the copied Worker was
  `84b3fba7b80f087f6bb125338f704eb5896f1349b2f28c74aeeadc01423566d4`.
  These identify this observation, not a receipt or signing/distribution gate.
- Canonical fixture unchanged: `test-data/prisena-demo.parquet`, SHA-256
  `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.

## Automated checks

| Check | Result |
| --- | --- |
| `bun test tests` | 1,394 passed, 0 failed; 19,007 assertions |
| Document identity regressions | 6 passed: both original failure timings, removed slot, same-operation paging/Preview, multiple Tabs and custom presentation identity |
| Original research probe after repair | Both scenarios report `reproduced: false, fenced: true` |
| `plugin-imports:test` | 15 passed; direct/native package forms, dynamic-import options and shared-barrel forwarding included |
| `bun run build` and test TypeScript check | Passed; no Browser Mock recording in dist |
| `cargo test --workspace --locked` | 515 passed, 0 failed, 0 ignored across the reported unit/doc-test results |
| `cargo fmt --all -- --check` and workspace Clippy with warnings denied | Passed |
| `wire:check` | 69 Rust schemas and both generated TS outputs current; no wire change |
| `format-plugins:check`, `marks:check`, `plugin-imports:check` | Passed |
| `frontend-selection:check` | All five profiles passed, including CSV-only and no-Query Parquet |
| `format-host:check` | Passed, including dependency checks for both macOS targets |
| `default-worker:check` | Feature graph, selected adapter tests and Clippy passed |

Focused recovery tests exercise one timeout then success, consecutive timeout
reset, cancellation of the original Job, an independently timed recovery
deadline, source revocation, old-epoch identity, known terminal preservation,
watchdog cancellation and exactly one terminal event. The Host transport test
uses a real tonic server on Unix streams with a delayed cancellation reply:
the recovery-only cancel preserves a live connection on timeout, retries
idempotently and never submits another Job. These are unit/fault-injection
tests, not spawned-process or native-UI timeout injection.

The first sandboxed frontend run failed only in Xcode icon generation; the
full rerun with the required tooling access passed. An intermediate sandboxed
Core run could not bind local TCP sockets for three existing discovery tests;
the final full workspace run with local-socket access passed. Those blocked
attempts are not source failures or passing checks.

## Browser presentation

The isolated Browser Mock was exercised in the in-app browser after Chrome
automation failed to connect. Overview/Quick Look → Row Group → Column Chunk
→ physical Page rendered, and Page detail completed its page. Preview read
and navigation controls worked. System, explicit light and dark were checked;
light/dark Preview and Quick Look remained usable at 1080 × 700. No error or
warning console entries were observed in the inspected browser log.

The recorded rows source contains its first window only: requesting a later
window in that mock yielded an explicitly empty recorded window. That is not
native paging evidence. Native paging below read real later rows. Browser
appearance was restored to System and the temporary viewport override reset.

## Native observations

The final native pass ran approximately 22:00–22:20 in the isolated app.
It used the real native picker, Worker processes, Job Channels and source reads.

| Case | Result |
| --- | --- |
| Open standard fixture | Passed: 6,000 rows, 12 Row Groups, 15 leaves; real Worker ready |
| Query success | `SELECT COUNT(*) AS n FROM data;` returned 6,000 in a new immutable Run |
| Query cancellation | `/* prisena-test:hold */ SELECT 1;` entered Running; Cancel ended with `Query canceled.` and restored the run control |
| Query failure | `/* prisena-test:fail */ SELECT 1;` returned `queryInjectedFailure`; the successful Run remained |
| Document replacement | Row Group #0 → vendor_id → Data Page V2 #1 completed its detail, including Stored payload, Levels, decoded layout and a 20-byte stored sample |
| Real Preview paging | Physical Page Preview advanced from 0–49 to 50–99 of 128 with native evidence |
| Worker loss | Sent SIGTERM only to the verified smoke Worker (PID 97436, parent 96970); the Session became lost and retained last-delivered evidence |
| Explicit Retry/Reopen | Retry restored a ready Worker without rebinding the old File; explicit Reopen created a fresh Session |
| Delivered Run after Worker loss | The old Run still displayed 6,000 after Retry/Reopen |
| Generate/reopen/query | SF 0.01 nation published 3.00 KiB, reopened natively, and SQL returned 25 rows |
| Cancel during generation | A fresh SF 1 lineitem batch reached 2,416,640 current-output rows before the stable task-page Cancel; it ended Canceled with no published output |
| Owner Window close during writing | Another SF 1 lineitem batch reached 2,564,096 rows; native Window close drained it, left no published output/staging directory and reaped the test Host/Worker |

All generated files were confined to the disposable parent above. The successful
nation output was `tpch-0.01-20261002-135927/parquet/nation.parquet`.
The canceled target `tpch-1-20261002-141728` and Window-close target
`tpch-1-20261002-141903` were absent afterwards, with no `.prisena-generating-*`
directory remaining. The process inventory contained no test Host or Worker
after Window close.

One initial cancellation click during Preparing did not operate the intended
control as the native UI changed layout; that batch completed normally and
is not counted as cancellation evidence. The successful cancellation above
used the task-page control after Generating was observed. An extra small
nation batch was also produced while exercising the native scale selector;
all such outputs remained in the disposable parent. Native selector automation
required rebinding the transient Go To sheet; the failed tool attempts are not
application defects.

## Limits

No real-process PollJobs delay or cancel-ack loss was injected; those paths
are covered by the fault-injection tests, while manual Worker termination
checks the actual process-loss/Retry path. No remote credentials, S3, native
CSV, multi-Window recovery exhaustion, release bundle, signing/notarization
or performance/footprint budget was accepted here. The native launch did not
capture a complete stderr/unified-log archive; the UI showed the expected
injected Query/Worker failures, and the browser console check is separate.

Current implementation and limits are in [PLUGINS](../PLUGINS.md),
[ARCHITECTURE](../ARCHITECTURE.md) and [ADR-0162](../decisions/0162-recover-known-job-observation-timeouts.md).
