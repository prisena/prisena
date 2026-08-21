# Menu and popover seam prototype

> PROTOTYPE — browser Mock, throwaway, not production evidence.

Decision recorded and graduated 2026-08-06 under the user's instruction to follow the
recommended Map path: variant B's semantic contract won, with Portal positioning
from C but without its modal underlay or focus trap. Production should use
Prisena-owned adapters over narrowly imported Radix Dropdown Menu and Popover
packages. Production adapters now live under `src/components/overlays/`; the
executable hand-written prototype was removed after graduation and this README
retains the decision only.

Three variants compare the existing native disclosure baseline with two
controlled overlay seams:

- A — Native details: minimum code and native disclosure behavior, but no
  consistent menu focus, Escape/outside dismissal, exclusive opening, or focus
  restoration contract.
- B — Narrow managed seam: Open is a Menu and Appearance is a non-modal Dialog;
  one controlled adapter owns exclusive opening, initial focus, Escape/outside
  dismissal, focus return, and menu Arrow/Home/End movement.
- C — Portal focus scope: the same semantic split renders in a portal and traps
  Tab within the modal Appearance Dialog, representing the additional machinery
  of a React-Aria-style overlay stack.

The removed prototype added no dependency, called no native API, and changed no
production theme or Workbench component. Browser acceptance now targets the
production Open Source Menu, Appearance Popover, and Pane Tab overflow Menu.
