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

- **Grammar: Dark Modern / Light Modern**, not classic Dark+. One uniform
  shell tone (`#181818` dark / `#F8F8F8` light) sits behind Activity Bar,
  sidebar, tab strip, title strip, and Status Bar; the editor surface is the
  lit pane (`#1F1F1F` / `#FFFFFF`); structure is drawn with hairline borders
  (`#2B2B2B` / `#E5E5E5`); accent appears only on states and controls (active
  tab top border, Activity Bar active stripe, focus, busy spinner). Classic
  Dark+ (shell lighter than editor, blue Status Bar) was the alternative and
  was not chosen: Dark Modern is VS Code's current shipped default and its
  hairline structure reads closer to macOS restraint.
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
