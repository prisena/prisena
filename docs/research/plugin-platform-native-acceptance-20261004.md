# Plugin platform native verification, 2026-10-04

This is the native (WKWebView) pass for the [plugin platform plan](plugin-platform-plan-20261003.md). The plan's PRs (#563–#587) ran only automated checks. The pass ran 13:56–14:25 Asia/Shanghai against the merged `main`.

## Source and environment

- Source: `99dad8ce` (#587). Its code is identical to `70b37fe6` (#586), the last code change of phase 9.
- macOS 27.0.1 (26A434), arm64; Rust 1.98.1, Bun 1.4.2.
- The isolated app `Prisena Phase9 Smoke.app`:
  - A debug Host built with identifier `app.prisena.phase9-smoke-20261004` and development URL `http://127.0.0.1:1436`. It used no data of the installed application.
  - The adjacent Worker was built with `build-configs/parquet-development.json` (Query, Generate and the Query test controls). `--describe` reported build `c04ad0415e2879ce` and plugins `[parquet]`.
  - The bundle was ad-hoc signed.
  - Host SHA-256: `742dd59dbd7aa727568a064536e502bc1d373c184f038d81924993784e1bc17a`.
  - Worker SHA-256: `29be32ea8ad07e8e761b0ec196ff66c1bd4f2def3f9d4ea47b266b3e1f64c72c`.
- Fixture: `test-data/prisena-demo.parquet`, unchanged (SHA-256 `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`).
- Generated outputs went to a disposable folder under `target/`.
- Method:
  - The app was driven through the macOS Accessibility API (press, focus, value) from a small local Swift tool.
  - Text was typed as key events on the ABC layout. Folder and file choices went through the real native picker's Go to field.
  - Results were read from the accessibility tree and from window screenshots. The Browser Mock was not used.

## Results

| Case | Result |
| --- | --- |
| Startup | The Host's log line named the Worker, its build `c04ad0415e2879ce` and `[parquet]` |
| Native picker Open | 6,000 rows, 12 Row Groups, 15 leaf columns; 346,300 bytes accounted for; status `1 Worker ready` |
| Worker confinement | `sandbox_check` reported the Worker sandboxed and the Host not |
| Preview paging | Windows 0–49, 50–99 and 100–149 of 6,000. Row 100's `pickup_at` is `2025-01-01T01:40:00Z`, following the fixture's one-minute step |
| Browsing and Page detail | Row Group #7 → `note` Column Chunk (5 pages) → Page #1 (Data Page V2): provenance, decoded layout and ZSTD on-disk bytes (42 B of 42 B); its logical rows 0–49 of 128 |
| Query | `SELECT COUNT(*) AS n FROM data` returned 6,000 in a new Run tab (41 ms) |
| Metadata tables | `SELECT row_group, num_rows FROM row_groups ORDER BY row_group` returned 12 rows of 500. The Run names `row_groups` as the table read |
| Failing statement | `queryPlanningFailed (sql)` with its bounded diagnostic ("No field named missing_column. Valid fields are …"). The earlier Run tabs stayed |
| Cancel | A `/* prisena-test:hold */` Query was running; Cancel ended it as `Query canceled.` |
| Cancel right after Run | Cancel pressed immediately after Run also ended the held Query as canceled. The next Query (`SELECT 2 AS n`) returned 2 |
| Generate | TPC-H SF 0.01, 8 tables as Parquet into the chosen folder. Prepare → Generate → Finalize → Published, 8 of 8 outputs (3.09 MiB) |
| Open a published output | `nation.parquet` opened from the generation tab. `COUNT(*)` = 25 and `MIN(n_name)` = `ALGERIA` |
| Generation cancel | SF 1, canceled at 7 of 8: `Canceled`, nothing published. The staging folder was removed and the progress stayed at 7 of 8 |
| Worker loss | The Worker was killed with `SIGKILL`. Each open File showed "Worker connection lost" with Reopen disabled. An earlier Run still showed 6,000; status `1 Worker failed · 1 format affected` |
| Retry and Reopen | Retry Worker gave `1 Worker ready` within 2 s; the new Worker was sandboxed. Reopen made a new Session, and the same Query returned `ALGERIA` again (26 ms) |
| Window closed during generation | The main window was closed at 7 of 8 of an SF 1 batch. Within 2 s the staging folder was gone, nothing was published, and the Host and Worker processes had exited |
| Parquet level colours | Phase 6c renamed the level tokens and kept their values. Row Group link and header pixels in this run's Preview match the 2026-10-01 [native screenshot](../assets/inspection-ui-20261001/native-preview.jpg) (dominant `#685898` in both) |
| Logs | The Host's stderr held only the Worker description, the expected `lost its process or a lane` after the kill, and CoreText font-name notes |

## Observations

- After a kill, Worker status reports `workerProtocolFailure`. The Host has given that code to every lost process or lane of a running Worker since 2026-09-17; phase 9 did not change it. A distinct "Worker lost" code would read better.
- A new generation batch keeps the folder name made when the batch was created. After switching from SF 0.01 to SF 1, the default name still began `tpch-0.01-`.
- "Cancel right after Run" shows that a cancel pressed that early lands. Accessibility timing cannot prove whether it reached the Host before or after the Host named the Job; the client's unit tests cover that ordering.

## Not covered

Remote (S3) sources, several Windows, detached Editor windows, Settings, the dark theme, the release bundle and distribution signing. Column Chunk and Page colours were not compared pixel by pixel; their token values are unchanged and tests lock them.
