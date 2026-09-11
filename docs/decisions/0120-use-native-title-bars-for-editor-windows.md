# ADR-0120: Use native title bars for Editor Windows

**Superseded by ADR-0126:** [ADR-0126](0126-give-an-editor-window-the-workspace-windows-chrome.md)
replaces this record's visible AppKit title bar, and the separate 35-point HTML
toolbar beneath it, with the Workspace window's own fused chrome. Only that
chrome choice is superseded. The WebKit user-content-controller isolation below
stays in force: replacing the popup's inherited `WKUserContentController` with a
fresh one before Wry initializes the child is what attributes the child's
`invoke` to the child, and therefore what lets a drag region in the child's own
document move the child's own window. The dated movement evidence below is
historical — it recorded that AppKit's title bar moved the new window, which was
never in doubt; it did not test an HTML drag surface on top of the controller
fix, because the fix and this workaround landed together.

- **Status:** Implemented; owner-confirmed real-mouse movement, automated gates,
  focused Browser Mock and clean macOS debug-bundle checks pass on 2026-09-10
- **Amends:** ADR-0119's popup configuration, chrome and movement verification
- **Preserves:** the Workspace's single Session owner, exact Tab/Run state,
  same-origin opener and read-only source authority

The owner reported that a detached Tab's new window could not be dragged
correctly. The earlier screenshot/focus checks did not measure movement.
Prisena now gives Editor Windows a visible macOS title bar: AppKit handles
dragging and the native traffic lights, and the title follows the active Tab.
Search, layout and appearance controls occupy a separate 35px HTML toolbar
below it. That row has neither a drag region nor a traffic-light spacer. Tab
drag continues to move Tabs. Main Workspace windows retain their fused chrome.
The child document's minimum width matches its native 720px limit instead of
inheriting the main Workspace page's 980px floor.

The pinned Tauri 2.11.5/Wry 0.55.1 popup path requires WebKit's supplied target
configuration to preserve `window.opener`. It inherits the parent's user-content
controller and its scripts/named `ipc` message handler. Wry catches duplicate
message-handler registration, leaving a shared callback owner. Before Wry
initializes the child, Prisena replaces only that controller with a fresh
`WKUserContentController`; the parent and sibling controllers are unchanged.
The shell directly names the already-locked `objc2-web-kit` 0.3.2 binding for
these public, main-thread WebKit calls without changing dependency versions.

Registered `ipc://` and asset URL-scheme handlers remain inherited: WebKit
raises an exception if an existing handler is replaced, including with `nil`.
The supplied configuration object, website data store and opener relationship
therefore remain intact. This is script-controller lifetime separation, not a
claim of independent native IPC authority. Source and Query operations continue
through the owner's existing action closures. Native title-bar movement avoids
the inherited IPC transport entirely. The child capability consequently needs
only `core:default`; its former `allow-start-dragging` permission is removed.

The native application adopts committed `appearance.mode` at startup and after
settings mutations. Light and Dark select an explicit native appearance; System
clears the override. Native title bars and subsequently created windows follow
the same application-wide setting as the existing HTML theme provider.

## Verification

A standalone main-thread WebKit regression target reproduces the inherited
controller before the production helper runs. It checks child/sibling controller
isolation, preservation of the parent's scripts, and retained scheme handlers
and data store without creating windows. A rendered frontend check verifies
that only the main Workspace chrome carries the deep drag region and that the
Editor Window toolbar omits native-controls spacing.

The owner explicitly confirmed real-mouse movement of the new system title bar.
During that gesture a temporary native probe recorded the child moving from
`(1534,3330)` to `(1590,3274)` while the main window remained at `(1120,306)`.
Tool-generated drags did not move even the native title bar, so those synthetic
gestures are not a passed movement gate. Probe code is removed from the final
source. This local prototype acceptance makes no distribution, remote-format
or clean unified-log claim.

The final source passes 1,508 frontend tests (9,932 assertions), the production
frontend build, 793 locked Rust workspace tests (8 intentionally ignored), the
additional main-thread WebKit regression, rustfmt and all-target workspace
Clippy with warnings denied. Browser Mock light/dark checks at measured
720×500 and 1080×700 viewports pass with no document-wide horizontal overflow
and no console warnings or errors; layout and appearance controls are usable.
Temporary viewport overrides and appearance changes were restored.

A rebuilt debug bundle without probes opens `test-data/prisena-demo.parquet`
in an Editor Window, runs `SELECT count(*) AS rows FROM data` with result
`6000`, and updates the native title to the selected Run. Explicit light/dark
changes update the system title bar with the HTML content. Closing the child
returns File and Run to the main window; executing the retained SQL there
produces another `6000` result. System appearance is restored afterward.
