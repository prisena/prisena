# ADR-0055: Bind one path to each native Window

- **Status:** Accepted; ownership, Connections Activity, and local/remote Root
  routing implemented; signed native interaction acceptance pending
- **Date:** 2026-08-15
- **Decision owners:** Repository owner and prototype maintainers
- **Amends:** ADR-0014's several Roots in one Workspace Explorer and ADR-0031/
  ADR-0035's Explorer-only Activity Bar
- **Preserves:** Root discovery-only ownership, non-cascading Root removal,
  Pane-local File/Run Tabs, recursive Editor Split Tree, Tool Dock ownership,
  and Session independence
- **Evidence:** [#133 Resolution](https://github.com/prisena/prisena/issues/133#issuecomment-5296129686),
  [approved prototype commit](https://github.com/prisena/prisena/commit/45438d7),
  and [the implementation specification](../S3_REMOTE_READING.md)

## Context

ADR-0014's original information architecture admitted several authorized Roots
in one Explorer, while the current local runtime already replaces its sole
Root when another directory is picked. Connection management added another
hierarchy, and an early prototype placed it beside Roots or in an Editor Tab.
Owner review selected a VS Code-like separation instead: make the current
zero-or-one Root limit a per-native-Window ownership rule, and put access
management in its own Activity.

Putting several paths, Connection configuration, discovery, and open work in
one sidebar would blur application configuration, Window runtime state, and
Session lifetime. A WebView modal/covering page would also interrupt the
Workbench and complicate multi-Window task ownership.

## Decision

Define a **Prisena Window** as one native WebviewWindow with zero or one bound
local-directory or object-store Workspace Root plus its own Pane/Tab/Session,
Activity, draft/task, discovery, and focus state. The application may own
several Windows. Connections and Mounted Root Specifications are
application-wide; runtime Roots and work remain Window-owned.

Add Connections as a peer Activity Bar item. Selecting it replaces only the
current Window's Primary Sidebar view and never creates an Editor Tab or changes
the active Target Tab. Its create/edit/check/delete/revoke, Bucket Discovery,
manual Mount, and confirmation flows use inline list/detail/form routes and
compact notices. Do not render a WebView dialog, scrim, covering page, or modal
focus trap. Static credential entry alone uses the owner-Window AppKit Sheet.

Connections is a fixed application Activity, not another movable Tool View.
Selecting it changes only the shell's effective Primary Sidebar projection and
does not mutate Tool Dock requested visibility, placement, active View, sizes,
or Panel Alignment. Returning to Explorer restores the prior Tool projection;
the other Tool regions remain unchanged.

Opening a Root focuses its existing owner Window, binds a truly blank caller
Window, or creates a new Window. One Root is never appended to an occupied
Window, and duplicate ownership is not created in V1. Native IPC derives the
owner from the invoking Window label; a renderer cannot address another
Window by supplying an ID.

Keep Close Path, Forget Mount, and Close Window separate. Close Path releases
only discovery and preserves Tabs/Sessions/evidence. Forget Mount removes the
application-wide specification and any matching runtime Root but preserves
open evidence. Close Window releases only that Window's runtime state and does
not delete Connections or Mounts.

## Consequences

Explorer becomes a projection of zero or one path, not a multi-root source
manager. Several paths remain usable through several native Windows, while
each Window restores its own tabs, activity, draft, task, disclosure, and focus
state during focus switching.

Application-wide edits broadcast safe registry changes. Mount edit replaces
only matching Window Root identity/generation; Connection access edit replaces
all matching Roots but does not rebind old Sessions. Delete/revoke/close and
late native/discovery completions require owner Window/task/Revision admission
so they cannot revive deleted state or steal focus.

The approved prototype remains decision evidence, not native acceptance. The
native implementation now has a Window directory
keyed by trusted WebviewWindow labels, Window-local Roots/Sessions/Open
attempts, focus-existing/bind-blank/open-new path disposition, Close Path,
Close Window, startup Root hydration, one shared process query gate, and
aggregate published-Session admission as described in the follow-up below.
Connections is a peer Activity with inline configuration, and committed remote
Mounts use the same zero/one Root routing. Persisted Window restoration,
dirty-task close policy, and the signed native interaction gate remain pending.

## Implementation follow-up on 2026-09-06

Window independence preserves separate Session registries; ADR-0052's process
limits now use one shared count/retained-byte ledger in
[`session_admission.rs`](../../crates/prisena-core/src/session_admission.rs),
owned by `ProcessWorkbenchRuntime`. Publication uses the opening attempt's
frozen policy and gives its Window-owned account one process permit. Closing
that Session or dropping the Window's Workbench releases the permit. Close Path
still preserves Sessions and their accounts. This shared resource owner neither
exposes another Window's Session identities nor changes Root ownership.

The implementation follow-up adds no native interaction or distribution
acceptance claim. The remaining gates below are unchanged.

## Rejected alternatives

- Connection nodes inside a multi-root Explorer;
- a Connections Editor Tab;
- a WebView modal, scrim, or covering settings page;
- several paths in one Window;
- renderer-supplied Window identity; and
- silently duplicating or moving a Root/Tab across Windows.

## Implementation and acceptance

The local adapter and remote Mount path now use the native Window directory.
Remaining acceptance gates cover zero/one Root, focus existing/new Window,
Window-local Tab/draft/discovery restoration, Close Path versus Forget Mount
versus Close Window, stale tasks, roving keyboard/focus, one visible live
region, no WebView secret state, and real native Window/Sheet ownership. Browser
Mock evidence alone is insufficient.
