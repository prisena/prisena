# ADR-0048: Follow system appearance in the application-icon background

- **Status:** Accepted 2026-08-13; its Default palette, beam-polarity, and
  absolute-contrast clauses were superseded by ADR-0049. Its decision that the
  background follows the system appearance stands
- **Supersedes:** ADR-0047's Default-background and shared-beam-colour clauses
- **Preserves:** ADR-0047's composition, geometry, material layers, source
  ownership, build pipeline, and rendition acceptance gate

## Context

ADR-0047 used dark grounds for both authored appearances. The values differed,
but the external icon still read as the same dark tile when macOS changed
between Light and Dark. The product owner wants the background itself to follow
the system appearance.

A bright cyan beam has insufficient contrast on a genuinely light ground. The
background cannot change polarity while the beam remains one fixed colour.

## Decision

Use a light ice ground (`#E7F0F5`) for Default and the existing near-black
ground (`#04090F`) for Dark. Default uses lighter pane fills and a dark teal beam
(`#0D3E50`); Dark retains its darker panes and bright cyan beam (`#7CE8FF`).

Keep the same four Icon Composer groups and opacity specializations. macOS still
selects the authored appearance; no application runtime or theme listener owns
the external icon.

Measure absolute Weber contrast in the rendition gate. Beam polarity is now
deliberately dark-on-light in Default and light-on-dark in Dark, so a signed
"beam must be brighter" assertion would reject the intended system adaptation.

## Consequences

The Dock and Finder icon now changes visibly with system appearance. The visual
identity remains three overlapping panes crossed by one narrowing beam, while
the beam's colour is appearance-specific rather than globally fixed.

The tracked palette and executable thresholds remain authoritative in
`docs/APP_ICON_SPEC.md` and `tests/app-icon-generation.test.ts`.
