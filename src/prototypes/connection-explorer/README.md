# Connection Explorer workflow prototype

> THROWAWAY PROTOTYPE — not production UI, not a native-access adapter, and
> not evidence that S3, Keychain, persistence, or Tauri behavior works.

Three variants of Connection management and Object-store Workspace Root
mounting are mounted inside a static Prisena Workbench shell and switched with
`?variant=`:

- **A — Tree-first inline:** Connections contain Mounted Roots, which contain
  discoverable Targets. Management stays inline with the hierarchy.
- **B — Connections Activity + one path per Window (selected direction):**
  Connections is a peer Activity Bar view and Explorer projects exactly the
  current Window's zero-or-one path. Mounted paths are application-wide;
  opening one focuses its existing owner Window, binds an empty Window, or
  creates a new Window. Target Tabs and inline Connection configuration drafts
  remain Window-owned. Create, edit, check, bucket discovery, manual mount,
  revocation, and delete confirmation use a reusable Editor Tab; B renders no
  application modal, scrim, or overlay.
- **C — Task-first mount:** Explorer remains Root-first. A guided task surface
  chooses or creates a Connection, checks local readiness, and mounts a Root.

All three share one in-memory application registry so switching variants does
not reset the scenario. Variant B additionally keeps separate in-memory Window
states for Activity, zero-or-one Root binding, Target Tabs, and configuration
drafts. The prototype covers explicit native-secret handoff without secret
fields, local-only Connection Check, edit/delete/revoke, multiple mounted paths,
locked credentials, unavailable endpoints, Retry, persistent HTTP warnings,
Root refresh/removal, focus-or-open Targets, loading/errors, keyboard/focus
behavior, and optional bounded Bucket Discovery with a manual form available
for every outcome.

The browser's `PROTOTYPE WINDOWS` strip simulates distinct native Windows for
interaction testing; only its selected Workbench is rendered. Production must
use one native WebView Window per Window state and derive its authority from the
native caller identity rather than a renderer-supplied Window ID.

The sole production exception to the no-overlay direction is the macOS-owned
secure credential handoff: secret fields live in a native AppKit Sheet and
never in the WebView. Variant B represents that boundary as an inline status
route with a simulated native completion, not as a fake browser dialog.

Run:

```bash
bun run prototype:connections
```

Open:

```text
http://127.0.0.1:1420/connection-explorer-prototype.html?variant=B
```

Use the floating arrows or Left/Right Arrow keys outside form controls. “Show
state” reveals the full relevant mock state at the right; it contains no
credential material. Nothing persists across reloads.
