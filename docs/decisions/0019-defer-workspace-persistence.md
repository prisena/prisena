# ADR-0019: Defer Workspace and source persistence

> [!WARNING]
> **Layout clauses superseded by
> [ADR-0173](0173-remember-the-workbench-layout-and-presentation-choices.md).**
> The Tool Dock layout and remembered presentation choices now persist in the
> native Workbench State Document, and AppKit keeps the main window's frame.
> Tab, Session, Run, Root, evidence and source-path persistence remain
> deferred. The original body is preserved.

- **Status:** Accepted
- **Date:** 2026-08-05
- **Superseded in part by:** ADR-0053 for non-secret Connection metadata,
  Mounted Root Specifications, and cleanup/revocation state only, and by
  ADR-0102, which accepts theme persistence as design through this decision's
  pre-authorized settings seam; Workspace, Root, Session, Tab, Run, evidence,
  and layout persistence remain deferred

## Context

Theme preference, Split Tree layout, Tabs, and recent sources currently live
only for the process lifetime. Persisting them appears small at the WebView
layer, but recent local sources contain sensitive canonical paths and a restored
Root must not bypass the native folder-picker authorization boundary. Restoring
Tabs also requires a defined stale-Revision, missing-file, migration, and native
Session recreation contract.

## Decision

Keep theme, layout, Tabs, and recent-source state in memory for the current
prototype. Do not introduce `localStorage`, a Tauri store plugin, new filesystem
permissions, or a persistence adapter in this milestone.

When persistence enters scope, first define one versioned settings/workspace
document and a native restoration flow. Theme-only persistence may use that
same settings seam, but must not establish a second ad hoc store. Recent source
paths require explicit disclosure, clearing controls, bounded retention, and a
security review. Restored Roots must be reauthorized or represented as
unavailable; persisted WebView data cannot mint opaque Root, Entry, Session, or
Revision references.

## Consequences

- Restart continues to discard appearance choices and Workspace layout.
- The current Tauri command/capability surface does not expand.
- There is no migration burden while File/Run lifecycle remains under native
  recheck.
- This decision must be revisited before claiming settings persistence or
  recent-source restoration.
