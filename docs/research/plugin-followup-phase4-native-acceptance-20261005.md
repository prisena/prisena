# Plugin follow-up phase 4 native verification, 2026-10-05

This is the fresh native WKWebView pass for
[#593](https://github.com/prisena/prisena/pull/593), phase 4 of the
[follow-up plan](plugin-platform-followup-plan-20261004.md). It ran
10:40–10:41 Asia/Shanghai, after the phase 3 full workflow, on its own paired
app and frontend checkout. The phase 3 artifact did not stand in for it.

## Source and environment

- Checkout: `ce2ec3720220bce127a9f33f07a27ad9c8a7db61`,
  `claude/followup-4-authoring-helpers`, clean at execution start.
- Paired Host/Worker build commit: `cf087f5decf645c36cfb0eb6d84d0300abf454f9`,
  built 2026-10-05 01:26 CST. Production code is the implementation at
  `3b271014`; the difference from the build commit to this checkout is
  documentation only. No binary was rebuilt for this pass.
- macOS 27.0.1 (26A434), arm64, Apple M2 Max; debug profile, Rust 1.98.1,
  Bun 1.4.2. `build-configs/parquet-development.json`: Parquet, Query,
  Generate and Query test controls.
- App: `target/native-smoke-followup4/Prisena Followup4 Smoke.app` inside the
  phase 4 worktree, identifier `app.prisena.followup4-smoke-20261005`.
  Vite `http://127.0.0.1:1438` served the worktree with the same selection.
- Host SHA-256:
  `9a849a4a36053fe95d5d1fc186bb6e5ce570fd07f1cf7da34867bf9f53c29bc3`.
- Worker SHA-256:
  `72ff5e471bd1d6e8fe177d7b761cefb63f5b82e647743d8e394ed88f053025a2`.
- Both digests matched the supplied manifest; the ad-hoc app passed
  `codesign --verify --deep --strict`. `--describe` and the actual startup
  log named the adjacent phase 4 Worker, build `6dc498b34453fff7`, protocol
  `prisena-worker-protocol-v3`, plugin `parquet` with 11 Functions.
- Tracked fixture unchanged: `test-data/prisena-demo.parquet`, SHA-256
  `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
- Method: existing native Swift AX tools, native picker's Go to Folder,
  ABC keyboard events, app-only screenshots and Accessibility trees.
  The real Tauri bridge/WKWebView handled all Queries; no Browser Mock.

## Prior blocked attempts

The 2026-10-04 22:20–2026-10-05 01:22 lockscreen interval provided no UI
evidence. At 09:39–09:44 on 2026-10-05, artifact checks passed but the owning
console was still locked during phase 3's launch, so this phase's app was
not launched and all interface cases remained not run. These are separate
from the unlocked pass below. No lockscreen or Accessibility permission
setting was changed.

## Results

| Case | Result |
| --- | --- |
| Startup and native picker Open | Passed. Correct paired Worker description; real picker opened tracked demo: 6,000 rows, 12 Row Groups, 15 leaf columns, `1 Worker ready`. |
| Metadata COUNT | Passed. `SELECT COUNT(*) AS n FROM row_groups` returned 12 in its own Run; context named `row_groups`. Executed Physical Plan Raw shows `ProjectionExec: expr=[12 as n]` over `PlaceholderRowExec`, schema `count(Int64(1)):Int64`. No synthetic metric or native built-byte count was introduced. |
| Narrow Query | Passed. `SELECT row_group, num_rows FROM row_groups ORDER BY row_group`: 12 fully drained rows, ordinals 0–11, all row counts 500. Displayed headings/types `row_group: UInt64`, `num_rows: UInt64`; Raw executed plan was inspected. |
| Full Query | Passed. `SELECT * FROM row_groups ORDER BY row_group`: 12 rows and the ten existing names in order: `row_group`, `num_rows`, `num_columns`, `compressed_bytes`, `uncompressed_bytes`, `total_byte_size`, `file_offset`, `column_index_coverage`, `bloom_filter_coverage`, `sorting_columns`. Each row has 500 rows and 15 columns. Row 0 compressed bytes 16,978 and uncompressed bytes 35,767 match the corresponding phase 3 result; native type labels/Raw schema were retained. Actual Raw plan uses `SortExec` over `DataSourceExec`, one partition and one batch. |
| Logs | Passed for captured native stderr and forwarded WebView performance records: only the Worker description and timing records, no unexpected errors; stdout empty. The Web Inspector keyboard shortcut opened no inspector, so its dedicated console remains not run. |
| Quit and cleanup | Passed. Closing the only native window exited Host and Worker; own Vite 1438 was stopped. No test process remains. |

These cases confirm the ordinary native metadata Query/plan/result path after
column-list authoring changed. They do not establish exhaustive nullability,
all values in all three metadata tables, malformed projections or near-budget
behavior: those remain the by-name, projection, SQL-corpus and conformance
unit evidence recorded in the plan. This is not a performance re-measurement.

## Evidence, isolation and cleanup

Raw evidence is ignored under the worktree's
`target/native-smoke-followup4/evidence-unlocked-20261005/`: `actions.log`,
`open.ax.txt`, `metadata-*.ax.txt`, corresponding app-only screenshots,
`host.stderr`, `host.stdout`, `vite.log` and `inspector-attempt.ax.txt`.
Artifact checks remain in `target/native-smoke-followup4/evidence-20261005/`.

The full session's formal `app.prisena.desktop` metadata before/after matched
exactly, as did normal `target/debug` Host/Worker digests (`fc4dc57a…`,
`e0c831ae…`); their snapshots are in the phase 3 evidence directory. Both
phases' Vite/app/Worker processes and temporary caffeinate were stopped.
No formal app/vault, fixture, CSP, permission, persistent sleep setting,
production code, default or other worktree/cache was changed.
Phase 3's successful disposable outputs remain separate and ignored.

## Not covered

- The [phase 3 full workflow](plugin-followup-phase3-native-acceptance-20261005.md)
  is independent evidence on phase 3's artifact. This phase repeated only
  Open and the three metadata Queries/Plans; it did not repeat data Preview,
  Page detail, failure/cancel/recovery or Generation.
- Real remote/S3, credential resolution, Worker loss/Retry/Reopen, multiple or
  detached windows, themes/minimum-window layout, release, x86_64,
  distribution and dedicated Web Inspector console.
