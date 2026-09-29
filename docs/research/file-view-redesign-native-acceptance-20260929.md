# File view redesign native acceptance — 2026-09-29

## Source and scope

- Source: `357c58b5` on `main` ("Draw the file's layout in the Structure
  overview", #530), the last of the five pull requests of the File view
  redesign (#526–#530, issue #525, ADR-0156). The worktree was clean.
- Fixes re-checked at `07665364` on branch `native-acceptance-fixes`
  (frontend only, merged with this report). Its code is the code the merged
  commit carries.
- Platform: macOS 27.0 (26A428), Apple Silicon (arm64); Bun 1.4.0 and Rust
  1.94.0.
- Selection: `build-configs/default.json`, plugin `parquet`, Query and
  Generate enabled, test controls disabled. Worker build `47a5a5d52d6028c4`.
- Builds: `bun run dev` for the debug startup check, with its Vite server on
  port 1422 because the owner's prototype server held 1420. Native UI
  observations used the release bundle from `bun run app:build`
  (`target/release/bundle/macos/Prisena.app`, 158.99 MiB), with the Host
  started from the bundle's executable so its log was kept. The debug Host
  has no bundle identifier, so desktop automation cannot address its window.
- Driver: desktop automation with the owner's approval. The Browser Mock was
  used only to check the fixes' presentation before the native re-check; it
  is not evidence here.
- Test root: `/tmp/prisena-acceptance-20260929/`, holding a copy of the
  tracked fixture and every generated output. Nothing from it is in Git.

## Automated results

At `357c58b5`, these gates ran on its tree-identical pull request head
`ae837448` immediately before the merge:

| Check | Result |
| --- | --- |
| `cargo fmt --all -- --check` | passed |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | passed |
| Clippy on `prisena-default-worker` with `plugin-parquet,plugin-csv,query,generate` | passed |
| `cargo test --workspace --locked` | passed: 491 tests |
| Worker library tests with `plugin-parquet,plugin-csv,query,generate` | passed: 59 tests, 1 ignored (the Browser Mock recorder) |
| `bun test tests` / `bun run typecheck` / `bun run build` | passed: 1,219 tests; no Browser Mock recording in `dist/` |
| `wire:check`, `default-worker:check`, `format-host:check`, `format-plugins:check`, `plugin-imports:check`, `frontend-selection:check`, `marks:check`, `git diff --check` | passed |

At `07665364`: `bun run typecheck`, `bun test tests` (1,221 tests),
`bun run build`, `plugin-imports:check`, `frontend-selection:check`,
`format-plugins:check`, `marks:check` and `git diff --check` passed. The fix
changes no Rust.

## Native observations at `357c58b5`

| Case | Result |
| --- | --- |
| Startup | passed: the debug and release Hosts both logged `described format Worker … (build 47a5a5d52d6028c4): plugins [parquet]` |
| Open File through the native picker | passed: `prisena-demo.parquet`, Revision `rev·f8dc839a46a2b8bb`, 6,000 rows, 12 Row Groups, 15 leaf columns, 888 Pages retained, producer `prisena demo generator`, Parquet version 2 |
| Landing page | passed: one column of banded spec lines under figures; the subject bar's reads in two rows (Preview data and Query, then File details) |
| File details and the File Tool | passed: the read opened the bottom Panel on the File Tool, stating Source, Format, Storage and Encoding and indexes; the same facts on the Schema, Row Group, Page and Query routes |
| The file's layout | passed: `346,300 B · every byte accounted for`, a strip of 29 regions and the tree from the tail. Its totals match an independent read of the footer with DuckDB's `parquet_metadata`: 180 Column Chunks, 203,236 B of pages and 91,500 B of bloom filters |
| Pointing at a Row Group's region | tip and Outline ring passed; the matrix row was not lit — **failed**, fixed in `07665364` |
| Clicking a Row Group's region | passed: opened Row Group #3 |
| Pointing at a Row Group in the Outline | passed: lit its two regions and its matrix row |
| Browsing through the Outline and the Breadcrumb | passed: Schema, Row Groups (compound rows), Row Group #0, Column Chunk `vendor_id`, its Physical Pages (compound rows), Page #1 and the Revision page |
| Preview | passed: Page #1's rows in the Preview Tool, `NATIVE EVIDENCE`, 0–49 of 128 |
| Introspect | passed: Page detail and the Physical entries Tool |
| Query | passed: `SELECT COUNT(*) FROM data;` opened a new Run (6,000) with Summary, Plans (DataFusion 54.1.0, executed-plan profile) and Arrow (one batch) |
| Failing statement | passed: `queryPlanningFailed (sql)`; the earlier Run stayed intact |
| Generate and reopen | passed: TPC-H SF 0.01 `nation` published and opened. Its layout, `3,074 B · every byte accounted for`, states a parquet-rs 58.4.0 format v1 file with no bloom filters. Query returned 25 rows, keys 0–24; DuckDB read the same |
| Generate a large table | passed: SF 1 `lineitem`, 6,001,215 rows, 227 MiB. DuckDB read 6,001,215 rows and `SUM(l_quantity)` 153,078,795, the TPC-H SF 1 values |
| Cancel generation | no partial batch published and the Worker went idle: passed. The batch then stayed `Canceling` for more than five minutes and never reached a terminal state — **failed**, not fixed here (below) |
| Close a Window during generation | passed: a second Window closed at 5 of 8 outputs published nothing; the Worker went idle and the other Window showed no generation |
| Quit with a batch stuck in `Canceling` | passed: the Host exited and the Worker was reaped |
| Light appearance | passed: the landing page, file layout and File Tool in Light, then restored to System |
| Minimum window with the Data generator and Outline side bars | the subject bar squeezed the file's name to one letter beside its reads, and the file layout clipped its branches' bars and shares — **failed**, fixed in `07665364` |

## Re-check at `07665364`

| Case | Result |
| --- | --- |
| Pointing at Row Group #3's pages | passed: its matrix row is ringed as well as the Outline row |
| Subject bar at the minimum window, both side bars open | passed: the name stays whole and the reads wrap under it |
| File layout in the same narrow card | passed: the four branches hang under Column chunks, bars and shares in full |

## Open defect

A canceled generation stays `Canceling`. With SF 1 and all eight tables,
Cancel generation at 7 of 8 outputs removed the batch's folder and left the
Worker idle, but the Generation tab, the Data generator side bar and the
status bar kept stating `Canceling` / `Generating data` until the application
quit. Sampling showed every Host and Worker thread parked. The redesign
changed no generation code (`src/components/generator`, `src/api`,
`src-tauri`, `crates/prisena-generator`), so this is not a regression of
#526–#530. It is filed as a follow-up.

### Follow-up: the defect is fixed

Later on 2026-09-29 the cause was found in the WebView.
- The terminal `canceled` event became a bare `{ state: "canceled" }` reading.
- The native generation snapshot then counted no outputs and no rows.
- The Window refused that snapshot as a regression of the progress it held (7 of 8).
- The monitor stops at the first terminal phase it reads, so it never read again.

The fix keeps a failed or canceled Job's last progress, as a completed Job's
already did, and the Window no longer refuses its batch's own terminal
snapshot. Unit tests cover both. The native re-check ran on the fix's branch
commit `70e2dfc8`, a release bundle of the same selection and Worker build:

| Case | Result |
| --- | --- |
| Cancel generation during SF 1 with all eight tables, at 6 of 8 outputs | passed: within a second the Generation tab and the side bar stated `Canceled`, `7 of 8`, `nothing was published`, and the status bar no longer stated `Generating data`. No batch folder was published and New batch was offered again |

The canceled page then showed a new spec-sheet defect. Its reason-only
coverage chip, `not applicable · No output batch was published.`, ran past the
line's 236px label column into its facts. The same change makes the chip wrap
inside that column. This was checked in the Browser Mock at a page width that
keeps the line unstacked, but not re-checked natively.

## Observations outside the redesign

- In three of three attempts, the first click on Run & Observe after typing
  a statement did not start a Run; the second did. The Query editor and its
  Run control are unchanged since before #526. The cause was not
  investigated, and synthetic input may contribute.
- A planning failure states only `queryPlanningFailed (sql)`, not the
  engine's message, and the File Tool repeats it as a banner.
- The generator reads `1 tables → Parquet → 1 outputs` and
  `Generate 1 outputs`, and a batch whose scale factor changed after New batch
  keeps the old one in its folder name (`tpch-0.01-…` for an SF 1 batch).
- The Host log holds one input-method diagnostic
  (`IMKCFRunLoopWakeUpReliable`) and no application error. The release build
  has no WebView inspector, so its console was not audited.

## Not run

Worker loss and Retry, Query cancellation and the hold/fail test controls
(the development selection was not built), concurrent Tabs beyond two
Windows, Channel transport under load, credential vault flows, remote
sources, signing, notarization or distribution, x86_64, and the complete
theme and window-size matrix. Only dark (System), Light and the minimum
window with two side bars were observed.

## Evidence

- `test-data/prisena-demo.parquet` and its copy under the test root:
  `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
- Generated `nation.parquet` (3,074 B):
  `ea34f6df3abe9ba3f9d579b947366e2681092276273318712cb16de4a9a52a3b`.
- Generated `lineitem.parquet` (238,380,852 B):
  `d288b9b7fe3de4a8efef9b50b8b8b1cac5f2d8ad4691ce8d543334dbe872ea16`.
- Host logs `host.log`, `host-2.log` and `host-3.log` and the build logs
  stay under the test root.

Appearance was restored to System. Window size and side bars are not
persisted, and the next launch opened at the default size. The canonical
fixture, lockfiles, generated contracts and user data were unchanged.
