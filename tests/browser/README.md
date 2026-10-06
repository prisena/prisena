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

## Virtual table pointer and keyboard focus

Open `/tests/browser/virtual-table-focus.html` on the local development server.
The report must have `data-result="passed"` and nine `PASS` lines. It mounts
the production VirtualTable in React StrictMode, scrolls its active row out
of the rendered window, and checks keyboard focus restoration after a pointer
release or cancellation outside the table (including stopped bubbling) and
after window blur. It also checks that pointer focus on a scrolled table does
not move the pressed row and that the following click selects that row.
This is a real client DOM regression, not native WKWebView acceptance.

## Grid performance diagnostics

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
there leaves the owner probe unobserved until it expires. Summary-only expiry
is covered by the pure probe tests rather than this DOM fixture.

## Performance capture preview

Open `/tests/browser/performance-capture.html?theme=light` and `?theme=dark`
 at 1080×700. The report must have `data-result="passed"` with ten PASS lines.
It mounts the ordinary production dialog with generated illustrative state and
mock command ports, checking explicit Watching, independent Frozen, report paging,
token-only canceled export, discard, missing p95 and horizontal layout. Use Escape
and keyboard focus manually. This is **browser presentation only**; no native
menu, WKWebView transport, NSSavePanel or filesystem claim follows from it.
