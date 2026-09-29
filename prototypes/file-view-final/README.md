# File view — final candidate and implementation brief

> **PROTOTYPE / BROWSER MOCK / THROWAWAY.** No Tauri command, native
> adapter, source or engine is called. The page replays the Browser Mock's
> recorded Worker replies through the production decoders and draws them with
> the production Document renderer, Quick Look, Outline styling and Tool Dock,
> restyled and recomposed by the prototype. Verified in the in-app Chromium
> browser only, in light and dark mode; not in the Tauri WKWebView.

Run from the repository root (or open the page on any running dev server):

```bash
bun run prototype:file-view-final
```

`http://127.0.0.1:1420/file-view-final-prototype.html` shows one design and
no switcher. The rounds that led here stay runnable
for reference: `prototype:file-view-layout`, `-density`, `-tables` and
`-color`.

## What the owner settled (2026-09-29)

1. **Structure** (round one): keep today's page model. Tool View placement
   is the reader's, since every view is draggable. The file's basic facts
   move to a **File** tool in the bottom Panel; dragged to a side bar it reads
   like an Inspector, so it lays itself out by its own width.
2. **Density** (round two): the **Spec sheet**. Each account is one line —
   its title and coverage on the left, its facts flowing across the width,
   its provenance at the end. The Overview does not list the Row Groups.
3. **Tables** (round three): **Compound rows** — related fields share one
   two-line cell, so a table holds its fields in the editor's width.
4. **Colour and lines** (round four): tables in the listed level's colour as
   a tinted head and alternating row **bands**; the metric strip as one line
   of **readings** instead of tiles; chips tinted instead of outlined; the
   Quick Look's controls and ribbon without frames.
5. **Sections** (round five): **one rule between sections, bands inside
   them.** A rule separates the readings from the Quick Look, the Quick Look
   from the run of spec lines, and each table or pointer from what precedes
   it; inside a run of spec lines or a table, rows alternate a faint band.
6. **Figures, reads and the file's layout** (round six): readings as
   figures behind their level's edge; the page's reads as Preview data,
   Query, File details and Introspect in at most two rows; the Quick Look
   titled **Structure overview**, drawing the file's layout to scale with its
   references as a tree; no rows pointer for the file's own rows on the
   landing page.

## Round six (2026-09-29)

**First pass, settled.** The owner asked for bigger readings (they read
thin), the Preview data read in the readings' own style rather than as a
framed button, a new name for the Quick Look (something that says "the whole
view"), and a redesign of the metadata lineage ribbon. Of three treatments
the owner chose **tone edges** for the figures and reads:

- **Figures.** Each reading is its label (with its level's icon), its number
  at 22px and its caption, behind a 2px edge in its level's colour
  (ADR-0108's Panel form), in columns that share the band's width; a caption
  wraps rather than hide a ratio. A figure that opens a page keeps round
  four's underline, in its level's colour.
- **Reads.** Preview data (and Introspect on a Page) is an unframed link in
  the colour of what it reads, behind the same edge. The Preview pointer's
  *Read into Preview* is the same link, and the columns it lists are tinted
  rather than outlined.
- **The name.** The Quick Look is titled **Structure overview**: on macOS,
  Quick Look is the Finder's content preview, which this picture is not.
  The first pass tried *Panorama*, which the owner found too fancy, then
  *Overview*, which collides with the landing page's own name: the Command
  Center labels the landing route "Overview" (`nav.overview`).

**Second pass, settled on B: a lineage that states the real structure.** The ribbon
drew `Footer → Column index → Offset index → Bloom filters` as a chain, which
is not the structure, and its "0 B" for the column index and the bloom
filters meant "not read" although the footer declares both lengths
(`quick_look.rs` never retains them). In Parquet the file's 8-byte tail (the
footer's length, then `PAR1`) locates the footer; the footer lists the row
groups; each row group lists its column chunks; and each column chunk
locates its own pages (`ColumnMetaData.dictionary_page_offset`,
`data_page_offset`), bloom filter (`bloom_filter_offset`, `_length`), column
index entry and offset index entry (`ColumnChunk.column_index_offset`,
`offset_index_offset`, and their lengths). Read from the fixture's own
footer, every one of its 346,300 bytes is declared:

```text
PAR1 4 B │ RG0 pages 16,978 │ RG0 bloom filters 7,625 │ RG1 … │ RG11 bloom filters │
Column index 16,944 (180 entries) │ Offset index 8,640 (180 entries) │ Footer 25,968 │ length + PAR1 8 B
```

The bloom filters (180 filters, 89.4 KiB, 26% of the file) sit after each
row group's pages: parquet-rs writes them there by default
(`BloomFilterPosition::AfterRowGroup`). The prototype reads this layout from
`fixture-layout.json`, a stand-in for a Worker projection, dumped once from
the fixture's footer by a throwaway example (not kept); `fileLayout.ts`
derives the regions as the Worker would.

Every variant draws the file to scale in byte order, each region in the
colour of the level it belongs to (a row group's pages in the row group's, a
column chunk's bloom filter in the column chunk's, the page index in the
page's, the footer in the file's), inside the picture above its controls.
Hovering a region names its bytes, its length and the field that locates it;
hovering a row group's run points the Tab at its page, so the matrix and the
Outline light it, and a pointer from either lights the run here; a row
group's pages open its page. The variants differ in how they state the
references:

| Variant | The references |
| --- | --- |
| A · Byte map and path | One line, as a reader follows it: tail → footer → row groups → column chunks → the four structures each chunk locates, with their totals |
| **B · Byte map and tree** (chosen) | The same references as a tree: the chain, then a branch per structure with its bytes and its share of the file as a bar |
| C · Byte map and ledger | One banded compound line per structure: what it holds, where it sits, its bytes and share, and the footer field that locates it |

The chosen tree keeps the column chunks and their four branches as one unit,
so a narrow pane wraps them together rather than hang the branches off the
wrong node. A and C were removed from the prototype once B was chosen.

**Third pass, settled.** The landing page draws no *Logical rows of the file*
pointer: its subject bar's Preview data reads the same rows. (Pages below the
file keep their rows pointer for now; the owner named only the landing
page.) The page's reads are, in order, **Preview data**, **Query**, **File
details** and **Introspect** where a physical Page offers it, laid out in at
most two rows that fill down and then to the right, each behind the edge of
what it reads: the first column reads data, the second the file and its
pages. Preview data and Introspect are the Worker's page actions; Query and
File details are the Workbench's and appear on every page with a subject
bar. Every file Tab has a Query page (the `{ root: "query" }` route, a
single-file read-only SQL query), which the prototype does not have, so its
Query is inert. File details shows the File tool wherever the reader docked
it, through the Tool Dock's `view.reveal`, opening a hidden Panel; Preview
data likewise shows the Preview tool.

```text
Preview data │ File details
Query        │ Introspect      (a physical Page that holds rows)
```

## The page, top to bottom

- Tab strip and structural crumbs, as today.
- Subject bar: kind eyebrow, name, and the page's reads as links in the
  colour of what they read, each behind its edge, in at most two rows:
  Preview data, Query, File details, then Introspect where a physical Page
  offers it.
- Figures (pages that state a metric strip): label, number at figure size,
  caption, behind a 2px edge in the level's colour, in aligned columns; a
  number that opens a page is underlined in its level's colour. No rule
  between the subject bar and the figures.
- Rule. The Structure overview (today's Quick Look): on the landing page,
  the file's layout to scale and its references as a tree, then its
  unframed controls and matrix.
- Rule. The run of spec lines, banded.
- Rule. Each table: its title and coverage, a head band in the level's
  colour, two-line compound rows with the identity in that colour, bands
  instead of row rules, sort by any head.
- Rule. Pointers to the Preview and Physical entries Tools (none for the
  file's own rows on the landing page).
- The File tool in the bottom Panel: the file's identity line, then Source,
  Format, Storage, Encoding and indexes, Open account and the Open's caveats
  in ADR-0108's Panel form, one to four columns by width.

## What production needs

The prototype proves presentation only. Landing it touches contracts, so it
needs the owner's go-ahead and, per `AGENTS.md`, superseding records where an
accepted decision changes.

1. **Page presentation (stylesheets and the Document renderer).** The Spec
   sheet line, readings, section rule and bands, tinted chips and unframed
   Quick Look chrome are CSS over today's markup in `account-grid.css`,
   `panels.css`, `quick-look.css` and `document.css`, plus moving the
   provenance chip to the line's end. It replaces ADR-0075's card grid, its
   four-row floor, its provenance footer and its tiled claims band while
   keeping coverage, provenance and depth order, so it needs a record that
   supersedes those clauses of ADR-0075; `docs/PLUGINS.md` ("How the Workbench
   presents a Document") and `CHANGELOG.md` follow.
2. **The File tool.** Today a block's `tool` is `evidence`, `preview`,
   `physical` or `none`, and `evidence` blocks are drawn on the page *and*
   restated by the Evidence Tool. The File tool needs blocks drawn **only**
   there: a new block placement (for example `tool: "file"`) in
   `prisena-model`, `bun run wire:write`, the Parquet adapter marking Source,
   Format, Storage, Encoding and indexes, Open account and the Open caveats,
   and a File Tool View in the Evidence View's slot. It supersedes ADR-0108's
   Evidence presentation and touches the fixed Tool View set (ADR-0034,
   ADR-0040).
3. **Compound tables.** `DocumentTableColumn` needs a grouping the plugin
   declares (which columns share a cell, primary or second line, the words
   around a value), the Parquet adapter declares it for Row Groups, Column
   Chunks, Physical Pages, Storage across Row Groups and the payload layout,
   and a compound table view renders it — virtualised at a fixed two-line row
   height, since a table may hold 4,096 rows. A table that declares no groups
   keeps one field per cell. The banding reads the column `tone` the Worker
   already states.

Suggested order: (1) as a presentation pull request, then (2), then (3), each
with its record, wire regeneration where the model changes, Rust and
frontend checks, a Browser Mock pass in light and dark mode and at the
minimum window, and a native smoke of the Document path.

4. **Round six.** The figures and the reads' two-row grid are CSS over
   today's markup. The name is the catalog's `quickLook.title` ("Structure
   overview"), plus the product name in `README.md`, `docs/PRODUCT_MAP.md`
   and `docs/PLUGINS.md` if the concept is renamed too; ADR-0087's body
   stays as written, and `CHANGELOG.md` records the copy change. The landing
   page's rows pointer is one line in `parquet_document.rs` (the Overview's
   `preview_rows`), with its test. Query and File details are Workbench
   actions drawn after the Worker's page actions: Query where the Tab's
   target can be queried (`BUILD_QUERY` and a requestable Query callability,
   as the navigation already checks), navigating to the Tab's Query page;
   File details dispatching `view.reveal` for the File Tool View through the
   pure Tool Dock interface (ADR-0034), never by placing it itself. The file
   layout is a contract change: the target's Quick Look account (or a
   retained projection of its own) carries the layout in place of `ribbon`,
   as regions in byte order (kind, first byte, end, the row group it belongs
   to, how many structures it holds) derived from the retained footer with
   zero source I/O; bytes no declaration covers are an `undeclared` region, a
   bloom filter declared without a length is a region of unknown length
   rather than a size, and the list is bounded (runs past a cap fold, as the
   picture's axes do). That is a `prisena-model` type, `bun run wire:write`,
   the Parquet adapter's derivation with its tests, and `QuickLookCard`
   drawing the layout where `QuickLookRibbon` was (the prototype portals it,
   and Query, into the page by DOM lookup, which production would not). It
   supersedes ADR-0087's ribbon, so it needs a record.

Not decided yet: the Schema page's tree-table, the Quick Look card's own
internal density, the File tool's icon (it borrows Evidence's here), whether
pages below the file drop their rows pointer as the landing page did, and
whether a Row Group's own page draws its layout too (its column chunks and
their bloom filters in byte order).

**Archive condition:** once implementation starts, move all five prototype
directories to a throwaway branch and remove them, their HTML entries,
`prototype:*` scripts, `prototypes/harness/`, `prototypes/PrototypeSwitcher.tsx`
and `tsconfig.prototypes.json` from `main`.
