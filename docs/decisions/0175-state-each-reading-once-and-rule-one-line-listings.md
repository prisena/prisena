# ADR-0175: State each reading once, and draw every listing one line a row between column rules

> [!WARNING]
> **Partly superseded by [ADR-0177](0177-open-every-layer-page-with-figures-a-picture-then-details.md) on 2026-10-11:** decision 1's Row Groups listing states figures of its own again — how its Row Groups are sized, none of them the Overview's wholes — and every layer page opens with its figures and one picture before its details. The Arrow page keeps decision 1. The body below is preserved verbatim.

- **Status:** Accepted and implemented 2026-10-09; the Rust and Bun gates and a
  Browser Mock pass over every page and Tool in light and dark pass; a native
  WKWebView click-through is the owner's
- **Date:** 2026-10-09
- **Decision owners:** Repository owner, who chose the column rules, the
  one-line rows and the split columns among presented alternatives
- **Supersedes in part:**
  - ADR-0156, decision 1: a listing's "no row or column rules" (a hairline now
    runs between its columns) and the figure that always draws a caption (a
    caption now states only what its label and number do not);
  - ADR-0156, decision 4: compound rows. A table draws one reading per cell,
    and the Document contract no longer carries column groups;
  - ADR-0158, decision 2: the subject line's "where it sits" (the file's path
    and the Revision drill, the trail below the file), the Session's state at
    rest, the sentence a page without properties adds, and the Location pointer
    a page keeps;
  - ADR-0158, decision 4: the shared provenance said once on the subject line,
    where it is the decoder's own default;
  - ADR-0109: R2(a), the hash as a drill on the identity line (the Outline
    leaf and the breadcrumb remain the ways in); R3's source path as the
    page's address; R5's four accounts, of which the page keeps what only it
    states.
- **Preserves:** ADR-0075's account grammar and honesty law; ADR-0076/0077's
  depth order; ADR-0157's coverage that is stated only where it falls short;
  ADR-0158's Properties Tool, its balanced list and its placement rules;
  ADR-0160's detail read; ADR-0109's Revision root and its Outline leaf;
  ADR-0029's ambient status bar.
- **Relates to:** ADR-0029, ADR-0052, ADR-0087, ADR-0173, ADR-0174

## Context

On 2026-10-09, with the Properties Tool now docked alone on the right
(ADR-0174), the owner found the pages cluttered: much of what they say is
explanation, the same facts recur, and tables are hard to read. They asked for
the explanations to go, for repeated content — the file's path first among
it — to be stated once across every page, for table columns to be told apart,
and for a long value no longer to stretch its row.

A pass over every page and Tool in the Browser Mock found:

- **Repetition.** On the landing page the file's name was drawn seven times:
  the Command Center, the Tab, the breadcrumb, the subject bar, the Properties
  subject line, its Source facts' `Name` and the status bar, which also
  restated its size and modification time. The Properties subject line drew
  the path and the Revision that its Source facts state again, and below the
  file the breadcrumb's trail. The Source Revision page drew the path as its
  address and again under Inputs, beside the Properties Tool's. The Preview and
  Physical entries rails repeated the trail, the Revision and, as a "Window",
  the Pager's own range. The Row Groups listing opened with the Overview's four
  figures, the Arrow page with the Run Summary's, and the Schema page restated
  the file's stored bytes. A Row Group page was titled "Row Group" over "Row
  Group #0". Every Column Chunk and Page page drew a Location the breadcrumb
  already states.
- **Explanation.** Figures carried captions that restate their labels
  ("declared logical rows", "physical leaves", "25 fully drained output
  rows"). Empty and ready states, the Query page, the Revision page ("What the
  Revision guards", the digest's recipe), the Page page's flow and byte sample,
  the Physical entries' ordinals, the Plan's evidence bar, the Arrow page and
  the Explorer, generator and Connections side bars each explained themselves
  in prose. Every Open repeated one caveat paragraph whatever the file, and
  the Open account echoed the Settings it was admitted under.
- **Tables.** Listings drew no rule between columns (ADR-0156), so a number set
  against its end edge ran into the words starting the next column ("1
  2025-01-01T00:00:00Z"). Compound cells doubled every row's height to hold a
  second line of quieter readings ("of 4.54 KiB 2.10×", "500 rows"), which
  made the columns harder still to follow.
- **Long content.** Fact values and rail readings wrapped and grew their rows,
  an identifier deliberately so; other values ended in an ellipsis, so the
  same panel did both.

The owner chose, among presented alternatives: a thin rule between every
column, head and body; every row one line, a long value ending in an ellipsis
with its whole words on hover, and a path cut in its middle so its file's name
stays read; and the compound cells split into columns of their own.

## Decision

1. **One statement of each reading.** A reading appears once on screen, where
   it belongs:
   - The file's name is its Tab's, its breadcrumb's and its subject bar's; the
     Command Center keeps it as its search scope. The status bar no longer
     restates the file, its size or its modification time.
   - The Properties Tool's subject line is the subject's emblem, its kind and
     its name, then only what nothing else says — a provenance other than the
     decoder's own and a read in flight — and a remote source's access tag,
     which, being a security reading, it states even beside the landing
     page's bar. Where they leave the name no room, the tags take their own
     line under it. The path
     and the Revision are the file's Source facts, its `Name` fact is gone (the
     line names it), where a subject sits is the breadcrumb's, and the Revision
     page is reached from its Outline leaf and breadcrumb. A page without
     properties of its own shows the file's under the file's name, without a
     sentence saying so.
   - A kind that the title already says — "Row group" over "Row Group #0" — is
     not drawn above it, on the page or in the Properties Tool.
   - The Row Groups listing and the Arrow page draw no figures of their own:
     their wholes are the Overview's and the Run Summary's, and the Properties
     Tool or the card's coverage states them beside the listing. The Schema
     page draws its shape, not the file's stored bytes.
   - Column Chunk and Page pages draw no Location.
   - The Source Revision page names the Revision and states its scheme, a
     remote object's inputs and the Session that holds it. A local file's
     inputs are its Source facts, and the guard is the contract's.
   - The Preview rail states what the window's rows are — named by the page's
     own rows block, or, for a read through a link to another subject, by the
     window's scope trail cut in its middle — its columns and notes, and its
     range only where no Pager states it; the Physical entries Tool has no
     rail.
2. **No explanatory prose.** A page or Tool states readings and offers its
   actions; an action's words say what it does. What goes: figure captions
   that restate their labels; the Preview, Explorer, generator and Connections
   explanations; the Query page's subtitle; the Revision page's recipe and
   guard; the flow notes, the byte sample's note and the ordinals' explanation
   on a Page; the Plan's evidence labels at rest and its profile's subtitle;
   the Arrow page's subtitle; the Quick Look layout's "every byte accounted
   for"; a rows window's note restating its own title ("Rows are logical rows
   of this scope"); the standing caveat every Open repeated; and the Open
   account's echo of the Open budget's Settings. A reason stays wherever something is
   unavailable, partial or refused, and a caption wherever it adds a reading
   ("of 419 KiB uncompressed", "of 19 declared nodes", a share of nulls).
3. **Listings between column rules.** Every table — a page's listing, a Tool's
   Arrow window and physical entries — draws a hairline between its columns,
   head and body, and sets each cell's words 11px from it. Rows keep their
   alternating bands and no rule between them.
4. **One reading per cell.** Compound cells are withdrawn. A table's columns
   are its cells, in the order the producer lists them, each under its own
   head and sorted by its own values; the row's way in leads and stays in view
   while the table scrolls sideways. The Document contract drops
   `DocumentBlock::Table.groups` with `DocumentTableColumnGroup`,
   `DocumentTableGroupPart` and their bounds; the decoder refuses a table that
   still names groups. The Parquet adapter orders its listings as they were
   read: Row Groups by Row Group, rows, stored and decoded size, ratio, offset,
   indexes and sorting; Column Chunks by column, ordinal, types, values,
   sizes, ratio, codec, range, index and data offset; Pages by Page, kind,
   encoding, Data Page ordinal, rows, values, sizes, header and offset.
5. **One line a row.** No table row, fact or rail reading grows to hold its
   value. A value too long for its line ends in an ellipsis, its whole words
   are its tooltip, and a selection copies all of it, since only the drawing
   is cut. A path gives way in its middle: its directories shrink to an
   ellipsis while its last segment keeps its whole width, giving way at its
   own end only when it alone is wider than the line. This reverses the
   earlier rule that an identifier wraps rather than truncates.

## Consequences

- The Document wire schemas and the generated TypeScript lose the column
  groups; `bun run wire:write` regenerates them and the Browser Mock is
  re-recorded. A Document that still names groups is refused by the
  decoders, as any undeclared field is.
- The Parquet adapter drops its restating rows and blocks (`Name`, Location,
  the Row Groups listing's figures, the Schema page's stored bytes, the Open
  account's policy echo, the standing caveat) and its restating captions;
  only shortfall caveats remain (no Bloom filter declared, external Column
  Chunk files, a remote Overview without its arena). The CSV adapter drops
  its `Name` fact.
- `docs/PLUGINS.md`, `docs/ARCHITECTURE.md`, `docs/agents/inspection-contracts.md`
  and `CONTEXT.md` describe the presentation; ADR-0156, ADR-0158 and ADR-0109
  gain status prefaces linking here, their bodies verbatim.
- Tables are wider where groups were narrow, so more of them scroll sideways;
  their leading column stays in view.

## Rejected alternatives

- **Rules on the head only, with wider gaps.** Lighter, but a right-aligned
  number and the left-aligned words after it can still read as one.
- **Alternating column fills.** Distinct, but laid over the rows' bands the
  table reads as a checkerboard.
- **Up to two lines, then an ellipsis.** Rows would vary between one and two
  lines, which is the unevenness the owner asked to end.
- **One line, a click expands the row.** A second state per row for what a
  hover and a copy already give.
- **Keeping compound cells, the second line moved to a tooltip.** The
  narrowest table, but the second readings would no longer be seen at a
  glance.
- **A two-level head, each group's label over its columns.** The columns'
  own labels already name them; a second header row costs height in every
  listing and complicates the sticky, frozen and resizable head.

## Revisit conditions

- A listing's columns cannot be read without the group they belong to.
- Values that differ only in a part an ellipsis hides are routinely compared
  in one column.
- The native WKWebView draws the hairlines, the ellipses or the middle-cut
  path differently from Chromium.
