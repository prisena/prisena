# ADR-0029: Adopt a VS Code-shaped Workbench Shell on macOS-native chrome

- **Status:** Accepted
- **Date:** 2026-08-07
- **Decision owners:** Repository owner and prototype maintainers
- **Preserves:** ADR-0018 File/Run Tab and Structural Breadcrumb semantics,
  the reducer's Workspace ownership, IPC contracts, evidence semantics,
  system/light/dark modes, semantic accent roles, and the separation of accent
  from success, warning, evidence, and coverage colors
- **Archives:** the `theme-chrome` prototype, whose recorded condition —
  a window-chrome ADR selecting a direction — this record fires

## Context

The `theme-chrome` prototype deferred a window-chrome direction, and the
wayfinder map "Adopt a VS Code-shaped Workbench Shell on macOS-native chrome"
(issue #60) resolved it: the owner asked for a frontend that reads like
current VS Code. A primary-source survey (issue #61,
`docs/research/vscode-shell-reference.md`) pinned VS Code's shell geometry
and theme grammar and Apple's macOS constraints; decision tickets #62 and #63
fixed the region composition and Status Bar content; the `vscode-shell`
prototype (issue #64) locked the visual target; and issues #65 and #66 landed
the skeleton and the token restyle.

## Decision

- **Hybrid chrome.** VS Code's layout and information architecture on
  macOS-native window chrome: the window keeps native decorations with
  overlay traffic lights, system typography (SF stack, SF Mono for numeric
  evidence), and no custom-drawn cross-platform chrome.
- **Shell regions.** A slim title strip owning only the traffic-light inset,
  the deep drag region, and app identity; a 48px Activity Bar whose Explorer
  item doubles as the sidebar toggle and whose bottom hosts the relocated
  Open and Appearance menus; a collapsible Explorer sidebar (300px default,
  170px minimum, pointer- and keyboard-resizable); the unchanged ADR-0018
  Pane Tab strips over the Structural Breadcrumb; and a 22px Status Bar.
- **Status Bar rule.** Ambient redundancy only — every item restates real
  state whose authoritative home is elsewhere (target identity and Revision
  summary, the single-flight query state, the Guarded and Browser Mock tags).
  Nothing critical lives only in the Status Bar, honoring the macOS HIG
  bottom-bar caution.
- **Modern grammar.** Semantic tokens carry the VS Code Dark Modern / Light
  Modern relationships: one uniform shell tone (`#181818` dark, `#f8f8f8`
  light) around a lit editor surface (`#1f1f1f`, `#ffffff`), hairline borders
  (`#2b2b2b`, `#e5e5e5`), and accent only on states and controls — the active
  Tab merges with the editor surface under an accent top border. Sidebar
  visibility and width are Shell presentation state outside the reducer.
- **Explorer icon language.** Folder outlines for directories, an
  accent-tinted columnar-file glyph for Parquet candidates, a neutral grid
  glyph for Paimon table candidates.

Command palette, a keybinding system, minimap, syntax-editor treatment of
evidence surfaces, a bottom Panel region, content-surface re-layout, and any
appearance persistence (ADR-0019, map issue #25) stay out of this decision.

Owner review on 2026-08-11 parked the four-color palette selector pending a
separate appearance redesign. The Shell retains one fixed semantic accent for
focus, selection, primary action, and drag/drop; this refinement does not
change the mode, persistence, or status/evidence-color clauses above.

## Consequences

Shell structure and theme values now have separate owners: geometry lives in
the Workbench layout and `--space`/geometry rules, while the grammar lives in
the semantic tokens, so future theme work edits token values without touching
layout. The `theme-chrome` prototype is archived from the working tree (its
learning is recorded here and in git history); the `vscode-shell` prototype
graduates and awaits archival after the next native File/Run Tab recheck
exercises the Shell. Native verification of the Shell rides that recheck, per
the AGENTS.md verification matrix.
