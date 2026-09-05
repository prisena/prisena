# ADR-0096: Size editor Tabs to their labels and shrink before scrolling

- **Status:** Proposed 2026-09-05; implemented the same day behind the
  frontend gates (`bun run build`, 1341 frontend tests across 122 files,
  `git diff --check`) and a Browser Mock smoke at 1440×920 and 1080×700 in
  light and dark; native Window acceptance pending
- **Amends:** ADR-0031's editor Tab geometry (a 200px flex basis with an
  always-reserved 22px close column) and ADR-0095's Tab presentation (fills
  and weights are kept; width and the close affordance change)
- **Preserves:** Tab ownership and the Split Tree (ADR-0010/ADR-0033), Tab
  drag and drop, the Pane-local Tab overflow menu, keyboard navigation, and
  ADR-0095's one selection fill
- **Relates to:** ADR-0031, ADR-0032, ADR-0094, ADR-0095

## Context

Prisena's editor Tabs were laid out as `flex: 0 1 200px` pills with a
22px close column, so a Pane with three or four Tabs already scrolled
sideways, and a short title such as a Run id occupied as much strip as a
long file name. The owner asked on 2026-09-05 for shorter Tabs and far less
sideways scrolling, aligned with Code-OSS 1.136.1.

Upstream's default `tabSizing: fit` renders a Modern UI Tab exactly as wide
as its label; its `shrink` mode renders the same while there is room and
then shrinks every Tab evenly to 80px before the strip scrolls. Upstream
also reserves a 28px action column on every Tab as trailing padding
(`tabActionReserveSpace` defaults to true) and draws the close action as a
24px overlay inside it, gives the strip a 3px auto-hiding scrollbar under
the pills, maps a vertical wheel to horizontal scrolling, and reveals the
active Tab on layout.

## Decision

Editor Tabs take upstream's `shrink` sizing — label width while there is
room, even shrinking to 80px before scrolling — with the ellipsis on the
label; every Tab reserves the 28px action column as trailing padding and the
close button becomes the 24px overlay inside it, shown on hover, focus and
on the active Tab; the strip gains the 3px hover-visible scrollbar in its
bottom gutter, vertical-wheel-to-horizontal scrolling when it overflows, and
active-Tab reveal. No new colour is introduced.

## Consequences

Short Tabs stop wasting strip; a Pane holds roughly twice as many Tabs
before it scrolls, and when it does the user can see and use the scrollbar
or the wheel. Nothing changes in what a Tab is or owns.
