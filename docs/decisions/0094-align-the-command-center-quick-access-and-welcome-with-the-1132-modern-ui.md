# ADR-0094: Align the Command Center, Quick Access, and Welcome with the 1.132 Modern UI

- **Status:** Proposed 2026-09-05; implemented the same day behind the
  frontend gates (`bun run build`, 1331 frontend tests across 121 files,
  `git diff --check`) and a Browser Mock smoke at 1440×920 and 1080×700 in
  light and dark with a clean console; native Window acceptance pending
- **Amends:** ADR-0031's Command Center presentation (trigger chip, popover
  placement, row and footer grammar) and its Welcome composition; ADR-0032's
  upstream manifest gains the Modern UI style-override inputs
- **Preserves:** ADR-0031's bound on what the Command Center searches (open
  Tabs, the active Tab's valid Routes, a fixed action union; no history,
  arbitrary path, or extensible registry), the label rule, the `⌘P` fixed
  shortcut, the Structural Quick Navigation bound, ADR-0029's macOS-native
  chrome and drag region, and ADR-0032's prohibition on vendoring Code-OSS
  Quick Input, List, or Workbench code
- **Relates to:** ADR-0029, ADR-0031, ADR-0032

## Context

ADR-0031 adopted the VS Code 2026 Workbench direction and ADR-0032 pinned
Code-OSS 1.132.0 as its visual reference, adapting a bounded set of upstream
values behind Prisena tokens and selectors. The Command Center and its Quick
Access overlay landed in that pass as a Radix popover hanging beneath the
trigger, with a visible `⌘P` chip, two-line 38px rows under group headings,
an accent-ringed input, and a keyboard-help footer. The Welcome page landed
as an icon tile, an eyebrow kicker, and two split-button cards.

Code-OSS 1.132 ships the Modern UI style-override modules
(`styleOverrides/browser/media/*.css`) and the 2026 themes. Read against
them, Prisena's top search surface differs in placement, geometry, surface,
row grammar, focus treatment, and motion, and the Welcome differs in
typography and composition. The owner asked on 2026-09-05 for the home page,
and above all the search surface at the top, to be brought to that design.

## Decision

Adopt the 1.132 Modern UI presentation for three surfaces, mapped through
Prisena tokens and selectors as ADR-0032 requires:

1. **Command Center trigger.** Transparent at rest inside a
   `commandCenter.border` hairline, `min(38vw, 600px)` by 22px and centred
   on the Window between two equal title-bar siblings as upstream's
   `.titlebar-left`/`.titlebar-right` are, the classic centred 14px search
   icon and 12px label, hover revealing the active
   background and border, the keybinding in the tooltip rather than a chip,
   hidden while the widget is open, and the whole title strip dimmed while
   the window is inactive.
2. **Quick Access widget.** A `min(62vw, 600px)` widget positioned 6px
   under the window top over the title bar, on the Action surface with the
   `widget.border` hairline and `shadow-xl` elevation, 8px corners, 250 ms open
   and 150 ms close scale-fade honouring reduced motion; a 26px input box
   with the `input.*` colours and an inset focus outline; 22px rows with an
   inline description, group names right-aligned on each group's first row
   above a `pickerGroup.border` hairline, hover on the neutral hover fill,
   the focused row filled with `quickInputList.focusBackground` in white,
   matched text bold in `list.highlightForeground`, and no footer — the
   visible count is an off-screen live region. The Pane-local Structural
   Quick Navigation takes the same grammar at upstream's anchored-picker
   geometry.
3. **Welcome page.** The Getting Started composition: product name at
   26px/600, subtitle at 18px/600, a description, a "Start" column of link
   rows (Open File…, Open Folder…, Open from Connection…) with a
   "Quick Access ⌘P" keybinding row, a "Supported targets" column of link
   rows for the eight formats, and a centred footnote. No Recent list, no
   walkthroughs.

Placement is achieved through the existing Popover seam with an explicit
Radix anchor; no Quick Input service, List widget, or new dependency is
introduced. Every colour is a named token mapped from `2026-dark.json`,
`2026-light.json`, or the registered default, listed in
`docs/HOME_QUICK_ACCESS_ALIGNMENT_PLAN.md`.

## Consequences

The Command Center keeps its bound and its keyboard model; only how it is
drawn changes. The Welcome loses its two split-button menus, so every open
command it offers is a single link row; the Command Center and Explorer
already carry the same union, and the format menu's "planned" entry goes.

The accent-filled focus row spends colour on selection, which ADR-0031
reserves accent for; the two dedicated tokens keep it apart from evidence,
status and coverage semantics. The dimmed inactive title strip and the
widget drawn over the Tauri drag region are only provable in the native
Window, so native acceptance remains a separate owner step.

`docs/UPSTREAM_VSCODE.md` records the newly adapted inputs with their
SHA-256; `THIRD_PARTY_NOTICES.md` already covers Code-OSS 1.132.0.
