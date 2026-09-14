# ADR-0127: Name the window a chrome drag moves

- **Status:** Implemented 2026-09-11; complete automated gates pass —
  `bun run build`, `bun test tests --timeout 30000` (1,614 tests),
  `cargo fmt --all -- --check`,
  `cargo clippy -p prisena --all-targets --locked -- -D warnings`,
  `cargo test -p prisena --lib --locked` (58 passed, one existing ignored), both
  main-thread harnesses with `--locked`, and `git diff --check`. The debug
  bundle rebuilds. The physical drag is the owner's acceptance and is not
  claimed here; see Verification
- **Amends:** ADR-0126's C2, which made an Editor Window's movement a matter of
  granting the child a permission
- **Refined by:** ADR-0136, which later removed renderer dialog permission from
  every Window while retaining host-owned native picker commands
- **Preserves:** ADR-0126's fused chrome, ADR-0120's controller isolation,
  ADR-0125's reveal, and the single Workspace owner

The owner ran the ADR-0126 bundle and reported that the Editor Window cannot be
dragged while the Workspace window still can. The trace shows only the
programmatic `moved` lines — the warm window's placement, the reveal's growth,
the next warm window — and none from a gesture.

## Why the permission was never consulted

`tauri-2.11.5/src/ipc/protocol.rs` carries an `invoke` over the custom scheme
`ipc://localhost/<command>`. Its handler is registered per WebView and
dispatches with the label captured at registration: line 39 takes that `label`
and resolves `manager.get_webview(label)`, and every ACL decision and command
argument follows from that WebView.

ADR-0120 recorded that WebKit refuses to replace an inherited URL-scheme
handler, including with nil, so a popup keeps its opener's `ipc` handler. It
drew the consequence for script and message-handler lifetime and replaced the
user-content controller, which is what gives the child its own bootstrap and
its own `__TAURI_INTERNALS__.metadata.currentWindow.label`. The consequence for
the scheme handler was not drawn: **every `invoke` from an Editor Window
arrives as its opener.**

So the drag region did fire, `plugin:window|start_dragging` did run, and it
resolved to the invoking window — the Workspace owner. The Workspace window is
what moved. ADR-0126's grant of `core:window:allow-start-dragging` to the
editor capability was never consulted, because the child is never the invoking
window; the Workspace capability's own grant is what admitted the command.

Two further facts, read from the generated ACL in `src-tauri/gen/schemas`:
`core:window:default` grants neither `allow-start-dragging` nor
`allow-internal-toggle-maximize`, so double-click-to-zoom on the chrome has
never been permitted in any Prisena window, and the drag region's macOS
double-click path has always been a denied command.

## Decision

**N1. The row names the window it is drawn in.** `AppChrome` stops rendering
`data-tauri-drag-region` and handles `mousedown` itself. A primary press whose
target is the row element itself is a drag: the leading column is
`pointer-events: none`, and the centre and actions columns are their own
subtrees, so that one condition reproduces exactly the regions the attribute
described. It invokes `plugin:window|start_dragging` with `label` set to
`nativeWindowLabel()`, the label the per-WebView bootstrap gives each document,
which is right in a child even though its transport is not. A Workspace window
keeps naming itself and behaves as before; an Editor Window now moves itself.
Double-click is not reimplemented, because the command it would send has never
been permitted. Where there is no shell the handler does nothing.

**N2. The permission belongs where the invoking window is.**
`capabilities/editor-window.json` returns to `core:default` alone, and
`capabilities/default.json` keeps `core:window:allow-start-dragging`. That one
grant admits every chrome drag in the Workspace and in each of its Editor
Windows, because the ACL always sees the Workspace window.

**N3. The attribution rule is written down.** An Editor Window's `invoke`
arrives as its opener, so anything window-scoped it asks for must carry an
explicit label. Two consequences are named and deliberately left alone:
ADR-0122's refusal of an editor label in `CallerWorkbench` cannot be reached
through the real popup path, and the child's `connectNativeSettingsMenu`
registers its `listen` against the opener, so a Settings command may not reach
the child. Neither is a regression introduced here and neither is fixed here.

**N4. One gesture is the evidence.** ADR-0126's `Moved` trace already prints
for Editor Window labels; a drag that works now prints a run of
`moved prisena-editor-… to (x, y)` lines, and one that does not prints nothing.

**Not decided here.** Prisena gains no command of its own for this: the window
plugin's `label` argument is the mechanism Tauri already offers, and the
Workspace window has used this exact command all along.

## Implementation notes

Four things the decision did not settle were decided while implementing it,
each the option closest to what the Workspace window already does:

- **The invoke lives with the Workspace window's other native controls.**
  `startNativeWindowDrag(nativeLabel)` is exported from
  `src/api/workspaceWindowPlatform.ts`, next to `focus`, `close` and `present`,
  and calls `invoke` from `@tauri-apps/api/core` the way its neighbours do. It
  takes the label as a required argument rather than reading it, so the one
  module that knows how to name a native window keeps doing exactly that and
  nothing decides on its own which window is meant.
- **The rule is a named function, not a closure in the row.**
  `startChromeWindowDrag` is exported from `AppChrome.tsx` and reads five
  fields of a press — `button`, `detail`, `target`, `currentTarget` and
  `preventDefault`. React's own mouse event satisfies that shape, and so does a
  plain object, which is what lets the rule be stated in a test at all: this
  repository's suite has no DOM, so a real `mousedown` cannot be raised.
- **A refused drag is swallowed where every other native call swallows one.**
  The row calls `void startNativeWindowDrag(label).catch(() => undefined)`, the
  same fire-and-forget idiom `editorWindows.ts` uses for `focus` and `close`,
  so a denied or failed command cannot reject into React's event dispatch.
  `preventDefault` is called only once a drag is actually about to start, after
  the label is read: where there is no shell the press is left completely
  alone, so the Browser Mock keeps the text selection it has always had.
- **The stylesheet's `-webkit-app-region` declarations stay.** `.app-chrome`
  still says `drag` and the centre and actions columns still say `no-drag`.
  They cannot be what moves a window here: an Editor Window wore both under
  ADR-0126 and the owner reports it did not move, so this WebView acts on
  neither. Deleting rules that do nothing is a second change to the row, and
  this pass makes one.

## Verification

- **Frontend.** `tests/app-chrome-window-drag.test.ts` states the rule in seven
  tests against a stubbed `window.__TAURI_INTERNALS__` whose
  `metadata.currentWindow.label` is the document's own: a primary single press
  whose target is the row invokes exactly
  `plugin:window|start_dragging` with `{ label: "prisena-editor-3" }` and
  prevents the default; the same press in a document labelled `main` names
  `main`; a press whose target is the centre or the actions column invokes
  nothing and prevents nothing; `button: 2` and `detail: 2` invoke nothing; with
  no `__TAURI_INTERNALS__` nothing is invoked and the default is not prevented;
  a rejected `start_dragging` returns `undefined` to the caller and settles in
  the handler. The rendered row contains no `data-tauri-drag-region`, with a
  centre and actions given. Three existing files were re-expressed rather than
  deleted: `tests/tauri-window-config.test.ts` and
  `tests/inspector-workbench-shell.test.tsx` now assert the absence of the
  attribute in rendered markup where they asserted `"deep"`, and
  `tests/vscode-shell-visual-contract.test.ts` asserts that `AppChrome.tsx`
  mentions the attribute nowhere and carries
  `onMouseDown={startChromeWindowDrag}`, `const label = nativeWindowLabel();`
  and `void startNativeWindowDrag(label)`.
- **Capability.** `src-tauri/capabilities/editor-window.json` lists
  `core:default` alone, which returns the file to its state at `HEAD`: git
  reports it unmodified. `capabilities/default.json` is untouched and still
  holds `core:default`, `core:window:allow-start-dragging` and
  `dialog:allow-open`; `tests/tauri-window-config.test.ts` asserts both lists
  exactly. This was the capability state accepted by this decision; ADR-0136
  later removes `dialog:allow-open` from the renderer and keeps pickers behind
  guarded host commands. No Rust changed here: N1 uses the window plugin's own `label` argument,
  and `get_window(window, label)` in `tauri-2.11.5/src/window/plugin.rs` is
  read from the source, not exercised here.
- **Gates**, all on 2026-09-11: `bun run build`; `bun test tests --timeout
  30000` — **1,614 tests** across 146 files, 10,387 assertions;
  `cargo fmt --all -- --check`;
  `cargo clippy -p prisena --all-targets --locked -- -D warnings`;
  `cargo test -p prisena --lib --locked` (58 passed, one existing ignored);
  `cargo test -p prisena --test editor_window_configuration --locked` (three
  PASS lines) and `cargo test -p prisena --test native_tab_drag_dispatch
  --locked` (twenty-nine PASS lines), both unchanged by this decision;
  `git diff --check`. `Cargo.lock` and `bun.lock` are unchanged and no
  dependency moved. The frontend gate was run red first: the new file failed on
  the missing `startChromeWindowDrag` export before the handler existed.
- **Not verified here.** No physical drag was performed, so N1 is proven by the
  rule, the label and the command name — not by observation — and N4's `moved`
  lines are the owner's to read. The Browser Mock cannot stand in: it has no
  shell, so `nativeWindowLabel()` is null there and the handler deliberately
  does nothing at all. `bun run tauri build --debug` rebuilt
  `target/debug/bundle/macos/Prisena.app` with this change and both offline
  resource verifiers passed; the application was not driven from here.
- **Owner acceptance.** Start the rebuilt bundle from a terminal with
  `PRISENA_TRACE_TEAR_OFF=1`, tear a Tab off, and drag the Editor Window by its
  chrome: a run of `prisena tear-off: moved prisena-editor-… to (x, y)` lines
  is the evidence N4 asks for. The Workspace window must still move the same
  way. If the Editor Window still does not move, the next thing to read is
  whether its `invoke` reaches the ACL at all, not whether it holds a
  permission.
