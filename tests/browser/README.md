# Browser client regression fixtures

These development-only pages mount real React client roots and exercise the
production Workbench components with illustrative data. They are not imported
by the production application and are not run by `bun test tests`.

## Surface error boundaries

Start the local development server from the repository root:

```sh
bun run dev:browser --host 127.0.0.1
```

Open `/tests/browser/surface-boundaries.html` on the printed local URL. The
report must have `data-result="passed"` and 27 `PASS` lines. It replays the
recorded Worker document and Query the Browser Mock uses, and covers actual
File (Inspection Document) and Run render failures, Tool contribution callbacks, independent
controls, stable/reset identities, explicit display retry and a short Tool
body whose error card must scroll to expose Retry.

For visual checks, use:

```text
/tests/browser/surface-boundaries.html?visual=file&theme=light
/tests/browser/surface-boundaries.html?visual=run&theme=dark
/tests/browser/surface-boundaries.html?visual=tool&panel=120&theme=dark
```

The controls switch File/Run/Tool failures and light/dark appearance. At both
1440×920 and 1080×700, inspect each failed surface and its unaffected peers in
both themes. Select **Allow display retry**, then use the failed surface's
**Retry display** button; the short Tool card must scroll without scrolling the
page. No fixture action reads a source or executes a native Job.

This fixture proves client render-error isolation, not native parsing, RPC or
WKWebView application acceptance. React boundaries do not isolate a frontend
dead loop, event-handler error, asynchronous rejection or error in shared state
projection outside the boundary. The boundary itself performs only presentation
retry; mounted plugin loaders retain their normal correlation/cache rules.

## Navigation scroll across window reveal

Open `/tests/browser/navigation-scroll.html` on the local development server.
The report must have `data-result="passed"` and six `PASS` lines. This fixture
mounts the production scroll hook with real React and ResizeObserver: a hidden
page keeps its saved 305px offset, then a newer owner focus intent reveals the
same mounted page. It also checks route retirement and retaining a reader's
latest offset through later focus. This is client lifecycle evidence; native
Editor Window movement is checked separately in the dated acceptance report.

## Query editor give-way

Open `/tests/browser/query-editor-give-way.html` on the local development
server in a viewport of at least 1280×900, then again at 400×270. Each report
must have `data-result="passed"` and 17 `PASS` lines; repeat with
`?theme=dark`. The page mounts the production Query editor in Pane-sized
boxes with illustrative Runs and checks what happy-dom cannot: container
queries, sticky positioning, ResizeObserver and focus (#659, the review of
#669). It draws 960 run lines — Runs 1, 12, 123 and 1,234, succeeded and
running, with the Run's Tab open and closed, with and without changed SQL,
with 3 and 100 Runs, at 15 widths from 218 to 900px — and requires every part
whole, the state drawn and the status naming its Run. It also checks idle
lines, pages from 147px tall keeping 48px of SQL and the run line without
scrolling (a refusal's compact form included), the sticky header of a 60px
page, a lost Session's editor, focus and the accessibility tree across the
576px crossing, and that popovers and Runs menu rows fit the viewport.
`?visual` draws a gallery of the bands for screenshots instead of checking.
This is presentation evidence for the editor page only; it runs no Query and
does not prove native WKWebView or Editor Window behaviour.

## Virtual table pointer and keyboard focus

Open `/tests/browser/virtual-table-focus.html` on the local development server.
The report must have `data-result="passed"` and nine `PASS` lines. It mounts
the production VirtualTable in React StrictMode, scrolls its active row out
of the rendered window, and checks keyboard focus restoration after a pointer
release or cancellation outside the table (including stopped bubbling) and
after window blur. It also checks that pointer focus on a scrolled table does
not move the pressed row and that the following click selects that row.
This is a real client DOM regression, not native WKWebView acceptance.

Open `/tests/browser/virtual-table-scroll.html` for the scroll-window contract.
Its report must contain 21 `PASS` entries and `data-result="passed"`. It checks
that micro-scrolling does not reconstruct unchanged cells while every exact
offset is delivered, then covers window transitions, active-descendant identity,
keyboard focus/navigation, restoration, sorting, row-height/viewport changes,
replacement evidence and pending/completed visibility probes. The optimized
micro-scroll case reports zero cell reconstructions; this is a functional
render-work assertion, not an FPS guarantee. Frozen headers and body cells
also stay aligned immediately after horizontal movement, before any scroll
callback, and after it settles, including reverse motion and the far edge.
Horizontal scrolling writes no inline styles and rebuilds no cells. Multiple
frozen columns retain their resolved insets after keyboard resizing and
virtual row replacement; turning freezing off restores normal movement.
Repeat with `?theme=light`, `?theme=dark` and the system default.

## Grid performance diagnostics

For a bounded timing feedback loop, open
`/tests/browser/grid-scroll-performance.html?rows=50&columns=15&visibleRows=12&axis=vertical&startDelayMs=5000`
and choose **Run idle + scroll sample**. The default run waits 5.25 seconds,
measures three seconds idle, then three seconds of real DOM scrolling after
a 250-ms gap. Read the final report after at least 12.5 seconds without AX,
screenshots or other external inspection during the baseline. The short
summary is accessible to native AX readers; the full JSON remains in `#report`.
`axis=horizontal` changes the scroll axis and `mode=burst` applies four spaced
offset changes. Rows, columns, duration and sample retention remain bounded.

The report states callback intervals, genuine React render observations,
cell-render and scroll counts, actual offset travel and visibility/focus/loss
flags. `failed` means the configured gap threshold was exceeded; `unavailable`
means foreground, actual visible rows, scrolling or retention requirements
were not met. It uses illustrative values through the production VirtualTable.
A native WKWebView loading this test page establishes that component's
scheduling only, not Worker or full-Workbench acceptance. For an AX-interference
arm, keep the same build, viewport, workload and timing and record the actual
AX request times; reads after the sample ended are not an interference arm.
Visibility/focus flags do not prove an unlocked or unoccluded desktop. Record
external display/lock conditions separately and exclude locked/sleeping runs
from timing comparisons even when the page still reports focus and visibility.

Open `/tests/browser/grid-performance.html` on the local development server.
The report must have `data-result="passed"` and 19 `PASS` lines. Run it on
both the default development server and `PRISENA_DEV_STATUS=0 bun run dev:browser`.
It mounts
the production ArrowGrid/VirtualTable in React StrictMode and checks one
`gridFirstVisible` only when a real data row intersects the viewport. Hidden
rows, an empty table, a collapsed clipping ancestor and visible overscan rows
cannot claim a viewport commit; revealing actual viewport rows completes the
pending probe. Child-only scrolls after successful completion and the ten-second
expiry perform no diagnostic visibility geometry reads. Processed scroll updates produce one `scrollGesture` and one
`scrollGestureFrameGapMax` after quiet, using the real rAF sampler. With
diagnostics off, diagnostic call stacks make no clock, timer or rAF calls.
Runtime Off synchronously releases an active scroll sampler and pending grid probe
without another scroll. The fixture tracks actual diagnostic frame/timer handles,
checks that no sampling occurs while Off, and verifies a fresh one-update gesture
after On on the same mounted grid.

This uses illustrative Arrow data in a browser client realm. It does not prove
native Open/Query transport, WKWebView scheduling, native stderr collection or
Editor Window handoff. An Editor Window's separate client realm does not share
the owner's weak table correlations or pending grid probes; a grid commit
there leaves the owner probe unobserved until it expires. Expiry while a Run
page shows another view than its Rows is covered by the pure probe tests
rather than this DOM fixture.

## Performance capture preview

Open `/tests/browser/performance-capture.html?theme=light` and `?theme=dark`
 at 1080×700. The report must have `data-result="passed"` with ten PASS lines.
It mounts the ordinary production dialog with generated illustrative state and
mock command ports, checking explicit Watching, independent Frozen, report paging,
token-only canceled export, discard, missing p95 and horizontal layout. Use Escape
and keyboard focus manually. This is **browser presentation only**; no native
menu, WKWebView transport, NSSavePanel or filesystem claim follows from it.

## Recorded Plan Map / Raw / Profile

Open `/tests/browser/plan-profile.html?theme=light` (also `dark` / `system`)
at 1440×920 and 1080×700. It replays the real Worker Run the Browser Mock
replays, through the production decoders a native claim uses: the Results
frame, its framed-result envelope and the Run Evidence segment, fed to the
reader in 1 MiB chunks (ADR-0181). It mounts the production Plan Pane beside
the production Profile (#655), leading to each other as the Run page's views
do. `metrics=off` replays the recorded metrics-off Run, whose Profile has
nothing to read. `map=N` draws only the Executed Map's first N operators and
`raw=BYTES` keeps only that much of its Raw text — simulated limits, so the
Map's "not drawn" note, Profile's "not in Map" marks and the cut Raw text's
note can be looked at; the recording itself is whole. The ignored
`spawned_worker_query_keeps_every_observation_beyond_the_old_per_node_caps`
test writes the frames and segments of its own Runs under
`PRISENA_PLAN_EVIDENCE_OUTPUT` for offline inspection; the page replays only
the recording. No recording is imported into a production bundle.

Check each representation, warning disclosures and operator links, the
Operators tree and its inspector (strips, the All toggle, heat cells for
`send_time`), the Observations table's search, facets, toggles and orders,
and keyboard access to the tree, strips, heat cells and tables. This is
browser presentation of real recorded metrics, **not native GUI
acceptance**. Its Run duration is an explicitly labeled illustrative zero;
operator values are untouched segment evidence.
