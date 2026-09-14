# ADR-0126: Give an Editor Window the Workspace window's chrome

**Amended by ADR-0127:** [ADR-0127](0127-name-the-window-a-chrome-drag-moves.md)
replaces C2's permission grant with naming the window a drag moves — an Editor
Window's `invoke` arrives as its opener, so the editor capability's
`core:window:allow-start-dragging` was never consulted and is withdrawn. C1's
fused row, C3's placement measure and C4's trace stand.

- **Status:** Implemented 2026-09-11; complete automated gates pass —
  `bun run build`, `bun test tests --timeout 30000` (1,607 tests),
  `cargo fmt --all -- --check`,
  `cargo clippy -p prisena --all-targets --locked -- -D warnings`,
  `cargo test -p prisena --lib --locked` (58 passed, one existing ignored), both
  main-thread harnesses with `--locked`, and `git diff --check`. The debug
  bundle rebuilds. The physical drag of the new chrome is the owner's
  acceptance and is not claimed here; see Verification
- **Supersedes:** ADR-0120's visible AppKit title bar for Editor Windows and
  the separate 35-point HTML toolbar beneath it, and ADR-0121's removal of the
  leading chrome column
- **Preserves:** ADR-0120's WebKit user-content-controller isolation, which is
  what makes this decision possible; ADR-0119/ADR-0122's single Workspace
  owner; ADR-0124's independent native windows; ADR-0125's reveal
- **Affects:** ADR-0125's placement arithmetic, which measured the web
  content's top from the native title bar

The owner opened a torn-off Tab and reported that the Editor Window carries a
row the Workspace window does not: AppKit's title bar above the toolbar. The
two windows present the same Workspace and should read as the same kind of
window.

## Why the extra row exists, and why it no longer has to

ADR-0119 gave the child the Workspace window's fused chrome. The owner then
reported that the window could not be dragged, and ADR-0120 replaced that
chrome with a system title bar. The same decision found and fixed the real
cause: a popup created through WebKit's supplied target configuration inherits
the opener's `WKUserContentController`, so Wry's attempt to register the
child's own `ipc` script-message handler raised a duplicate-registration
exception that Wry swallows, leaving the child talking through the opener's
handler. ADR-0120 replaces that controller with a fresh one before Wry
initializes the child.

Wry registers its macOS IPC as a `WKScriptMessageHandler` on that controller
(`wry-0.55.1/src/wkwebview/class/wry_web_view_delegate.rs`), and the handler
closure carries the WebView it was built for. With the controller replaced,
the child's handler is its own and an `invoke` from the child is attributed to
the child. Tauri's drag region is exactly such an `invoke`:
`tauri-2.11.5/src/window/scripts/drag.js` walks the composed path for
`data-tauri-drag-region`, skips clickable elements, and calls
`plugin:window|start_dragging` — on the invoking window.

So the fix and the workaround landed together, and the fix was never tried
without the workaround. The workaround is what the owner is now looking at.

Upstream agrees with the owner: VS Code's auxiliary window builds the same
custom title bar the main window has —
`src/vs/workbench/browser/parts/editor/auxiliaryEditorPart.ts` creates one
through `titleService.createAuxiliaryTitlebarPart` whenever the main window
uses one — and its window options set `titleBarStyle: 'hidden'` for both
(`src/vs/platform/windows/electron-main/windows.ts`).

## Decision

**C1. One fused row, in both windows.** An Editor Window is built with the
three chrome properties the Workspace window already uses:
`TitleBarStyle::Overlay`, `hidden_title(true)` and traffic lights at
`(14, 17)`. `windowCapabilities` stops describing a native title bar: both
roles render the same `AppChrome`, with the leading column, its traffic-light
spacer and application identity, and the deep drag region. The
`is-native-toolbar` rules, the `nativeTitlebar` capability and the prop that
carried it are removed rather than set to false everywhere. The active Tab
still names the window through `on_document_title_changed`, which the Window
menu shows even though the title itself is hidden, exactly as for a Workspace
window.

**C2. Movement is the Workspace window's mechanism.** The child's capability
gains `core:window:allow-start-dragging`, the one permission the Workspace
window's capability holds for this, so the two differed only by the Workspace
window's `dialog:allow-open` when this decision was accepted. ADR-0136 later
removed that renderer permission from every Window and retained pickers behind
guarded host commands. Nothing else is added here: double-click behaviour,
clickable-element exclusion and the `deep`/`false` semantics all come from the
same injected script both windows already run. No Prisena command, native
mouse hook or drag-region reimplementation is introduced; a mechanism the
Workspace window does not need is a mechanism this decision does not want.

**C3. The web content's top is no longer below a title bar.** ADR-0125's
placement measures the native title height as
`frame.height − contentLayoutRect.height` and lifts the window by it so the
released Tab lands under the ghost. `contentLayoutRect` still excludes
AppKit's title-bar band for a window whose content view spans the whole frame,
which a fused window's does, so that measure would now lift the window by a
band the document does not have. It becomes
`frame.height − contentView.frame.height`: the distance from the window's top
edge to the document's own top edge, which is the title height for a window
with a title bar and zero for a fused one. `STRIP_LEFT` and `STRIP_TOP` are
measured inside the document and do not move.

**C4. Diagnostics, and a one-line way back.** The existing
`PRISENA_TRACE_TEAR_OFF` trace gains a rate-limited line for a native `Moved`
event on an Editor Window, so a debug bundle started from a terminal shows
whether a drag gesture actually reaches AppKit. If the owner finds the window
cannot be dragged, the escape hatch is to restore
`TitleBarStyle::Visible`/`hidden_title(false)` for the child alone: one
`#[cfg(target_os = "macos")]` builder branch, with the capability permission
and the fused row left in place for the next attempt.

**Not decided here.** The child's Command Center, Tool Dock and Activity rail
differences (ADR-0121) are unchanged: this decision is about the window's
chrome, not about what the window may do. No new command, event, URL,
transport or persisted state is introduced.

## Implementation notes

Four things the decision did not settle were decided while implementing it,
each the option closest to what the Workspace window already does:

- **The measure is named for what it is and lives beside the placement that
  uses it.** `document_top_offset(window)` in `editor_window_presentation.rs`
  answers `frame.height − contentView.frame.height` and is read by both the
  placement and the growth band, so the two cannot drift apart. A window with
  no content view — which AppKit does not produce for either of these — answers
  zero, the fused case, rather than lifting a window by a band nothing measured.
- **The harness builds the fused chrome from AppKit, not from Tauri.** The
  window harness creates real `NSWindow`s, and Tauri's builder is not available
  to it, so the second window states what `TitleBarStyle::Overlay` with
  `hidden_title` produces: `NSWindowStyleMask::FullSizeContentView`,
  `titlebarAppearsTransparent`, and a hidden title visibility. What the
  assertions then prove is the AppKit fact the decision rests on, and the
  builder properties themselves are read from the code.
- **`STRIP_LEFT` and `STRIP_TOP` do not move, and were re-measured to say so.**
  The fused row is the same 35-point `--titlebar-height` the toolbar it replaces
  was, so the first Tab's top-left inside an Editor Window document is still
  `{ x: 9, y: 40 }`. The constants' comment now says "HTML title row" where it
  said "HTML toolbar", because the row is no longer only a toolbar.
- **The movement trace keeps its own rate-limit state, and the drag harnesses
  are allowed not to reach it.** A `Moved` line is a Window event rather than a
  drag-source callback, so the two harnesses that include
  `native_tab_drag_reveal.rs` to exercise the five hooks reach none of the three
  items C4 adds. They carry `#[cfg_attr(test, allow(dead_code))]` individually,
  which keeps the hooks themselves covered by those harnesses instead of
  silencing the whole file.

## Verification

- **Config and capability.** The Editor Window builder in
  `src-tauri/src/window_runtime.rs` now states `TitleBarStyle::Overlay`,
  `hidden_title(true)` and `traffic_light_position(LogicalPosition::new(14.0,
  17.0))` — the same three properties, in the same `#[cfg(target_os = "macos")]`
  shape, as the Workspace owner builder in the same function. Every other
  builder property is unchanged, including `background_throttling`, the 720x500
  minimum and `on_document_title_changed`, which still names the window for the
  Window menu. `src-tauri/capabilities/editor-window.json` lists exactly
  `core:default` and `core:window:allow-start-dragging`;
  `tests/tauri-window-config.test.ts` asserts both capabilities' permission
  lists exactly. At this decision's acceptance the two differed only by the
  Workspace window's `dialog:allow-open`; ADR-0136 later removed that renderer
  permission.
- **Frontend.** `windowCapabilities` has no `nativeTitlebar` key at all:
  `tests/workbench-window-role.test.ts` asserts the exact remaining key order
  for both roles and that neither has the property, and its invariant is now
  `explorer === activityBar === workspaceRootActions`. The
  `.app-chrome.is-native-toolbar` rules and the prop are deleted rather than set
  false. `tests/vscode-shell-visual-contract.test.ts` replaces its
  `nativeTitlebar={capabilities.nativeTitlebar}` assertion with one that reads
  what now holds: `InspectorWorkbench.tsx` renders exactly one `<AppChrome`,
  `AppChrome.tsx` carries the literal `data-tauri-drag-region="deep"` and no
  computed drag-region expression and the traffic-light spacer div, and neither
  source nor the stylesheet mentions `nativeTitlebar` or `is-native-toolbar`.
- **Window harness.** `cargo test -p prisena --test editor_window_configuration
  --locked` keeps every earlier assertion and now runs ADR-0125's placement and
  growth for *both* chromes through one shared closure. It prints:
  `document top is 32 for a titled Window and 0 for a fused one, whose
  contentLayoutRect still subtracts 32`. That last number is exactly the trap
  C3 names — the withdrawn measure reports a 32-point title band for a window
  whose document starts at the frame's top — and it is asserted equal to the
  titled window's real band, so the two cannot be confused. With
  `TabGrabOffset { x: 96, y: 13, width: 150, height: 35 }` and a release at
  `(640, 680)`, both windows put the first Tab's top-left at `pointer − grab`,
  both grow from the band around that Tab, both refuse to be bounded by a
  720x500 `contentMinSize` while doing it, and both end at the prepared frame
  with `DocumentWindow` restored. The pure band arithmetic keeps its unit test
  in `cargo test -p prisena --lib`, which now also states the fused case: a
  document top of zero leaves the band exactly `STRIP_TOP + tab height +
  STRIP_BOTTOM` tall.
- **Diagnostics.** `tauri::WindowEvent::Moved` on a label matching the Editor
  Window prefix prints one `prisena tear-off: moved <label> to (x, y)` line
  through the existing `trace_tear_off`, so it is debug-only, silent without
  `PRISENA_TRACE_TEAR_OFF`, and rate limited to one line per window per 200 ms.
  The rate limit is read from the code, not observed: no gesture was performed
  here, and the harnesses do not raise Window events.
- **Browser Mock, 2026-09-11, presentation evidence only.** `bun run dev` at
  `http://localhost:1420`, emulated at 1440x920. The main Workspace chrome
  renders its leading column at `x: 12`, the 75-point traffic-light spacer at
  `x: 12`, the identity "Prisena THROWAWAY PROTOTYPE", and the Command Center
  centred at **719.996** against a window centre of **720**, with
  `data-tauri-drag-region="deep"` on the row. An Editor Window document was then
  reached through the Tab menu's **Move into New Window**: Chrome refuses the
  real popup in this pane, so `window.open` was intercepted and the child hosted
  in a same-origin iframe at 1080x665 whose `opener` was reassigned to the owner
  across the navigation through a `MessageChannel` loop; the child connected to
  the real host and took the real File Tab. That child rendered the *same*
  leading column — spacer 75 points wide at `x: 12`, the same identity — with
  `data-tauri-drag-region="deep"` and a computed `-webkit-app-region: drag` on
  the row, where it previously rendered a bare toolbar with an empty leading
  cell. Its Command Center measured **539.996** against a window centre of
  **540**, so the centring ADR-0121 asked for is unchanged. It still has no
  Activity Bar, its first Tab is still at `{ x: 9, y: 40 }` — `STRIP_LEFT` and
  `STRIP_TOP` unchanged — and there was no document-wide horizontal overflow and
  no console warning or error. The probe was removed, the page reloaded and the
  viewport override cleared afterwards.
- **Gates**, all on 2026-09-11: `bun run build`; `bun test tests --timeout
  30000` — **1,607 tests** across 145 files, 10,370 assertions;
  `cargo fmt --all -- --check`;
  `cargo clippy -p prisena --all-targets --locked -- -D warnings`;
  `cargo test -p prisena --lib --locked` (58 passed, one existing ignored);
  `cargo test -p prisena --test editor_window_configuration --locked` (three
  PASS lines) and `cargo test -p prisena --test native_tab_drag_dispatch
  --locked` (twenty-nine PASS lines, unchanged); `git diff --check`.
  `Cargo.lock` and `bun.lock` are unchanged, no dependency moved and no feature
  was added. The frontend gate was run red first: the capability assertion
  failed on the missing `core:window:allow-start-dragging` before the
  permission was added.
- **Not verified here.** No physical mouse drag of the new chrome was
  performed, so C2 is proven only by the permission, the rendered drag region
  and the injected script both windows already run — not by observation. C4's
  rate limit and its line are read from the code for the same reason. The
  Browser Mock has no shell: it has no `data-tauri-drag-region` consumer, no
  traffic lights behind the spacer and no native title band, so what it shows is
  the document, not the window. `bun run tauri build --debug` rebuilt
  `target/debug/bundle/macos/Prisena.app` with this change and both offline
  resource verifiers passed; the application was not driven from here, because
  reaching its Open picker and Tab menu needs Accessibility permission the owner
  has not granted. The bundle is in place for the owner, who can start it from a
  terminal with `PRISENA_TRACE_TEAR_OFF=1` and see a `moved …` line for each
  drag of an Editor Window's chrome. If that line never appears, C4's escape
  hatch is the one builder branch named above.
