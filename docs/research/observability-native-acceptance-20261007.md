# Observability native GUI acceptance (2026-10-07)

**Status: [LOCAL_ACCEPTANCE step 9](../LOCAL_ACCEPTANCE.md#native-smoke) passed on an
unlocked desktop** for the ordinary build with the development line off, for the explicit
React profiling build and for the development Status Bar line. The run found three defects,
fixed in [#606](https://github.com/prisena/prisena/pull/606) and
[#607](https://github.com/prisena/prisena/pull/607) and re-verified natively. The WebView
console was not inspected. Omissions are listed below. This is functional evidence, not a
performance baseline or a release sign-off.

## Binding

- The owner unlocked the console at 06:06:59 CST. Recorded GUI cases ran from 06:07 to
  07:03 CST on macOS 27.0.1 (26A434), arm64. An earlier exploratory window (00:04–00:49 CST)
  ran on pre-fix source. It found the #606 defect and is not counted below.
- Each app is an isolated `tauri build --debug --bundles app` bundle with
  `build-configs/parquet-development.json` (Query test controls). The identifiers are
  `app.prisena.observability-native-20261007` and `app.prisena.observability-profiling-20261007`.
  Each copy was re-signed ad hoc and passed `codesign --verify --deep --strict`. Every launch
  logged `described format Worker … (build 11e3b97a8ce2e04c): plugins [parquet]`, ran as a
  Foreground process and used the Worker sidecar adjacent to the Host.

| Build | Source | Host SHA-256 | Worker SHA-256 |
| --- | --- | --- | --- |
| Normal, cases 1–16 | `ae1ad524` (#606) | `3a0a4ed12f3f9924751fb6c2d508849ad8915beebdc382b4fd8a54bc47b554df` | `f8b83462a66b97ca11b4d958ea9ccaed97e43bf230421136614f61cb745b0941` |
| Normal, cases 17–18 | `847ea2e3` (#607) | `53f9e60096d52683c12285d868c0fc96dccb850c6447a9c023aed358cf1cd28f` | same |
| Profiling, case 19 | `847ea2e3` | `9550de8aeb6da7858bf362857277e4ab121406b46b59d1813efa9edbd29e1c03` | same |
| `bun run dev`, case 20 | `847ea2e3` | unbundled debug binary | debug Worker, same build ID |

- The run was driven by a Swift Accessibility driver: press, focus and value actions on the
  real WKWebView and menus. Native panels received real HID keystrokes, sent only after
  checking that Prisena was frontmost. WebView text used keystrokes posted to the app
  process, and the grid used real scroll-wheel events. Screenshots captured only the task's
  windows. No WebView JavaScript was injected and no Browser Mock was used.
- Fixtures lived outside the repository. A DuckDB-written Parquet file whose folder, file
  name, columns and cell values are sentinels (`qzpathdir7731/qzfilename4402.parquet`,
  SHA-256 `9addc5c5…cdf6`), a copy of `test-data/prisena-demo.parquet` under a sentinel name
  (`78c20112…1588`), and generator output under a sentinel folder.

## Results

| # | Case | Result |
| --- | --- | --- |
| 1 | Startup | Passed. The Status Bar shows `Performance` and no development line. Help › Performance lists Record Performance (60 Seconds), Record Until Jobs Finish, Stop, Watch Performance (Keep 30 Seconds) and Save Last 30 Seconds. |
| 2 | Capture Off baseline | Passed. A native-panel Open showed 5,000 rows and 3 row groups. The sentinel Query returned `qzvalue8826`, 5,000 in 23 ms. A missing table gave `queryPlanningFailed (sql)`, hold then cancel gave `Query canceled.`, the fail directive gave `queryInjectedFailure (query)`, and Preview read rows 0–49 of 5,000. |
| 3 | Record 60 seconds from the menu | Passed. Query, error, hold and cancel, failure, Preview, wheel scroll and a second native Open gave the same results as with capture Off. Status read Recording at 59.0 s, Finishing at 60.4 s, and at 61.2 s the capture froze and the dialog opened. Facts: `deadline`, 60,000,000 µs, 1,051 records, 0 missing segments or final flushes. |
| 4 | Copy summary | Passed. Space on the focused button showed `Summary copied.`. The 12,581-byte summary uses wire names and contains no sentinel. |
| 5 | NSSavePanel cancel and save | Passed. The panel is titled `Export performance capture` and defaults to `prisena-performance.json`. Escape showed `Save canceled. The capture is still available.`. Saving showed `Capture saved locally.` and produced a file with mode 0600. |
| 6 | Export failure | Passed. Saving onto an existing non-empty folder name and confirming Replace showed `The performance action could not finish. The current capture is preserved.`. No temporary file remained and the folder was untouched. The re-export is byte-identical (`2f27fed7…7878`). |
| 7 | Record Until Jobs Finish, late Job | Passed. An early held Query kept the capture Recording through 64 s. A held Query dispatched at 64.8 s was late. Cancelling the early Job at 69.0 s gave Finishing after 0.6 s and froze the capture after 1.3 s while the late Job still ran. Facts: `jobsSettled`, 68,997,188 µs, `extended`, 1 eligible Job started, 0 pending. |
| 8 | 600-second limit | Passed. An eligible `generate_series` Query (10¹² rows) kept running. Status read Recording at 599.0 s, Finishing at 600.4 s, frozen at 601.2 s. Facts: `extensionLimit`, 600,000,000 µs, `extended`, 1 eligible Job pending. |
| 9 | Another owning Window | Passed. Its Status Bar shows plain `Performance`. Its dialog shows the global phase with every control disabled and `No saved capture yet.`, during Recording, Watching and while a snapshot is held. Help-menu Stop, Record, Watch and Save issued with it focused left the owner unchanged. |
| 10 | Editor Window routing | Passed. A Run Tab moved with "Move into New Window" mirrors the owner's state. Save Last 30 Seconds with the Editor Window focused created the owner's 296-record snapshot while both kept Watching. Editor projection records appear in the capture. |
| 11 | Watching lifecycle | Passed. Watch from the menu. Cancelling the panel and saving left Watching on, and the export reads `watchingSnapshot`, 30,000,000 µs. Discard showed `No saved capture yet.` and Watching continued. A new snapshot expired 600 s later and Watching continued. Stop turned capture Off and kept the latest snapshot as `Ready to preview`. |
| 12 | Generate | Passed. SF 0.01 wrote 8 Parquet outputs in about 2 s. The generated `nation` table gave 25 rows with `MIN(n_name) = ALGERIA`, matching a DuckDB readback. Cancelling an SF 1 batch showed `Canceled · No output batch was published.` and left no partial folder. A snapshot covering a later batch holds Worker `generate` records and no sentinel. |
| 13 | Privacy | Passed. All 10 saved exports have mode 0600. A full-byte scan of every export and the copied summary found no sentinel: paths, file and column names, cell values, SQL, aliases, the error table, generator folder names, Job handles, the target revision, Host and Worker PIDs, window labels, dates or epoch timestamps. |
| 14 | Keyboard | Passed. Space on the Status Bar button opens the dialog. Tab stays inside the modal dialog, Escape closes it, and focus returns to the button. |
| 15 | Appearance and minimum size | Passed. The non-owner dialog and the owner dialog with a preview table render in light, dark and System. A requested 900×600 window clamps to 1080×700, where both dialogs fit and the preview scrolls. Appearance was restored to System. |
| 16 | Logs | Host stderr contains only the Worker description line. No error, warning or panic appeared. |
| 17 | Rebuilt export validation | Passed on `847ea2e3`. The deadline export is exact, contains no `null`, passes the generated validator and passes `bun scripts/perf/analyze.ts summary`. The hidden warm Editor Window's realm omits its unmeasured refresh interval. |
| 18 | Manual Stop | Passed. Finishing after 0.4 s and frozen after 1.4 s. Facts: `manual`, 8,953,694 µs, matching the Stop time. |
| 19 | React profiling build | Passed. `frontendBuild` and every painted realm read `profiling`. Actual and base records appear for all five Profiler regions (Workbench, Tools, Document, Result Grid, Editor projection) across mount, update and nested update. `reactRenderDuration` leaves the unavailable list, and the export validates. |
| 20 | Development line (`bun run dev`) | Passed. The line shows frame statistics, then Open, Query and Preview stage breakdowns with Worker phases. Clicking it hides it. ⌥⌘P shows and hides it when sent as a real modifier chord, and ⌘P opens Quick Access. |

Coverage counters stay explicit. In case 3, 364 local-overflow records came from automated
typing that exceeded the Event Timing budget of 16 qualifying events per second. One record
arrived after the cutoff. Two duplicates are the designed deduplication of an Open's read
and decode stages, which arrive both from the Worker stream and from its terminal timing.
One Worker tail was unavailable at freeze.

## Defects found and fixed

1. **Frozen state never reached the owner UI in WKWebView ([#606](https://github.com/prisena/prisena/pull/606)).**
   The client's `cancelTimer` port was the bare `clearTimeout`. WebKit throws when it runs
   with another receiver. The capture's calibration timer is always pending, so every freeze
   threw: the Status Bar stayed on Finishing until an unrelated render, and the error path
   left WebView collection on after Off. A second owning Window read `Capture: Off` from the
   Host meanwhile, and a temporary diagnostic caught the throw in `cancelScheduled`. After the
   fix, case 3 opened the dialog at 61.2 s with no missing final flush.
2. **Summary text printed Rust debug names (#606).** It showed
   `Webview/Job/EventTimingDurationSome(PointerInput)`, `Some(…)` values and `threshold16ms`.
   It now prints wire names and `unavailable`.
3. **Exports wrote `null` that the schema forbids ([#607](https://github.com/prisena/prisena/pull/607)).**
   Unlimited settings and an unmeasured refresh interval made the analyzer reject native
   exports. The ae1ad524 exports below show this, and case 17 shows the fix.

## Observations, not fixed

- The preview table breaks long stage names mid-word at narrow widths.
- A new generator batch keeps the previous batch's scale in its default folder name. An
  SF 0.001 batch was named `tpch-1-…`. This lies outside observability.
- During the exploratory window the unbundled dev binary became LaunchServices
  `BackgroundOnly` and could no longer be activated. The cause was not established, and
  the bundled apps never showed it.
- `/* prisena-test:hold */` expires after 120 s (`queryHoldExpired`). A first 600-second
  attempt therefore ended as `jobsSettled` at about 121 s, so extension tests need a
  genuinely long Query.
- Synthetic Command shortcuts reach page handlers only when the modifier keys themselves are
  pressed. This is a test-tooling fact, not a product defect.

## Omissions

The WebView console was not inspected. Remote/S3, distribution, x86_64 and the complete
layout matrix were not run; the layout cases are representative. Durations are debug-Host
observations and are not baselines.

## Isolation and cleanup

No production source, default, dependency, permission or system lock setting changed during
the run. Only the two PR fixes changed code. The test identifiers kept their own app data,
and appearance was restored to System. A temporary display-awake assertion ran only while the
desktop was unlocked and was stopped. All Host, Worker and dev-server processes exited.
Fixtures and generator output stayed outside the repository.

## Evidence

[`evidence/observability-native-20261007/`](evidence/observability-native-20261007/) holds the
sentinel-clean exports, the copied summary and the analyzer outputs. `index.json` lists each
file's SHA-256, capture facts, coverage, validator result and scan result. Screenshots and
driver logs contain local paths, so they stay in the ignored build directory.
