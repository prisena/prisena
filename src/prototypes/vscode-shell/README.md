# VS Code-shaped Shell prototype

> Decision: visual target locked for map issue #60 under the map owner's
> delegation to recommended options. Archive after the Shell skeleton (#65) and
> token reskin (#66) land and the Shell-direction ADR (#67) is recorded; delete
> instead if map #60 is abandoned before graduation.

**Owner question** (issue #64): make the hybrid direction concrete enough to
lock the visual target — Activity Bar, collapsible Explorer sidebar, Pane Tab
strips with the Structural Breadcrumb, Status Bar, macOS-native chrome — plus
the three-mode palette grammar and the Explorer file-icon language.

**Decision trigger:** map #60's prototype-first charting decision; consumed by
implementation tickets #65 and #66.

This throwaway, browser-only mock is a static page: no Tauri, no backend, no
evidence, no runtime state. Every value shown is invented for shape only and
the page carries a permanent MOCK ribbon.

Run it with:

```bash
bun run dev
```

Then open:

```text
http://127.0.0.1:1420/vscode-shell-prototype.html
```

Use the floating controls to switch System / Light / Dark and to collapse the
sidebar. Review gates: 1440 × 920 and 1080 × 700, light and dark.

## What it locks

- **Grammar: floating cards on a backdrop plane** (updated 2026-08-08 by
  ADR-0030, after owner review found the first flat-plane pass didn't read as
  current VS Code). Title strip, Activity Bar, Status Bar, and the gutters
  are one backdrop tone (`#181818` dark / `#E8E8E8` light); the Explorer and
  each editor Pane are lit cards (`#1F1F1F` / `#FFFFFF`) with an 8px radius,
  a hairline edge (`#2B2B2B` / `#DCDCDC`), and an 8px gutter between them.
  Accent appears only on states and controls, and the active tab is a rounded
  segment chip inside the Pane card rather than a full-height slab with an
  accent top border. Classic Dark+ (shell lighter than editor, blue Status
  Bar) was rejected earlier; the flat Dark Modern plane this replaces is
  recorded in ADR-0029.
- **Regions** exactly as resolved in issue #62: slim title strip
  (traffic-light inset + drag + identity only), 48px Activity Bar (Explorer on
  top; Open and Appearance at the bottom), 300px/min-170px resizable
  collapsible sidebar, ADR-0018 tab strip (35px) over the Structural
  Breadcrumb (22px), 22px Status Bar.
- **Status Bar content** exactly as resolved in issue #63: left target
  identity and Revision summary, middle single-flight query state, right
  Guarded and Browser Mock tags; ambient redundancy only.
- **Explorer icon language**: plain folder outline for directories, accent
  "P" badge for Parquet candidates, grid badge for Paimon table candidates,
  small play glyph for Run Tabs.
- **Typography**: system SF stack at 13px UI body, SF Mono for numeric
  evidence; macOS accent semantics stay with Prisena's four accent choices in
  production (`data-accent`), mapped onto the accent roles above.

Production tokens land in `src/theme/` through issue #66; this page's CSS
custom properties are anchors, not the production token names.
