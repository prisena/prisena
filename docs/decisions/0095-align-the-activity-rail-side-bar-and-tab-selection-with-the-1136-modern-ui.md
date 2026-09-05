# ADR-0095: Align the Activity rail, side bar, and tab selection with the 1.136.1 Modern UI

- **Status:** Proposed 2026-09-05; implemented the same day behind the
  frontend gates (`bun run build`, 1334 frontend tests across 121 files,
  `git diff --check`) and a Browser Mock smoke at 1440×920 and 1080×700 in
  light and dark measured against computed styles; native Window acceptance
  pending
- **Amends:** ADR-0031's neutral-selection presentation for the Activity
  Bar, editor Tabs and Tool tabs (a translucent fill becomes the theme's
  `list.inactiveSelectionBackground`), and the Explorer's accent-tinted
  active-source row; ADR-0032's upstream manifest gains a Code-OSS
  `1.136.1` input set beside the `1.132.0` one
- **Preserves:** ADR-0031's rule that accent is reserved for focus, primary
  action and drag/drop; ADR-0034/ADR-0045's Tool Dock Layout ownership (the
  rail's seam is presentation only); ADR-0029's macOS-native chrome; the
  Explorer's discovery bound and evidence semantics; ADR-0032's prohibition
  on vendoring Code-OSS Workbench code
- **Relates to:** ADR-0029, ADR-0031, ADR-0032, ADR-0034, ADR-0045, ADR-0094

## Context

ADR-0031 adopted the VS Code 2026 Workbench direction against Code-OSS
1.132.0, and the shell's Activity rail, Explorer rows and Tabs were drawn
from that reference with neutral translucent fills. Code-OSS 1.136.1 moved
the Modern UI out of `contrib/styleOverrides` into `contrib/modernUI`,
introduced `floatingPanels.css`'s treatment of the Activity rail as a
bordered card joined flush to the primary side bar, and registered the
`modernActivityBarItem.*`, `modernTab.*` and `modernEditorTab.*` colour ids
whose defaults chain every selected state to `list.inactiveSelectionBackground`
and every hover to `list.hoverBackground`. The owner asked on 2026-09-05 for
the navigation rail — above all its selected state — and the left side bar
to be brought to that release.

## Decision

Adopt the 1.136.1 Modern UI presentation for the navigation surfaces,
mapped through Prisena tokens and selectors as ADR-0032 requires:

1. **One selection fill.** Two tokens, `--list-inactive-selection-bg` and
   `--list-hover-bg`, mapped from the 2026 themes' `list.*` ids, carry the
   selected and hovered state of the Activity rail, the editor Tabs, the
   Tool tabs and the Explorer's active source; `--list-selection-fg` carries
   the selected foreground. Accent leaves the Explorer row.
2. **The rail is a card joined to the side bar.** The rail is a
   `surface`-coloured, `surface.border`-framed card 44px wide (a 36px action
   column in an 8px lane) whose outer corners are 8px and whose inner edge
   is flat against the Primary Side Bar, which drops its facing border and
   corners; the rail regains its corners when no card stands beside it and
   then leaves the 4px inter-card gap every card owns on its leading edge.
   Items are 36px with an 8px gap and 24px codicons; the selected and hovered
   item is a 32px, 4px-radius square.
3. **Explorer rows are 22px, inset 4px, rounded 4px**, indented 8px per
   level with a 16px twistie box; the root is a 28px pane header; keyboard
   focus draws a 1px inset ring and pointer focus draws nothing.
4. **Tab labels are 13px regular**, inactive at half foreground; active and
   hover fills follow item 1.

Everything is CSS and one row-height constant; no Tool Dock, Workspace,
Session or evidence rule changes.

## Consequences

The Explorer loses its accent tint and bar; the selected row now reads as
the same neutral selection the rail and the Tabs use, which is what 1.136.1
does. Rows get denser (22px from 28px), so the tree shows more entries per
viewport and the page size derived from the row height grows.

`docs/UPSTREAM_VSCODE.md` records the 1.136.1 inputs with their SHA-256
beside the 1.132.0 set; the 1.132.0 rows stay valid for the files that are
byte-identical in 1.136.1 and are marked where they are not.
`THIRD_PARTY_NOTICES.md` already covers Code-OSS. The native drag region and
window-inactive states are unaffected, but the rail's seam and the row
density are only provable natively, so native acceptance remains a separate
owner step.
