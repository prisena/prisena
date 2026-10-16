# ADR-0174: Let every Workbench boundary follow the pointer

> [!NOTE]
> **Panel default amended by
> [ADR-0182](0182-read-a-runs-evidence-on-its-page-and-retire-the-run-result-tool.md).**
> The default Panel holds Preview, Physical entries and Selected bytes; Run
> Result leaves the fixed set. Implementation pending.

> [!WARNING]
> **Partly superseded by [ADR-0178](0178-browse-a-pages-complete-bytes-in-fixed-windows.md) on 2026-10-12:** decision 8's schema 2 gives way to schema 3, and the default bottom Panel gains the Selected bytes Tool after Physical entries. A schema 2 document is read and rewritten as schema 3 with the Tool beside Physical entries; one that already names the Tool is damaged. The body below is preserved verbatim.

- **Status:** Accepted and implemented 2026-10-09; automated gates, the
  sashes' pointer, keyboard and double-click paths in a DOM test, and a Browser
  Mock check of every boundary at 1024×768, 1600×900 and 400×270 pass; a
  native WKWebView click-through of the sashes and of the 400×270 window is
  the owner's
- **Date:** 2026-10-09
- **Supersedes in part:** ADR-0033's 10–90 percent Split ratio bound
  (decision 5); ADR-0034's default placement of the active-Tab Outline in the
  Secondary Sidebar; ADR-0046's finite 200–420px side-docked Panel bounds;
  ADR-0173's schema 1 document (decisions 1 and 2) and its default of
  Properties under the Outline (decision 8)
- **Amends:** ADR-0031's 1080×700 minimum window, which its acceptance matrix
  names; ADR-0037's "Sidebar-like bounds" for a side-docked Panel, which now
  mean Code-OSS's Side Bar minimum and no fixed ceiling
- **Preserves:** ADR-0034/0035's pure Tool Dock layout interface, which still
  owns every placement and size rule; ADR-0046's 35px Editor restore strip and
  its explicit Maximize; ADR-0173's storage discipline, last-writer-wins rule
  and refusal to touch a newer document; ADR-0121/0126's Command Center
  centred on the window; ADR-0119's Editor Windows, which still keep no
  layout of their own
- **Relates to:** ADR-0031, ADR-0037, ADR-0097, ADR-0119, ADR-0173

## Context

On 2026-10-09 the owner asked for the Outline on the left and for every size
in the window to be freely draggable, with Code-OSS 1.139.1 as the reference.
The Workbench stopped short almost everywhere. The Outline and Properties
stacked in the Secondary Side Bar split its height evenly with no sash between
them. Each Side Bar, and a Panel docked beside the Editor, stopped at 420px,
and every sash stopped once the Editor reached 520px. An Editor Split stayed
between 10 and 90 percent whatever its width. The Preview metadata rail
stopped at 420px and the Plan's Phase Pair between 32 and 68 percent. The
Settings window could only be maximized or restored. The Workspace window
could not be made smaller than 1080×700, nor an Editor Window than 720×500.

Code-OSS draws these boundaries with one widget. A sash is a 4px track that
highlights after the pointer rests 300ms, keeps the resize cursor over the
whole document while dragged, and shows the one direction left at the end of
its travel. A Part has a minimum and no maximum — 170px Side Bars, a 77px
Panel, a 220×70 Editor (`DEFAULT_EDITOR_MIN_DIMENSIONS`) — and a Side Bar or
Panel dragged below half its minimum snaps closed; a hidden Part keeps its
sash at its edge, so it can be dragged out again. Panes stacked in a Side Bar
share it through `SplitView`: a sash moves the panes on either side nearest
first, carrying on past one that reaches its 22px header and 120px body; a
double-click shares the two nearest expanded panes equally, and the sizes are
kept per view. Its modal editor resizes from every edge and corner and moves
by its header. A window's minimum is 400×270 (`WindowMinimumSize`), and the
Outline stands under the Explorer.

## Decision

1. **The Outline under the Explorer.** The default layout stacks the Explorer
   and the Outline in the Primary Side Bar and leaves Properties alone in the
   Secondary Side Bar; the Panel keeps Preview, Physical entries and Run
   Result. Reset Layout returns there. An Editor Window, which has no
   Explorer, shows the Outline alone in its Primary Side Bar when its owner's
   layout puts it there. Clicking the selected Explorer item in the Activity
   rail closes the Side Bar it stands in, as Code-OSS's does, rather than
   folding the Explorer away under the Outline.
2. **A sash between stacked Views.** Wherever an expanded View stands on each
   side, a pane sash separates two Views of a Side Bar. It moves the Views on
   either side nearest first: an expanded View shrinks to its 28px header and
   a 120px body, then the drag carries on into the next; a collapsed View
   keeps its header; a Side Bar too short to give every expanded View that
   minimum lets each shrink to its header instead. A double-click shares the
   nearest expanded Views on either side equally; arrow keys move it 12px and
   Home or End as far as it goes. The heights a drag leaves are remembered per
   View (`viewSizes`) and read as each View's share of its Side Bar, so the
   Views scale together when the Side Bar does; a View nobody sized takes a
   default share and keeps its share wherever it is moved.
3. **Regions with a floor and no ceiling.** A Side Bar, and a Panel docked
   beside the Editor, has Code-OSS's 170px minimum; a bottom Panel 77px. A
   requested size may be any finite size above that. Projection keeps the
   Editor at 220×70 — a bottom Panel may still be dragged down to the 35px
   restore strip — and narrower windows shrink and then suppress Regions in
   the existing order. A Region's sash runs from its minimum to the size that
   leaves the Editor its minimum. Dragged below half its minimum, a Region
   closes, and dragged back over that line in the same drag it opens again. A
   closed Side Bar or bottom Panel keeps a pointer-only sash in the gap it
   opens from — beside a standalone Activity rail, in the window's trailing
   gutter, or above the Status Bar — and dragging it out opens the Region at
   the size the pointer asks for. A double-click returns a Region to its
   default size.
4. **Editor Splits measured in pixels.** A Split's divider stops only where a
   side would leave its Editor Groups less than 220px across or 90px high
   (Prisena's 54px Tab band with a little of its page), counted through every
   nested Split at the share that Split keeps; anywhere between, the share is
   kept to a hundredth. A side the window already squeezed below its minimum
   may still grow. A double-click shares the Split evenly.
5. **Inner rails and the Settings window.** The Preview and Physical entries
   metadata rail grows until the rows beside it keep 180px, and the Phase Pair
   splitter until each Artifact keeps 240px; a double-click resets either. The
   Settings window resizes from every edge and corner down to Code-OSS's
   modal 400×300 and up to the area below the title bar, moves by its header
   within that area, settling back into the centre within 20px of it, and
   returns to its default on a double-clicked edge; its size and place last
   for the process, as Code-OSS keeps a modal editor's.
6. **One sash behaviour.** Every sash follows the pointer on the window from
   where the drag began, keeps its resize cursor over the whole document and
   selects nothing until release, highlights after 300ms of hover and at once
   while dragged or focused, and shows the one direction left at the end of
   its travel.
7. **Windows down to 400×270.** Workspace windows and Editor Windows take
   Code-OSS's 400×270 minimum, and the page no longer holds a wider minimum of
   its own. Below 600px the title bar keeps the Command Center's search glyph
   only, and below 460px the history arrows step aside, so the three columns
   stay centred on the window; the Status Bar clips rather than running items
   into each other.
8. **Workbench State Document schema 2.** The remembered layout gains
   `viewSizes`, at most one size per View within 1..16384px. A schema 1
   document is read as schema 2 with no sizes, keeping its placements and
   choices, and the next write replaces it as schema 2. The build before this
   decision reads a schema 2 document as newer and leaves it untouched, as
   ADR-0173 requires.

## Consequences

Nothing in the Workbench stops a drag for a reason other than the Editor's own
minimum or the minimum of what is being dragged. The new rules stay in
`src/workbenchLayout` — the stack's drag (`resizeWorkbenchViewStack`), its
reset (`equalizeWorkbenchViewStack`), a Region's range
(`workbenchRegionDragBounds`) and snap line (`workbenchRegionSnapSize`) — and
`src/workbench/layoutTree` for Splits (`splitRatioBounds`), so the React
adapters only measure and dispatch. The layout keeps no pixel position of a
sash: Side Bar Views keep shares, Splits keep a ratio, and both follow the
window.

A narrow window now shows narrow Tools. At 400×270 the Side Bars yield to the
Editor and a bottom Panel may leave it only its restore strip; the reader can
drag either. Remembered layouts written by ADR-0173 still restore, since every
size they hold is within the new bounds. A remembered schema 2 layout opened by
the previous build is ignored there, and that build writes no layout over it.

## Alternatives considered

- **Keep the Outline on the right and only add the sash.** Rejected: the owner
  asked for the left, and Code-OSS keeps its Outline under its Explorer —
  where ADR-0031 first put it.
- **Remember stacked heights per Region as one array, or as fractions.**
  Rejected: a View's own size follows it when it moves, needs no reshuffling
  when Views are reordered or hidden by the active Tab, and is what Code-OSS
  keeps per view.
- **Add `viewSizes` to schema 1 as an optional field.** Rejected: the strict
  schema 1 reader would discard the whole document as damaged instead of
  leaving a newer one untouched.
- **Keep a 520px Editor minimum for narrow windows and a smaller one for
  drags.** Rejected: projection would undo the drag on the next frame.
- **Code-OSS's flexible title-bar sections.** Rejected: they let the Command
  Center drift off the window's centre, under the Quick Access widget that
  stays centred (ADR-0121, ADR-0126); folding the centre keeps it there.
- **Corner sashes where a Side Bar's and the Panel's sashes meet, and an edge
  sash for a closed side-docked Panel.** Deferred: the first is a convenience
  over two separate drags; the second would share its edge with a Side Bar's.

## Revisit when

A Tool needs more than its share's floor to be usable; Region layouts become
remembered per Root or per Editor Window; or the reader needs corner sashes.
