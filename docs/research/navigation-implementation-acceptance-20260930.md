# Tab and navigation implementation checks — 2026-09-29/30

This report distinguishes implementation, automated checks, Browser Mock
presentation and native observations. It is not distribution acceptance.

## Source and environment

- Step 1: `d8e2492d7fb74111c7e7db27533ba9474e31c04d`,
  [connected Tabs](https://github.com/prisena/prisena/pull/539).
- Step 2: `adf2c2496f7e7549d6ff007939f43c4039d4e1ae`,
  [Workspace history](https://github.com/prisena/prisena/pull/540).
- Step 3: `feat/workbench-history-controls`, based on step 2, with the
  controls/controller/shared-scroll and explicit native focus-origin changes
  in this PR. The final native pass on 2026-09-30 binds to
  `9e914901c2102966bb6b84c9b8d3f81ba7be4c94`. The earlier lock block was
  resolved; the two defects found by this pass were fixed and rechecked.
- macOS 27.0, arm64; Rust 1.94.0; Bun 1.4.0. Native development selection:
  `build-configs/parquet-development.json`, debug profile, plugin `parquet`,
  existing Query hold/fail controls enabled. Worker description reported
  build `47a5a5d52d6028c4`.
- Native UI used a distinctly named temporary `Prisena Navigation QA.app`,
  containing copies of the current debug Host/Worker with a local app
  identifier. This avoids accidentally inspecting the older installed app.
  Its WebView uses the worktree's development server on localhost:1438;
  plain Browser Mock checks use localhost:1437. The final run used a distinct
  `Prisena Navigation Trace.app` to retain sanitized process logs, with the
  built frontend served statically on localhost:1438. This prevents dev hot
  reload from invalidating hidden-window state during acceptance.
- Two disposable copies of `test-data/prisena-demo.parquet`, named
  `/tmp/prisena-navigation-smoke-20260929/{warehouse,archive}/orders.parquet`.
  Both SHA-256: `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
  The tracked fixture was not modified.

## Automated — passed

- Final `bun run build`, `bun test tests`: **1,340 tests passed**, 134 files.
  No Browser Mock recording appears in the build output; the existing Vite
  large-chunk warning remains.
- `cargo fmt --all -- --check`, `cargo test --workspace --locked`:
  **496 tests passed**; `cargo clippy --workspace --all-targets --locked -- -D warnings`.
- `bun run wire:check`: 68 schemas and both generated TypeScript files current.
- `format-plugins:check`, `marks:check`, `frontend-selection:check`,
  `format-host:check`, `default-worker:check` passed. The Host dependency graph
  remains engine-free on both macOS targets; this is not x86_64 UI execution.
- `git diff --check` passed. bun.lock is unchanged. Cargo.lock adds only the
  Host's direct dependency edge to the already resolved `dispatch2 0.3.1`;
  no package version changed. Existing Foundation notification/block features
  and dispatch2's main serial queue support focus capture and deferred delivery.
  No Tauri permission was broadened.

Coverage includes exact identities and 50-position bounds, branching and
fallback, Opening fresh/existing/Retry mapping, stale Query presentation,
awaited focus false/throw/move/close, programmatic focus reports before and
after promise settlement, ordinary focus after stale reports, no live-read
replay, retained-page loading, shortcut/overlay/IME event ownership, scroll
key retirement, and cancellation of delayed scroll restoration without a
following scroll event.

The focus regression was reproduced with the real host/controller/reducer:
a late untagged programmatic focus could be mistaken for a user visit after
its pending replay disappeared. The fix carries origin from the native
operation instead of using a time window. AppKit's synchronous
[notification observer contract](https://developer.apple.com/documentation/Foundation/NotificationCenter/addObserver%28forName%3Aobject%3Aqueue%3Ausing%3A%29)
with a nil queue permits capture before Tao's later Focused delivery. Scope,
serialization, ownership, cleanup and stale-delivery behavior have automated
coverage. The final real-window check passed after delivery was deferred onto
macOS's main serial dispatch queue. Emitting directly inside a synchronous
AppKit notification had re-entered Wry's borrowed window map during window
closure and exited with `RefCell already mutably borrowed`; that failure was
reproduced, captured and eliminated by the final native rebuild.

## Browser Mock — passed presentation checks

- System-resolved light, explicit light and dark at 1080×700; connected Tab
  surfaces, neutral icons and visible keyboard focus.
- Duplicate Session ordinals, keyboard Home activation, two editor groups,
  and the narrow-split close control remaining inside its strip viewport.
  Distinct-source suffix semantics also have dedicated local/S3/Unicode tests.
- Overview → Schema enables Back; Back restores Overview and enables Forward;
  Control+Shift+- returns to Schema.
- Scrolling Overview to 700px, visiting the recorded Run and returning with
  Back restores the main-content scrollTop to 700px. Scrolling itself creates
  no visit.

- The real React/ResizeObserver regression at
  `/tests/browser/navigation-scroll.html` first failed on the moved-window
  pattern, then passed all six assertions. A hidden page retains its 305px
  destination; a new focus intent revealing that same mounted page reattaches
  restoration. Actual route changes retire the old subscription and preserve
  each page's own offset.

These use recorded Worker replies and cannot establish native focus, source
reading or physical input-device delivery. Hot reload during model/schema
editing produced transient stale-state errors; the final checks were made
from a fresh load, not from those invalidated development states.

## Native observations

| Case | Status | Evidence / boundary |
| --- | --- | --- |
| Real Open of the two same-name fixture copies | Passed on step 2 code | Exact paths appear in the native tooltips; Tab suffixes show warehouse/archive. WebView URL localhost:1438, not the installed release's tauri URL. |
| `SELECT COUNT(*) AS rows FROM data;` | Passed on step 2 code | Success creates a new immutable Run; native result captures one output row. |
| Held Query; navigate to the other File, return, choose Overview, cancel | Passed on step 2 code | `/* prisena-test:hold */ SELECT * FROM data;` uses the selected development control. After cancellation, the File remains on Overview and reports `Query canceled.` |
| Final native focus-origin Host/Worker rebuild | Passed build/startup and UI | Source `9e914901`, debug Parquet development selection. Host SHA-256 `5b626c7be0e3ed6c01f13937a019596f588174382ad52a9bf7a66a746dd8831b`; Worker SHA-256 `9a21714c707f8aa96e90097cff488972c85c4532caf34544a00ec6f63a1cc7ff`. |
| Same-window Back/Forward and SQL-focus shortcuts | Passed | Control+- returns Query to Overview while the SQL editor has focus; Control+Shift+- returns Query. A successful COUNT Run reports one captured output row with value 6,000. Back returns to that File's Query without executing it again. |
| Exact cross-file and cross-window replay | Passed | Archive Schema → warehouse Overview → Back returns archive Schema. Move archive into an Editor Window; Back focuses the main warehouse Window, Forward focuses archive's Editor Window and Schema. Repeated replay does not produce a spurious new visit. |
| Branch and closed-target behavior | Passed | Back to Overview then choose Schema disables Forward. Closing the historical archive Tab leaves warehouse Overview with unreachable archive positions pruned and both arrows disabled. No file is reopened. |
| Menu priority | Passed | Control+- while the native Tab menu is open leaves the menu and Schema route in place; Escape restores the same route and history labels. IME composition remains automated coverage only. |
| Scroll restoration across Editor Window movement | Passed after fix | The original one-File move preserved its memory but a native focus intent canceled the hidden view's restore, leaving it at the top. Reattaching the subscription on the new intent restores the same retained page. The native move and close/return path preserves the visible content position. |
| Editor Window closure | Passed after fix | Closing the Editor Window returns its Tab to the owner and the process remains alive. This reproduced the inline-emission Wry panic before deferred FIFO delivery and passed on the final binary. |
| Physical mouse side-button delivery | Not run | DOM button 3/4 lifecycle is tested; the available native input tool exposes only left/right/middle buttons. Actual device/WKWebView delivery is not claimed. |
| Generate/reopen and full Preview/Introspect regression on final source | Not run | Existing model and unit coverage passed; this run did not repeat the entire native acceptance matrix. |

## Final boundary

The scoped native focus/navigation pass is complete on `9e914901`; the code
was clean at that tested revision. Subsequent acceptance/documentation updates
are documentation only. The final source keeps exact programmatic origin
capture synchronous, and delivers its copied event asynchronously in FIFO order
on the main dispatch queue. It adds no custom event buffer or source authority.

The physical side-button device path, native IME composition, and the entire
Preview/Introspect/Generate regression matrix were not repeated in this pass.
Their existing automated/model evidence is not relabelled as fresh native
execution. This remains local debug acceptance, not distribution or remote
acceptance. Rebase/squash integration must preserve the tested implementation
content; compare the final tree before extending this record to the mainline.
