# ADR-0097: Make the empty Explorer a welcome pane and close the card seam to 4px

- **Status:** Proposed 2026-09-05; implemented the same day behind the
  frontend gates (`bun run build`, 1341 frontend tests across 122 files,
  `git diff --check`) and a Browser Mock smoke at 1440×920 and 1080×700 in
  light and dark; native Window acceptance pending
- **Amends:** the Explorer's empty state under ADR-0034/ADR-0045 (a centred
  glyph, title and accent chip) and the Dock Host's 6px sash tracks; the
  `--button-*` tokens ADR-0094 left unused are retuned to the 2026 themes
- **Preserves:** the Tool Dock Layout's ownership of placement and sizes,
  the Explorer's discovery bound, the heading's open-folder control and its
  focus return, drag and drop, and ADR-0095's populated Explorer
- **Relates to:** ADR-0031, ADR-0032, ADR-0094, ADR-0095, ADR-0096

## Context

The owner compared Prisena with a Code-OSS 1.136.1 window that has no
folder open. There, the Explorer shows a real pane — a 28px "No Folder
Opened" header with a chevron over a welcome column of left-aligned
paragraphs and full-width primary buttons — while Prisena shows a centred
glyph, a title, centred grey text and a small accent chip. The owner also
pointed at the divider between the side bar and the Editor: upstream's
cards sit 4px apart, Prisena's 6px.

## Decision

With no Root bound, the Explorer renders one collapsible pane at the root
header's grammar, titled "No Folder Opened", whose body is upstream's
welcome column: 20px side padding, paragraphs at 13px full width, and two
full-width buttons capped at 300px — Open Folder and Open from Connection —
in the 2026 themes' `button.*` colours, separated by the existing discovery
sentence. The primary and secondary button tokens are retuned to those
themes. Every Dock sash track becomes 4px so the cards stand upstream's
inter-card margin apart; both card borders stay.

## Consequences

The empty Explorer reads like every other pane rather than like a notice,
and the Connection Quick Pick gains a second, discoverable entry beside the
Explorer heading. The narrower sash is still the grabbable boundary; its
grip and hover highlight are unchanged. `docs/UPSTREAM_VSCODE.md` records
the inputs.
