# ADR-0119: Detach Tabs into Workspace-owned Editor Windows

> [!WARNING]
> **Close policy superseded by
> [ADR-0172](0172-close-an-editor-windows-tabs-with-the-window.md).** Closing
> an Editor Window now closes its Tabs; only a Tab that cannot close then
> returns to the main window. The rest of this record remains current.

- **Status:** Implemented 2026-09-09–10; automated gates, required-size
  light/dark Browser Mock checks, and native File/Run pointer tear-off,
  menu/Query/return smoke pass on 2026-09-10
- **Amends:** ADR-0055's one-native-window presentation of a Workspace and
  ADR-0118's omission of Move into New Window
- **Preserves:** one Root and native Workbench per Workspace owner, exact
  Session/Revision identities, immutable Runs, bounded evidence, read-only
  sources, and the existing Session close/admission rules

The owner requested Tab tear-off using the supplied VS Code 1.136.1 source.
`editorTabsControl.ts::maybeCreateAuxiliaryEditorPartAt` refuses a new window
when the drop is still inside the source window; `multiEditorTabsControl.ts`
moves the existing editors into an auxiliary editor part. Prisena adopts
that distinction between a Workspace owner and an **Editor Window**.

Dragging a Tab beyond its window and releasing it, or choosing **Move into
New Window**, opens an Editor Window for that existing Tab. Each window has
its own Split Tree and active Pane. All Tab and Session records remain in
the original Workspace reducer, so moving an Opening Tab, a running Query,
or a retained Run neither restarts work nor copies evidence. New query Runs
land beside the File Tab in its current window. Closing the Editor Window
returns its remaining Tabs to the main window; closing its last Tab uses
the ordinary close lifecycle and closes the empty window. Closing the owning
Workspace window closes its Editor Windows as well.

Each child mounts its own React/UI realm and consumes projections and action
closures from its same-origin opener. A React portal was rejected because
the existing keyboard, menu, drag and CodeMirror owners must use the child's
document. Serializing and transferring Sessions between independent native
Workbenches was rejected because File and Run Tabs may still share the same
Session across the two windows. The child owns no additional native Session,
Root, Open budget, query gate or retained-account permit.

Generation Tabs likewise use the original Window's live generation controller;
the child starts no second generation poller and does not mislabel that job as
replaced. Opening Tabs keep their original request and publish into their moved
Pane. Neither change alters cancellation or output authority.

The shell admits only a popup of the owner's exact origin, path and query,
with the fixed editor-window fragment grammar. It creates a linked WKWebView
using Tauri's existing `NewWindowFeatures`, denies other popup URLs and
navigation away, and records the trusted owner/child relationship. The
opener admits a move only after the exact child Window connects; a blocked
popup or a 15-second startup timeout leaves the original Tab in place.
The fixed editor-window label namespace gets its own chrome/event capability,
without the Workspace's dialog permission;
no new native command, external URL, transport, file authority or persistence
is introduced.

This adds a presentation window to the local inspection prototype. It does
not authorize distribution or remote-support claims. Cross-workspace Tab
transfer and saved window restoration remain outside this decision.

## Verification

- Frontend build and 1,508 tests pass; the final capability-specific check also
  passes. Locked Rust workspace tests pass (793 passed, 8 intentionally ignored),
  as do rustfmt and workspace all-target Clippy with warnings denied.
- Browser Mock verifies moving a File Tab, Query/Run in the child, preserved
  Session identity and returning File plus Run together. The child uses the
  existing Outline and contextual tools without an empty Explorer or Activity
  rail. This remains presentation evidence.
- A rebuilt macOS debug bundle opened `test-data/prisena-demo.parquet`, moved
  its existing Session through the Tab menu into a real WKWebView window,
  executed `SELECT count(*) AS rows FROM data` with result `6000`, and returned
  File and Run to the main window after the child closed.
- After unlocking the Mac, the final debug bundle (including the separate
  Editor Window capability) was restarted and rechecked on 2026-09-10. Dragging
  the File Tab beyond the native window and releasing it created a real Editor
  Window with the retained Revision. Title-bar movement, native centering and
  zoom/restore, light/dark appearance, a fresh `count(*) = 6000` Run, and closing
  the child to return File plus Run passed. The original system theme was
  restored afterward.
- The actual Browser Mock child window passed visual inspection at 1440×920
  and 1080×700 in light and dark. Each reported the exact requested viewport,
  no document-wide horizontal overflow, and no console warnings or errors.
  The temporary viewport override and theme change were restored.
- Opening and generation transitions, including the original live generation
  controller, have automated lifecycle coverage. The native smoke above
  exercised File/Run windows; it does not extend native generator, clean-log,
  remote-format or distribution acceptance.

### 2026-09-10 title-bar correction

The title-bar movement claim above was overstated: the earlier screenshot,
focus and centering checks did not prove that a real drag moved the child.
The owner subsequently reported broken movement. ADR-0120 replaces the child's
HTML drag surface with AppKit's system title bar and isolates its WebKit script
controller. The owner then confirmed that physically dragging the system title
bar moves the new window normally; a native coordinate probe also recorded
child movement with the main window unchanged. Tool-generated drag gestures
failed even on the native title bar and are not accepted as movement evidence.
The other dated File/Run checks above remain independent of that correction.
