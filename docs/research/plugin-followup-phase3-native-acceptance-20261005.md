# Plugin follow-up phase 3 native verification, 2026-10-05

This is the fresh native WKWebView pass for the runtime-cost changes in
[#592](https://github.com/prisena/prisena/pull/592), phase 3 of the
[follow-up plan](plugin-platform-followup-plan-20261004.md). The full workflow
ran 10:30–10:39 Asia/Shanghai; live staging-presence and teardown checks were
repeated with the same artifact at 10:42–10:45. No application was rebuilt.

## Source and environment

- Checkout: `628f11729149cc1945015f4c4bfd36bfbdd215fc`,
  `claude/followup-3-runtime-costs`, clean when execution began.
- Paired Host/Worker build commit: `5ec6208442becc839445cced314a9752f01565fc`,
  built 2026-10-04 23:18 CST. Production code is the final implementation at
  `18bc9b2a`; the difference from the build commit to the tested checkout is
  documentation only. This binds the pass to these binaries and sources,
  not to a later merged revision or a performance SLA.
- macOS 27.0.1 (26A434), arm64, Apple M2 Max; debug profile, Rust 1.98.1,
  Bun 1.4.2. Selection: `build-configs/parquet-development.json` (Parquet,
  Query, Generate and Query test controls).
- App: `target/native-smoke-followup3/Prisena Followup3 Smoke.app`;
  identifier `app.prisena.followup3-smoke-20261004`; Vite
  `http://127.0.0.1:1437`, served from this phase's checkout with that selection.
  The real Tauri bridge and WKWebView were used; Browser Mock was not used.
- Host SHA-256:
  `c4968f19c365634c8852045a6deef4fc4b6ff2cc9abb222b3a40902910b7bc1a`.
- Worker SHA-256:
  `431dc0fd6c0db1ca7f52fc2f21e3ed5e772eb5a74ca31b1a09f80f6a9a5fa53b`.
- SHA checks matched the supplied manifest; the ad-hoc bundle passed
  `codesign --verify --deep --strict`. `--describe` and the Host's startup log
  reported build `6dc498b34453fff7`, `prisena-worker-protocol-v3`, plugin
  `parquet`, and the adjacent Worker path. This is debug-artifact integrity,
  not distribution acceptance.
- Fixture: unchanged `test-data/prisena-demo.parquet`, SHA-256
  `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
- Driver: the existing Swift Accessibility tools under `target/native-smoke/`.
  AX press/focus, ABC keyboard events and the real pickers' Go to Folder
  field drove the app. AX trees and app-window screenshots record observations.
  A temporary Python wrapper saved those tool outputs and timestamps.

## Prior blocked attempts

The 2026-10-04 22:20–2026-10-05 01:22 locked-screen interval ran no UI case.
At 09:39–09:44 on 2026-10-05 another attempt verified the artifacts and
started this paired app, but `IOConsoleLocked=Yes` and
`CGSSessionScreenIsLocked=Yes` prevented usable WebView Accessibility.
Its screenshot showed only the untouched welcome view. It was stopped;
none of its interface cases is counted as passed. That attempt remains in
`target/native-smoke-followup3/evidence-20261005/`.
At 10:30 the console reported `IOConsoleLocked=No`; a hit test exposed the
WKWebView and native controls before the cases below ran. Temporary
`caffeinate -di` prevented idle sleep during this pass and was stopped afterward.
No persistent lockscreen or permission setting changed.

## Results

| Case | Result |
| --- | --- |
| Startup and confinement | Passed. Correct description/admission log; on first Open, `sandbox_check` reported Host PID 79859 unsandboxed and Worker PID 80640 sandboxed. Worker status was `1 Worker ready`. |
| Native picker Open | Passed. Tracked demo: 6,000 rows, 12 Row Groups, 15 leaf columns; Schema states 19 declared nodes. Run context retained Revision `rev·55ee1a253d08b978`. |
| Browsing and Page detail | Passed. Overview → Schema → Overview → Row Group #7 → `note` Column Chunk → Page #1. The chunk has dictionary plus four data pages. Page #1 states Data Page V2, its decoded layout and the stored ZSTD bytes, `42 B sampled of 42 B`. |
| Preview paging | Passed. 0–49, 50–99 and 100–149 of 6,000; row 100 `pickup_at` = `2025-01-01T01:40:00Z`. |
| Data Query | Passed. `SELECT COUNT(*) AS n FROM data` returned 6,000 in a new Run. |
| Metadata count and Plans | Passed. `SELECT COUNT(*) AS n FROM row_groups` returned 12 and named `row_groups` as the table read. Executed Physical Plan, Raw: `ProjectionExec: expr=[12 as n]` over `PlaceholderRowExec`, with the actual native metrics retained. This is the observed statistics answer; native column-build bytes were not instrumented. |
| Narrow metadata Query | Passed. `SELECT row_group, num_rows FROM row_groups ORDER BY row_group`: 12 output rows, ordinals 0–11, each 500 rows; result headings are `row_group`, `num_rows`. |
| Full metadata Query | Passed. `SELECT * FROM row_groups ORDER BY row_group`: 12 rows and the ten existing column names in order; `num_rows` 500, `num_columns` 15. The retained result displays the producer's types. Exhaustive schema/nullability and all three tables' semantic equivalence remain the phase's automated corpus evidence. |
| Run Arrow view | Passed. Opened the metadata-count Run's Arrow page; it states one retained batch, one result row and one result column, alongside the immutable result 12. |
| Metadata completion | Passed. After `FROM row_groups`, completing `row_groups.` in `WHERE` offered its columns, including `num_rows`, `compressed_bytes`, `file_offset` and `column_index_coverage`. |
| SQL failure preserves Runs | Passed. `SELECT missing_column FROM data` reported `queryPlanningFailed (sql)` and the bounded `No field named missing_column…` diagnostic. All four successful preceding Run tabs remained. |
| Query cancel and recovery | Passed. `/* prisena-test:hold */ SELECT 1 AS n` stayed running until Cancel query; then `Query canceled.`. `SELECT 2 AS n` returned 2 in another Run. |
| Generate | Passed. TPC-H SF 0.01 published all eight Parquet outputs into the native-picker-selected disposable parent, in `tpch-0.01-20261005-023037/parquet/`. |
| Independent generated readback | Passed. DuckDB 1.4.4 read every file: region 5, nation 25, supplier 100, customer 1,500, part 2,000, partsupp 8,000, orders 15,000, lineitem 60,175. These match the native published-output counts. |
| Generated output Open and Query | Passed. Open nation from Published outputs; `SELECT COUNT(*) AS n, MIN(n_name) AS first FROM data` returned 25 and `ALGERIA`. |
| Generation cancel | Passed. SF 1 was canceled in progress; terminal state `Canceled`, nothing published and Worker stayed available. The repeat explicitly recorded `.prisena-generating-fb7c6122b4bc8b073d9d22594ea0e9b5` before cancel and its removal after drain; no `sf1-canceled-confirmed` destination appeared. |
| Close window during Generate | Passed. SF 1 at 4 of 8; the repeat recorded `.prisena-generating-7e51d561539f62f897166e21a92addb0` before native close. Two seconds after close it was gone, no `sf1-close-confirmed` destination existed, and both Host and Worker had exited. |
| Logs | Passed for captured native logs and opt-in WebView performance records forwarded there: only Worker description and performance records, no unexpected error lines; stdout empty. The dedicated Web Inspector console was not opened. Intentional SQL failure/cancel remained visible UI evidence. |

## Observations and evidence

- A new batch's default folder name is created before later changing SF;
  switching SF does not rename it, as already observed in phase 1.
- AX-setting the frontend New folder name did not update React's controlled
  draft; the successful SF 0.01 batch retained its displayed default name.
  Subsequent names were entered with keyboard events and verified in the UI.
  This is a driver distinction, not evidence of a runtime regression.
- During the repeated cancellation, a snapshot 0.7 seconds after Cancel still
  showed `Canceling` and staging. A later terminal snapshot showed `Canceled`
  and no staging. The pass claims completed drain, not a sub-second bound.
- The first staging collector incorrectly searched for `.staging`, while the
  real prefix is `.prisena-generating-`. Its empty files establish no live
  staging presence. The explicit repeat above supplies that evidence.
- Fresh raw evidence remains ignored under
  `target/native-smoke-followup3/evidence-unlocked-20261005/`: `actions.log`,
  `*.ax.txt`, app-only `*.png`, `host*.stderr`, `vite*.log`,
  `confinement.txt`, `duckdb-readback.txt`, and `staging-confirmed-*.txt`.
  SHA/description/signature checks are in the retained 09:39 attempt directory;
  the same unchanged artifact was used in this pass.

## Isolation and cleanup

Both isolated Host instances exited on closing their last native window;
their Workers were reaped. Both Vite instances and temporary caffeinate were
stopped. Final process inspection found no smoke Host, Worker, Vite on
1437/1438 or test caffeinate. Only this task's ignored evidence and published
SF 0.01 outputs were retained; canceled SF 1 batches left no output or staging.
No formal app, vault, permission, CSP, fixture, production code or defaults
were changed. The formal `app.prisena.desktop` data-directory metadata
(path, mode, size and mtime) matched its saved before snapshot exactly.
Normal `target/debug/prisena` and `prisena-default-worker` SHA-256 digests also
matched before/after (`fc4dc57a…`, `e0c831ae…`).

## Not covered

- Real S3 credentials/resolution, HEAD or remote reads; concurrent remote
  credential answers remain automated evidence, not part of this local pass.
- Worker loss/Retry/Reopen, concurrent or detached windows, themes and the
  minimum-window layout matrix, release artifacts, x86_64 and distribution.
- Budget-limit paths, preparation races and maximum-size metadata tables are
  unit/probe evidence only. This pass makes no latency/memory-budget claim.
- The dedicated Web Inspector console, and a Page-scoped logical Preview
  window (file Preview and Page detail were exercised separately).
