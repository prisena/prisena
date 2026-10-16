# ADR-0158: State the routed subject's properties in a Properties tool, as one balanced list

> [!NOTE]
> **Extended to Run Tabs by
> [ADR-0182](0182-read-a-runs-evidence-on-its-page-and-retire-the-run-result-tool.md).**
> On a Run Tab the Properties Tool View states the Run: the facts its page does
> not state, the same on every view and never following a selection.
> Implementation pending.

> [!WARNING]
> **Partly superseded by [ADR-0175](0175-state-each-reading-once-and-rule-one-line-listings.md) on 2026-10-09:** decision 2's subject line is the subject's emblem, kind and name, then only a remote source's access tag, a provenance other than the decoder's own and a read in flight; the path and the Revision are the file's Source facts, where the subject sits is the breadcrumb's, a page without properties of its own shows the file's without saying so, and no page keeps a Location pointer. Decision 4's shared provenance is not stated where it is the decoder's own default. The body below is preserved verbatim.

> [!WARNING]
> **Partly superseded by [ADR-0160](0160-read-a-pages-detail-when-it-opens.md) on 2026-09-30:** the Parquet adapter has no Introspect page. A physical Page's detail read completes its own page, whose properties include the Page Detail's facts, and the Page keeps no Page detail pointer. The change lands in two stages. The body below is preserved verbatim.

- **Status:** Accepted on 2026-09-30 by the repository owner after a throwaway
  prototype of four layouts and a second round on the chosen one. Execution
  is staged in three pull requests tracked by
  [#544](https://github.com/prisena/prisena/issues/544); each lands its part
  with its checks and documentation, and the documents describe what is
  implemented at each step.
- **Date:** 2026-09-30
- **Decision owners:** Repository owner
- **Decision evidence:** the prototype ran on the real Workbench over the
  Browser Mock recordings. At the owner's choice it was not committed; #544
  records the brief, the layouts compared and the choice.
- **Supersedes in part:**
  - ADR-0156, decision 2 (the File tool): the `file` placement that only the
    landing page's blocks may name, the File Tool View with view id `file`,
    and its identity line over the landing page's blocks in ADR-0108's Panel
    form. Decision 3's "File details" read is renamed.
  - ADR-0108: the Panel form that ADR-0156 kept, in which every group sat
    side by side under its own head with its coverage and provenance chips.
- **Unchanged:**
  - ADR-0156 decisions 1, 4, 5 and 6, as ADR-0157 refines them.
  - The fixed Tool View set's placement rules (ADR-0034, ADR-0035,
    ADR-0040). The Properties Tool View takes the File Tool View's place.
  - ADR-0109 (the Source Revision route), ADR-0153 (plugin state slots) and
    ADR-0155 decision 5 (one Document renderer).

## Context

On 2026-09-30 the owner asked for two changes to the File tool in the bottom
Panel.

- **What it states.** It always stated the file's facts, whatever page the
  Tab showed. A reader on a Row Group page wanted the Row Group's facts at
  hand, and likewise a Column Chunk's, a Page's or a schema field's.
  ADR-0156 had named this as its revisit condition: "Its facts need to vary
  with the routed page."
- **Uneven heights.** Its groups sat side by side in an auto-fit grid. For
  the demo file they were 6, 3, 3, 4, 12 and 1 rows tall (78–274 px), so the
  groups ended at different heights and the grid left holes.

A throwaway prototype on the real Workbench compared four layouts:

- lines on tab stops shared across the panel;
- one list balanced across columns;
- a rail of groups beside the one chosen;
- today's groups, each exactly the panel's height and scrolling on its own.

The owner chose the balanced list. In a second round they asked for it to
follow the page's design language and to tell kinds of facts apart by
colour. Reviewing the first implementation, they asked for a clear gap
between groups: stacked edge to edge, the groups of a column read as one long
table.

The owner's first word for the tool was "Details". It collides with the
Parquet adapter's "Page detail", the title and crumb of the Introspect page.
"Properties" collides with nothing in the catalog and is the plain word other
software uses.

## Decision

1. **The name.** The File Tool View becomes the Properties Tool View.
   - It has view id `properties` and its own Workbench mark,
     `workbench.properties`, drawn from the pinned Codicon `info`. It sits
     in the bottom Panel by default.
   - The page read "File details" becomes "Properties". It reveals the Tool
     through the Tool Dock's `view.reveal` and never places it.
2. **What it states: the subject of the routed page.**
   - **Placement.** `DocumentBlockTool`'s `file` becomes `properties`: a block
     the Properties Tool View states instead of its page.
     - Any page's `keyValues`, `badges` and `warnings` blocks may name it; no
       other kind may.
     - `keyValues` blocks still default to their page (`none`).
   - **The adapters.** A page's own facts about its subject are
     `properties`. For Parquet:
     - the landing page: the file's, as before;
     - a Row Group: its structure, physical layout and auxiliary structures;
     - a Column Chunk: its identity and encoding, statistics and indexes, and
       physical layout;
     - a physical Page: its identity, physical layout, row evidence and
       inline preview;
     - its Introspect page: the Page's identity and levels, header and
       stored payload;
     - a schema field: its declaration and storage summary.

     Figures, flows, listings, pictures, byte samples, rows and pointers
     (Location, Page detail) stay on the page.
   - **The subject line.** The Tool names the routed page's subject on one
     line:
     - its level's emblem, its kind and its name;
     - then where it sits. On the landing page that is the file's path and
       the Revision drill. Below it, it is the trail down to the subject,
       each crumb a way there where the Session knows the page;
     - then remote-access tags and the Session's state.
   - **Pages without properties.** A route whose page states no properties of
     its own (Schema, Row Groups, Revision, Query) shows the file's and says
     so. While the routed page is still being read, the Tool says so rather
     than showing another level's properties.
   - **The page.** A page no longer draws its `properties` blocks. A page left
     with nothing of its own says that its properties are in the Properties
     Tool. How such a page should look is a later question.
3. **The balanced list.**
   - **One list.** The groups are one list, read down and then across. It
     is balanced over as many columns as fit, so the columns end within a row
     or two of one another.
   - **Separate groups.** Each group is its own listing: a head, then its
     facts, one row each. A gap sets it apart from the group above it in its
     column.
   - **Breaks.** A group breaks across columns only where it must, and then
     under a "continued" head. A head never ends a column, and a short group
     never breaks.
   - **Colour.** Each group is drawn as a listing in its level's colour. Its
     head is tinted in that colour, with its words in it. Its rows alternate
     lighter bands of the same colour, as a page listing's rows do. There are
     no rules.
   - **Shares.** A share of a declared whole is a small gauge in the group's
     colour, set before its reading. The share stays in words for assistive
     technology.
   - **Caveats.** They are notes under the list, not facts.
   - **Side bars.** Docked in a side bar, the list is one column and reads
     like an Inspector.
4. **Provenance once.**
   - Every group's provenance stays on screen. A provenance that every group
     shares is stated once, on the subject line. Where groups differ, each
     states its own on its head.
   - Coverage follows ADR-0157.

## Consequences

- **The three steps.**
  - **Step 1** lands the name, the mark and this record. The Tool still
    states the landing page's `file` blocks.
  - **Step 2** lands the subject line and the balanced list. It is frontend
    only.
  - **Step 3** changes a wire contract (`DocumentBlockTool`), the Parquet and
    CSV adapters, the page renderer and the Tool, and re-records the Browser
    Mock.
- **Earlier records.** ADR-0156 and ADR-0108 gain status prefaces that link
  here. Their bodies stay verbatim.
- **Where presentation is recorded.** Below this level, presentation is owned
  by `docs/PLUGINS.md` ("How the Workbench presents a Document") and
  `CHANGELOG.md`.
- **Pages left with pointers.** Once their facts move, a physical Page's page
  keeps its pointers and its rows, and a dictionary Page's keeps only its
  pointers.

## Rejected alternatives

- **Lines on shared tab stops.** Each group's right edge was ragged, like
  text, and a long group wrapped.
- **A rail of groups.** It showed one group at a time and hid the rest.
- **Even columns.** Today's groups, each the panel's height and scrolling on
  its own. This was the minimal fix, but it made a panel of separate scroll
  boxes.
- **Stating the facts on the page and in the Tool.** ADR-0156 settled that no
  layer repeats another.
- **Groups edge to edge on one row grid.** The first implementation set every
  head and fact on one grid of rows shared by all the columns, so that the
  bands ran straight across the panel. Without a gap, a column's groups read
  as one long table.
- **Names.** "Details" collides with "Page detail". "Info" is free, but less
  plain for a list of facts.

## Revisit conditions

- A subject has so many properties that the panel's height no longer shows
  enough of them.
- A format's subject needs properties that are not facts, badges or caveats.
- The native WKWebView draws the list's grid differently from Chromium.
- Pages left with only pointers are designed.
