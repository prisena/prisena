# Plugin follow-up phase 1 native verification, 2026-10-04

This is the native (WKWebView) pass for phase 1 of the [plugin platform follow-up plan](plugin-platform-followup-plan-20261004.md), the control message budget ([#590](https://github.com/prisena/prisena/pull/590)). Its automated checks and the `spawned_worker` smoke are listed in the plan; as [Local Acceptance](../LOCAL_ACCEPTANCE.md) says, they do not replace this pass. It ran 19:04–19:23 Asia/Shanghai.

## Source and environment

- Source: `030bf147` on `claude/followup-1-control-message-budget`. The working tree differed only in `CHANGELOG.md` wording, which no build reads.
- macOS 27.0.1 (26A434), arm64; Rust 1.98.1, Bun 1.4.2. Debug profile.
- The isolated app `Prisena Followup1 Smoke.app`, under `target/native-smoke-followup1/`:
  - The debug Host was built with identifier `app.prisena.followup1-smoke-20261004` and development URL `http://127.0.0.1:1436`. Both came from `TAURI_CONFIG` at build time; `tauri.conf.json`, the CSP and the Tauri permissions were unchanged. Its settings and credential vault were created under its own identifier. Nothing in the installed application's Application Support folder changed.
  - The adjacent Worker was built from the same tree with `build-configs/parquet-development.json` (Query, Generate and the Query test controls). `--describe` reported build `6dc498b34453fff7`, protocol `prisena-worker-protocol-v3` and plugins `[parquet]`. Phase 1 changed the contract sources, and with them the build identity. The [phase 9 pass](plugin-platform-native-acceptance-20261004.md) ran build `c04ad0415e2879ce`; none of its binaries were reused.
  - The frontend was served by Vite with the same build configuration.
  - The bundle was ad-hoc signed.
  - Host SHA-256: `d3ad253e2237168a28ee5501ce034cfd4838f3afa67798e3e47ae0cbfb4a33ab`.
  - Worker SHA-256: `1065a7e67af784d82a27dc0948bdf4193a1c196575cd21330cedb2c46f9aba6c`.
- Fixture: `test-data/prisena-demo.parquet`, unchanged (SHA-256 `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`).
- Generated outputs went to a disposable folder under `target/`.
- Method: the same as the phase 9 pass, with its tools reused.
  - The app was driven through the macOS Accessibility API (press, focus, value) from a small local Swift tool.
  - Text was typed as key events on the ABC layout. Folder and file choices went through the real native picker's Go to field.
  - Results were read from the accessibility tree and from window screenshots. The Browser Mock was not used.
- The Mac's screen was locked from launch until 19:14. Until then only the startup log could be read: window screenshots failed (`could not create image from window`), an Accessibility hit test returned `-25208`, and the window's tree exposed only the menu bar. Every interface case below ran after the owner unlocked the screen.

## What the cases exercise

Today's plugins stay far inside the new bounds, so phase 1 changes nothing visible. The cases show that the changed paths still carry ordinary work:
- the Host now measures every submit before sending it: Open, Preview and Page reads, Query and Generation;
- every Query Run envelope is now held to the 60 KiB result budget;
- a Generation now builds and validates its result envelope before its publication claim. The published-outputs list comes from that envelope.

## Results

| Case | Result |
| --- | --- |
| Startup | Passed. The Host's log line named the Worker, its build `6dc498b34453fff7` and `[parquet]` |
| Native picker Open | Passed. 6,000 rows, 12 Row Groups, 15 leaf columns, 198 KiB of 419 KiB; 346,300 bytes accounted for; status `1 Worker ready`. Properties: Revision `rev·55ee1a253d08b978` (binding Verified), created by `prisena demo generator` |
| Worker confinement | Passed. `sandbox_check` reported the Worker sandboxed and the Host not |
| Preview paging | Passed. Windows 0–49, 50–99 and 100–149 of 6,000. Row 100's `pickup_at` is `2025-01-01T01:40:00Z` |
| Browsing and Page detail | Passed. Row Group #7 → `note` Column Chunk (a dictionary page and 4 data pages, 246 B) → Page #1 (Data Page V2). The Page showed provenance, its decoded layout and its ZSTD on-disk bytes (42 B of 42 B). Its logical rows read as 0–49 of 128 |
| Query | Passed. `SELECT COUNT(*) AS n FROM data` returned 6,000 in a new Run tab (40 ms) |
| Metadata tables | Passed. `SELECT row_group, num_rows FROM row_groups ORDER BY row_group` returned 12 rows of 500 (14 ms). The Run names `row_groups` as the table read |
| Failing statement | Passed. `queryPlanningFailed (sql)` with its bounded diagnostic ("No field named missing_column. …"). Both earlier Run tabs stayed |
| Cancel | Passed. A `/* prisena-test:hold */` Query ran for about 7 s; Cancel ended it as `Query canceled.` |
| Cancel right after Run | Passed. A Cancel pressed immediately after Run also ended the held Query as canceled. The next Query (`SELECT 2 AS n`) returned 2 |
| Generate | Passed. TPC-H SF 0.01, 8 tables as Parquet into the chosen folder. It went Prepare → Generate → Finalize → Published in about 6 s, with 8 of 8 outputs (3.09 MiB) and each table's row count listed |
| Independent readback | Passed. DuckDB 1.4.4 read the 8 published files: 5, 25, 100, 1,500, 2,000, 8,000, 15,000 and 60,175 rows (region through lineitem). This matches the published-outputs list and TPC-H SF 0.01 |
| Open a published output | Passed. `nation.parquet` opened from the generation tab. `COUNT(*)` = 25 and `MIN(n_name)` = `ALGERIA` |
| Generation cancel | Passed. SF 1; its staging folder existed at 5 of 8. Cancel gave `Canceled` within 2 s, at 6 of 8, with "nothing was published". The staging folder was removed and the Worker stayed ready |
| Window closed during generation | Passed. The main window was closed at 5 of 8 of an SF 1 batch, while its staging folder existed. Within 1 s the staging folder was gone, nothing was published, and the Host and Worker processes had exited |
| Logs | Passed for the native log. The Host's stderr held only the Worker description and its stdout was empty. The WebView's Web Inspector console was not opened |

## Observations

- As in the phase 9 pass, a new batch keeps the folder name made when the batch was created: after switching to SF 1, the default name still began `tpch-0.01-`. After the cancel, the next generation offered the canceled batch's folder name (`tpch-0.01-20261004-112130`) again; nothing had been published under it.

## Not covered

- The over-budget paths cannot be reached from the interface with today's plugins. Unit tests and the in-process channel test cover them (G1–G6 and the submit tests in the [plan](plugin-platform-followup-plan-20261004.md)): a Generation envelope past 60 KiB, a submit past 64 KiB and a settings snapshot near 24 KiB.
- Phase 1 did not change these cases, which ran in the phase 9 pass: Worker loss with Retry and Reopen, and the Row Group colour.
- The Plans and Arrow evidence of a Run were not opened. Completion of `row_groups` columns after `FROM row_groups` was not exercised.
- Remote (S3) sources, several Windows, detached Editor windows, Settings, the dark theme, the release bundle and distribution signing.
