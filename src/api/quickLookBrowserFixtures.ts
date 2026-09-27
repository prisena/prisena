/**
 * Browser Mock Quick Look accounts (ADR-0087).
 *
 * The browser preview has no Session arena, so these accounts are derived from
 * the same illustrative fixtures every other browser reading comes from. They
 * exist so the whole slice — the fold, the un-elided picture, the refusal past
 * its bounds, the ribbon — can be exercised before any native projection
 * exists, and they claim nothing a native read produced:
 * the numbers are the mock's own Row Group and Page arithmetic.
 *
 * Every account builds one *inventory* — every member a head, nothing elided,
 * no bound — and hands it to `withDetail`, which either folds it to 24 × 48 or
 * holds it to the un-elided bounds (ADR-0087, Phase 7). One transform rather
 * than one per account, because "the folded picture is the fold of the whole
 * layer" is the property the two states have to share, and a copy per account
 * is a chance for a margin to reconcile in one state and not the other.
 *
 * Nothing here is a source of truth for Phase 2. When the native projection
 * lands, its payloads decode through `quickLookDecode.ts` and this module keeps
 * answering only when `isTauri()` is false.
 */
import {
  makeMockColumnChunks,
  makeMockParquetPages,
  type MockParquetStructureFixture,
} from "../mockData";
import { QUICK_LOOK_LIMITS } from "./quickLookDecode";
import type {
  ColumnChunk,
  ParquetPage,
  QuickLookAccount,
  QuickLookCell,
  QuickLookHead,
  QuickLookLoad,
  QuickLookRequest,
  QuickLookRibbonHead,
  QuickLookSubject,
} from "../types";

/**
 * The load of nothing: what a head with no cells weighs, and where every sum
 * starts. Both record readings start at a known zero, as the native `LoadSum`
 * does, so a sum over declared readings stays a number and only an undeclared
 * member turns it into `null`.
 */
const EMPTY_LOAD: QuickLookLoad = { bytes: 0, records: 0, deleteRecords: 0, leaves: 0 };

/**
 * The null-preserving sum the margins rule names: one member that declares no
 * count makes the total unknowable rather than smaller, for records and for
 * delete records alike (the native `LoadSum` rule).
 */
function sumLoads(loads: readonly QuickLookLoad[]): QuickLookLoad {
  return loads.reduce<QuickLookLoad>((total, load) => ({
    bytes: total.bytes + load.bytes,
    records: total.records === null || load.records === null
      ? null
      : total.records + load.records,
    deleteRecords: total.deleteRecords === null || load.deleteRecords === null
      ? null
      : total.deleteRecords + load.deleteRecords,
    leaves: total.leaves + load.leaves,
  }), EMPTY_LOAD);
}

function leafTotal(cells: readonly QuickLookCell[]): number {
  return cells.reduce((total, cell) => total + cell.load.leaves, 0);
}

// ---------------------------------------------------------------------------
// The two states of detail
// ---------------------------------------------------------------------------

/**
 * Fold an axis of `total` heads into at most `limit` consecutive ranges, as
 * lists of the positions each range stands for.
 *
 * The split is even rather than "keep the first 24 and bundle the rest": a
 * picture whose first twenty-three rows are one Row Group each and whose last
 * row is two hundred and ninety-seven of them is not a reading of the file, it
 * is a reading of the bound. Every range covers a comparable span, so a band of
 * heat means the same thing wherever it falls.
 */
function foldAxis(total: number, limit: number): number[][] {
  if (total <= limit) {
    return Array.from({ length: total }, (_, index) => [index]);
  }
  return Array.from({ length: limit }, (_, index) => {
    const from = Math.floor((index * total) / limit);
    const to = Math.floor(((index + 1) * total) / limit);
    return Array.from({ length: to - from }, (_, step) => from + step);
  });
}

/** The key a folded head mints, on the axis that folded it. */
function foldKey(axis: "rows" | "columns", members: readonly number[]): string {
  const first = members[0] ?? 0;
  const last = members[members.length - 1] ?? first;
  return `${axis}:${first}-${last}`;
}

/** How an axis's ranges are labelled and named, in the format's own words. */
interface FoldWords {
  /** The axis as the fold note names it: "Row Groups", "columns", "page positions". */
  word: string;
  /**
   * What a range prints, from the first and last member it stands for. An
   * ordinal axis reads `#0–#2`; a column axis reads `a … b`, because two
   * column paths joined by a dash read as one path with a dash in it.
   */
  span?(first: QuickLookHead, last: QuickLookHead): string;
}

interface DetailWords {
  rows: FoldWords;
  columns: FoldWords;
}

function spanOf(words: FoldWords, first: QuickLookHead, last: QuickLookHead): string {
  return words.span ? words.span(first, last) : `${first.label}–${last.label}`;
}

/**
 * One inventory account for the subject the request names, in the state of
 * detail it asked for.
 *
 * The request rather than its state of detail, for the reason the native
 * `Projection::finish` takes it (Phase 13, V2): a subject's row filter is
 * applied here, once, before the fold and before the bounds — so the mock
 * mirrors the native rule through the same one transform for every target.
 *
 * `all` publishes the inventory as it stands, or refuses it: past 2,048 rows,
 * 256 columns or 32,768 cells there is no un-elided picture to draw, and a
 * prefix would be exactly the mixed state the owner's rule forbids — so the
 * account answers `notRetained` with the axis named and the folded picture is
 * what stands in its place.
 *
 * `folded` elides both axes to 24 × 48. Every margin still counts every member:
 * a folded head's load is the sum of the heads it stands for, and a folded
 * cell's is the sum of the cells it covers, so the grand total is the same
 * number in both states. A folded head carries no identity and no gesture; a
 * folded cell keeps one only when exactly one leaf-bearing cell fell into it,
 * because one leaf is one node and two are a reading of two.
 */
function withDetail(
  whole: QuickLookAccount,
  request: QuickLookRequest,
  words: DetailWords,
): QuickLookAccount {
  const { detail } = request;
  const inventory = withRowFilter(whole, request.subject);
  if (detail === "all") return bounded(inventory, words);

  const rowFolds = foldAxis(inventory.rows.length, QUICK_LOOK_LIMITS.foldedRows);
  const columnFolds = foldAxis(inventory.columns.length, QUICK_LOOK_LIMITS.foldedColumns);
  const rows = rowFolds.map(
    (members) => foldedHead(inventory.rows, members, "rows", words.rows),
  );
  const columns = columnFolds.map(
    (members) => foldedHead(inventory.columns, members, "columns", words.columns),
  );

  const source = new Map<string, QuickLookCell>();
  for (const cell of inventory.cells) source.set(`${cell.row}|${cell.column}`, cell);
  const cells: QuickLookCell[] = [];
  for (const [row, rowMembers] of rowFolds.entries()) {
    for (const [column, columnMembers] of columnFolds.entries()) {
      const covered = rowMembers.flatMap((from) => columnMembers.flatMap((to) => {
        const cell = source.get(`${from}|${to}`);
        return cell === undefined ? [] : [cell];
      }));
      // A crossing the inventory never made is an absence, not a zero.
      if (covered.length === 0) continue;
      const one = covered.length === 1 && rowMembers.length === 1 && columnMembers.length === 1 ? covered[0] : null;
      cells.push({
        row,
        column,
        load: sumLoads(covered.map((cell) => cell.load)),
        identity: one?.identity ?? null,
        flags: [...new Set(covered.flatMap((cell) => cell.flags))],
        ...(one?.nestedCount ? { nestedCount: one.nestedCount } : {}),
      });
    }
  }

  return {
    ...inventory,
    detail,
    rows,
    columns,
    cells,
    coverage: { kind: "complete", leaves: leafTotal(cells) },
    notes: [
      ...foldNote(inventory.rows.length, rows.length, words.rows),
      ...foldNote(inventory.columns.length, columns.length, words.columns),
      ...inventory.notes,
    ],
  };
}

/**
 * The whole inventory narrowed to the rows whose label holds the subject's
 * filter, on the whole inventory's own scale.
 *
 * The native rule, spelled the same way (`prisena-model`'s
 * `Projection::apply_row_filter`): case-insensitive on both sides, every column
 * head kept whether a cell of it survived or not, the cells following their
 * rows, and the row filter and the scale published only when the subject
 * carries a filter — so an unfiltered account is the one this mock has always
 * built. The scale is read BEFORE the rows are dropped, because after that
 * nothing in the account could see the table any more.
 */
function withRowFilter(
  inventory: QuickLookAccount,
  subject: QuickLookSubject,
): QuickLookAccount {
  const asked = subject.kind === "target" ? subject.rowFilter?.trim() ?? "" : "";
  // An empty filter is not a narrower subject; the native contract refuses one
  // outright, and the mock answers the whole subject rather than inventing a
  // second way for a request to mean nothing.
  if (asked === "") return { ...inventory, subject };
  const needle = asked.toLocaleLowerCase();
  const moved = new Map<number, number>();
  const kept = inventory.rows.filter((row, at) => {
    if (!row.label.toLocaleLowerCase().includes(needle)) return false;
    moved.set(at, moved.size);
    return true;
  });
  const cells = inventory.cells.flatMap((cell) => {
    const row = moved.get(cell.row);
    return row === undefined ? [] : [{ ...cell, row }];
  });
  // Every head weighs the cells that SURVIVED, on both axes (the margins rule,
  // as the native `Projection::finish` measures every head from the cells it
  // stands for). The column heads are all kept, so a head that kept the whole
  // target's load too would print a column total of the table beside a grid
  // showing three rows of it. A column no surviving row crossed weighs the
  // empty sum — zero — exactly as an unfiltered column of zero cells does.
  const measured = (
    heads: readonly QuickLookHead[],
    axis: (cell: QuickLookCell) => number,
  ): QuickLookHead[] => heads.map((head, at) => ({
    ...head,
    load: sumLoads(cells.filter((cell) => axis(cell) === at).map((cell) => cell.load)),
  }));
  const occupied = new Set(inventory.cells.map((cell) => `${cell.row}|${cell.column}`));
  return {
    ...inventory,
    subject,
    rows: measured(kept, (cell) => cell.row),
    columns: measured(inventory.columns, (cell) => cell.column),
    cells,
    rowFilter: { text: asked, matched: kept.length, of: inventory.rows.length },
    // The scale is the WHOLE target's and is therefore NOT re-summed: it is the
    // one reading a narrowed picture keeps from the table (V3).
    scale: {
      load: sumLoads(inventory.cells.map((cell) => cell.load)),
      crossings: occupied.size,
    },
    coverage: { kind: "complete", leaves: leafTotal(cells) },
  };
}

function foldedHead(
  heads: readonly QuickLookHead[],
  members: readonly number[],
  axis: "rows" | "columns",
  words: FoldWords,
): QuickLookHead {
  const covered = members.flatMap((at) => {
    const head = heads[at];
    if (head === undefined) throw new Error("Browser Mock Quick Look folded an axis it lacks");
    return [head];
  });
  const first = covered[0];
  const last = covered[covered.length - 1];
  if (first === undefined || last === undefined) {
    throw new Error("Browser Mock Quick Look folded no heads into a range");
  }
  // A range of one is the head itself, identity and all: nothing was elided.
  if (covered.length === 1) return first;
  const label = boundedLabel(spanOf(words, first, last));
  return {
    key: foldKey(axis, members),
    label,
    short: label,
    load: sumLoads(covered.map((head) => head.load)),
    // A range stands for several heads, so it is not one of them and opens
    // nothing at all: the one way past a fold is the whole layer.
    identity: null,
    folded: covered.length,
  };
}

function foldNote(total: number, drawn: number, words: FoldWords): string[] {
  return total > drawn ? [`${total} ${words.word} folded into ${drawn} ranges`] : [];
}

/**
 * The un-elided account, or the refusal its own size earns it.
 *
 * Rows first, then columns, then the crossing: the axis a reader would have to
 * be told about is the one that overflowed first, and naming the cells when the
 * row axis alone was already too long would state the symptom rather than the
 * cause.
 */
function bounded(inventory: QuickLookAccount, words: DetailWords): QuickLookAccount {
  const refusal = (axis: string, attempted: number, limit: number): QuickLookAccount => ({
    ...inventory,
    detail: "all",
    rows: [],
    columns: [],
    cells: [],
    // The lineage is not the picture, and it fits whatever the matrix could
    // not, so a refused account still states where the layer came from.
    coverage: { kind: "notRetained", axis, attempted, limit },
  });
  if (inventory.rows.length > QUICK_LOOK_LIMITS.allRows) {
    return refusal(words.rows.word, inventory.rows.length, QUICK_LOOK_LIMITS.allRows);
  }
  if (inventory.columns.length > QUICK_LOOK_LIMITS.allColumns) {
    return refusal(words.columns.word, inventory.columns.length, QUICK_LOOK_LIMITS.allColumns);
  }
  if (inventory.cells.length > QUICK_LOOK_LIMITS.allCells) {
    return refusal("cells", inventory.cells.length, QUICK_LOOK_LIMITS.allCells);
  }
  return { ...inventory, detail: "all" };
}

/** What an ordinal axis's range prints: `#0–#2`, in the account's file order. */
function ordinalSpan(first: QuickLookHead, last: QuickLookHead): string {
  return `${first.label}–${last.label}`;
}

/** What a verbatim-value axis's range prints, where a dash would read as a value. */
function valueSpan(first: QuickLookHead, last: QuickLookHead): string {
  return `${first.label} … ${last.label}`;
}

const utf8 = new TextEncoder();

/**
 * Verbatim evidence cut to the byte budget the contract states.
 *
 * The decoder rejects a label past 128 UTF-8 bytes, and a column path is a
 * field a source may write at any length. Cutting here is the same rule the
 * native projection's `bounded_utf8` applies: the alternative is an account
 * that decodes on one file and throws on the next, which reads as the picture
 * being broken rather than the label being long.
 */
function boundedLabel(
  text: string,
  limitBytes: number = QUICK_LOOK_LIMITS.labelBytes,
): string {
  if (utf8.encode(text).length <= limitBytes) return text;
  let cut = text;
  while (cut.length > 0 && utf8.encode(`${cut}…`).length > limitBytes) {
    cut = cut.slice(0, -1);
  }
  return `${cut}…`;
}

// ---------------------------------------------------------------------------
// Parquet
// ---------------------------------------------------------------------------

/**
 * The target picture's column axis: one head per leaf column, each opening the
 * column's own page (ADR-0087, Phase 10).
 *
 * The identity's `fieldId` is the leaf's dotted path verbatim, because that is
 * what the Schema field page is addressed by — the native mints `SchemaField.id`
 * from the same path, so the two agree without either side parsing the other's
 * key. The ordinal is the axis position, kept so a head can be told from a
 * reading; it plays no part in the address.
 */
function columnHeads(fixture: MockParquetStructureFixture): QuickLookHead[] {
  return fixture.leafFields.map(([path], ordinal) => ({
    key: `column:${ordinal}`,
    label: path,
    short: path.split(".").pop() ?? path,
    load: EMPTY_LOAD,
    identity: { kind: "parquetColumn", column: ordinal, fieldId: path },
    folded: null,
  }));
}

function chunkLoad(chunk: ColumnChunk, leaves: number): QuickLookLoad {
  return {
    bytes: chunk.compressedBytes,
    records: chunk.values,
    deleteRecords: null,
    leaves,
  };
}

function pageLoad(page: ParquetPage): QuickLookLoad {
  return {
    bytes: page.compressedBytes,
    // A Page that declares no value count has none to report, which is not the
    // same as reporting zero.
    records: page.numValues ?? null,
    deleteRecords: null,
    leaves: 1,
  };
}

function withLoad(head: QuickLookHead, load: QuickLookLoad): QuickLookHead {
  return { ...head, load };
}

/**
 * Row Groups × leaf Columns, one cell per Column Chunk.
 *
 * `leaves` is the chunk's real Page count from the mock's own Page arithmetic
 * rather than a constant, because the Page count is the one reading on this
 * picture that a reader cannot derive from the other two.
 */
function parquetTargetAccount(
  fixture: MockParquetStructureFixture,
  request: QuickLookRequest,
): QuickLookAccount {
  const columns = columnHeads(fixture);
  const cells: QuickLookCell[] = [];
  const rows: QuickLookHead[] = fixture.rowGroups.map((_group, row) => {
    const chunks = makeMockColumnChunks(row, fixture);
    const rowCells: QuickLookLoad[] = [];
    for (const [column] of columns.entries()) {
      const chunk = chunks[column];
      if (!chunk) throw new Error("Mock Parquet fixture has no such Column Chunk");
      const load = chunkLoad(chunk, makeMockParquetPages(row, column, fixture).length);
      rowCells.push(load);
      cells.push({
        row,
        column,
        load,
        identity: { kind: "parquetColumnChunk", rowGroup: row, column },
        flags: chunk.encodings.includes("RLE_DICTIONARY") ? ["dictionary"] : [],
      });
    }
    return {
      key: `rowGroup:${row}`,
      label: `#${row}`,
      short: `#${row}`,
      load: sumLoads(rowCells),
      identity: { kind: "parquetRowGroup", rowGroup: row },
      folded: null,
    };
  });

  return withDetail(
    {
      subject: { kind: "target" },
      detail: "all",
      rowKind: "rowGroup",
      columnKind: "column",
      rowsNative: true,
      columnsNative: true,
      leafKind: "page",
      recordWord: "values",
      rows,
      columns: columns.map((head, column) => withLoad(
        head,
        sumLoads(cells.filter((cell) => cell.column === column).map((cell) => cell.load)),
      )),
      cells,
      // The lineage belongs to the target in both states of detail: the ribbon
      // is not the picture, and folding the matrix elides nothing about where
      // the layer came from.
      ribbon: parquetRibbon(fixture),
      coverage: { kind: "complete", leaves: leafTotal(cells) },
      provenance: "accountDerived",
      notes: [],
    },
    request,
    {
      rows: { word: "Row Groups", span: ordinalSpan },
      columns: { word: "columns", span: valueSpan },
    },
  );
}

function parquetRibbon(fixture: MockParquetStructureFixture): QuickLookRibbonHead[] {
  const { overview } = fixture;
  const columnWord = `${overview.leafColumnCount} columns`;
  const head = (
    key: string,
    kind: QuickLookRibbonHead["kind"],
    label: string,
    lead: string,
    bytes: number,
  ): QuickLookRibbonHead => ({ key, kind, label, lead, bytes, members: [], chain: true });
  return [
    head("footer", "footer", "Footer", overview.parquetVersion, overview.footerBytes),
    head(
      "columnIndex",
      "columnIndex",
      "Column index",
      overview.hasColumnIndex ? columnWord : "not present",
      0,
    ),
    head(
      "offsetIndex",
      "offsetIndex",
      "Offset index",
      overview.hasOffsetIndex ? columnWord : "not present",
      0,
    ),
    head(
      "bloomFilters",
      "bloomFilters",
      "Bloom filters",
      overview.hasBloomFilter ? columnWord : "not present",
      0,
    ),
  ];
}

/** The page positions one Row Group's chunks are written at, in file order. */
function pagePositionHeads(pagesByColumn: readonly ParquetPage[][]): {
  heads: QuickLookHead[];
  positionOf(page: ParquetPage): number;
} {
  const hasDictionary = pagesByColumn.some(
    (pages) => pages.some((page) => page.kind === "dictionary"),
  );
  const dataPages = pagesByColumn.reduce(
    (most, pages) => Math.max(most, pages.filter((page) => page.kind !== "dictionary").length),
    0,
  );
  const labels = [
    ...(hasDictionary ? ["dict"] : []),
    ...Array.from({ length: dataPages }, (_, index) => `p${index}`),
  ];
  return {
    heads: labels.map((label, index) => ({
      key: `pagePosition:${label}`,
      label,
      short: label,
      load: EMPTY_LOAD,
      identity: null,
      folded: null,
    })),
    positionOf: (page) => (
      page.kind === "dictionary"
        ? 0
        : (hasDictionary ? 1 : 0) + (page.dataPageOrdinal ?? 0)
    ),
  };
}

/**
 * Column Chunks × page positions, one cell per physical Page.
 *
 * Row heads sum their Page cells (bytes, values, pages) rather than repeating
 * the Column Chunk's own readings, so margins reconcile with the picture the
 * way the native projection's do.
 */
function parquetPagesAccount(
  fixture: MockParquetStructureFixture,
  subject: Extract<
    QuickLookSubject,
    { kind: "parquetRowGroup" } | { kind: "parquetColumnChunk" }
  >,
  request: QuickLookRequest,
): QuickLookAccount {
  const rowGroup = subject.rowGroup;
  if (rowGroup >= fixture.rowGroups.length) {
    throw new Error("Browser Mock Quick Look subject names no retained Row Group");
  }
  const chunks = makeMockColumnChunks(rowGroup, fixture);
  const ordinals = subject.kind === "parquetRowGroup"
    ? chunks.map((_, ordinal) => ordinal)
    : [subject.column];
  if (ordinals.some((ordinal) => ordinal >= chunks.length)) {
    throw new Error("Browser Mock Quick Look subject names no retained Column Chunk");
  }
  const pagesByColumn = ordinals.map((ordinal) => makeMockParquetPages(rowGroup, ordinal, fixture));
  const positions = pagePositionHeads(pagesByColumn);

  const cells: QuickLookCell[] = [];
  const rows = ordinals.map((ordinal, row) => {
    const chunk = chunks[ordinal];
    const pages = pagesByColumn[row];
    if (!chunk || !pages) throw new Error("Mock Parquet fixture has no such Column Chunk");
    for (const page of pages) {
      cells.push({
        row,
        column: positions.positionOf(page),
        load: pageLoad(page),
        identity: {
          kind: "parquetPage",
          rowGroup,
          column: ordinal,
          page: page.ordinal,
        },
        flags: page.kind === "dictionary" ? ["dictionary"] : [],
      });
    }
    return {
      key: `column:${ordinal}`,
      label: chunk.path,
      short: chunk.path.split(".").pop() ?? chunk.path,
      load: sumLoads(pages.map(pageLoad)),
      identity: { kind: "parquetColumnChunk" as const, rowGroup, column: ordinal },
      folded: null,
    };
  });

  return withDetail(
    {
      subject,
      detail: "all",
      rowKind: "column",
      columnKind: "pagePosition",
      rowsNative: true,
      columnsNative: true,
      leafKind: "page",
      recordWord: "values",
      rows,
      columns: positions.heads.map((head, column) => withLoad(
        head,
        sumLoads(cells.filter((cell) => cell.column === column).map((cell) => cell.load)),
      )),
      cells,
      ribbon: null,
      coverage: { kind: "complete", leaves: leafTotal(cells) },
      provenance: "accountDerived",
      notes: [],
    },
    request,
    {
      rows: { word: "columns", span: valueSpan },
      columns: { word: "page positions", span: valueSpan },
    },
  );
}

export function browserParquetQuickLookAccount(
  fixture: MockParquetStructureFixture,
  request: QuickLookRequest,
): QuickLookAccount {
  const { subject } = request;
  switch (subject.kind) {
    case "target":
      return parquetTargetAccount(fixture, request);
    case "parquetRowGroup":
    case "parquetColumnChunk":
      return parquetPagesAccount(fixture, subject, request);
  }
}
