# ADR-0087: Adopt the Quick Look Account and the picture body kind

> [!WARNING]
> **Partly superseded by [ADR-0156](0156-draw-inspection-documents-as-a-spec-sheet.md) on 2026-09-29:** the metadata lineage ribbon is replaced by the file's layout, its regions in byte order derived from the retained footer, drawn to scale with its references as a tree. The card is titled "Structure overview". The account, its axes, its detail states and the even share stay as below. The replacement lands in stages tracked by [#525](https://github.com/prisena/prisena/issues/525). The body below is preserved verbatim.

> [!WARNING]
> **Partly superseded by [ADR-0159](0159-drop-the-structure-overviews-table-twin.md) on 2026-09-30:** the table twin is no longer drawn. A reader the palette fails turns on the Numbers control, which prints every cell's value; assistive technology reads the grid's cells, which name their row, column and value. The body below is preserved verbatim.

- **Status:** Accepted 2026-09-04 (proposed 2026-09-02). The owner ran the native smoke step 14 in the Tauri app on `test-data/prisena-demo.parquet` and `test-data/paimon/partitioned_buckets` and confirmed the pictures; frontend and Rust gates were green at the landing commit `798240f`
- **Relates to:** ADR-0074 (the Outline owns addresses), ADR-0075 (Account Grid),
  ADR-0076 (evidence-depth ordering), ADR-0077 (one most-detailed account per
  page), ADR-0078 (the evidence window), ADR-0082 (table-format parity)
- **Decision evidence:** `prototypes/paimon-quick-look/EVALUATION.md`, rounds
  one to seven, archived 2026-09-04 on the throwaway branch
  `archive/paimon-quick-look` and removed from the tree. The prototype is
  evidence and a reference for behaviour; it is never a source to port from.

## Context

Every middle page states what a subject *is* and lists what it contains. None
of them shows where the subject's weight actually sits, and that is the first
question a reader has about a file or a table: which Row Groups are heavy,
which column dominates, which partition holds everything, which bucket is a
thousand small files. A reader could answer it today only by reading a listing
column by column and doing the arithmetic themselves.

Seven prototype rounds narrowed the picture and the placement. Round one chose
an icicle from four candidates; rounds two and three answered scale, colour and
format coverage; round four made the picture a projection of the Tab's route
rather than a widget with a selection of its own; round five extended the heat
matrix to every format and settled the placement as a page card; round six
replaced the icicle with the matrix and brought back round one's metadata
ribbon; round seven fixed the per-layer axes and the height rule.

Seven owner decisions came out of that and are inputs here, not open questions:

| Decision | Chosen |
| --- | --- |
| The picture | The heat matrix replaces the icicle |
| Colour | Green → red heat, continuous, with its colour-blindness caveat, per-cell size text and a table twin. Amended 2026-09-03: colour reads each node against the **even share** (the layer's declared load ÷ the member crossings that declare it) in doublings, clamped to a chosen range (2× / 4× / 8×): yellow is even, the ramp cools below it and warms above it, so an evenly spread layer draws yellow everywhere instead of red, and one colour means one skew in every picture. See "Colour against the even share" |
| Placement | A page card — an account on every layer page, scrolling with the page |
| Metadata | Round one's lineage ribbon, above the matrix on a target's own page |
| Axes beneath the target | Parquet crosses Column Chunk × page position; every other format crosses the subject's children × a role of its leaves |
| Detail | Two states per subject: `folded` (rows past 24 and columns past 48 fold into ranges) and `all` (nothing folded, bounded at 2,048 rows / 256 columns / 32,768 cells, else `notRetained` and the folded picture stands). "Load all" is the Tab's choice per subject, kept for the Tab's life. Amended 2026-09-03 from the owner's review |
| Folding | Count-based and native, only in the `folded` state; a folded head carries no identity, and a click on a folded head or cell loads the whole layer and lands on its first member |

Round seven also left one grammar question open that this record answers: the
prototype declared the card `bodyKind="facts"` and `wide` so that ADR-0076
would place it first, which worked and said the wrong thing — a matrix is not a
ledger of terms, and ADR-0077's rule about how many accounts may share a rank
cannot be reasoned about if two different readings share one name.

## Decision

### One account, projected with no source I/O

A **Quick Look Account** is one bounded projection of a Session's *already
retained* structure as two axes and their crossed cells, for one **subject** —
the target itself, or one addressed node beneath it. It is answered by
`get_quick_look_account(sessionId, fileReference?, request)`, dispatched in
`prisena-core` on the Session's target kind and implemented per format module.

It performs no stat, no open and no read. Everything a picture needs is already
retained at Open: Parquet's footer, Row Group, Column Chunk and physical Page
inventory; ORC's stripes, columns and streams; Avro's blocks; Paimon's Current
Revision partitions, bucket coordinates, data-file identities, deletion-vector
ledger and manifest lineage; Iceberg's manifest entries; Delta's log artifacts
and active files; Hudi's timeline, file groups and slices. Its provenance is
therefore always `accountDerived`, and the frontend contract lives in
`src/types.ts` with a strict decoder in `src/api/quickLookDecode.ts`.

The account knows every word it prints. Axis kind, leaf kind and record word
are keys the catalog renders, so one component draws Parquet's Row Groups × leaf
Columns and Paimon's partitions × buckets without a branch on format. A head's
`label` is verbatim evidence — a partition value, a column path, `p3` — and is
never translated.

An account states its own coverage in a four-state vocabulary: `complete` with
its leaf count; `notApplicable` with the reason a subject has no picture (a
Parquet Page has no members to cross; CSV declares no physical substructure);
`notRetained` with the axis, the attempted count and the limit, for a section
that hit its retention budget — never a silent prefix; and `unavailable` for a
projection that could not be made.

### `picture` joins the Account Grid at depth 1

`AccountBodyKind` gains `picture`: a reading drawn as a matrix rather than
listed. It sits at depth 1, tied with `facts`, because it reaches the same
distance into the evidence — both state conclusions about a whole rather than
enumerating its members — and because ADR-0076's sort is stable, a page that
authors the picture first gets it first. The card is `wide`: a matrix in a
260px track is the same waste a seven-column table is.

A page admits **exactly one** picture, enforced at the source in
`tests/account-page-composition.test.ts` for the same reason ADR-0077's rule is:
two matrices on one page are two answers to the same question, and unlike two
collections they do not even look wrong — they look like a dashboard, which is
what the Account Grid exists instead of.

The picture's body meets the card's edge, like a listing and a byte sample,
because it brings its own frame; it is deliberately outside the four-row floor
`facts` and `fields` keep, since it is `wide` and so has no neighbour to be
measured against.

### The metadata lineage ribbon

On a **target's own page only**, the account may carry a ribbon: heads with a
lead reading and a bytes bar, each with up to twelve members. A head is a
snapshot, a schema, a manifest list, a footer, a checkpoint group, a timeline;
a member is a manifest, a commit, an instant, an index entry. Consecutive
memberless heads marked `chain` are drawn joined by an arrow, which is how
`snapshot → schema` and `footer → column index → offset index` read as lineage
rather than as a row of tags.

A layer beneath the target inherits nothing. The ribbon is the target's own
lineage, so an account for a Row Group or a bucket carries none, and the
decoder rejects one that arrives anyway.

### One axes rule per layer

At the target the format's own two layers cross. Beneath it, the subject's
children are the rows and a **role of its leaves** is the columns; when the
children *are* leaves, the row is the subject itself, so a Column Chunk × its
Pages is a one-row picture rather than a diagonal. A leaf has no picture.

An axis is either **native** — a layer the format actually wrote, so a cell IS
a node with an identity — or **classified**, a reading of the leaves the account
computed. `rowsNative` and `columnsNative` say which, and the card says so on
the page: a classified axis is honest and useful, and a cell on one is not an
address.

### The two states of detail

A subject has exactly two pictures. The `folded` one is the whole layer in an
elided form: an axis longer than 24 rows or 48 columns folds into that many
ranges, and nothing is capped beneath the fold. The `all` one is the whole
layer with nothing elided on either axis; it is asked for once, by the strip
under the folded picture, and drawn in its place. Which of the two the reader
chose is Tab UI state keyed by subject key (`quickLookExpanded`), so it
survives every move within the Tab and dies with the Tab — deliberately
neither the picture's own state, which a re-render would lose, nor the route,
which a navigation would. There is no third state: a folded head or cell has no page of its own, so a
click on it is the strip's own ask — it loads the whole layer and lands on the
first member the node stood for — and the owner's rule (2026-09-03) is that a
picture is never both elided and not fully loaded.

Folding hides members of the *picture*, never readings. Margins and totals
count every member of the account before the reader asks, so the fold is a
height rule rather than a coverage rule and the coverage chip is unaffected by
it. An `all` picture the bounds cannot hold (2,048 rows, 256 columns, 32,768
cells) is refused as `notRetained` with the axis named, and the folded picture
stands with that reason on its strip. A wide `all` picture scrolls
horizontally inside the card; scrolling is not elision.

### Colour against the even share

Colour is a reading of **skew**, and the only thing it means is how a node sits
against its **even share**.

For the chosen metric, the even share is the layer's declared load divided by
the **member crossings** that declare it, where one drawn cell stands for
`(row.folded ?? 1) × (column.folded ?? 1)` crossings. A node's *expected* load
is the even share times the crossings it stands for; its colour is
`log₂(value ÷ expected)`, clamped to the range the reader picks (2× / 4× / 8×,
default 4×) and mapped so that expected sits at the yellow stop, a quarter of
the way up the ramp: below it the ramp cools to green, above it it warms
through orange to red, so three quarters of the ramp's contrast are spent on
what is heavier than its share. A head's expected load is the even share times
its own members times every member of the other axis, so a head and the cells
beneath it read on one scale. Zero load is still the empty surface rather than
the ramp's foot, an undeclared metric is still the caveat, and the margin bars
keep their max-relative lengths — a length is not a colour.

**Per member crossing, not per drawn cell.** A fold's ranges are uneven (13 and
14 Row Groups in a 320-row file). An even share per cell would draw the
14-member range warmer than the 13-member one on a file where every member
weighs exactly the same — a skew the fold invented and the reader would read as
the file's. Weighted by crossings, an evenly spread layer is yellow in both
states of detail, which is the only way `folded` and `all` can be two views of
one file rather than two claims about it.

**What the reader is told**, because a scale nobody can state is a scale nobody
can trust: the legend reads `≤ 1/4× · ramp · ≥ 4× · 1× = 2.71 MiB per Row Group
× Column` in the axes' singular words, and says `no even share` where nothing
declares one; the axes caption gains one sentence — colour reads each cell
against its even share, yellow even, green lighter, red heavier; and the tip
and the pinned strip state the node's own ratio on the metric on screen
(`Against the even share · 1.4×`), for a head and a cell alike, or that it
declares none. The ratio is composed at render out of each node's load and
crossings rather than folded into the node index, which is memoised on the
account: rebuilding thousands of nodes whenever the reader changes a control
would spend the whole hover budget on a line of text.

This is a reading of one account and costs nothing native: the share is
arithmetic over the cells the card already holds.

### Both margins read horizontally

The row totals sit beside their rows and the column totals sit beneath the grid
as a list — `label · bar · value · ratio`, one line per column head in the
axis's own order — because the two margins answer the same question about the
two axes and a reader should not have to turn their head for the second. The
column margin was a row of vertical bars under the columns until the 32px cell
floor collided their value texts into `337 MiB1.06 GiB`; as a list it sits
outside the scrolling wrapper, so it keeps the card's width while a wide matrix
scrolls, and it elides nothing of its own — at most 48 lines folded, one line
per column when the whole layer is drawn. A bar's length is the head's load
over the heaviest head's on the metric on screen, and its fill is the head's own
reading against its even share, so length says how much and colour says how
skewed; a head that sits nowhere on the ramp draws the empty surface, as a cell
does. The grand total is the list's footer as text with no bar and no ratio: it
is the whole subject rather than a column, and a bar beside the columns would
read as one longer than all of them. Each line carries the column's node key, so
the card's one delegated pointer path gives it the tip, the pin and the drill,
and the live ring lands on the grid's column head above — the node itself.

### Linkage

- **The Outline stays the address owner** (ADR-0074). The picture is a
  projection of the Tab's route, not a second navigator.
- **A head or a cell carries a typed identity, never a route.** A per-format
  frontend adapter turns an identity into a route with the builders that already
  exist. Where no page exists for a node — Iceberg, Delta and Hudi partitions
  have listing pages, not per-partition pages — the head is a head and not a
  drill.
- **One Tab-owned hover id** (`quickLookHover`). The picture sets it from a
  head or cell key; the Outline and the page's collection set it from their node
  ids; a per-format map from identity to Outline id is what lets all three ring
  the same node.
- **The detail is view state, never a route.** The `all` picture is a second
  account under its own key; only real nodes are addresses.

### Limits

| Limit | Value | Purpose |
| --- | ---: | --- |
| Quick Look folded rows / columns / cells | 24 / 48 / 1,152 | The elided form of a whole layer |
| Quick Look all rows / columns / cells | 2,048 / 256 / 32,768 | The un-elided form; beyond any bound the account is `notRetained` |
| Quick Look ribbon heads / members per head | 16 / 12 | Members beyond fold into ranges |
| Quick Look head label / ribbon lead | 128 / 64 UTF-8 bytes | Bound verbatim evidence fields |

Unknown subject kinds for the Session's format and foreign references are
rejected rather than answered.

## Consequences

- A reader gets the shape of a file or a table on the page they are already on,
  from evidence the Session already holds, with no read and no wait beyond one
  IPC round trip.
- The Account Grid's depth ladder gains a rank-sharing pair. `facts` and
  `picture` tie, so between them the page's own order decides — which is where
  editorial judgement belonged all along, and is why ADR-0076's sort was made
  stable.
- Six format modules gain a projection each, landed phase by phase. Until a
  format's phase lands, its pages simply have no picture; the contract, the
  card and the decoder are shared, so nothing about the picture is written
  twice.
- The heat palette ships with a caveat rather than a fix. Red and green collapse
  under deuteranopia and protanopia, so per-cell size text and the table twin
  are not optional decoration — they are the reading for anyone the palette
  fails, and removing either would leave a picture that says nothing to them.
- `quickLook` on every `*InspectorData` and two fields on `InspectorUiState`
  are a visible cost across eight formats' data shapes. They are one map and two
  Tab-scoped values rather than a parallel store, so a Session's accounts die
  with the Session and a Tab's posture dies with the Tab, with no lifetime
  anyone has to remember.

## Explicitly out of scope

- **Per-partition pages for Iceberg, Delta and Hudi.** They would make those
  formats' partition heads drills. A separate slice.
- **"Heaviest first" ordering of the fold.** Ranges follow file order, so the
  picture is a reading of the file rather than a leaderboard.
- **A colour-blind-safe palette as a setting.** The heat palette ships with its
  caveat, its size text and its table twin.
- **Opening one range in place.** Shipped in Phases 2–5 and withdrawn on
  2026-09-03: a picture that is both folded and partly opened is two
  reductions at once, which the owner's rule forbids; the reader gets one
  switch with two honest states instead.
- **Any source I/O for a picture.** A picture is always a projection.

## Amendment 2026-09-06

The card narrows to its own container, and its guidance moves behind one ⓘ.
Measured on a 480px card, 180px stood between the controls and the matrix, and
almost all of it was instruction rather than evidence: how to read the axes,
what the ramp is measured against, whom the palette fails, that an axis is a
classified reading, and how to pin one. Those five sentences are the same words
on every picture, so they left the flow for a popover on the card header's
`actions` slot — one icon-only trigger, opened by a pointer resting on it and
pinned by a click — and `quickLookInfoParagraphs` composes them once so the
surface and any future host print the identical guide. The flow keeps only what
is true of the account in front of the reader: the undeclared-metric caveat, the
notes, the fold strip, the column totals, and a pinned reading when there is
one; with nothing pinned the strip draws nothing at all. The compact column
head keeps the shape Phase 10 settled — one horizontal ellipsized line, every
track the same width, the whole name in `title`, and a click that opens ONE
column out to its segments. This amendment first turned that label to
`vertical-rl` so a 32px track could carry a whole name, and the owner withdrew
it the same day: a rotated label reads as a different kind of thing from every
other label in the product, and an ellipsis a gesture can undo is a default
rather than a truncation. And the narrow-layout rules are keyed to `@container
account-card` rather than to the viewport, because what they were always about
is how much width the CARD has: a picture in a narrow pane of a wide window used
to keep the wide layout and draw bars it had no room for.

## Rejected alternatives

- **Declaring the card `bodyKind="facts"` and `wide`, as the prototype did.**
  Free, and it already placed the card correctly. Rejected because it makes the
  grammar lie in the one place the grammar is read by machine: ADR-0077's rule
  counts accounts at a rank, and a matrix filed as a ledger of terms cannot be
  counted separately from one.
- **A new depth of its own, above `facts`.** Reads as "the picture always
  leads", which is true today and is a page's decision rather than the grammar's
  — an Overview that wants its identity ledger first should be allowed to say
  so.
- **A navigation strip rather than a card.** Chrome that never scrolls away, and
  the round-four prototype built it. Rejected with round five's owner decision:
  a strip is not an account, has no coverage chip, and would need the ADR-0075
  exemption Plan and Query hold — which is a large concession for a projection
  that is perfectly happy being an account.
- **Normalising colour against the heaviest cell.** What Phases 2–5 shipped,
  and the obvious scale: the largest cell is red, everything else is a fraction
  of it. Rejected on the owner's review (2026-09-03, "全部都是一个数值的话就都是
  红色"): a layer whose cells all weigh the same drew red everywhere, because
  every cell *was* the heaviest — true, and useless. Worse, the denominator was
  a different number in every picture, so one colour meant one skew here and
  another there, and the reader could not carry a reading from one page to the
  next. The even share is a denominator the account can state, which is why the
  legend can now print it.
- **Reading the picture from a fresh source pass.** Would allow finer readings
  than the arena holds. Rejected because a picture that reads the source is a
  picture that can be slow, can fail, and can disagree with the page around it;
  every reading here is already retained.
- **Keeping loaded-ness in the route.** Survives a re-render for free.
  Rejected because a cap is a reading posture and not an address: it would make
  two Tabs on the same route different, and would put a UI preference into
  history.
