# Quick-look prototype evaluation

## Round one — which picture?

Four pictures of the same Paimon table on the Overview page, one filter row,
one validated ramp: A Treemap, B Heat matrix, C Icicle, D Heat ledger.

**Owner selection (2026-09-02): Variant C — Icicle**, with three demands that
came with the choice: it has to survive very large tables, the colour should be
more dynamic (a red-to-green heat reading was named), and it has to serve all
four table formats, not Paimon alone.

Why C fits: it is the one picture that shows *depth of structure* and *where
the bytes sit* on the same marks — a Hudi file slice is visibly under a file
group under a partition, and a Paimon L0 shard is visibly a sliver of its
bucket — and its zoom is the flame-graph move every engineer already knows.
A treemap shows size without depth; a matrix needs a two-key hierarchy
(partition × bucket) that only Paimon has; a ledger is a table.

Borrow from the losers:

- **From A (Treemap):** nothing structural. Area-by-bytes is already what the
  icicle's width does, one row at a time.
- **From B (Heat matrix):** the *global* scale. The matrix's whole point was one
  scale for every cell; the icicle keeps it as the `Scope: whole table` switch
  beside the zoom-following default.
- **From D (Heat ledger):** the table twin. Every icicle folds open "as a
  table" underneath itself, so no value is reachable by colour alone.

## Round two — the three demands

**Scale.** Rows with more than 96 members fold consecutive siblings into
ranges (count-based, like the Outline's range nodes, so a zoom path does not
change with the pane's width); nodes narrower than 1.5px are not drawn and not
descended into; a click on any node with children zooms and the breadcrumb
zooms back. The huge Hudi table (365 partitions, ~36k file groups, ~157k
nodes) draws a few hundred DOM nodes and stays responsive; its generation is
the only visible cost (a few hundred milliseconds, once).

**Colour.** Continuous OKLab-interpolated palettes replace the six steps.
`Heat · green → red` is the default, as asked; the legend states the caveat —
red and green collapse under deuteranopia and protanopia — and every node keeps
its size text, so the reading is never colour-alone. `Safe · blue → yellow`
(viridis-like, one lightness ramp) and `Mono · teal` (round one's validated
ramp) sit beside it. Colour follows the zoom by default (`Scope: zoomed`), so
inside one partition the buckets re-read against each other.

**Formats.** One tree type, four generators, each in its own layer vocabulary
read off the nodes into the gutter: Paimon partition › bucket › data file;
Iceberg partition › data or delete file; Delta partition › data file with
deletion-vector marks; Hudi partition › file group › file slice › base or log
file. Metadata stays a facet with its own scale in every format: manifest
lists and manifests, `_delta_log` commits and checkpoints, the Hudi timeline
and metadata table.

## Round three — the single-file formats

The same picture, extended to every target kind Prisena opens. Parquet, ORC and
Avro each have a real byte-level containment, so each is drawn in its own
vocabulary rather than translated into the table formats': Parquet `Row group ›
Column chunk › Page`, ORC `Stripe › Column › Stream`, Avro `Data block`.

Three things the extension forced, each of which is a rule the production
version should keep:

- **Not every layer declares every reading.** An ORC Stream states bytes and no
  record count; the picture draws that row as surface and says whose reading it
  is, rather than inventing a number for it. This is the same honesty rule the
  coverage vocabulary already applies to collections, applied to a magnitude.
- **Rolling up is a per-format decision, not a default.** A Parquet Row Group's
  bytes ARE the sum of its column chunks', but its rows are not the sum of their
  values — every chunk in the group holds the same rows. Summing would have
  multiplied the file's row count by its column count. `branch(..., declare)`
  makes the exception explicit at the one place that knows.
- **The format's own words travel with the tree.** The countable leaf and the
  word for a record are declared by the model and used by the metric control,
  the legend, the claim and the breadcrumb, so "Data files" never leaks onto a
  Parquet page.

**CSV is the interesting case.** It declares no physical substructure at all —
no block, page, index or footer — so there is nothing for a picture to divide.
Rows and columns exist but neither has a byte extent, and width here is always
bytes. The Quick look card states `notApplicable` with that reason and renders
no body, which under ADR-0076 sorts it to the foot of the page behind the Read
Contract. The grammar degrades to a sentence without a special case, which is
the strongest evidence so far that it is the right grammar.

## Round four — the picture as the page's address (variant E)

The owner kept the heat palette and asked for the UX to interlock with the
layered information. Variant E answers with one rule: **the picture and the
layer pages share one route.** The page's subject is the picture's focus; the
picture's ancestors are rails of their siblings with the current one lit;
every click on a node is a route change; every hover is one id the host owns
and three surfaces ring. Demonstrated on Parquet (file › row group › column
chunk › page), built for any target.

What it settled:

- **Ownership does not move.** The Outline remains the address owner
  (ADR-0074) and the Tab remains the route owner; the picture, the breadcrumb
  and the ledger are projections of one address. This is the same shape the
  breadcrumb already has, extended to a picture.
- **Rails read against the whole file; rows read against the scope.** A rail
  answers "where am I in the file", so its colour must not change with the
  zoom; the rows below answer "what does this page hold", so they follow the
  scope switch. Two normalisations on one picture, each stated.
- **Ranges are not addresses.** Opening a folded range expands it in place;
  only real ancestors become the route. A range has no page to open.
- **The page's ledger is the picture's next row.** Same nodes, same ids, one
  hover; the collection card is the page's deepest account and sits last.

Two placements are offered because they are genuinely different objects: a
card is an account with a coverage chip and scrolls with the page; a strip is
chrome that never leaves. Which one ships is the owner's call, and it is the
same question ADR-0075's Plan-pane exemption answered for a projection that is
not an account.

## Round five — the matrix for every format (variant B), and a decision

**Placement: Page card** (owner selection, 2026-09-02). The linked picture is
an account on every layer page, with its coverage chip, and scrolls with the
page. The navigation strip stays behind the switch as the record of the
alternative and needs no ADR-0075 exemption.

The owner then asked whether the heat matrix — round one's variant B, the
picture the owner had liked second — holds for every format. It does in three
grades, and the grade is a property of the format, not of the view:

- **Native (Paimon, Parquet, ORC).** Two crossing layers exist, so a cell IS
  a node — a bucket coordinate, a column chunk, a column of a stripe — and
  everything the icicle can do with a node (hover, pin, drill) the matrix can
  do with a cell. This is the form at its best, and for Parquet it is the
  classic reading every Parquet tool draws.
- **Classified (Iceberg, Delta, Hudi).** One crossing layer exists. The second
  axis is a classification of the leaves — size bands, file roles — which is a
  reading of each file, not a structure the format wrote. Honest and useful
  (small-file problems, compaction debt) but a cell is not an address, so
  there is nothing for a drill to land on beyond the row.
- **Histogram (Avro) and none (CSV).** Avro's rows and columns are both
  classifications of the same blocks; CSV has no axis, and the card says so.

Rules that carry: the spec declares `rowsNative` / `columnsNative` and a note
in the format's own words; classified heads are set in italic and the note
is a caveat; past 96 rows or 48 columns the heads fold into ranges, like the
icicle's rows;
cells keep the corner flag for deletion vectors, delete files and slices
pending clean. The old Paimon-only matrix is retired, not deleted.

## Round six — the matrix replaces the icicle

**Owner selection (2026-09-02): the heat matrix replaces the icicle as the
quick look.** Two things came with the choice:

- **Round one's ribbon comes back.** The owner remembered the design that
  sat above the original matrix: the metadata lineage as chips — snapshot →
  schema, then each manifest list with its manifests, every chip leading with
  its own reading and carrying a bar of its bytes. `MetadataRibbon` is that
  ribbon generalised to every format (a head is a snapshot, a manifest list,
  a checkpoint group, a timeline; a member is a manifest, a commit, an
  instant, an index page), folded to twelve chips per head so a log of
  thousands of commits stays one line. Its heads and members join the
  picture's hover map. The icicle keeps its own equal-width facet
  (`MetadataFacet`) as its record.
- **Folded ranges open.** A huge table folds its rows and columns into ranges;
  the matrix now opens a range on click — the same source laid out over the
  range's members — with a breadcrumb back. Opening is view state, not a
  selection and not an address, exactly as the icicle's range zoom was.

What this means for variant E: the linkage rules (one route; hover lights
every projection; the page's ledger is the picture's next layer) are
picture-agnostic and carry over, but the linked picture on a layer page
becomes the matrix of that layer — for Parquet, the file page is row group ×
column, a row group page is column chunk × page ordinal, and a column chunk
page has one row. Choosing those per-layer axes for each format is the next
design step; E keeps the icicle until then, as the record of the linkage.

## Round seven — the matrix on every layer page, held to a height

Owner's rules (2026-09-02): **Parquet crosses column chunk × page ordinal;
every other format crosses children × role for now; the matrix is held to a
row cap, the rest loads on a click, and once loaded a layer stays loaded
until the tab closes.**

What the rules became:

- **One axis rule beneath the table.** `matrixSourceFor(table, subject,
  depth)`: at depth 0 the table's own axes; beneath it the subject's children
  as rows and the format's *role* of its leaves as columns — Parquet page
  position (native: a cell IS a page), ORC stream kind (native: a cell IS a
  stream), Paimon LSM level, Hudi base / log / previous slice, Iceberg data /
  delete, Delta data / with-DV (all classified, and said so). When the
  children are leaves the row is the subject itself, so a bucket × its levels
  and a column chunk × its pages are one-row matrices rather than diagonals.
  A leaf page has no matrix; its card says `notApplicable` with the reason.
- **The cap is a height rule, not a coverage rule.** 24 rows drawn, then one
  strip that loads the rest once. Margins and column totals count every row
  before the reader asks, so nothing about the table is hidden — only rows of
  the picture. Folding (96 rows into ranges) happens first; the cap applies
  to what folding left.
- **Loaded is the tab's memory.** Keyed by target, size and layer, kept by the
  host for the tab's life: come back to a layer and it is as you left it;
  close the tab and it is gone. It is deliberately not the picture's own state
  and not the route, so neither a re-render nor a navigation can lose it.
- **E on every target.** With the matrix as the picture the linked pages no
  longer need Parquet's depth to be interesting, so E opens all eight
  targets; a target change resets the route to its root.

This assessment is based only on browser presentation. It is not native,
source, query, decoder, or remote acceptance evidence.

## Open for the owner

1. **Heat or Safe as the shipped default?** Heat is the requested reading and
   the more legible one for people with full colour vision; Safe is the one
   that survives colour-blindness and print. Shipping Heat means shipping the
   caveat with it.
2. **Is the top-level view of a huge table enough?** At 1,095 partitions the
   first screen is one row of ranges; everything below needs a zoom. The
   alternative is a summary row per drawn parent ("120 × data file"), which
   says fragmentation but not load.
3. **Is a picture a `facts` reading?** The card is declared `bodyKind="facts"`
   and `wide` so it leads the page under ADR-0076; a new body kind would be a
   grammar change.
5. ~~Card or strip for the linked picture?~~ **Settled: Page card.**
6. ~~Matrix beside the icicle, or instead of it?~~ **Settled: instead, for
   every format** (the classified four as honest histograms, CSV as none).
7. ~~Per-layer axes for the linked pages.~~ **Settled: Parquet column chunk ×
   page ordinal; the rest children × role** (round seven).
8. **The cap's number and order.** 24 rows in file order. Should a heavy
   table lead with its heaviest rows instead, and is 24 right?
9. **One-row layers.** A bucket, a column chunk, a slice and an Iceberg or
   Delta partition each draw one row × their roles. Picture, or ledger only?
4. **Do Avro and CSV earn a quick look at all?** Avro is two layers deep and
   CSV is none. The picture is honest at both depths, but a two-row icicle may
   be worth less than the ledger it folds open, and CSV's card is a sentence.
   Shipping the account for every format keeps the page grammar uniform;
   shipping it only where there is depth keeps the page shorter.

## Closed against production (2026-09-03)

The picture landed in production as the Quick Look Account (ADR-0087,
`docs/QUICK_LOOK_LANDING_PLAN.md`). What the landing settled of the list
above, and what it did not:

1. **Heat, with its caveat.** The owner kept the green→red ramp (round four,
   "不需要调整"); production ships it as theme tokens with the colour-blindness
   caveat, the size text on every cell and the table twin. No Safe palette was
   landed; that stays a possible follow-up, not an open decision.
2. **Huge tables fold, then cap.** Native count-based folding (96 rows, 48
   columns) into ranges that open in place, then the 24-row cap with a
   load-once strip whose loaded-ness is the Tab's; margins and totals always
   count every row. The "summary row per parent" alternative was not taken.
3. **A picture is its own body kind.** `picture` joined the grammar at depth 1
   with `facts`; a page admits one and places it first. A card whose account
   settled `notApplicable` declares `none` and sorts with the footnotes.
4. **Every format ships the account.** Avro draws block ranges × size bands
   (classified, with the note); CSV is a one-line `notApplicable` footnote.
   Uniform page grammar won over shorter pages.
8. **Still open for the owner:** the cap's number (24) and order (file order);
   production shipped both as prototyped.
9. **One-row layers draw a picture.** A Parquet Column Chunk, a Paimon bucket
   and an ORC column each draw one row × their positions, kinds or levels.

Where production departed from the prototype: every head's readings are the
null-preserving sums of its cells (the prototype rolled readings up per
format); the metadata ribbon belongs to the target only (the strict decoder
refuses one beneath it); a Paimon data file opens through the existing reveal
rather than a hand-built route; Iceberg, Delta and Hudi draw target pictures
only, with no per-partition subject or drill (plan §9); ORC cells declare no
rows and say so. The prototype itself is decision evidence: nothing in it was
ported.

This assessment is based only on browser presentation. It is not native,
source, query, decoder, or remote acceptance evidence.
