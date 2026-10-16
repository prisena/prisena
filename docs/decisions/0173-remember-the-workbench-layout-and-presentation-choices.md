# ADR-0173: Remember the Workbench layout and presentation choices across restarts

> [!NOTE]
> **Run Result choice and Panel default amended by
> [ADR-0182](0182-read-a-runs-evidence-on-its-page-and-retire-the-run-result-tool.md).**
> The Run Result context rail is no longer remembered, the Plan's remembered
> view is Map or Raw (Profile is a Run page view of its own), and the Panel
> holds Preview, Physical entries and Selected bytes. Implementation pending.

> [!WARNING]
> **Schema 1 and the Properties-under-Outline default superseded by
> [ADR-0174](0174-let-every-workbench-boundary-follow-the-pointer.md).** The
> document is now schema 2: the layout also remembers each stacked View's
> height, and a schema 1 document is read and rewritten as schema 2. The
> default stacks the Outline under the Explorer and leaves Properties alone
> in the Secondary Side Bar. The original body is preserved.

> [!WARNING]
> **Schema 2 superseded by [ADR-0178](0178-browse-a-pages-complete-bytes-in-fixed-windows.md) on 2026-10-12.** The document is now schema 3, whose View set includes the Selected bytes Tool. A schema 1 or 2 document is read and rewritten as schema 3 with the Tool right after Physical entries, keeping its placements, sizes and choices. The original body is preserved.

- **Status:** Accepted and implemented 2026-10-09; automated gates, a Browser
  Mock check, the three commands over Tauri's mock IPC and a native relaunch
  of the development app (main window frame restored, an off-screen frame
  brought back on screen) pass; a native WKWebView click-through of the
  remembered layout and choices across a restart is the owner's
- **Date:** 2026-10-09
- **Supersedes in part:** ADR-0019's deferral of layout persistence (the Tool
  Dock layout and view presentation only); ADR-0034's rejected alternative
  "Persist the layout now"; ADR-0037's "Layout still does not persist";
  ADR-0153's exclusion of persisted plugin state, for presentation choices
  only
- **Amends:** ADR-0053's single strict document for what persists natively: a
  second native document holds Workbench *state*, under the same storage
  discipline
- **Preserves:** ADR-0019's deferral of Tab, Session, Run, Root, route,
  evidence and source-path persistence; ADR-0053's bans on `localStorage`, a
  Tauri store plugin, SQLite, an append journal and a generic settings trait;
  ADR-0102's Settings Domains (a layout is not a setting and has no Effect
  Timing class); ADR-0034/0035's pure Tool Dock layout interface; ADR-0122's
  one main window; ADR-0153's Workbench-owned slots, through which a plugin
  still receives everything it may touch
- **Relates to:** ADR-0034, ADR-0035, ADR-0037, ADR-0087, ADR-0119, ADR-0122,
  ADR-0124

## Context

On 2026-10-09 the owner asked that the controls on a page be remembered for
good — where the windows sit, and the settings of the chart — and that the
Properties Tool default to the right. Every Workbench choice reset with the
process: the Tool Dock layout (which Region holds each Tool, which Regions are
open, their sizes, where the Panel docks), the main window's frame, the Quick
Look picture's colour, range and numbers, the Plan's view and its map's zoom
and Fit width, the metric profile's order, the Preview's metadata rail and columns and the
Run Result's context rail. ADR-0019 deferred exactly this, and ADR-0034,
ADR-0037 and ADR-0153 repeated the deferral for their own subjects.

ADR-0019 asked that persistence, when it came, use one versioned native
document and a native restoration flow, never an ad hoc WebView store.
ADR-0053 then made the Application Settings Document that store for
configuration: strict, revisioned, written under optimistic concurrency,
broadcast to every Window, exported and imported. Layout is different in kind.
It changes with every sash drag, belongs to the window that drew it, needs no
concurrency check — the last arrangement is the right one — and must not
appear in a portable settings export. Putting it in the settings document would
bump the settings revision on every drag, race the Settings window's edits and
force a schema version older builds cannot read. The owner chose a separate
document.

Code-OSS draws the same line: `settings.json` holds configuration, its
storage service holds view placement, sizes and visibility, and Electron keeps
the window bounds.

## Decision

1. **One Workbench State Document.** The Host owns `workbench-state.json`
   (`prisena.workbench-state`, schema version 1) in the application-config
   directory beside the settings mirrors, through
   `prisena-core::workbench_state`. It is owner-only, opened without following
   links, bounded to 64 KiB before parsing, strict (unknown fields refuse the
   document) and replaced by a synchronized same-directory candidate and
   rename, without a backup mirror: losing it costs a layout, never
   configuration. A damaged document is discarded and replaced by the next
   write; a document of a newer schema is neither read nor overwritten. The
   last writer wins. It is not part of the Settings surface, the settings
   revision or the portable export.
2. **What it holds.** The requested Tool Dock layout — the layout interface's
   `WorkbenchLayoutState`, now defined in Rust because it crosses the
   boundary — and at most 64 presentation choices. A choice is keyed
   `<owner>.<name>`: `workbench.…` for the Workbench's own controls, or a
   custom block's kind for a plugin's (`parquet.quick-look.metric`). Its value
   is a short token (`^[A-Za-z0-9][A-Za-z0-9._-]{0,31}$`) that the owner reads
   against its own closed set; a token it does not offer reads as its default.
   The document carries no source path, Root, Session, Tab, Run, evidence or
   secret, and nothing in it grants authority or changes a read.
3. **Restoring.** Every window reads the document once before its first
   Workbench frame, giving up after 1.5 seconds. A remembered layout must pass
   the layout interface's own validation, or the default stands in. The empty
   startup Welcome closes every Region over the requested layout without
   rewriting it; the first Tab opens the remembered Regions, and a Region the
   reader opens meanwhile leaves the Welcome alone.
4. **Keeping.** A Workspace window hands its requested layout back about
   400 ms after the last change; an unchanged layout is not written. An Editor
   Window starts from the layout its owner requests when the Editor Window's
   Workbench mounts — asked of the owner through the opener, because a warm
   window is prepared long before a Tab is torn off into it — and keeps none of
   its own. Its Workbench never hands one back; the Host could not tell such a
   call from its owner's, since WebKit routes a popup's `invoke` through its
   opener. A presentation choice applies in its window at once, reaches the
   Host about 250 ms after that key last changed and is broadcast to every
   window (`prisena://workbench-state/presentation-choice-changed`, admitted to
   Editor Windows' application events), so a control on screen anywhere
   follows it; a window ignores an echo older than its own unacknowledged
   choice.
5. **What is remembered now.** The Tool Dock layout; the Quick Look's colour,
   range and numbers; the Plan's Map, Profile or Raw view (where a Plan can
   draw it) and the Plan map's zoom and Fit width; the metric profile's order;
   the Preview and Physical entries metadata rail, its width and the metadata
   columns; and the Run Result's context rail.
6. **Plugins.** A custom block's render input gains `memory`: the choices of
   its own kind, scoped by the Workbench, presentation only. A plugin reads
   only its own kind and still imports no Workbench state or native API.
7. **The main window frame.** AppKit keeps the main Workspace window's frame
   (`NSWindow Frame PrisenaWorkspaceWindow` in the application's defaults):
   restored before the window first draws, constrained by AppKit to the
   window's limits, recentred when no attached screen shows enough of it, and
   rewritten whenever it moves or resizes. Only one window can hold the name,
   so further Workspace windows open at the default frame as before. The frame
   never crosses the WebView and is not in the document.
8. **Properties beside the page.** The default layout docks the Properties
   Tool in the Secondary Side Bar under the Outline, as a property sheet docks
   to the right; the Panel keeps Preview, Physical entries and Run Result.
   Reset Layout returns to it.

## Consequences

A restart reopens the main window where it was, with the Tools where the
reader put them and every remembered control as it was left. The shell gains
three commands — `read_workbench_state`, `remember_workbench_layout`,
`remember_presentation_choice` — and one event, all under the existing
`core:default` capabilities; no permission, network reach or secret path is
added. A slow or unreadable document costs only the defaults; a failed write
leaves the window's own state in place. Two Workspace windows, or two
processes, each write the layout they last changed. An older build ignores the
document; this build preserves a newer one untouched. The Browser Mock keeps
the document for the page only, so a reload starts from the defaults there.

Collapsing the Panel's last Tool while the Panel is maximized now also leaves
maximized mode: a closed, maximized Panel kept the Editor replaced by nothing,
and a remembered layout would have carried that into the next launch.

## Alternatives considered

- **A V6 section of the Application Settings Document.** Rejected by the owner:
  every drag would bump the settings revision and race the Settings window's
  optimistic edits, layout would enter the portable export, and older builds
  could not read V6.
- **WebView `localStorage`.** Rejected under ADR-0053: per-origin, outside the
  Host, invisible to a native restoration flow.
- **`tauri-plugin-window-state` or a Tauri store plugin.** Rejected: a new
  dependency, and ADR-0053 bans the store plugin; AppKit's frame autosave
  already does the window-state part natively.
- **Remember each Editor Window's layout, or reopen Tabs.** Deferred with Tab
  and Session persistence under ADR-0019.
- **Write the frame into the document.** Rejected: the Host would have to
  re-implement AppKit's screen constraints on restore.

## Revisit when

Tab, Session or Root persistence enters scope; a Workspace needs a layout of
its own per Root; or the reader needs one command to forget every remembered
choice.
