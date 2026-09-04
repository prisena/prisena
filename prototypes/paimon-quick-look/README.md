# Quick look — throwaway prototype

> **PROTOTYPE / BROWSER MOCK / THROWAWAY.** Every value is static in-memory
> design evidence. This route calls no Tauri command, native adapter, local
> file, remote source, DataFusion engine, or mutation API.

Question tested: what should a table's **quick look (速览)** be — one picture
that shows the whole table's structure *and* where its load sits, with load
carried by colour — so a reader knows in one glance where the data is, how
skewed it is, how fragmented it is, and what metadata holds it together?

**Round one** compared four pictures on the Paimon Overview page. **The owner
chose C, the icicle** (see [EVALUATION.md](EVALUATION.md)). **Round two** grew
it to the three demands that came with the choice: very large tables, a more
dynamic red-to-green colour, and all four table formats. **Round three** extends
the same picture to the four single-file formats, so one grammar now covers
every target kind Prisena opens. **Round four** (variant E) makes the picture
interlock with the layered pages themselves — the picture is the page's
address — demonstrated on Parquet; the owner chose the **Page card**
placement. **Round five** takes the heat matrix (variant B) to every target
kind, to see whether the form holds beyond Paimon. **Round six:** the owner
chose the matrix to *replace* the icicle as the quick look; it got round
one's metadata lineage ribbon back above it (generalised to every format)
and the ability to open a folded range. **Round seven** put the matrix on every linked layer page (variant E) with the
owner's per-layer axes and a row cap that loads once per layer. A and D stay
reachable as the record of what was compared; they are Paimon-only and
frozen; C stays as the record.

This is UI prototype sub-shape A: the quick look renders as the **Quick look
account** on the Overview page, inside the production Workbench frame
(`AppChrome`, `WorkbenchDockHost`, `StatusBar`) and the production Account Grid
(`AccountGridPage`, `TargetHeader`, claims band, `AccountCard`, `AccountFacts`,
`AccountBoundary`). Only the Explorer, Outline and tab strip are static mocks.

Run exactly one command from the repository root:

```bash
bun run prototype:paimon-quick-look
```

Open:

```text
http://127.0.0.1:1420/paimon-quick-look-prototype.html?variant=B
```

Use the floating switcher or Left/Right Arrow keys outside controls:

- `?variant=C` — **Icicle.** Replaced by B as the quick look (round six);
  kept as the record and as variant E's picture. The **Family** switch in the mock
  banner picks *Table formats* (Paimon `orders`, Iceberg `events`, Delta
  `transactions`, Hudi `trips`) or *File formats* (`orders.parquet`,
  `orders.orc`, `events.avro`, `orders_export.csv`); tabs switch between the
  four of the active family. The **Size** switch picks *Fixture* (test-data
  sized), *Production* or *Huge*.
- `?variant=E` — **Linked layers.** Every target; the picture and the layer
  pages share one address, carried in `?path=`. Each layer page draws its
  subject's matrix (the Page card the owner chose): the table page as in B;
  beneath it, **Parquet crosses column chunk × page ordinal, every other
  format crosses the subject's children × a role of the leaves** — Paimon
  bucket × level, Hudi file group × base / log / previous slice, ORC column ×
  stream kind, Iceberg and Delta partition × data / delete or DV. When the
  children are themselves leaves the row is the subject itself (a bucket × its
  levels, a column chunk × its pages, a slice × base or log); a leaf page has
  no matrix and says so. Click a row head or a native cell and its page opens;
  hover lights the same node in the Outline and in the page's ledger.
- `?variant=B` — **Heat matrix · selected as the quick look.** The same
  family, format and size chrome as C. Round one's **metadata lineage
  ribbon** sits above the grid: one chip per head (snapshot, schema, manifest
  list, checkpoint group, timeline…), its members as small chips that lead
  with their own reading ("29 entries", "v512", "deltacommit") and carry a
  bar of their bytes against the largest member of the same head; memberless
  heads that follow each other are joined with an arrow. Two axes
  whose product cells carry bytes: native where
  the format has two crossing layers (Paimon partition × bucket, Parquet row
  group × column, ORC stripe × column — a cell is a node the icicle also
  draws), *classified* where it has one (Iceberg and Delta partition × size
  band, Hudi partition × file role, Avro block range × size band — a reading
  of each leaf, not a structure the format wrote, set in italic with a caveat),
  none for CSV. Past 96 rows or 48 columns, consecutive heads fold into
  ranges; a range head is dotted-underlined and opens on click, with a
  breadcrumb back to every row.
- `?variant=A` — Treemap, `?variant=D` — Heat ledger: round one, Paimon
  only, kept as the record.

## What the icicle does now

- **Layers are the format's own.** The gutter reads each row's kind off the
  nodes. Table formats: Paimon `Partition › Bucket › Data file`; Iceberg
  `Partition › Data / delete file`; Delta `Partition › Data file` (deletion
  vectors as marks); Hudi `Partition › File group › File slice › File` (base or
  log). File formats: Parquet `Row group › Column chunk › Page` (dictionary and
  data pages); ORC `Stripe › Column › Stream` (index and data sections); Avro
  `Data block`, two layers deep and no more; CSV, none at all — see below.
- **Every word is the format's own, not the table formats' borrowed.** The
  countable leaf is a Data file, a Page, a Stream or a Data block, and that word
  is what the metric control, the legend, the claim and the breadcrumb all say.
  A record is a "physical record" for a table format, a "row" for Parquet, ORC
  and CSV, an "object" for Avro.
- **A layer that declares no reading keeps the zero.** An ORC Stream states
  bytes and never a record count, so colouring ORC by records draws the Column
  and Stream rows as surface, with a line saying whose reading it is. A Parquet
  Row Group's bytes ARE its column chunks' bytes, but its rows are not their
  values — every chunk holds the same rows — so the row count is declared, not
  summed. Summing it would have multiplied the file's rows by its column count.
- **CSV draws nothing, and says why.** It declares no block, page, index or
  footer, so there is nothing for a picture to divide; rows and columns exist
  but neither has a byte extent, and width here is always bytes. The Quick look
  card therefore states `notApplicable` with the reason and renders no body —
  which, under ADR-0076's depth ordering, sorts it to the foot of the page
  behind the Read contract. That is the grammar working, not a gap.
- **Width is bytes, always.** Each row is the row above split by bytes; the
  stack is containment. Colour is the chosen load — bytes, physical records or
  data files — each row against its own largest member.
- **Scale.** Rows with more than 96 members fold consecutive siblings into
  hatched *ranges* (`12 × partition`), count-based so a zoom path survives a
  resize. Nodes narrower than 1.5px are not drawn and not descended into.
  Click any node with children to zoom; the breadcrumb zooms back. The huge
  Hudi table is ~157k nodes and draws a few hundred.
- **Colour is continuous** (OKLab interpolation, 48-step lookup) and the
  palette is a control: `Heat · green → red` (default, with its colour-blind
  caveat under the legend), `Safe · blue → yellow` (viridis-like, one lightness
  ramp), `Mono · teal` (round one's validated ramp). Dark theme has its own
  stops per palette. Zero load draws as surface, never as the low end. Text on
  a fill takes its ink from the fill's luminance.
- **Scope** switches whether colour normalises inside the zoom (default, so
  the buckets of one partition re-read against each other) or across the whole
  table (round one's global matrix scale).
- **Metadata is a facet** with its own scale in every format: heads are equal
  width (structure, not size), members split their head by bytes and are
  coloured by bytes among all members. Paimon: snapshot, schema, manifest lists
  and manifests, index manifest. Iceberg: `v*.metadata.json`, the manifest
  list, data and delete manifests. Delta: `_last_checkpoint`, checkpoints,
  JSON commits. Hudi: `hoodie.properties`, the active timeline, the metadata
  table.
- **Hover/focus reading** on every mark, a **pinned selection strip** with the
  account the mark would drill into (inert here), and a **table twin** of the
  zoomed node's members so no value is reachable by colour alone.

The card is declared `bodyKind="facts"` and `wide`, so it leads the page under
ADR-0076's depth ordering; whether a picture is a `facts` reading is one of the
questions left for the owner.

## Height: the row cap

A matrix of 90 partitions is taller than a page. Both B and E draw the first
**24 rows** and then one strip — "Show all 90 partitions · 66 more" — that
loads the rest once. The margins and the column totals already count every
row, so the cap hides rows, never readings. Whether a layer has been loaded
is the **tab's** state, keyed by target and layer: it survives every move
within the tab (open a partition, come back, the rows are still there) and
dies when the tab closes. Folded ranges (past 96 rows) sit above the cap:
a huge table folds first, then caps.

## Does the matrix hold for every format? (variant B)

The question round five answers. A matrix needs two axes whose product cells
carry bytes, and formats fall into three kinds:

| Format | Rows | Columns | Axes | A cell is |
| --- | --- | --- | --- | --- |
| Paimon | partition | bucket | both layers | one bucket coordinate (a node) |
| Parquet | row group | column | both layers | one column chunk (a node) |
| ORC | stripe | column | both layers | one column of one stripe (a node) |
| Iceberg | partition | size band + "delete files" | column classified | the partition's data files in that band |
| Delta | partition | size band | column classified | the partition's files in that band |
| Hudi | partition | file role: base / log / previous slice | column classified | the partition's files in that role |
| Avro | block range | size band | both classified | the blocks of that range in that band |
| CSV | — | — | none | nothing; the card says why |

The native three are the form at its best: the cell is a real node, so hover,
selection and (in production) the drill all land on something the Outline
addresses. The classified four are honest histograms — useful (Delta's
small-file problem is the left columns filling up; Hudi's compaction debt is
the log column outweighing base) but a reading, not an address, and the view
says so. Avro is a histogram on both axes. CSV has no axis at all.

## How the linked variant (E) interlocks

One route, four projections, one hover (round four's rules, unchanged by the
change of picture):

- **Route.** A path of node ids from the file down to the page's subject
  (`?path=pq:3/pq:3:17` is row group 3 › `payload`). Range bins are view
  state, never addresses: a range has no page, so opening one expands it in
  place and only the real ancestors on the way become the route.
- **The picture.** The subject's matrix, its rows the subject's children (or
  the subject itself when they are leaves) and its columns the layer's axis.
  Click a row head to go down, a native cell to go to the node it is, a crumb
  to go up. Round four's icicle with rails is kept in `LinkedIcicle.tsx` as
  the record of the first form.
- **The page.** Identity band for the file; `AccountSubjectBar` for anything
  deeper, as production does. Claims for the subject (rows, bytes, its
  children, where it sits), one facts card of its readings, and one
  *collection* card listing its children — the same nodes the picture's next
  row draws — each row a drill. The collection is the page's deepest account
  and sits last (ADR-0077).
- **The Outline.** A live tree of the same nodes, expanded along the route,
  the route lit. It stays the address owner (ADR-0074); the picture is another
  projection of the address, not a second owner.
- **The hover.** One id the host owns. Picture, Outline and ledger each set it
  and each ring the node that matches, so pointing at anything shows where it
  is everywhere else.

## What to look at

1. **Huge tables.** Switch every format to *Huge*. The first screen is one row
   of ranges; zoom twice and the files appear. Is that enough for a glance, or
   does the top level need a summary row?
2. **Heat versus Safe.** Flip the palette on the same table. Heat reads faster
   for full colour vision; Safe is the one that survives colour-blindness.
   Which ships as the default?
3. **Skew and fragmentation per format.** Paimon's hot bucket b5 and backfill
   day; Iceberg's recent days of many small files with delete files beside
   them; Delta's un-optimised recent partitions; Hudi's slices with pending
   logs; Parquet's one fat `payload` column owning every row group; ORC's index
   streams against its data streams. Each should be visible before reading a
   number.
6. **The two degenerate shapes.** Avro is two layers and CSV is none. Does the
   picture still earn its place at those depths, or should a shallow target
   fall back to the ledger?
7. **Card or strip.** Settled: *Page card* (owner, 2026-09-02); the strip
   switch is gone, the code is the record.
10. **The row cap.** Open Delta in variant E: 24 partitions and the strip.
    Load the rest, open a partition, come back — still loaded. Is 24 the right
    number, and should the strip also offer a "top N by bytes" instead of
    "the first N in order"?
11. **The one-row pages.** A bucket, a column chunk, a slice, an Iceberg or
    Delta partition each draw one row × their roles. Is one row a picture, or
    should such a page show only its ledger?
9. **Matrix per format.** In variant B, walk the eight tabs. Where the axes
   are italic the columns are a classification: is that reading still worth a
   glance, or does the classified matrix add nothing the icicle's row did not?
8. **Rails at scale.** Switch variant E to *Huge* (64 row groups × 240
   columns). The column-chunk rail folds into ranges; open one and only the
   real row group becomes the address.
4. **Scope.** Zoom into one partition with `Scope: zoomed`, then switch to
   `Whole table`. The first answers "which bucket is hot here", the second
   "is this partition hot at all".
5. **Dark theme.** Use the Appearance menu; every palette has its own dark
   stops and should not read as a dimmed copy of light.

Owner question deadline: settle the round-two questions before a production
Quick look account is specified for the Overview pages (Paimon first, then
Iceberg, Delta and Hudi under ADR-0082 parity).

Archive condition: after the decisions are recorded in `EVALUATION.md`, retain
this only as throwaway branch/history evidence; do not evolve it beside
production.

The route is absent from `src/`, the production `index.html`, and Vite's
production input. `bun run build` neither reaches nor packages it. Its explicit
development-only switcher is also gated by `import.meta.env.DEV`. Type-check it
on demand with `bun run typecheck:prototypes`.
