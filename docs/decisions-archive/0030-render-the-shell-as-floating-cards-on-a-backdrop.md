# ADR-0030: Render the Shell as floating cards on a backdrop plane

- **Status:** Accepted
- **Date:** 2026-08-08
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes:** ADR-0029's flat-plane surface clause — the uniform shell
  tone with full-bleed dividers, and the active Tab marked by an accent top
  border on a full-height slab
- **Preserves:** every other ADR-0029 clause (hybrid macOS-native chrome, the
  Shell region composition, the ambient-redundancy Status Bar rule, the
  Explorer icon language), plus ADR-0018 Tab semantics, reducer ownership,
  IPC contracts, evidence semantics, the three appearance modes, and the fixed
  semantic accent roles

## Context

ADR-0029 landed the VS Code Dark Modern / Light Modern grammar as a flat
plane: one shell tone behind every chrome region, cards nowhere, regions
separated by full-bleed hairlines. Owner review against current VS Code found
that this reproduced the palette but not the shape — recent VS Code lifts the
sidebar and each editor group onto rounded cards over a darker backdrop, and
the effect, not the hex values, is what makes the window read as current.

## Decision

- **Two planes.** The backdrop carries the title strip, Activity Bar, Status
  Bar, and the gutters between cards. The Explorer host and every editor Pane
  are cards resting on it.
- **Card treatment.** `--surface-card` fill, a `--card-border` hairline, an
  8px `--card-radius`, and an 8px `--shell-gutter` between cards and at the
  window's trailing and bottom edges. The split-view divider track is the same
  gutter token, so a split reads as two cards with one gap rather than two
  panes with a seam.
- **Tokens.** `--surface-backdrop`, `--surface-card`, `--card-border`,
  `--card-radius`, and `--shell-gutter` are the shell's structural vocabulary.
  Dark retains differentiated backdrop, Editor, and Tool planes with neutral
  card edges; light uses one `#ffffff` title/backdrop plane behind white Editor
  cards and subtly tinted Tool cards. The light cards remain legible through their
  role-specific hairlines rather than a grey gutter. This light-theme
  refinement records owner visual review on 2026-08-11.
- **Tabs are segment chips.** The active Tab is a rounded chip inside the Pane
  card carrying its own fill and hairline; Tabs no longer merge with the
  editor surface, take an accent top border, or sit behind vertical rules.
- **Focused Pane.** The active Pane is marked by an accent-tinted card edge
  that follows the radius, replacing the inset top bar that would cut across a
  rounded corner.

The Activity Bar and Status Bar remain transparent over the backdrop. The
visible AppChrome title strip paints the same light `#ffffff` as that backdrop
without an independent hard separator or shadow; the cards immediately below
own their own top edges. Dark retains its explicit titlebar tone, edge, and
shadow. This keeps the title and light gutter reading as one structural plane
without drawing a duplicate horizontal rule above the cards.

Owner review on 2026-08-11 also parked the four-color palette selector pending
a separate appearance redesign. System/light/dark remain session-local, while
one fixed semantic accent continues to identify focus and interaction state.

## Consequences

The gutters cost roughly 24px of horizontal room at the default window and
narrow with the window, which the 1080 × 700 minimum-window gate covers. Any
future region added to the Shell must choose a plane — backdrop chrome or
card content — and that choice is now a design decision rather than an
inherited default. Backdrop chrome derives from the backdrop or dedicated
titlebar tokens; a future surface that needs its own tone must introduce it
deliberately rather than rely on `--surface-sidebar`, which no longer paints
the Shell.
