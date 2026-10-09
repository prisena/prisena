# ADR-0156: Draw Inspection Documents as a spec sheet, with a File tool, compound rows and the file's layout

> [!WARNING]
> **Partly superseded by [ADR-0175](0175-state-each-reading-once-and-rule-one-line-listings.md) on 2026-10-09:** decision 1's listings draw a hairline between their columns, head and body, every row one line; a figure draws a caption only where it adds a reading. Decision 4's compound rows are withdrawn: a table draws one reading per cell, and the Document contract no longer carries column groups. The body below is preserved verbatim.

> [!WARNING]
> **Partly superseded by [ADR-0157](0157-state-coverage-only-where-it-falls-short.md) on 2026-09-30:** decision 1's "mandatory coverage chip" is drawn only where the coverage falls short of the whole, and the Structure overview draws no provenance chip. The body below is preserved verbatim.

> [!WARNING]
> **Partly superseded by [ADR-0158](0158-state-the-routed-subjects-properties-in-a-balanced-list.md) on 2026-09-30:** decision 2's File tool becomes the Properties tool (view id `properties`), and decision 3's "File details" read becomes "Properties". The tool states the routed page's subject: `DocumentBlockTool` `file` becomes `properties`, which any page's facts, badges and caveats may name. Its groups are one list balanced across columns, drawn as listings in their level's colour, instead of ADR-0108's Panel form. The change lands in stages tracked by [#544](https://github.com/prisena/prisena/issues/544). The body below is preserved verbatim.

- **Status:** Accepted on 2026-09-29 by the repository owner after six rounds
  of throwaway prototypes. Execution is staged in five pull requests tracked
  by [#525](https://github.com/prisena/prisena/issues/525); each lands its
  part with its checks and documentation, and the documents describe what is
  implemented at each step.
- **Date:** 2026-09-29
- **Decision owners:** Repository owner
- **Decision evidence:** the prototypes and their brief,
  `prototypes/file-view-final/README.md`, on the throwaway branch
  [`archive/file-view-prototypes-20260929`](https://github.com/prisena/prisena/tree/archive/file-view-prototypes-20260929),
  never merged. They are evidence and a reference for behaviour, not a
  source to port from.
- **Supersedes in part:**
  - ADR-0075: the card grid (auto-fill tracks sized for a two-column facts
    card, the four-row floor, the stretched rows, the tiled claims band and
    the provenance footer closing each card). Its grammar stays.
  - ADR-0108: what the Evidence Tool View states (the active Tab's Source,
    Session, the routed page's `evidence` blocks and the Latest successful
    Run). Its Panel form stays and becomes the File Tool View's.
  - ADR-0087: the metadata lineage ribbon. The picture, its axes, its two
    detail states and the even share stay.
  - The fixed Tool View set of ADR-0034, ADR-0035 and ADR-0040: the Evidence
    Tool View becomes the File Tool View. The placement rules are unchanged.
- **Unchanged:**
  - ADR-0076 (depth order) and ADR-0077 (the deepest account's whole window).
  - ADR-0109 (the Source Revision route).
  - ADR-0153 (plugin state slots).
  - ADR-0155 decision 5 (one Document renderer).

## Context

On 2026-09-29 the owner found the File view cluttered. The clutter came from
four layers that repeated one another, not from their styling:

- a metric strip of tiles;
- the Quick Look card;
- a grid of fact cards;
- the Evidence Tool, which restated the page's fact cards one pane below.

Several things added to it:

- **Frames and lines.** Each card had its own frame, top border and footer
  rule, and the controls were boxes. Close parallel lines ran down every
  page.
- **Crowded tables.** A 726px editor showed tables of up to 14 columns, some
  holding long logical type labels.

Six throwaway rounds restyled the production renderer over the Browser Mock
recordings. The owner chose, in order:

1. **Structure.** Keep the page model. The file's own facts move to a Tool
   in the bottom Panel that lays itself out by its width, so docked in a side
   bar it reads like an Inspector.
2. **Density.** The spec sheet: an account is one line.
3. **Tables.** Compound rows, where related fields share a two-line cell.
4. **Colour.** Level-tinted bands instead of rules, and chips tinted rather
   than outlined.
5. **Lines.** One rule between sections, with bands inside them.
6. **Figures, reads, name and layout.** Figures behind their level's edge;
   the page's reads as links in at most two rows, including the Workbench's
   Query and File details; a new name for the Quick Look; and the file's
   real layout in place of the lineage ribbon.

The ribbon was wrong, not merely busy:

- **Wrong chain.** It chained Footer → Column index → Offset index → Bloom
  filters. In Parquet the 8-byte tail (the footer's length, then `PAR1`)
  locates the footer. The footer lists the Row Groups, and each Row Group
  its Column Chunks. Each Column Chunk locates its own pages, bloom filter,
  column index entry and offset index entry.
- **False zeros.** Its "0 B" for the column index and the bloom filters
  meant "not retained", although the footer declares both lengths.

The demo fixture's footer declares every one of its 346,300 bytes, and its
bloom filters are 26% of the file.

Two names were also wrong:

- **"Quick Look"** is the macOS Finder's content preview, which this picture
  is not.
- **"Overview"** was considered as a replacement, but the Command Center
  already names the landing route that.

## Decision

1. **The spec sheet.** Every Account Grid page is one column of sections:
   File, Run, Revision, Generate and the Open progress.
   - **Spec lines.** A `facts` or `fields` account is one spec line: its head
     (icon, title, coverage chip), its facts flowing as name–value pairs, then
     its provenance chip. A 2px edge in the account's level tone runs down it.
     The line stacks, head and provenance over the facts, when the page is
     too narrow to give its facts a line of several pairs.
   - **Wide sections.** A picture, listing, byte sample, raw block or pointer
     takes the width under a slim head, with its provenance after it.
   - **Rules and bands.** One rule opens each section, including each run of
     spec lines. Lines alternate a faint band. A listing is drawn in its
     level's colour: a tinted head and alternating bands keyed by row index,
     with no row or column rules.
   - **Chips.** Chips are tinted, not outlined, and the Quick Look's controls
     lose their frames.
   - **Figures.** The claims band becomes figures. Each is its label under its
     level's icon, its number at figure size and its caption, behind a 2px
     edge in the level's colour. A figure that opens a page is underlined in
     that colour.
   - **Reads.** A page's reads are links in the colour of what they read,
     behind the same edge, in at most two rows that fill down and then to the
     right. The reads are the Worker's page actions and, from decision 3, the
     Workbench's. A pointer's read and a rows account's read are the same
     link.
   - **What stays from ADR-0075.** One account per block, a mandatory coverage
     chip and a provenance on evidence, the depth order, the honesty law, the
     boundary account and the exempt Query and Plan surfaces.
   - **Where presentation is recorded.** Presentation below this level is
     owned by `docs/PLUGINS.md` ("How the Workbench presents a Document") and
     `CHANGELOG.md`, as the record policy requires, not by this record.
2. **The File tool.**
   - **Placement.** `DocumentBlockTool`'s `evidence` is replaced by `file`: a
     landing-page block drawn only by the File Tool View. `keyValues` blocks
     default to `none`.
   - **The Tool View.** The File Tool View replaces the Evidence Tool View in
     the fixed set (view id `file`, in the bottom Panel by default). It states
     the target's identity line (name, path, the Revision drill,
     remote-access tags, state) and then the landing page's `file` blocks in
     ADR-0108's Panel form. The Session and Latest successful Run groups are
     not carried over: the Structural Breadcrumb states the route, and a Run
     is its own Tab.
   - **The landing page.** It opens with a subject bar (the file's name, the
     page's kind, remote-access tags) instead of the Target header.
   - **The Parquet adapter.** It marks Source, Format, Storage, Encoding and
     indexes, Open account and the Open Attempt's caveats `file`. The landing
     page drops its rows pointer, because its subject bar's Preview data reads
     the same rows.
3. **The Workbench's reads.** After a page's own reads, the Workbench offers
   two of its own:
   - **Query.** Offered when the build includes Query and the producer's Query
     Function is requestable. It navigates the Tab to `{ root: "query" }`.
   - **File details.** It reveals the File Tool View through the Tool Dock's
     `view.reveal` and never places it.

   The reads run Preview data, Query, File details, then Introspect.
4. **Compound rows.** A `table` block may declare column groups that partition
   its columns.
   - **A group.** It has a head label, its primary column and further columns,
     each with optional words before and after it. The table draws a group as
     one two-line cell at a fixed row height and sorts it by its primary
     column.
   - **Without groups.** A table that declares none keeps one column per cell.
   - **The Parquet adapter.** It declares groups for Row Groups, Column Chunks,
     Physical Pages, Storage across Row Groups and the payload layout.
5. **The file's layout.** The target's Quick Look account carries `layout` in
   place of `ribbon`. The layout is the file's regions in byte order:
   - **A region.** Each has a kind (magic, pages, bloom filters, column index,
     offset index, footer, tail, undeclared), its first byte, its end, its Row
     Group and how many structures it holds.
   - **Derivation.** It comes from the retained footer with zero source I/O,
     and it is bounded: a longer run of Row Groups folds into ranges.
   - **Undeclared and unknown bytes.** Bytes no declaration covers are an
     `undeclared` region. A bloom filter declared without a length is placed
     at its offset with its length stated as unknown, never measured.
   - **The drawing.** The card draws the file to scale, then its references
     as a tree: tail → footer → Row Groups → Column Chunks → pages, bloom
     filters, column index and offset index.
6. **The name.** The Quick Look card is titled "Structure overview". "Quick
   Look" remains the name of the account in code and in the records.

## Consequences

- **Step 1** lands the spec sheet and this record. The Account Grid's visual
  contract tests move from the card grid to the spec sheet: one column, the
  line's areas, section rules and bands.
- **Step 2** changes a wire contract (`DocumentBlockTool`), the Parquet and
  CSV adapters and the fixed Tool View set, and re-records the Browser Mock.
- **Step 3** is frontend only. The Workbench hands the page a way to reveal a
  Tool View without passing it the Dock's state.
- **Steps 4 and 5** each change a wire contract (`DocumentTableColumn` groups
  and `QuickLookAccount.layout`). Each runs `bun run wire:write`, adds the
  adapter derivation with its tests and re-records the Browser Mock.
- **Earlier records.** ADR-0075, ADR-0087 and ADR-0108 gain status prefaces
  that link here. Their bodies stay verbatim.
- **Evidence Tool references.** The glossary, `docs/agents/inspection-contracts.md`
  and the plugin guide describe the File Tool View from step 2 on.

## Rejected alternatives

- **Round one, structure.** Three options were rejected in favour of keeping
  the page model:
  - a persistent layout canvas with a node drawer and an Inspector;
  - a Quick Look strip pinned above the page, which ADR-0087 had already
    rejected once;
  - a byte-order structure master.
- **Round two, density.** Tight cards and ADR-0108's Panel form drawn on the
  page. Both were denser, but still framed every account.
- **Round three, tables.** A quiet table with every column, and an essentials
  table with a column chooser. They either overflowed the editor or hid
  fields, where compound cells hold them in its width.
- **Round four, colour.** A level-toned stored-size bar and the Quick Look's
  heat ramp in table cells.
- **Round six, lineage.** The references as one path line, or as a banded
  ledger instead of a tree.
- **Names.** "Panorama", which the owner found too fancy, and "Overview",
  which collides with the landing route's name.

## Revisit conditions

- **WebKit.** The native WKWebView draws the spec sheet differently from
  Chromium. The sheet relies on container queries, `:has()` and
  `:nth-child(… of …)`.
- **Tables.** A table can no longer be read as compound rows in the minimum
  window.
- **The file's layout.** A format's file layout needs region kinds or
  references this layout cannot state.
- **The File tool.** Its facts need to vary with the routed page.
