# VirtualTable keyboard prototype

> PROTOTYPE — browser Mock, throwaway, not production evidence.

Decision recorded and graduated 2026-08-06: variant A's focus-then-commit behavior won, with
one composite Grid retaining DOM focus and exposing the active Row through
`aria-activedescendant`. The tested production implementation now lives in
`src/components/VirtualTable.tsx` and `virtualTableModel.ts`. The executable
prototype was removed after graduation; this README retains the compared
contracts and decision only.

Three incompatible keyboard contracts for a 240-row virtualized fixture are
switchable with `?variant=A|B|C`:

- A — Focus then commit: one composite Grid retains DOM focus while
  Arrow/Home/End/Page keys move its active Row; Enter or Space commits
  selection.
- B — Selection follows focus: roving listbox options move DOM focus and
  immediately change the inspected Row Group.
- C — Cell grid: two-dimensional roving cell focus tests the cost and semantics
  of spreadsheet-like navigation.

Every variant surfaces focused row/column, committed selection, scrollTop,
mounted range, and the last input. Movement clamps at boundaries, Page keys
move one visible window, offscreen targets are scrolled into view before focus
is restored, and embedded buttons retain their native keyboard behavior.

The removed route never imported `VirtualTable`, called `inspectorApi`, or
changed the production Workbench. Browser acceptance now targets the production
Row Groups Grid instead.
