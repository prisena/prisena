# prisena-parquet-footer-document

Inspection Document pages for one held Parquet data file's checked footer
([ADR-0233](../../docs/decisions/0233-build-held-parquet-footer-pages-in-one-leaf.md)).
A table plugin lends the neutral helper's borrowed `FooterEvidence` and gets
back one page in the Parquet plugin's page grammar.

The leaf depends only on `prisena-model` and on `prisena-parquet-admission`
with `physical`. It reads nothing and holds no source, Session, Task, account
or funding authority. It never reaches a table provider or a format leaf.

## Pages

| Page | Selector | Figures | Picture | Details | Listing |
| --- | --- | --- | --- | --- | --- |
| Data file | `File` | Rows, Row Groups, Leaf columns, Compressed | compressed per leaf column, summed over Row Groups | footer declarations (Properties) | — |
| Physical schema | `Schema { offset }` | nodes, leaves, groups, depth | — | — | a window of nodes, depth first |
| Row Groups | `RowGroups { offset }` | count, median rows, median compressed, Compressed | compressed per Row Group | — | a window of Row Groups |
| Row Group | `RowGroup { row_group, offset }` | Rows, Column Chunks, Compressed | compressed per Column Chunk, ranked | the Row Group's declarations (Properties) | a window of its Column Chunks |
| Column Chunk | `ColumnChunk { row_group, column }` | Values, Compressed | — | identity, codec, encodings and layout (Properties) | — |

- **Kinds and marks.** Page kinds read as Parquet's do ("Row groups", "Row
  group", "Column chunk"); titles, crumbs and card titles keep the capitals.
  A codec and each encoding draw Parquet's storage marks
  (`prisena_model::storage_mark`), each mark one more paid text request.
- **Windows.** A window holds `WINDOW` (32) records. Page actions move
  between windows, back to the data file and up to the Row Group.
- **Read counters.** Every page states its read's own counters in the
  Properties Tool, as an `ObservedRead` account, so the page itself reads
  figures, picture, then listing.
- **Declarations only.** Every value is a footer declaration. Statistics stay
  `NotCaptured`, and no Page level, stored Bytes, physical Preview, applied
  delete or logical row is drawn.
- **Long text.** Source text longer than `CELL` (512) bytes, or holding
  control characters, is Absent. A column path too long for a label titles
  its page by position (`Column Chunk #7`).

## Contract with a consumer

- **`Payer`** pays each request from the consumer's original P before it is
  made. It may bracket each request (`construct`) to trace allocations, and
  may refuse to go on (`checkpoint`), which the builder asks before each step
  of every walk over the footer.
- **`Model`** makes every String and Vec at exactly the size it paid. It
  refuses a request past its lease list or past the largest request it was
  given.
- **`Navigator`** mints page ids and deferred links. The consumer owns the
  operation and its private request; each page id must name the member, the
  section, the Row Group, the Column Chunk and the window. Its
  `member_links` draw the data file page's actions, at most the page's four:
  the consumer's ways back to its own pages for the file, paid like every
  other link.
- **Bounds.** A page makes at most `MAX_REQUESTS` requests of its own and
  `MAX_LINKS` links, each link adding the navigator's own requests. No
  request exceeds `MAX_REQUEST_BYTES` bytes. `upper_bytes` turns these into a
  prior P admission: a ceiling to admit, never credit to spend.
- **Footer bounds.** A footer past the helper's default bounds (32 Row
  Groups, 512 columns per Row Group, 2,048 schema nodes) is refused.
- **Refusing before paying.** A page the footer does not have is refused
  before any request is made.

`FooterPage::from_parts` turns a private request's section, offset, Row Group
and column into a page, and returns `None` for a selector the page does not
take or a window off the grid.

## Checks

```bash
cargo test -p prisena-parquet-footer-document --locked
```

```bash
cargo clippy -p prisena-parquet-footer-document --all-targets --locked -- -D warnings
```

The tests prepare real footers, written by the Parquet writer, from memory:
- two Row Groups;
- the helper's widest, 32 Row Groups of 40 columns, with long names and a
  nested group;
- one with no Row Group.

A thread-local allocator proves that every allocation of every page was paid
first and that no Vec grew. The tests also hold the request and link bounds,
the refusal one byte short, and refusal before any request.
