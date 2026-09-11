# ADR-0125: Reveal a torn-off Editor Window under the released Tab

- **Status:** Implemented 2026-09-11; complete automated gates pass, including
  two main-thread AppKit/WebKit harnesses. The debug bundle rebuilds and
  launches, but the native smoke and the physical mouse tear-off were not
  obtained and are not claimed; see Verification
- **Follow-up implemented 2026-09-11** (reveal at release, fill afterwards):
  R1-R4 below are in the tree and the same gates pass again — `bun run build`,
  `bun test tests` (1,604 tests), `cargo fmt`, `cargo clippy --all-targets`,
  `cargo test --lib` (57), both main-thread harnesses, `git diff --check`. The
  physical tear-off is still the owner's acceptance
- **Follow-up implemented 2026-09-11** (the released Tab expands into its
  window): S1-S3 below are in the tree and the same gates pass again —
  `bun run build`, `bun test tests` (1,605 tests), `cargo fmt`,
  `cargo clippy --all-targets`, `cargo test --lib` (58), both main-thread
  harnesses, `git diff --check`. The physical tear-off remains the owner's
  acceptance, and `PRISENA_TRACE_TEAR_OFF=1` is how it is reported
- **Follow-up implemented 2026-09-11** (the shipping WebKit's legacy
  `dragImage:…slideBack:` entry): T1-T2 below are in the tree and the same
  gates pass again — `bun run build`, `bun test tests` (1,605 tests),
  `cargo fmt`, `cargo clippy --all-targets`, `cargo test --lib` (58), both
  main-thread harnesses, `git diff --check`. This fifth hook is the one a real
  page drag on this system reaches; the physical tear-off remains the owner's
  acceptance
- **Amends:** ADR-0123's native presentation of a torn-off Tab and
  ADR-0124's `present_editor_window` contract and placement
- **Preserves:** ADR-0119/ADR-0122's single Workspace owner, ADR-0123's
  one-use drag transaction, ADR-0124's independent native windows, and exact
  Tab/Session/Run identities

The owner asked for the complete window-creation effect when a Tab is dragged
beyond its window: the dragged Tab should become a new Editor Window where it
was released, the way VS Code does it. The reference is the owner-supplied
VS Code **1.136.1** source at
`/Users/xunixhuang/Source/github_project/vscode-1.136.1`.

## Source comparison

- `src/vs/workbench/browser/parts/editor/multiEditorTabsControl.ts:1218-1240`
  sets the drag image at drag start: a text pill via `applyDragImage` when
  tabs shrink, otherwise the Tab element itself with its top-left under the
  cursor. Lines 1286-1315 handle `dragend`: when the drop was not over a
  VS Code window, `maybeCreateAuxiliaryEditorPartAt(e, tab)` opens the
  window, the editors are moved into its active group, and that group is
  focused.
- `src/vs/workbench/browser/parts/editor/editorTabsControl.ts:522-549` reads
  the native cursor point, refuses a new window while the pointer is still
  inside the active focused window, and places the window at
  `point - (tab.offsetWidth / 2, 30 + tab.offsetHeight / 2)` so the Tab
  strip lies under the cursor, clamped to the display origin.
- `src/vs/workbench/services/auxiliaryWindow/browser/auxiliaryWindowService.ts:331-387`
  opens the window with `popup=yes,width,height,left,top` and an optional
  `window-background-color`. `src/vs/platform/auxiliaryWindow/electron-main/auxiliaryWindowsMainService.ts:83-101`
  turns those features into `defaultBrowserWindowOptions`, which
  `src/vs/platform/windows/electron-main/windows.ts` builds with `show: true`
  for a normal window and `backgroundColor` set to the theme background.
- Nothing in the renderer animates. The visible effect is the operating
  system's: the ghost disappears at release, an ordinary titled window
  materialises at the release point with the theme colour, and the editor
  content follows. On macOS that materialisation is AppKit's document-window
  behaviour, the same zoom and fade every titled window gets when it is first
  ordered front.

## What Prisena already does, and where it falls short

ADR-0123/ADR-0124 keep a warm hidden Editor Window per Workspace, commit the
moved Tab into it before showing it, and show it with one
`makeKeyAndOrderFront` at a frame derived from the native pointer. That is
already ahead of upstream, which shows a blank window first. Four things keep
the result from reading as "the Tab became a window":

1. **The ghost flies home first.** WebKit begins the Tab drag as an AppKit
   `NSDraggingSession` whose `animatesToStartingPositionsOnCancelOrFail`
   defaults to true. A release that no drop target accepted therefore slides
   the drag image back to the source Tab, and AppKit delivers
   `draggingSession:endedAtPoint:operation:` — from which WebKit fires
   `dragend` — only after that slide. Prisena's whole release path
   (`finishNativeWorkspaceTabDrag` → `moveAtPointer` → geometry → detach →
   publish → `didRender` → `present`) cannot start until the ghost has
   returned, so the window appears late and somewhere the ghost no longer is.
2. **The window animation is implied, not stated.** The child's
   `animationBehavior` is AppKit's `Default`, which resolves by heuristics.
   The behaviour must be `DocumentWindow`, stated once where the window is
   prepared, so both the reveal and the later close use it.
3. **The Tab does not land where the ghost was.** `prepare_editor_window_presentation`
   places the window at fixed offsets (80 points left, 52 points above the
   pointer plus the title bar). The drag image, by contrast, is the real Tab
   element offset by the reader's grab point. The two only coincide by
   accident.
4. **A stale first frame is possible.** The warm document shows
   "Opening editor window…" while hidden. If AppKit snapshots the window
   before WebKit has composed the committed Tab, the reveal animation shows
   that placeholder for its first frames.

## Decision

**D1. Suppress the slide-back only where a release would open a window.**
The shell adds `draggingSession:movedToPoint:` to Wry's live WKWebView
subclass (the class of the actual instance, as `native_tab_drag_dispatch.rs`
already inspects it), installed once when the main Window is built. On every
move it sets the session's `animatesToStartingPositionsOnCancelOrFail` to
*true* while the screen point lies inside any visible, non-miniaturised
Prisena window and to *false* otherwise. If WKWebView itself implements the
selector, the added method forwards to it first. A release inside a window
that no target accepts keeps the standard slide-back; a release beyond every
window ends immediately, `dragend` fires at once, and the Editor Window is
revealed where the ghost vanished. This is gated by geometry, not by
pasteboard content, because the geometry is the same rule
`get_workspace_window_geometry` already applies to the release.

**D2. State the document-window animation.** `prepare_independent_window`
sets `NSWindowAnimationBehavior::DocumentWindow` on Workspace and Editor
Windows. Presentation remains a single `show` of a window that has never been
ordered front — `focus_workspace_window` already refuses a warm window, and
nothing else may order one front before `present_editor_window`. Closing an
emptied or returned Editor Window (`close_editor_window` → destroy) uses the
same behaviour, so the window leaves as it arrived. No custom Core Animation
is added: animating an `NSWindow` frame re-lays out the WebView, whereas
AppKit scales a snapshot, and the result is what every other Mac window and
VS Code's own windows do.

**D3. Carry the grab point so the Tab lands under the ghost.** The gesture
lease (`NativeWorkspaceTabDragSession`, beside rather than inside the Tab's
`NativeWorkspaceTabDragSource`, because the grab belongs to the gesture and
not to the Tab) records the grab offset the drag image already uses — pointer
minus the Tab element's top-left at `dragstart`, in CSS pixels, clamped to the
element once and used for both. `finishNativeWorkspaceTabDrag` hands it to
`moveTabAtNativePointer(tabId, grab)`, the host passes it to
`present(nativeLabel, pointer, grab)`, and the native adapter sends it as a
separate strict `tabOffset: { x, y }` argument (finite, non-negative, bounded)
beside the existing `screenPoint`; `present_editor_window` denies unknown
fields as before. Placement then puts the new window's first Tab exactly
where the ghost was: window left = `pointer.x − grab.x − stripLeft`, window
content top = `pointer.y − grab.y − stripTop`, where `stripLeft`/`stripTop`
are the measured offsets of the first Tab's top-left inside an Editor
Window's document — **9 and 40 points**, measured in the Browser Mock and
recorded as named constants in `editor_window_presentation.rs`: 4 for the
Workbench shell's left padding plus 1 for the editor host's border plus 4 for
the Tab strip's left padding, and 35 for the HTML toolbar plus that same 1
plus 4 for the Tab list's top padding. The native title bar height is added
above. Clamping to the destination display's visible frame is unchanged.
Without a grab point (Move into New Window from a menu, or the Browser Mock)
placement falls back to the existing cascade and pointer offsets.

**D4. Show a bare surface until a wait is worth explaining.** The warm
document renders only its themed surface for the first 400 ms after mount
and the loading text after that, so a snapshot taken a frame early is a
blank themed window — upstream's `backgroundColor` flicker reduction — rather
than a message. A paint acknowledgement from the child before reveal is *not*
added by this decision; it is the escalation if the native smoke below still
shows a stale frame.

**Not decided here.** A window created mid-drag that follows the pointer
(Chrome/Safari tab tear-off) is rejected: upstream creates on release, and a
following window would fight WebKit's own drag session for the pointer.
Unconditional suppression of the slide-back is rejected in favour of D1's
geometry gate. Cross-Workspace transfer and saved window restoration remain
outside this record.

## Implementation notes

Two things the decision did not anticipate were settled while implementing it,
both closest to what upstream and AppKit already do:

- `setFrameTopLeftPoint` snaps a fractional origin to whole points, so a grab
  offset with a fractional CSS pixel lands the Tab within half a point of
  `pointer − grab` rather than exactly on it. Placement keeps the fractional
  offset — discarding it would be a larger error — and the harness asserts the
  exact landing with a whole-point grab.
- The `tabOffset` bound is display-sized (4,096 points), not Tab-sized. A
  Tab's title is never truncated and the chip's `max-width` is `fit-content`,
  so a long name makes a wide Tab; a tighter bound would have refused a
  legitimate grab near the right edge of such a Tab and bounced it back with
  an error. The bound now refuses only values no Tab element can produce.
- D1's method is added to the class of the *instance* Tauri hands over, which
  is Wry's `WryWebView` and not `WKWebView`. `WKWebView` itself does not
  declare `draggingSession:movedToPoint:` on this system, so the forwarding
  branch is present and correct but currently inert; it exists so a later
  macOS that does declare it keeps whatever WebKit does with the move.

## Verification

- **Rust main-thread harnesses.** `cargo test -p prisena --test
  editor_window_configuration --locked` prepares two real `NSWindow`s and
  reports `NSWindowAnimationBehavior::DocumentWindow` on the Workspace and the
  Editor Window. With `TabGrabOffset { x: 96, y: 13 }` and a release at
  `(640, 680)`, the prepared frame puts the first Tab's top-left exactly at
  `pointer − grab` — `origin.x + STRIP_LEFT == 544` and
  `origin.y + height − titleHeight − STRIP_TOP == 693` — and a release at
  `(4, 1198)` on an 1800x1200 visible frame still clamps to `x == 0` and
  `top == 1200`. The pure release rule is exercised against those actual
  prepared frames, and against listed frames including a display left of and
  above the primary one by
  `window_runtime::tests::a_release_beyond_every_window_frame_is_outside_the_application`.
- **One reveal, read from the code.** Every `show`, `set_focus`, `unminimize`
  and `orderFront` in `src-tauri/src` was reviewed. The popup builder shows a
  new Editor Window only when it is not warm; `focus_workspace_window` refuses a
  warm window through `can_manage_window`'s `!is_warm_editor_window` guard, as
  its existing command test asserts; `close_editor_window` destroys without
  showing; and the two remaining `set_focus` calls target a Workspace owner
  resolved from the Root-owner directory, which no Editor Window label can
  enter. `present_editor_window` is therefore still the only path that orders a
  warm window front, and it prepares the window — animation behaviour, ordinary
  system controls, placement — before doing so.
- **Native drag-source dispatch.** `cargo test -p prisena --test
  native_tab_drag_dispatch --locked` prints, in addition to its three existing
  superclass-forwarding lines: the live Wry WebView class answers
  `draggingSession:movedToPoint:`; a repeated installation adds no second
  implementation; a move inside a visible window keeps AppKit's slide-back; a
  move beyond every visible window releases the ghost in place. The session is
  an in-memory `NSObject` subclass exposing only
  `animatesToStartingPositionsOnCancelOrFail`, seeded with the opposite value
  before each call so a method that never ran cannot be mistaken for one that
  decided. No system input event is posted, no pasteboard or source is touched
  and no user window is operated: this is dispatch evidence, not a gesture.
- **Measurement.** `STRIP_LEFT`/`STRIP_TOP` were measured on 2026-09-11 in the
  Browser Mock Editor Window at `http://localhost:1420`, reached through the
  Tab menu's Move into New Window. Chrome blocked the real popup, so the mock
  document was hosted in a same-origin iframe given the owner as its `opener`;
  the child connected to the real host, took the real Tab, and rendered the
  real Editor Window layout — native toolbar, no Activity Bar, no Sidebar.
  `document.querySelector('[data-workspace-tab]').getBoundingClientRect()`
  reported `{ x: 9, y: 40 }` at 1080x665 and again at 760x520, with the
  ancestor chain confirming 4 + 1 + 4 and 35 + 1 + 4. The probe was removed and
  the page reloaded afterwards.
- **Frontend.** The lease records the clamped grab the drag image hangs from
  and clamps both together; a refused drag leaves no lease even though the grab
  is measured first; `finishNativeWorkspaceTabDrag` hands the offset to
  `moveTabAtNativePointer` and a gesture begun without one still releases; the
  host retains it across detach, commit and the child's layout acknowledgement
  and forwards it to `present`; the strict wire test denies unknown fields on
  `tabOffset` exactly as it does on `screenPoint`, asserts the exact serialized
  argument `{ nativeLabel, screenPoint, tabOffset }`, and asserts that the menu
  path still sends `{ nativeLabel }` alone. D4 is covered by rendering the warm
  document — its first frame is the bare `.editor-window-root` with no
  `role="status"` and neither message — and by driving the 400 ms schedule
  through an injected scheduler.
- **Gates**, all on 2026-09-11: `bun run build` passes; `bun test tests
  --timeout 30000` passes **1,600 tests** across 145 files with 10,340
  assertions; `cargo fmt --all -- --check`,
  `cargo clippy -p prisena --all-targets --locked -- -D warnings`,
  `cargo test -p prisena --lib --locked` (56 passed, one existing ignored), both
  harness targets with `--locked`, and `git diff --check` pass. `Cargo.lock` is
  unchanged; the added `objc2-app-kit` and `objc2-web-kit` features change no
  version. `bun run build` was failing before this change on two pre-existing
  type errors in `tests/editor-window-native-wire.test.ts` — a mock assigning
  to the read-only `Window.closed` — masked by a stale `tsbuildinfo`; the mock
  now keeps its own flag and crosses to `Window` only where the host needs one.
- **Native smoke: attempted, not obtained.** `bun run tauri build --debug`
  rebuilt `target/debug/bundle/macos/Prisena.app` on 2026-09-11 with this
  change; the offline ORC Generator and Generator runtime resource verifiers
  both pass. The application launched and its Workspace window appeared. It
  could not be driven from here: reaching the native Open picker and the Tab
  menu needs Accessibility/Automation permission, whose grant is the owner's
  own system-settings decision and was not made, and `screencapture` can only
  take the whole desktop, which would record the owner's unrelated windows. So
  **no first-frame observation of the revealed window was made**, and neither
  the bare surface at reveal nor the system close animation is claimed. The
  rebuilt bundle is in place for the owner to run.
- **Not verified here.** No physical mouse tear-off was performed, so the
  suppressed slide-back and the reveal under the released ghost are proven only
  by dispatch and placement evidence. The Browser Mock cannot show the native
  animation. Every added native behaviour is `#[cfg(target_os = "macos")]` and
  the non-macOS counterpart was reviewed by reading the gates rather than
  compiled, since that toolchain is not installed here. The owner's acceptance
  of the real gesture remains outstanding.

### 2026-09-11 follow-up: reveal at release, fill afterwards

The owner tried the rebuilt bundle and reported that the Editor Window still
appears only after a wait. The release path above was read again end to end,
and the wait has a structural cause the first decision left in place.

**Where the time goes.** After `dragend`, the host reads native geometry, then
`detach` runs, then the *owner* re-renders its whole Workbench, then
`publish` hands the snapshot to the child, then the *child* renders the Tab's
page, then `didRender` finally asks the shell to `present`. Only then is the
window ordered front — and because a hidden WKWebView performs no rendering
updates, WebKit must still style, lay out and paint the entire committed page
before the first frame exists. The owner and the child share one WebContent
process, so those renders are serial. Every one of those steps sits between
the release and the first visible pixel; the earlier decision made the window
wait for content, whereas upstream does the opposite:
`auxiliaryWindowService.ts:387` opens the window at once and
`auxiliaryEditorPart.ts:192-…` fills it afterwards, so the reader sees the
window materialise immediately and the editor arrive a moment later.

Two smaller uncertainties compound it. D1 sets the slide-back flag only from
`draggingSession:movedToPoint:`; if AppKit samples the flag when the session
begins rather than when it ends, the ghost still slides home and `dragend`
still waits for it. And the warm document has shown its loading text since it
mounted, so a window revealed before its Tab arrives would read as a stall.

**Decision.**

- **R1. Reveal at admission, not at render.** In the native host, a release
  admitted beyond every window (or a menu request) first applies `detach`, so
  the Tab leaves its source, and then *immediately* requests
  `present(nativeLabel, pointer, grab)` while the owner's render, `publish`
  and the child's render proceed. The window is ordered front bare, with the
  system document-window animation, within a few milliseconds of `dragend`;
  the Tab's page lands in it when the child commits. `didRender` no longer
  triggers presentation: it acknowledges that the Tab arrived and clears the
  15-second watchdog, which now fires on a window that was presented but never
  rendered its Tab, closing it and returning the Tab with the existing error.
  A `present` that fails, or a source that changed meanwhile, closes and
  restores exactly as before; a `detach` that fails never presents. The
  Browser Mock path is unchanged, since its popup is visible from `open`.
- **R2. Decide the slide-back at session start as well.** The shell also adds
  `draggingSession:willBeginAtPoint:` to Wry's live class. For a session whose
  pasteboard carries none of AppKit's content types (file URL, string, URL,
  HTML, RTF, TIFF, PNG) — a Tab drag carries only WebKit's custom data — it
  sets `animatesToStartingPositionsOnCancelOrFail` to *false* at once;
  `movedToPoint:` keeps re-deciding from geometry on every move. Whichever
  moment AppKit samples the flag, a release beyond every window ends where the
  ghost was let go. A drag that carries content keeps its default at start.
- **R3. Explain the wait only in a visible window.** The child learns from the
  host that its window has been presented (`connect` gains an `onPresented`
  callback beside `nativeLabel`), and starts its 400 ms explanation timer only
  then; a warm document that was never presented shows nothing but its themed
  surface, and a presented one is bare until the Tab lands or 400 ms pass.
  The host raises it when `present` resolves (native) or at `assign` (Browser
  Mock).
- **R4. Measure instead of guessing.** The host records `performance.mark`s in
  the owner's realm the way upstream marks `code/auxiliaryWindow/*`:
  `prisena/editorWindow/dragend`, `…/geometry`, `…/detached`,
  `…/presentRequested`, `…/presented`, `…/rendered`, with measures between
  consecutive marks. They are silent; the owner or a later agent reads them in
  the Web Inspector or with `performance.getEntriesByType("measure")`.

**Not changed.** The geometry read still precedes presentation, so the host
remains the one that decides inside-versus-outside (ADR-0121/ADR-0124). No
early publication ahead of the owner's render is added: it would let the Tab
appear in the new window before the old UI releases it, which ADR-0123 forbids;
the child's content latency is measured by R4 first. A window created mid-drag
remains rejected.

#### Implementation notes

Three things the follow-up did not anticipate were settled while implementing
it, each the option closest to upstream and to what the shell already does:

- **What frees the one hidden slot is now the reveal, not the content; what
  starts the next warm document is still the content.** `releaseStage` runs
  when `present` resolves, which is before the child's render rather than
  after it, so a second tear-off no longer queues behind the first window's
  fill. `prepareWhenIdle` does not move with it: the owner and its children
  share one WebContent process, so loading another bundle right after the
  reveal would compete with the render that is about to fill the revealed
  window. The next warm document is prepared when `didRender` acknowledges the
  Tab, or when the watchdog takes an unfilled window away.
- **`didRender` acknowledges in the Browser Mock too.** Its native-only guard
  was dropped so the mark exists in both realms; nothing else about the Mock
  path changed, because the Mock has no `present` to call and its popup has
  been visible since `open`. The Mock therefore records `detached` and
  `rendered` only, and its one measure is `detached→rendered`.
- **A child that connects into a window already on screen learns at once.**
  `connect` raises `onPresented` when the entry was presented *before* that
  call, so a re-connecting or late child still starts its 400 ms timer. The
  consequence of R3's rule is that a document whose owner is gone — no
  `opener`, so never presented — stays a bare themed surface instead of saying
  it failed. In the shell such a window is never shown at all, which is why the
  rule is stated in terms of presentation and not of failure.

#### Verification

- **Host tests** (`tests/editor-window-warm-host.test.ts`,
  `editor-window-native-platform.test.ts`, `editor-window-host.test.ts`,
  `editor-window-warm-races.test.ts`). A warm tear-off's events are
  `detach` then `present`, in that order, with no publication and no
  acknowledgement between them; the retained release point and grab offset
  still reach `present`; a stale acknowledgement — an earlier snapshot, a
  foreign window, a Tab moved back — leaves the watchdog in charge, and firing
  it closes the revealed window, restores the Tab and withdraws the child's
  projection, while an exact acknowledgement leaves both alone; a refused
  `present` returns the Tab before the child could have been given it; a failed
  `detach` never presents; a late completion cannot reclaim a returned Tab; the
  slot is released at the reveal, so the next Tab opens its own window;
  `onPresented` fires once, after `present` resolves, and at `assign` in the
  Browser Mock, where a re-connect learns immediately; the next warm document
  opens only after the revealed window's Tab has rendered, not when the
  reveal's idle timer runs. The marks and measures
  are asserted through an injected `performance`: exactly
  `dragend, geometry, detached, presentRequested, presented, rendered` and the
  five measures between them.
- **Strict wire test.** `tests/editor-window-native-wire.test.ts` now asserts
  one `present_editor_window` *before* the publication and before `didRender`,
  with the same exact serialized arguments as before — `{ nativeLabel,
  screenPoint, tabOffset }` for a release, `{ nativeLabel }` alone for the menu.
- **Dispatch harness.** `cargo test -p prisena --test native_tab_drag_dispatch
  --locked` prints ten PASS lines: the three superclass-forwarding ones, both
  added selectors answered by the live Wry class, one repeated installation
  adding nothing, the two geometry decisions, and the two new begin decisions —
  a session whose pasteboard declares only
  `com.apple.WebKit.custom-pasteboard-data` is set to *false*, and one declared
  with `NSPasteboardTypeString` and given a string keeps *true*, seeded with
  `true` beforehand so a wrong decision would show. The type rule itself is a
  pure function with its own unit test in `cargo test -p prisena --lib`.
- **Placeholder.** Nothing is scheduled and nothing is ever explained for a
  window that was not presented; a presented one schedules exactly one 400 ms
  explanation and disposes it with the document. The warm document's first
  frame is still the bare `.editor-window-root`, with neither message.
- **Browser Mock measurement, 2026-09-11.** The same iframe technique as above:
  Chrome refuses `window.open` in this pane even under a real click, so the
  child was hosted in a same-origin iframe given the owner as its `opener` —
  bound through a `MessageChannel` loop, because the pane is hidden and its
  timers are clamped to 500 ms. Four Move-into-New-Window runs measured
  `prisena/editorWindow/detached→rendered` at **226.3, 213.4, 208.3 and
  207.5 ms** — the owner's whole Workbench render, the publication, and the
  child's own first layout of the Tab. That is the interval the old order put
  *before* the window appeared and the new order puts after it. The probe was
  removed, the Tab returned and the page reloaded afterwards.
- **Gates**, all on 2026-09-11: `bun run build`; `bun test tests --timeout
  30000` — **1,604 tests** across 145 files, 10,354 assertions;
  `cargo fmt --all -- --check`;
  `cargo clippy -p prisena --all-targets --locked -- -D warnings`;
  `cargo test -p prisena --lib --locked` (57 passed, one existing ignored);
  both harness targets with `--locked`; `git diff --check`. `Cargo.lock` is
  unchanged and no dependency version moved.
- **Not verified here.** No physical mouse tear-off was performed, so neither
  the reveal at release nor the suppressed slide-back is claimed from
  observation; the begin-time decision is proven by dispatch, not by a gesture.
  The Browser Mock cannot show a native reveal, and its numbers are its own
  realm's, not the shell's. `bun run tauri build --debug` rebuilt
  `target/debug/bundle/macos/Prisena.app` with this change and both offline
  resource verifiers passed, but the application was not driven from here, for
  the same Accessibility reason as above; the bundle is in place for the owner.

### 2026-09-11 follow-up: the released Tab expands into its window

The owner tried the second bundle and was precise: the delay itself is short,
but the dragged Tab still slides back to its origin first, and the window
opens only once that slide has finished. What the owner wants is the opposite
reading — the part that was dragged out becomes the window.

**What was found.** The shipping WebKit source
(`Source/WebKit/UIProcess/mac/WebViewImpl.mm`, `WebViewImpl::startDrag`)
begins a page drag with `beginDraggingSessionWithItems:event:source:` — or,
where AppKit gesture support exists, `beginDraggingSessionWithItems:gesture:source:`
— on the WKWebView, with the WKWebView as the source, and both
`draggedImage:endedAt:operation:` and `draggingSession:endedAtPoint:operation:`
end in `sendDragEndToPage`, which dispatches `dragend`. So D1's source
callbacks are the right hooks. Two things defeated them. WebKit's comment in
the same function records that `beginDraggingSessionWithItems:` clears the
drag pasteboard and populates it from a placeholder `NSPasteboardItem` carrying
only `public.data`; WebKit restores its own custom-typed data only after the
session has begun. And the second follow-up's `movedToPoint:` re-enabled the
slide-back whenever the pointer lay inside any visible window of the
application — a rule that cannot be trusted during a drag, when AppKit's own
drag-image window is under the pointer and is an application window too. The
geometry gate is withdrawn. Chromium, VS Code's platform
(`content/app_shim_remote_cocoa/web_contents_view_cocoa.mm`), begins its drags
the same way and leaves the flag at its default, so upstream inherits AppKit's
slide-back; the owner's request goes deliberately beyond that.

**Decision.**

- **S1. A Tab drag never slides back.** Every hook that can reach the session
  sets `animatesToStartingPositionsOnCancelOrFail` to *false* for a drag whose
  pasteboard carries none of AppKit's content types, and leaves a content drag
  alone: `draggingSession:willBeginAtPoint:` (already added),
  `draggingSession:movedToPoint:` (now re-asserting the same decision from the
  pasteboard on every move, no geometry), and new overrides of
  `beginDraggingSessionWithItems:event:source:` and
  `beginDraggingSessionWithItems:gesture:source:` on Wry's live class that
  call the installed class's superclass first and then set the flag on the
  session they return. At session start WebKit's pasteboard holds only the
  placeholder, so the start-time hooks decide *false* for every drag WebKit
  begins; the move-time hook, which runs after WebKit has restored its types,
  is the one that hands a content drag its default back. Whichever moment
  AppKit samples the flag, a Tab is released where the reader let go, and
  `dragend` follows at once.
- **S2. The reveal grows out of the released Tab.** With a grab point, the
  gesture lease also carries the Tab element's size, and `tabOffset` gains
  `width` and `height` (finite, positive, display-bounded, still
  `deny_unknown_fields`). `present_editor_window` computes the final frame as
  today, then sets the window to a start frame with the same top-left whose
  content is just the toolbar-and-strip band around that Tab — width
  `STRIP_LEFT + tab width + STRIP_LEFT`, content height `STRIP_TOP + tab
  height + 4`, plus the native title bar — orders it front with
  `NSWindowAnimationBehavior::None`, and animates `animator().setFrame(final,
  display: true)` inside an `NSAnimationContext` group of 180 ms with ease-out;
  the completion restores `DocumentWindow` so the window still leaves the way
  every document does. Programmatic `setFrame` is not subject to the window's
  minimum size; the harness proves it on a real window. Without a grab point
  — the Tab menu, the Browser Mock — the reveal stays the plain
  document-window materialisation of D2. The window is bare while it grows
  (R3), so the growth is cheap for WebKit; the Tab's page lands after.
- **S3. A diagnostic the owner can read.** In debug builds, when
  `PRISENA_TRACE_TEAR_OFF=1` is set in the environment, each hook above and
  `present_editor_window` print one line to stderr — the selector, the
  pasteboard's declared types, and the decision or frame — so a bundle started
  from a terminal shows exactly which hooks ran for a real gesture. Nothing is
  printed otherwise, and release builds compile it out.

**Not changed.** R1's reveal at admission, R3's presented-gated placeholder
and R4's marks stay. No custom animation of the *content* is added, and the
ghost is still AppKit's: it disappears at release and the window grows from
its place, which is the continuity the owner described.

#### Implementation notes

Four things the decision did not settle were decided while implementing it, each
the option closest to what AppKit and the shell already do:

- **The forwarding superclass is derived from the installation, not held in one
  process-wide cell.** Each added method walks up from the receiver's own class
  to the deepest class that *declares* the selector rather than inheriting it —
  the runtime answers an inherited lookup with the very same `Method`, so the
  two differ exactly where an implementation lives — and forwards to that
  class's superclass. A single `OnceLock` captured at install could not serve
  both the production class and the dispatch harness's own, which is installed
  beside it in the same process; this also survives a runtime subclass, which
  KVO mints, sitting below the installed one. `class_addMethod` is still
  guarded by the same `Once` for the production install, and the ungated worker
  is what the harness calls for its class.
- **The growth uses AppKit's default timing curve.** `NSAnimationContext`'s
  `setTimingFunction:` takes a `CAMediaTimingFunction`, which needs the
  `objc2-quartz-core` feature of `objc2-app-kit` and therefore a new edge in
  `Cargo.lock`. The group states its 180 ms duration and nothing else; only
  `NSAnimation` and `NSAnimationContext` were added to the existing crate's
  feature list, and no dependency version or lock entry moved.
- **A programmatic frame really is not bounded by the minimum size.** The
  window harness sets a real Editor Window's `contentMinSize` to 720x500 — what
  the popup builder asks for — and `setFrame:display:` still applies the band
  around a 150x35 Tab, 168 points wide, exactly. Nothing has to lower the
  minimum for the reveal, so nothing has to restore it.
- **This system's `NSView` does not declare
  `beginDraggingSessionWithItems:gesture:source:`**, which the dispatch harness
  prints as an observation. The override is installed anyway and returns nil
  there, exactly as the decision states; WebKit does not call it on such a
  system either, so it is present and inert until AppKit gains gesture support.

`point_within_any_frame` stays in `editor_window_presentation.rs` although the
withdrawn geometry gate was its only caller in the shell: it is the projection
`get_workspace_window_geometry` hands the host, and both the window harness and
the release-rule unit test still read it against real prepared frames. It is
marked `allow(dead_code)` outside tests rather than deleted with its coverage.

#### Verification

- **Dispatch harness.** `cargo test -p prisena --test native_tab_drag_dispatch
  --locked` prints its three superclass-forwarding lines and sixteen more. The
  live Wry class answers all four selectors *with an implementation of its own*
  rather than with the one it inherits from `NSView` — which is what had to be
  asserted, since `NSView` answers two of the four by itself — and a repeated
  installation adds nothing. `movedToPoint:` decides *false* for a pasteboard
  declaring only `com.apple.WebKit.custom-pasteboard-data` at a point inside a
  visible test window, and *true* for one carrying a string at a point far
  beyond every window, so no geometry is left in the rule;
  `willBeginAtPoint:` decides the same two ways. Both begin overrides are
  exercised on a class of the harness's own whose superclass is a recorder: the
  recorder is handed exactly the three objects the override was given, its probe
  session comes back out of the override, and that probe ends *false* for
  WebKit's placeholder-only `public.data` pasteboard and *true* for one
  declaring a string, seeded with `true` beforehand so a wrong decision would
  show. Wry's live class is never asked to *begin* a session — forwarding one
  there would start a real drag from a real WebView — so this remains dispatch
  evidence, not a gesture. The type rule keeps its own pure unit test, which now
  also states that the placeholder is not content.
- **Window harness.** `cargo test -p prisena --test editor_window_configuration
  --locked` keeps every earlier assertion, including the grab placement at
  `pointer − grab`, and adds the growth on the same real window. With
  `TabGrabOffset { x: 96, y: 13, width: 150, height: 35 }` the band's width is
  `STRIP_LEFT + 150 + STRIP_LEFT`, its height is
  `title + STRIP_TOP + 35 + STRIP_BOTTOM`, and its top-left is the prepared
  frame's. With `contentMinSize` set to 720x500, `setFrame:display:` applies
  that band exactly; `animationBehavior` is `None` while the window is ordered
  front, the run loop is driven until the frame reaches the prepared one, and
  the completion has restored `DocumentWindow`. The fallback is exercised too:
  from the band, `cancel_editor_window_growth` lands the prepared frame at once
  with `DocumentWindow` restored, so a window that could not be ordered front is
  never stranded at the size of one Tab. The band arithmetic has its own pure
  unit test in `cargo test -p prisena --lib`, including a prepared frame smaller
  than the band, which is not grown into.
- **Wire.** `EditorWindowTabOffset` is `{ x, y, width, height }` with
  `deny_unknown_fields`; its unit test asserts serde's own refusal —
  ``unknown field `tabId`, expected one of `x`, `y`, `width`, `height` `` — and
  that a Tab measuring zero, negative or beyond the display bound in either
  dimension is refused while the grab offset itself may still be zero.
  `tests/editor-window-native-wire.test.ts` mirrors both of serde's phrasings at
  the IPC boundary and asserts the exact serialized argument
  `{ nativeLabel, screenPoint, tabOffset: { x, y, width, height } }` for a
  release and `{ nativeLabel }` alone for the menu.
- **Frontend.** One `getBoundingClientRect()` at `dragstart` now yields the
  clamped grab *and* the Tab's size, so the ghost, the landing and the band
  cannot disagree; the lease carries all four, `finishNativeWorkspaceTabDrag`
  hands them to `moveTabAtNativePointer`, and the host forwards them to
  `present` unchanged. A gesture begun without a measurable grab still releases
  with no offset at all.
- **Trace.** `PRISENA_TRACE_TEAR_OFF=1 cargo test -p prisena --test
  native_tab_drag_dispatch --locked` prints one `prisena tear-off:` line from
  each of the four hooks for each decision — for example
  `beginDraggingSessionWithItems:event:source: types=[public.data,
  CorePasteboardFlavorType 0x7362466C] animatesToStartingPositions=false` —
  and nothing at all without the variable. The harness makes one move per
  decision, so the rate limit itself is read from the code rather than observed:
  `movedToPoint:` prints only when the decision differs from the last one an
  atomic recorded, and the three start-time hooks clear that atomic, so a real
  drag prints once per session and once per change of mind rather than once per
  mouse move. `present_editor_window` prints the
  label with its start and prepared frames, or "plain reveal" without a grab.
  The whole body is `#[cfg(debug_assertions)]`, and the line is built lazily, so
  an untraced debug run formats nothing and a release build has no trace at all.
  *(Superseded in part by the fourth follow-up: a fifth hook prints the same
  way, and the owner's run of this bundle proved that none of the four above is
  reached by a real page drag on this system. What a real tear-off prints now is
  the `dragImage:…slideBack:` line, then `present_editor_window`.)*
- **Gates**, all on 2026-09-11: `bun run build`; `bun test tests --timeout
  30000` — **1,605 tests** across 145 files, 10,359 assertions;
  `cargo fmt --all -- --check`;
  `cargo clippy -p prisena --all-targets --locked -- -D warnings`;
  `cargo test -p prisena --lib --locked` (58 passed, one existing ignored);
  both harness targets with `--locked`; `git diff --check`. `Cargo.lock` is
  unchanged and no dependency version moved.
- **Not verified here.** No physical mouse tear-off was performed. The
  suppressed slide-back is proven by dispatch at all four hooks and the growth
  by a real `NSWindow`, but neither the ghost's disappearance at release nor the
  window growing out of it was observed, and neither is claimed. The Browser
  Mock cannot show a native reveal. `bun run tauri build --debug` rebuilt
  `target/debug/bundle/macos/Prisena.app` with this change and both offline
  resource verifiers passed; the application was not driven from here, for the
  same Accessibility reason as above, so the trace lines quoted are the
  harness's, not a gesture's. The bundle is in place for the owner, who can
  start it from a terminal with `PRISENA_TRACE_TEAR_OFF=1` and read exactly
  which hooks a real tear-off reaches.

### 2026-09-11 follow-up: the shipping WebKit begins a page drag with `dragImage:…slideBack:YES`

The owner ran the third bundle with `PRISENA_TRACE_TEAR_OFF=1` and reported
the trace verbatim: one `present_editor_window … grows … into …` line and
nothing else. None of the four drag-source hooks printed, so none of them ran.
The slide-back was never theirs to decide.

**What was found.** The system's WebKit is `CFBundleVersion 21624.5.1.11.3`,
which is the repository tag `WebKit-7624.5.1.11.3`. Its
`Source/WebKit/UIProcess/mac/WebViewImpl.mm`, `WebViewImpl::startDrag`
(lines 4518-4590), has two paths. A promised-attachment drag begins with
`[view beginDraggingSessionWithItems:@[draggingItem] event:lastMouseDownEvent
source:view]` (line 4576). Every other page drag — a Tab drag among them —
writes `WebDummyPboardType` to the drag pasteboard and then calls, under
`ALLOW_DEPRECATED_DECLARATIONS`,
`[view dragImage:dragNSImage at:clientDragLocation offset:NSZeroSize
event:lastMouseDownEvent pasteboard:pasteboard source:view slideBack:YES]`
(line 4589). That legacy `NSView` method takes the slide-back as a parameter;
AppKit does not consult the source's modern session callbacks for it, and the
drag ends through `draggedImage:endedAt:operation:` →
`WebViewImpl::draggedImage` → `sendDragEndToPage`, which is where `dragend`
comes from. The trunk source the third follow-up cited adopted
`beginDraggingSessionWithItems:` for every drag later than this release; that
is why the hooks were right for trunk and silent here.

**Decision.**

- **T1. Override the legacy entry as well.** The shell adds
  `dragImage:at:offset:event:pasteboard:source:slideBack:` to Wry's live
  class beside the four existing hooks, with the same installation and
  forwarding rules: it forwards every argument unchanged to the installed
  class's superclass, except that the slide-back becomes *false* when the
  supplied pasteboard advertises none of AppKit's content types (the Tab's
  custom data and WebKit's dummy type are not content); a caller's *false* is
  never turned into *true*, and a pasteboard carrying content keeps whatever
  the caller asked. The four modern hooks stay: they are the promised-
  attachment path today and every page drag on a later WebKit.
- **T2. The trace names this entry too**, in the same debug-only,
  environment-gated form: selector, declared pasteboard types, and the
  slide-back value handed to the superclass. A real tear-off on this system
  should now print exactly one such line before `present_editor_window`.

The earlier geometry gate stays withdrawn; whether AppKit's drag-image window
would have defeated it is moot on a system whose page drags never reach the
session callbacks.

#### Implementation notes

Three things the decision did not settle were decided while implementing it,
each the option closest to what AppKit and the shell already do:

- **The decision and its trace are made before the forward, not after it.** The
  four session hooks call their superclass first and decide afterwards, because
  what they decide about is the session that call returns. `dragImage:…` is the
  opposite: the slide-back is an argument, and the call itself runs AppKit's
  drag loop until the reader lets go. Deciding after it would be too late and
  tracing after it would print the line at the end of the gesture rather than at
  its start.
- **`TRACED_MOVE` is cleared here too**, as at the three other start-time hooks,
  although on this system the session hooks a real page drag would report to are
  never reached. It costs nothing and keeps the first move of a later WebKit's
  session reporting.
- **The pasteboard is the one argument read rather than forwarded blind.** It is
  borrowed from its raw pointer for the length of the rule and nothing else; a
  nil pasteboard, which WebKit never passes, declares nothing, and nothing is
  not content, so a nil would drop the slide-back rather than raise it.
  `WebDummyPboardType`'s spelling — `Apple WebKit dummy pasteboard type` — was
  read out of this system's dyld shared cache rather than guessed, but the
  harness does not depend on it: what the case proves is that a custom type is
  not content.

#### Verification

- **Dispatch harness.** `cargo test -p prisena --test native_tab_drag_dispatch
  --locked` prints its three superclass-forwarding lines and twenty-six more.
  The live Wry class answers all *five* selectors with an implementation of its
  own rather than with the one it inherits — `NSView` declares the legacy entry
  itself, so inherited and declared had to be distinguished here as they already
  were for the begin overrides — and a repeated installation adds nothing. The
  legacy override is exercised on a class of the harness's own whose superclass
  is a recorder deriving from `NSObject`, not from `NSView`: it writes down its
  arguments and returns, so no real drag is begun and AppKit's drag loop is
  never entered. That recorder is handed the same image, point, offset, event,
  pasteboard and source in all four cases, and the slide-back it is handed is
  *false* for a pasteboard declaring only
  `com.apple.WebKit.custom-pasteboard-data`, *false* for one declaring only
  `Apple WebKit dummy pasteboard type`, *true* for one carrying a string through
  `setString:forType:NSPasteboardTypeString`, and *false* again for that same
  string pasteboard when the caller asked for *false* — a caller's refusal is
  never turned into a slide-back. A method that never ran fails the forwarding
  half of each case, so it cannot be mistaken for one that decided. The pure
  type rule keeps its unit test in `cargo test -p prisena --lib`, which now also
  states that WebKit's dummy type is not content.
- **Trace.** `PRISENA_TRACE_TEAR_OFF=1 cargo test -p prisena --test
  native_tab_drag_dispatch --locked` prints one line per decision from all five
  hooks, the new one reading
  `dragImage:at:offset:event:pasteboard:source:slideBack:
  types=[com.apple.WebKit.custom-pasteboard-data] slideBack=false`, and nothing
  at all without the variable. A real tear-off on this system should therefore
  print exactly two lines: that one, with WebKit's own types listed and
  `slideBack=false`, and then `present_editor_window … grows … into …`.
- **Gates**, all on 2026-09-11: `bun run build`; `bun test tests --timeout
  30000` — **1,605 tests** across 145 files, 10,359 assertions;
  `cargo fmt --all -- --check`;
  `cargo clippy -p prisena --all-targets --locked -- -D warnings`;
  `cargo test -p prisena --lib --locked` (58 passed, one existing ignored);
  `cargo test -p prisena --test editor_window_configuration --locked` and
  `cargo test -p prisena --test native_tab_drag_dispatch --locked`;
  `git diff --check`. `Cargo.lock` is unchanged, no dependency moved and no
  feature was added.
- **Not verified here.** No physical mouse tear-off was performed and the
  application was not driven from here, so the suppressed slide-back on this
  WebKit is proven by dispatch only; the quoted line is the harness's, not a
  gesture's. `bun run tauri build --debug` rebuilt
  `target/debug/bundle/macos/Prisena.app` with this change and both offline
  resource verifiers passed. The bundle is in place for the owner, who can start
  it from a terminal with `PRISENA_TRACE_TEAR_OFF=1` and should now see the
  `dragImage:…slideBack:` line where the third bundle showed nothing.
