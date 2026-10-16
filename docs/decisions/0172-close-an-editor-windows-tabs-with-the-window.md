# ADR-0172: Close an Editor Window's Tabs with the window

> [!NOTE]
> **Revisit condition met; wording amended by
> [ADR-0180](0180-give-every-accepted-query-run-its-own-run-tab.md).**
> A Tab's own Close now asks before closing a queued or running Run's Tab.
> Closing an Editor Window by hand returns such a Tab to the main window
> without asking or canceling it, and decision 2's "its Query is running"
> reads "its Run is queued or running". Implementation pending.

- **Status:** Accepted and implemented 2026-10-08; automated gates and a
  Browser Mock close/return check pass; native window close acceptance is the
  owner's
- **Date:** 2026-10-08
- **Supersedes:** the Editor Window close policy of ADR-0119 ("Closing the
  Editor Window returns its remaining Tabs to the main window"), ADR-0123
  ("Closing a window that still contains Tabs continues to return those Tabs
  to the main window") and ADR-0124 ("closing an Editor Window returns remaining
  Tabs to the main window rather than closing their read-only inspection
  lifetimes")
- **Preserves:** ADR-0119/ADR-0122's single Workspace owner, the one owner
  reducer and retained Tab/Session identities; ADR-0123's one-use move;
  ADR-0124's independent native windows; the explicit **Move All Tabs Back to
  Main Window**; the ordinary Tab close and final-reference Session release
- **Relates to:** ADR-0119, ADR-0123, ADR-0124, ADR-0125

## Context

An Editor Window presents Tabs the Workspace owner still holds. Since
ADR-0119, closing that window returned every Tab it held to the main window,
and ADR-0124 kept that as Prisena's own explicit-close policy. The owner
reported on 2026-10-08 that this reads as wrong: a Tab put into a window and
closed with it comes back. The way to keep a Tab is to drag it back to another
window; closing the window should close what is in it.

Code-OSS 1.139.1 does the same. When an auxiliary window closes,
`auxiliaryEditorPart.ts` `doClose(true)` first closes every editor that needs
no confirmation (`closeAllEditors({ excludeConfirming: true, force: true })`)
and merges only the remaining ones — those that would ask to save — into the
main window's most recent group, so closing never loses work. Its
`onBeforeUnload` vetoes the close only when such an editor cannot move.

## Decision

1. **Closing an Editor Window closes its Tabs.** When the reader closes the
   window — its document unloads, its native window is destroyed, or a Browser
   Mock popup is closed — without the owner having taken it away, each Tab it
   holds closes as its own Close button would: a Tab that shares its Session
   with another Tab at once, a Session's last Tab once the Worker releases the
   Session.
2. **What cannot close returns.** A Tab whose Close is refused at that moment
   — its Query is running, its Open cannot be cancelled, its Session is
   already closing — and a Tab whose release fails return to the main window
   together, once every close has settled. This is the counterpart of
   upstream's confirming editors: nothing in progress is discarded, and a
   failed release stays visible with its error.
3. **The Tabs close in turn.** Each close sees the Session references the
   previous one left, so a File Tab and its Run Tabs in the same window end
   with exactly one Session release. Until they settle the window record holds
   them out of sight; the window itself is already gone.
4. **Returning stays explicit.** Dragging a Tab to another window, **Move into
   Main Window** and **Move All Tabs Back to Main Window** move Tabs without
   closing them. A window the owner takes away — an explicit return, a window
   that never received its Tab, the owner closing or reloading — still returns
   its Tabs.

The host distinguishes the outcomes in one place (`editorWindows.ts`
`close(id, "return" | "close" | "keep")`); the child reports
`windowClosing`; the owner's `closeEditorWindowTabs` runs the ordinary
`closeTab` for each Tab and then returns what remains with the existing
`editor-window/return` transition.

## Consequences

Closing a window now releases the Sessions of the files it held, as closing
their Tabs one by one always did; a reader who wants a file back must reopen
it. Running work is never cut short by a window close, because its Tab cannot
close and returns instead. Navigation history prunes the closed Tabs as any
Tab close does. No wire, permission, capability or Rust change: the native
window events and the reducer transitions are the existing ones.

## Alternatives considered

- **Keep returning every Tab (ADR-0124).** Rejected by the owner: it makes a
  window close undo itself and differs from VS Code.
- **Ask before closing.** Upstream prompts only for unsaved editors, and a
  Prisena Tab holds no unsaved document; a prompt on every window close would
  add a step without protecting anything that closing a Tab directly does not.
- **Return Tabs first, then close them in the main window.** Rejected: the
  closing Tabs would flash in the main window while their Sessions release.

## Revisit when

A Tab gains unsaved state that its own Close would ask about; such a Tab must
then return or confirm, as upstream's confirming editors do.
