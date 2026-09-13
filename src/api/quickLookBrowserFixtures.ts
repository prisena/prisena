/**
 * Browser Mock Quick Look accounts (ADR-0087).
 *
 * The browser preview has no Session arena, so these accounts are derived from
 * the same illustrative fixtures every other browser reading comes from. They
 * exist so the whole slice — the fold, the un-elided picture, the refusal past
 * its bounds, the ribbon, an absent picture — can be exercised before any
 * native projection exists, and they claim nothing a native read produced: the
 * Parquet numbers are the mock's own Row Group and Page arithmetic, and the
 * Paimon numbers come from the Paimon browser account pages the Structure views
 * already draw.
 *
 * Every format builds one *inventory* — every member a head, nothing elided,
 * no bound — and hands it to `withDetail`, which either folds it to 24 × 48 or
 * holds it to the un-elided bounds (ADR-0087, Phase 7). One transform rather
 * than eight, because "the folded picture is the fold of the whole layer" is
 * the property the two states have to share, and eight copies of it is eight
 * chances for a margin to reconcile in one state and not the other.
 *
 * Nothing here is a source of truth for Phase 2. When the native projection
 * lands, its payloads decode through `quickLookDecode.ts` and this module keeps
 * answering only when `isTauri()` is false.
 */
import {
  makeMockColumnChunks,
  makeMockParquetPages,
  mockParquetStructureFixture,
  type MockParquetStructureFixture,
} from "../mockData";
import { mockDeltaPage } from "./deltaBrowserFixtures";
import { mockHudiPage } from "./hudiBrowserFixtures";
import { mockIcebergPage } from "./icebergBrowserFixtures";
import { browserPaimonAccountPage } from "./paimonBrowserFixtures";
import { QUICK_LOOK_LIMITS } from "./quickLookDecode";
import type {
  AvroBlock,
  AvroFileOverview,
  AvroHeaderEvidence,
  ColumnChunk,
  DeltaLogArtifact,
  DeltaLogicalFile,
  DeltaPageKind,
  DeltaTableOverview,
  HudiArtifact,
  HudiFileGroup,
  HudiFileSlice,
  HudiPageKind,
  HudiPartition,
  HudiTableOverview,
  HudiTimelineOccurrence,
  IcebergManifestEntryItem,
  IcebergManifestOccurrence,
  IcebergPartitionValue,
  IcebergTableOverview,
  IcebergTypedValue,
  OrcColumn,
  OrcFileOverview,
  OrcSchemaNode,
  OrcStream,
  OrcStripe,
  PaimonAccountPage,
  PaimonAccountPageKind,
  PaimonBucketCoordinateItem,
  PaimonDataFileIdentityItem,
  PaimonPartitionItem,
  PaimonTableOverview,
  ParquetPage,
  QuickLookAccount,
  QuickLookCell,
  QuickLookDetail,
  QuickLookHead,
  QuickLookLoad,
  QuickLookRequest,
  QuickLookRibbonHead,
  QuickLookRibbonMember,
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

/**
 * A subject the Session's format cannot own.
 *
 * Rejected rather than answered `notApplicable`: an ORC stripe asked of a
 * Parquet Session is not a subject with no picture, it is a request that got
 * lost, and answering it would teach a caller that the mix-up is a shape of the
 * format.
 */
function foreignSubject(): never {
  throw new Error("Browser Mock Quick Look subject is not owned by this Session");
}

/**
 * One account with no picture and the reason there is none. The Browser Mock's
 * own cut is stated as the mock's, never as a property of the format — the
 * formats whose projections land in later phases have pictures, just not here.
 */
function absent(
  subject: QuickLookSubject,
  detail: QuickLookDetail,
  reason: string,
): QuickLookAccount {
  return {
    subject,
    detail,
    rowKind: "rowGroup",
    columnKind: "column",
    rowsNative: true,
    columnsNative: true,
    leafKind: "file",
    recordWord: "rows",
    rows: [],
    columns: [],
    cells: [],
    ribbon: null,
    coverage: { kind: "notApplicable", reason },
    provenance: "accountDerived",
    notes: [],
  };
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

/**
 * A margin, summed the way `quickLookModel.sumLoads` sums one.
 *
 * Distinct from `sumLoads` above, whose empty sum is a zero record count
 * because every Parquet Page that reported no values still counted them. ORC's
 * layers below the Stripe report bytes and never rows, so an empty sum here has
 * to stay null: "no contributor declared such a reading" and "every contributor
 * declared none" are the two facts the contract's null exists to keep apart,
 * and a head that reconciles with its cells under one rule and not the other is
 * a margin the reader cannot check.
 */
function sumCells(loads: readonly QuickLookLoad[]): QuickLookLoad {
  return sumLoads(loads);
}

/** How an axis's ranges are labelled and named, in the format's own words. */
interface FoldWords {
  /** The axis as the fold note names it: "Row Groups", "stripes", "levels". */
  word: string;
  /**
   * What a range prints, from the first and last member it stands for. An
   * ordinal axis reads `#0–#2`; a partition axis reads `a … b`, because two
   * partition values joined by a dash read as one value with a dash in it.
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
 * mirrors the native rule through one transform rather than eight, for every
 * format's target, even though only Paimon's card offers the control today.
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
        load: sumCells(covered.map((cell) => cell.load)),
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
    load: sumCells(covered.map((head) => head.load)),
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
 * The decoder rejects a label past 128 UTF-8 bytes, and a partition value, a
 * partition path and a base64 bound are all fields a source may write at any
 * length. Cutting here is the same rule the native projection's `bounded_utf8`
 * applies: the alternative is an account that decodes on one table and throws
 * on the next, which reads as the picture being broken rather than the label
 * being long.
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

/** The last segment of a path, which is the name a reader recognises. */
function fileName(path: string): string {
  const at = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  const name = at === -1 ? path : path.slice(at + 1);
  return name.length > 0 ? name : path;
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
  const { subject, detail } = request;
  switch (subject.kind) {
    case "target":
      return parquetTargetAccount(fixture, request);
    case "parquetRowGroup":
    case "parquetColumnChunk":
      return parquetPagesAccount(fixture, subject, request);
    default:
      return foreignSubject();
  }
}

// ---------------------------------------------------------------------------
// Paimon
// ---------------------------------------------------------------------------

/**
 * One whole Paimon browser account page, narrowed to its own item type.
 *
 * The kind is checked at run time and asserted once here rather than at each
 * call site: the union is discriminated on a literal, and a generic parameter
 * cannot narrow it, so the alternative is the same assertion written four
 * times where a reader would have to trust each one separately.
 */
function paimonPage<Kind extends PaimonAccountPageKind>(
  overview: PaimonTableOverview,
  kind: Kind,
): Extract<PaimonAccountPage, { kind: Kind }> {
  const page = browserPaimonAccountPage(overview, {
    kind,
    parent: null,
    offset: 0,
    limit: 500,
  });
  if (page.kind !== kind) throw new Error("Browser Mock Paimon account page kind drifted");
  return page as Extract<PaimonAccountPage, { kind: Kind }>;
}

/**
 * The partition's own display string, printed exactly as the native
 * projection and the Layout page print it (`formatPaimonPartitionValues` in
 * `src/workbench/paimonCurrentRevisionState.ts`: `field=VALUE / field=VALUE`,
 * `NULL` for a null), so a head read here and a head read in the Tauri app
 * are the same evidence.
 */
function partitionLabel(item: PaimonPartitionItem): string {
  if (item.typedValues.status !== "available") return item.rawBinaryRowHex;
  return item.typedValues.values
    .map((value) => `${value.fieldName}=${value.isNull ? "NULL" : value.value}`)
    .join(" / ");
}

function decimal(value: string): number {
  const parsed = Number(value);
  return Number.isSafeInteger(parsed) && parsed >= 0 ? parsed : 0;
}

/** Partitions × bucket ids; one cell is one Bucket Coordinate. */
function paimonTargetAccount(
  overview: PaimonTableOverview,
  request: QuickLookRequest,
): QuickLookAccount {
  const partitions = paimonPage(overview, "partitions").items;
  const buckets = paimonPage(overview, "bucketCoordinates").items;
  const indexes = paimonPage(overview, "indexEntries").items;
  const identities = paimonPage(overview, "dataFileIdentities").items;
  const bucketIds = [...new Set(buckets.map((bucket) => bucket.bucketId))]
    .sort((left, right) => left - right);

  const cells: QuickLookCell[] = [];
  const rows: QuickLookHead[] = partitions.map((partition, row) => {
    const label = partitionLabel(partition);
    for (const [column, bucketId] of bucketIds.entries()) {
      const bucket = buckets.find((item) => (
        item.partitionReference === partition.partitionReference
        && item.bucketId === bucketId
      ));
      if (!bucket) continue;
      const declaresDeletionVectors = indexes.some((entry) => (
        entry.indexType === "DELETION_VECTOR"
        && entry.partitionReference === partition.partitionReference
        && entry.bucketId === bucketId
      ));
      cells.push({
        row,
        column,
        load: {
          bytes: decimal(bucket.fileBytes),
          records: decimal(bucket.physicalRecords),
          deleteRecords: decimal(bucket.deleteRecords),
          leaves: bucket.activeFiles,
        },
        identity: {
          kind: "paimonBucket",
          partitionReference: partition.partitionReference,
          bucketCoordinateReference: bucket.bucketCoordinateReference,
          mode: bucket.mode,
          bucketId: bucket.bucketId,
        },
        flags: declaresDeletionVectors ? ["deletionVector"] : [],
        nestedCount: {
          kind: "level",
          count: new Set(identities.filter((file) => file.membership === "active"
            && file.bucketCoordinateReference === bucket.bucketCoordinateReference).map((file) => file.level)).size,
        },
      });
    }
    return {
      key: `partition:${partition.partitionReference}`,
      label,
      short: label,
      load: sumLoads(cells.filter((cell) => cell.row === row).map((cell) => cell.load)),
      identity: {
        kind: "paimonPartition",
        partitionReference: partition.partitionReference,
        label,
      },
      folded: null,
    };
  });

  const columns: QuickLookHead[] = bucketIds.map((bucketId, column) => ({
    key: `bucket:${bucketId}`,
    // The head's own words, exactly as the native projection composes them
    // (Phase 13, V8): a bare `0` is a reading nobody can place once it leaves
    // the grid, and the picture that draws it knows no format. `short` is the
    // bare id, which is what a two-character column head prints.
    label: `Bucket ${bucketId}`,
    short: String(bucketId),
    load: sumLoads(cells.filter((cell) => cell.column === column).map((cell) => cell.load)),
    // A bucket id crossed with every partition is not one node, so it opens
    // nothing. The Bucket Coordinate under a cell is the node with an address.
    identity: null,
    folded: null,
  }));

  return withDetail(
    {
      subject: { kind: "target" },
      detail: "all",
      rowKind: "partition",
      columnKind: "bucket",
      rowsNative: true,
      columnsNative: true,
      leafKind: "dataFile",
      recordWord: "physicalRecords",
      rows,
      columns,
      cells,
      ribbon: paimonRibbon(overview),
      coverage: { kind: "complete", leaves: leafTotal(cells) },
      provenance: "accountDerived",
      notes: partitions
        .filter((partition) => partition.typedValues.status !== "available")
        .map((partition) => partition.rawBinaryRowHex),
    },
    request,
    {
      rows: { word: "partitions", span: valueSpan },
      columns: { word: "buckets", span: ordinalSpan },
    },
  );
}

function paimonRibbon(overview: PaimonTableOverview): QuickLookRibbonHead[] {
  const occurrences = paimonPage(overview, "manifestOccurrences").items;
  const indexes = paimonPage(overview, "indexEntries").items;
  const heads: QuickLookRibbonHead[] = [
    {
      key: "snapshot",
      kind: "snapshot",
      label: "Snapshot",
      lead: String(overview.snapshotId ?? 0),
      bytes: (overview.snapshotJson ?? "").length,
      members: [],
      chain: true,
    },
    {
      key: "schema",
      kind: "schema",
      label: "Schema",
      lead: String(overview.schemaId),
      bytes: (overview.schemaJson ?? "").length,
      members: [],
      chain: true,
    },
  ];

  const lists = [...new Set(occurrences.map((item) => item.declaringManifestList))];
  for (const list of lists) {
    const members = occurrences.filter((item) => item.declaringManifestList === list);
    heads.push({
      key: `manifestList:${list}`,
      kind: "manifestList",
      label: list,
      lead: members[0]?.role ?? null,
      bytes: members.reduce((total, item) => total + decimal(item.observedFileSize), 0),
      members: members.slice(0, QUICK_LOOK_LIMITS.ribbonMembers).map((item) => ({
        key: item.manifestOccurrenceReference,
        label: item.manifestFileName,
        lead: `${item.entryCount} entries`,
        bytes: decimal(item.observedFileSize),
        identity: null,
        folded: null,
      })),
      chain: false,
    });
  }

  const indexManifests = [...new Set(indexes.map((item) => item.indexManifestFileName))];
  for (const manifest of indexManifests) {
    const members = indexes.filter((item) => item.indexManifestFileName === manifest);
    heads.push({
      key: `indexManifest:${manifest}`,
      kind: "indexManifest",
      label: manifest,
      lead: `${members.length} entries`,
      bytes: decimal(members[0]?.indexManifestObservedBytes ?? "0"),
      members: members.slice(0, QUICK_LOOK_LIMITS.ribbonMembers).map((item) => ({
        key: item.indexEntryReference,
        label: item.fileName,
        lead: item.indexType,
        bytes: decimal(item.fileBytes),
        identity: null,
        folded: null,
      })),
      chain: false,
    });
  }

  return heads.slice(0, QUICK_LOOK_LIMITS.ribbonHeads);
}

/**
 * One data file's own load. `leaves` is 1 because on a Layout picture the data
 * file *is* the leaf: a cell counts files, and the cell that holds one is the
 * only one that can carry its identity.
 */
function identityLoad(item: PaimonDataFileIdentityItem): QuickLookLoad {
  return {
    bytes: decimal(item.fileBytes ?? "0"),
    records: item.physicalRecords === null ? null : decimal(item.physicalRecords),
    deleteRecords: item.declaredDeleteRecords === null
      ? null
      : decimal(item.declaredDeleteRecords),
    leaves: 1,
  };
}

/**
 * Bucket coordinates × LSM levels, one cell holding that bucket's files at that
 * level.
 *
 * Only *active* identities are counted, and that is what makes the two pictures
 * one reading: the table's own picture draws a Bucket Coordinate cell straight
 * from the coordinate's declared aggregate — which counts active files — so a
 * partition picture that summed inactive files too would contradict the cell the
 * reader drilled to get here. The files it leaves out are named in the notes
 * rather than silently dropped.
 *
 * The level axis is not native: Paimon writes a level on each data file, but a
 * *column of levels* is this account's own classification of the leaves, so the
 * card states it as one (`columnsNative: false`).
 */
function paimonLayoutAccount(
  overview: PaimonTableOverview,
  subject: Extract<
    QuickLookSubject,
    { kind: "paimonPartition" } | { kind: "paimonBucket" }
  >,
  request: QuickLookRequest,
): QuickLookAccount {
  const coordinates = paimonPage(overview, "bucketCoordinates").items;
  const identities = paimonPage(overview, "dataFileIdentities").items;
  const declarations = paimonPage(overview, "deletionVectors").items;

  let owned: PaimonBucketCoordinateItem[];
  if (subject.kind === "paimonPartition") {
    const partitions = paimonPage(overview, "partitions").items;
    if (!partitions.some((item) => item.partitionReference === subject.partitionReference)) {
      throw new Error("Browser Mock Quick Look subject names no retained partition");
    }
    owned = coordinates.filter(
      (item) => item.partitionReference === subject.partitionReference,
    );
  } else {
    const one = coordinates.find(
      (item) => item.bucketCoordinateReference === subject.bucketCoordinateReference,
    );
    if (!one) {
      throw new Error("Browser Mock Quick Look subject names no retained bucket coordinate");
    }
    owned = [one];
  }

  const activeFilesOf = (coordinate: PaimonBucketCoordinateItem) => identities.filter(
    (item) => item.membership === "active"
      && item.bucketCoordinateReference === coordinate.bucketCoordinateReference,
  );
  const omitted = identities.filter(
    (item) => item.membership !== "active"
      && owned.some(
        (coordinate) => (
          coordinate.bucketCoordinateReference === item.bucketCoordinateReference
        ),
      ),
  );

  // Only the levels this subject's own files were written at. A level nothing
  // reached is a column of empty cells, which reads as a gap in the data rather
  // than as a level the account never had a file for.
  const levels = [
    ...new Set(
      owned.flatMap((coordinate) => activeFilesOf(coordinate).map((item) => item.level)),
    ),
  ].sort((left, right) => left - right);

  const cells: QuickLookCell[] = [];
  const rows: QuickLookHead[] = owned.map((coordinate, row) => {
    const files = activeFilesOf(coordinate);
    for (const [column, level] of levels.entries()) {
      const atLevel = files.filter((item) => item.level === level);
      if (atLevel.length === 0) continue;
      const one = atLevel.length === 1 ? atLevel[0] : null;
      cells.push({
        row,
        column,
        load: sumLoads(atLevel.map(identityLoad)),
        // One file is one address; two are a reading of two, and the contract
        // has no identity for "these files" — so a fuller cell opens nothing
        // and the reader reaches its files through the bucket's own listing.
        identity: one === null
          ? null
          : {
              kind: "paimonDataFile",
              dataFileIdentityReference: one.dataFileIdentityReference,
              fileName: one.fileName,
            },
        flags: atLevel.some((item) => declarations.some(
          (declaration) => (
            declaration.dataFileIdentityReference === item.dataFileIdentityReference
          ),
        ))
          ? ["deletionVector"]
          : [],
      });
    }
    const label = String(coordinate.bucketId);
    return {
      key: `bucket:${coordinate.bucketCoordinateReference}`,
      label,
      short: label,
      load: sumLoads(cells.filter((cell) => cell.row === row).map((cell) => cell.load)),
      identity: {
        kind: "paimonBucket",
        partitionReference: coordinate.partitionReference,
        bucketCoordinateReference: coordinate.bucketCoordinateReference,
        mode: coordinate.mode,
        bucketId: coordinate.bucketId,
      },
      folded: null,
    };
  });

  const columns: QuickLookHead[] = levels.map((level, column) => ({
    key: `level:${level}`,
    // The native projection names a level as Paimon's own writers do (`L0`),
    // so a level head is never read as a bucket id on the other axis.
    label: `L${level}`,
    short: `L${level}`,
    load: sumLoads(cells.filter((cell) => cell.column === column).map((cell) => cell.load)),
    // A level crossed with every bucket is a classification, not a node.
    identity: null,
    folded: null,
  }));

  return withDetail(
    {
      subject,
      detail: "all",
      rowKind: "bucket",
      columnKind: "level",
      rowsNative: true,
      columnsNative: false,
      leafKind: "dataFile",
      recordWord: "physicalRecords",
      rows,
      columns,
      cells,
      // The lineage belongs to the target. A layer beneath it inherits nothing.
      ribbon: null,
      coverage: { kind: "complete", leaves: leafTotal(cells) },
      provenance: "accountDerived",
      notes: omitted.map((item) => `${item.fileName} is no longer active`),
    },
    request,
    {
      rows: { word: "bucket coordinates", span: ordinalSpan },
      columns: { word: "levels", span: ordinalSpan },
    },
  );
}

export function browserPaimonQuickLookAccount(
  overview: PaimonTableOverview,
  request: QuickLookRequest,
): QuickLookAccount {
  const { subject, detail } = request;
  switch (subject.kind) {
    case "target":
      return paimonTargetAccount(overview, request);
    case "paimonPartition":
    case "paimonBucket":
      return paimonLayoutAccount(overview, subject, request);
    default:
      return foreignSubject();
  }
}

// ---------------------------------------------------------------------------
// ORC
// ---------------------------------------------------------------------------

/**
 * The retained ORC structure one Browser Mock Session stands on.
 *
 * Passed in rather than read from the module's own constants so a caller can
 * hand over a taller file: the fold rules only show themselves past 96 rows,
 * and a fixture that can never reach them is a fold nobody ever checks.
 */
export interface MockOrcStructureFixture {
  overview: OrcFileOverview;
  schema: readonly OrcSchemaNode[];
  stripes: readonly OrcStripe[];
  columns: readonly OrcColumn[];
  streams: readonly OrcStream[];
}

export interface MockAvroStructureFixture {
  overview: AvroFileOverview;
  header: AvroHeaderEvidence;
  blocks: readonly AvroBlock[];
}

/**
 * What one ORC column prints as a head: its own field name, or its id.
 *
 * The schema's name is the evidence a reader recognises; a column the type tree
 * gave no name — a struct, a list's element — has only its id, and `#2` says
 * that plainly rather than printing a bare number beside three field names.
 * Shared by both pictures so the same column reads the same on either.
 */
function orcColumnLabel(
  fixture: MockOrcStructureFixture,
  columnId: number,
): string {
  const named = fixture.schema.find((node) => node.columnId === columnId);
  return named?.fieldName ?? `#${columnId}`;
}

/**
 * Stripes × the schema's Columns, one cell per column of one stripe.
 *
 * A cell's bytes are that column's index and data streams summed, and its
 * `records` is null: an ORC column declares no row count of its own — the
 * Stripe does — and a head may not carry a reading its cells lack, so the whole
 * picture states bytes and streams and says in a note whose count is missing.
 */
function orcTargetAccount(
  fixture: MockOrcStructureFixture,
  request: QuickLookRequest,
): QuickLookAccount {
  // Every column the schema declares, in id order: the file's own column axis
  // is the type tree's, not whichever ids one stripe happened to write.
  const columnIds = fixture.schema.map((node) => node.columnId)
    .sort((left, right) => left - right);

  const cells: QuickLookCell[] = [];
  const rows: QuickLookHead[] = fixture.stripes.map((stripe, row) => {
    for (const [column, columnId] of columnIds.entries()) {
      const streams = fixture.streams.filter((item) => (
        item.columnId === columnId && item.stripeOrdinal === stripe.ordinal
      ));
      // A stripe that wrote no stream for a column has no cell there. An empty
      // one would read as a column that cost nothing rather than as one this
      // stripe never carried.
      if (streams.length === 0) continue;
      cells.push({
        row,
        column,
        load: {
          bytes: streams.reduce((total, item) => total + item.length, 0),
          records: null,
          deleteRecords: null,
          leaves: streams.length,
        },
        identity: { kind: "orcColumn", stripe: stripe.ordinal, column: columnId },
        flags: [],
      });
    }
    const label = `#${stripe.ordinal}`;
    return {
      key: `stripe:${stripe.ordinal}`,
      label,
      short: label,
      load: sumCells(cells.filter((cell) => cell.row === row).map((cell) => cell.load)),
      identity: { kind: "orcStripe", stripe: stripe.ordinal },
      folded: null,
    };
  });

  const columns: QuickLookHead[] = columnIds.map((columnId, column) => {
    const label = orcColumnLabel(fixture, columnId);
    return {
      key: `column:${columnId}`,
      label,
      short: label,
      load: sumCells(cells.filter((cell) => cell.column === column).map((cell) => cell.load)),
      // One column id crossed with every stripe is not one node: the Column
      // page a reader opens is a column *of a stripe*, which is the cell.
      identity: null,
      folded: null,
    };
  });

  return withDetail(
    {
      subject: { kind: "target" },
      detail: "all",
      rowKind: "stripe",
      columnKind: "column",
      rowsNative: true,
      columnsNative: true,
      leafKind: "stream",
      recordWord: "rows",
      rows,
      columns,
      cells,
      ribbon: orcRibbon(fixture),
      coverage: { kind: "complete", leaves: leafTotal(cells) },
      provenance: "accountDerived",
      notes: ["a column of a stripe declares no row count, so this picture omits rows"],
    },
    request,
    {
      rows: { word: "stripes", span: ordinalSpan },
      columns: { word: "columns", span: valueSpan },
    },
  );
}

/**
 * Postscript → File footer → Stripe statistics.
 *
 * The first two are the container's own chain and the retained evidence gives
 * no byte count for either, so they carry their reading and a zero rather than
 * a number the mock invented. The third has members, because per-stripe
 * metadata is retained one artifact per stripe and each one's stored size is
 * known — the Stripe Footer's byte count.
 */
function orcRibbon(fixture: MockOrcStructureFixture): QuickLookRibbonHead[] {
  const { overview } = fixture;
  return [
    {
      key: "postscript",
      kind: "postscript",
      label: "Postscript",
      lead: overview.formatVersion.join("."),
      bytes: 0,
      members: [],
      chain: true,
    },
    {
      key: "fileFooter",
      kind: "fileFooter",
      label: "File footer",
      lead: `${overview.typeCount} types`,
      bytes: 0,
      members: [],
      chain: true,
    },
    {
      key: "stripeStatistics",
      kind: "stripeStatistics",
      label: "Stripe statistics",
      lead: `${overview.statisticRecords} records`,
      bytes: fixture.stripes.reduce((total, stripe) => total + stripe.footerBytes, 0),
      members: fixture.stripes.slice(0, QUICK_LOOK_LIMITS.ribbonMembers).map((stripe) => ({
        key: stripe.stripeReference,
        label: `#${stripe.ordinal}`,
        lead: `${stripe.rows} rows`,
        bytes: stripe.footerBytes,
        identity: null,
        folded: null,
      })),
      chain: false,
    },
  ];
}

/**
 * Columns × Stream kinds, one cell per Stream.
 *
 * The kind axis is native: a kind is the layer ORC wrote the bytes on, not a
 * band this account computed. Index kinds come first because that is the order
 * the Stripe stores them in, so the picture reads left to right the way the
 * file does.
 *
 * A column that wrote two Streams of the same kind has one cell holding both,
 * and that cell opens nothing: two Streams are not one address, and the note
 * says which column the picture had to sum.
 */
function orcStripeAccount(
  fixture: MockOrcStructureFixture,
  subject: Extract<QuickLookSubject, { kind: "orcStripe" } | { kind: "orcColumn" }>,
  request: QuickLookRequest,
): QuickLookAccount {
  const stripe = fixture.stripes.find((item) => item.ordinal === subject.stripe);
  if (!stripe) throw new Error("Browser Mock Quick Look subject names no retained Stripe");
  const owned = fixture.columns.filter((item) => item.stripeOrdinal === stripe.ordinal);
  const columnIds = subject.kind === "orcStripe"
    ? owned.map((item) => item.columnId)
    : [subject.column];
  if (subject.kind === "orcColumn" && !owned.some((item) => item.columnId === subject.column)) {
    throw new Error("Browser Mock Quick Look subject names no retained Column");
  }
  const streamsOf = (columnId: number) => fixture.streams.filter((item) => (
    item.stripeOrdinal === stripe.ordinal && item.columnId === columnId
  ));
  // Only the kinds this subject's own Streams were written on. A kind nothing
  // reached is a column of empty cells, which reads as a gap in the file rather
  // than as a layer this subject never wrote.
  const present = columnIds.flatMap(streamsOf);
  const kinds = [...new Set(present.map((item) => item.kind))].sort((left, right) => {
    const section = (kind: string) => (
      present.find((item) => item.kind === kind)?.section === "index" ? 0 : 1
    );
    const order = section(left) - section(right);
    if (order !== 0) return order;
    return present.findIndex((item) => item.kind === left)
      - present.findIndex((item) => item.kind === right);
  });

  const summed: string[] = [];
  const cells: QuickLookCell[] = [];
  const rows: QuickLookHead[] = columnIds.map((columnId, row) => {
    for (const [column, kind] of kinds.entries()) {
      const streams = streamsOf(columnId).filter((item) => item.kind === kind);
      if (streams.length === 0) continue;
      const one = streams.length === 1 ? streams[0] : null;
      if (one === null) summed.push(`column ${columnId} · ${kind}`);
      cells.push({
        row,
        column,
        load: {
          bytes: streams.reduce((total, item) => total + item.length, 0),
          // A Stream states its stored length and never a row count.
          records: null,
          deleteRecords: null,
          leaves: streams.length,
        },
        identity: one === null
          ? null
          : { kind: "orcStream", stripe: stripe.ordinal, stream: one.streamOrdinal },
        flags: [],
      });
    }
    const label = orcColumnLabel(fixture, columnId);
    return {
      key: `column:${columnId}`,
      label,
      short: label,
      load: sumCells(cells.filter((cell) => cell.row === row).map((cell) => cell.load)),
      identity: { kind: "orcColumn", stripe: stripe.ordinal, column: columnId },
      folded: null,
    };
  });

  const columns: QuickLookHead[] = kinds.map((kind, column) => ({
    key: `streamKind:${kind}`,
    // Verbatim: the kind is the word ORC's own Stream descriptor carries.
    label: kind,
    short: kind,
    load: sumCells(cells.filter((cell) => cell.column === column).map((cell) => cell.load)),
    // A kind crossed with every column is a layer, not a node with a page.
    identity: null,
    folded: null,
  }));

  return withDetail(
    {
      subject,
      detail: "all",
      rowKind: "column",
      columnKind: "streamKind",
      rowsNative: true,
      columnsNative: true,
      leafKind: "stream",
      recordWord: "rows",
      rows,
      columns,
      cells,
      // The lineage belongs to the target. A layer beneath it inherits nothing.
      ribbon: null,
      coverage: { kind: "complete", leaves: leafTotal(cells) },
      provenance: "accountDerived",
      notes: [
        ...summed.map((where) => `${where} holds more than one stream`),
        "a stream declares no row count, so this picture omits rows",
      ],
    },
    request,
    {
      rows: { word: "columns", span: valueSpan },
      columns: { word: "stream kinds", span: valueSpan },
    },
  );
}

export function browserOrcQuickLookAccount(
  fixture: MockOrcStructureFixture,
  request: QuickLookRequest,
): QuickLookAccount {
  const { subject, detail } = request;
  switch (subject.kind) {
    case "target":
      return orcTargetAccount(fixture, request);
    case "orcStripe":
    case "orcColumn":
      return orcStripeAccount(fixture, subject, request);
    default:
      return foreignSubject();
  }
}

// ---------------------------------------------------------------------------
// Size bands, shared by every classified size axis
// ---------------------------------------------------------------------------

/** How many size bands one picture may draw. */
const SIZE_BANDS = 8;

/**
 * The first band's exclusive upper bound.
 *
 * Everything under one kibibyte is one band, because a picture that gave a
 * 3-byte leaf and a 300-byte one a column each would spend half its axis on
 * sizes no reader compares — and the leaves worth telling apart are the heavy
 * ones. It is the same floor `prisena-avro`'s projection applies, and the two
 * have to agree: a mock that banded differently would draw a picture the native
 * read then redraws.
 */
const FIRST_BAND_UPPER = 1024;

/**
 * The band a stored size falls in: band 0 is everything under a kibibyte, and
 * band *k* covers `[2^(9+k), 2^(10+k))`.
 */
function bandOfBytes(bytes: number): number {
  return bytes < FIRST_BAND_UPPER ? 0 : Math.floor(Math.log2(bytes)) - 9;
}

/** A band's inclusive lower bound in bytes. Band 0 starts at nothing at all. */
function bandLower(band: number): number {
  return band === 0 ? 0 : 2 ** (9 + band);
}

/** A band's exclusive upper bound in bytes. */
function bandUpper(band: number): number {
  return 2 ** (10 + band);
}

/**
 * One power-of-two byte count in the largest binary unit that keeps it whole.
 *
 * Written here rather than taken from `Formatters` because an account is data:
 * a head label is verbatim evidence the projection minted, and a label that
 * changed with the reader's locale would be a reading that changed with it too.
 * Every bound this axis prints is a power of two of at least one kibibyte, so
 * the division is exact and no edge a reader compares a file against is
 * rounded.
 */
function scaledBytes(bytes: number): { value: number; unit: string } {
  const units: readonly (readonly [number, string])[] = [
    [2 ** 60, "EiB"],
    [2 ** 50, "PiB"],
    [2 ** 40, "TiB"],
    [2 ** 30, "GiB"],
    [2 ** 20, "MiB"],
    [2 ** 10, "KiB"],
  ];
  for (const [size, unit] of units) {
    if (bytes >= size) return { value: bytes / size, unit };
  }
  return { value: bytes, unit: "B" };
}

/** One column of the size axis: a run of consecutive power-of-two bands. */
interface SizeBandColumn {
  low: number;
  /** Inclusive. Equal to `low` on a column the merge never joined. */
  high: number;
}

/** The column as the reader sees it: `< 1 KiB`, `1–2 KiB`, `512 KiB–1 MiB`. */
function bandLabel(column: SizeBandColumn): string {
  const upper = scaledBytes(bandUpper(column.high));
  // A column that opens at band 0 opens at nothing, and `0 B–1 KiB` would read
  // as a range with a floor a file could fall below.
  if (column.low === 0) return `< ${upper.value} ${upper.unit}`;
  const lower = scaledBytes(bandLower(column.low));
  return lower.unit === upper.unit
    ? `${lower.value}–${upper.value} ${upper.unit}`
    : `${lower.value} ${lower.unit}–${upper.value} ${upper.unit}`;
}

interface SizeBands {
  labels: string[];
  bandOf(bytes: number): number;
  /** What the caption states when the smallest bands had to merge; empty otherwise. */
  notes: string[];
}

/**
 * The size bands a set of stored sizes falls in, low to high.
 *
 * Fixed power-of-two edges rather than quantiles, because a band has to mean
 * the same thing in two files for the picture to be worth comparing; a band
 * nothing fell in is omitted, because a column of empty cells reads as a gap in
 * the data rather than as a size nothing happened to be. When more bands are
 * occupied than the axis may draw, the *smallest* ones join first, so the heavy
 * end — where one more leaf changes the reading most — keeps its own column
 * longest, and the account says in a note that it did so.
 *
 * One rule, not three: Avro's Data Blocks, Iceberg's data files and Delta's
 * active files are all classified by their stored size, and three copies of the
 * edges would be three pictures that cannot be read against each other. The
 * rule is `prisena-avro`'s, verbatim, so the mock's picture and the native one
 * are the same reading of the same bytes.
 *
 * `leaves` names what fell in the bands, as the note's own subject; it is the
 * one word that differs between the three formats sharing this axis.
 */
function sizeBands(sizes: readonly number[], leaves: string): SizeBands {
  const occupied = [...new Set(sizes.map(bandOfBytes))]
    .sort((left, right) => left - right);
  const merged = occupied.length > SIZE_BANDS
    ? occupied.length - SIZE_BANDS + 1
    : 0;
  const columns: SizeBandColumn[] = merged > 0
    ? [
        { low: occupied[0], high: occupied[merged - 1] },
        ...occupied.slice(merged).map((band) => ({ low: band, high: band })),
      ]
    : occupied.map((band) => ({ low: band, high: band }));
  return {
    labels: columns.map(bandLabel),
    bandOf: (bytes) => {
      const band = bandOfBytes(bytes);
      const at = columns.findIndex(
        (column) => band >= column.low && band <= column.high,
      );
      return at === -1 ? 0 : at;
    },
    notes: merged > 0
      ? [
          `${leaves} fall in ${occupied.length} power-of-two size bands;`
            + ` the smallest ${merged} are drawn as one column`
            + ` so the picture keeps at most ${SIZE_BANDS}`,
        ]
      : [],
  };
}

// ---------------------------------------------------------------------------
// Avro
// ---------------------------------------------------------------------------

/**
 * What the band rule names in Avro's own words, when it has to say that the
 * smallest bands merged. Verbatim from `prisena_avro::quick_look`, because the
 * mock's caption and the native's are one sentence a reader compares across a
 * Browser Mock walk and a native one.
 */
const BANDED_AVRO_LEAVES = "This file's Data Blocks";

/**
 * Block ranges × size bands, one cell holding the blocks of that range in that
 * band.
 *
 * The row axis is native and folded by count exactly as Parquet's Row Groups
 * are: an unfolded row is one Data Block and opens it, and a folded one stands
 * for its members and opens nothing. The column axis is a classification —
 * Avro writes a block and never a size class — so the card says so, and a band
 * head opens nothing.
 */
function avroTargetAccount(
  fixture: MockAvroStructureFixture,
  request: QuickLookRequest,
): QuickLookAccount {
  const bands = sizeBands(
    fixture.blocks.map((block) => block.storedBytes),
    BANDED_AVRO_LEAVES,
  );

  const cells: QuickLookCell[] = [];
  const rows: QuickLookHead[] = fixture.blocks.map((block, row) => {
    const column = bands.bandOf(block.storedBytes);
    cells.push({
      row,
      column,
      load: {
        bytes: block.storedBytes,
        records: block.objectCount,
        deleteRecords: null,
        leaves: 1,
      },
      identity: { kind: "avroBlock", block: block.ordinal },
      flags: [],
    });
    const label = `#${block.ordinal}`;
    return {
      key: `block:${block.ordinal}`,
      label,
      short: label,
      load: sumCells(cells.filter((cell) => cell.row === row).map((cell) => cell.load)),
      identity: { kind: "avroBlock", block: block.ordinal },
      folded: null,
    };
  });

  const columns: QuickLookHead[] = bands.labels.map((label, column) => ({
    key: `sizeBand:${column}`,
    label,
    short: label,
    load: sumCells(cells.filter((cell) => cell.column === column).map((cell) => cell.load)),
    // A size band is a reading of the blocks, not a node with a page.
    identity: null,
    folded: null,
  }));

  return withDetail(
    {
      subject: { kind: "target" },
      detail: "all",
      rowKind: "blockRange",
      columnKind: "sizeBand",
      rowsNative: true,
      columnsNative: false,
      leafKind: "block",
      recordWord: "objects",
      rows,
      columns,
      cells,
      ribbon: avroRibbon(fixture),
      coverage: { kind: "complete", leaves: leafTotal(cells) },
      provenance: "accountDerived",
      notes: bands.notes,
    },
    request,
    {
      rows: { word: "data blocks", span: ordinalSpan },
      columns: { word: "size bands", span: valueSpan },
    },
  );
}

/** The OCF header and the writer schema it carries. Two links of one chain. */
function avroRibbon(fixture: MockAvroStructureFixture): QuickLookRibbonHead[] {
  const { overview } = fixture;
  return [
    {
      key: "header",
      kind: "header",
      label: "Header",
      lead: overview.codec,
      bytes: overview.headerBytes,
      members: [],
      chain: true,
    },
    {
      key: "writerSchema",
      kind: "writerSchema",
      label: "Writer schema",
      lead: `${overview.schemaNodeCount} nodes`,
      bytes: fixture.header.writerSchemaJson.length,
      members: [],
      chain: true,
    },
  ];
}

export function browserAvroQuickLookAccount(
  fixture: MockAvroStructureFixture,
  request: QuickLookRequest,
): QuickLookAccount {
  return request.subject.kind === "target"
    ? avroTargetAccount(fixture, request)
    : foreignSubject();
}

// ---------------------------------------------------------------------------
// CSV
// ---------------------------------------------------------------------------

/**
 * CSV's one account: no picture, and the reason is the format's own.
 *
 * `csv-standard-v1` declares rows and columns and nothing beneath them, so
 * there is no physical layer to cross and no subject but the target. A subject
 * that names one is rejected rather than answered, because an ORC Stripe asked
 * of a CSV Session is not a node with no picture — it is a request that got
 * lost.
 *
 * The detail is echoed and never acted on: there is nothing to elide and
 * nothing to un-elide, so both states of a CSV target are the same reason.
 */
export function browserCsvQuickLookAccount(
  request: QuickLookRequest,
): QuickLookAccount {
  if (request.subject.kind !== "target") return foreignSubject();
  return {
    ...absent(request.subject, request.detail, "CSV declares no physical substructure"),
    leafKind: "file",
    recordWord: "rows",
  };
}

// ---------------------------------------------------------------------------
// Iceberg
// ---------------------------------------------------------------------------

/**
 * The retained Iceberg inventory one Browser Mock Session stands on.
 *
 * Passed in rather than read from the module's own constants for the reason the
 * ORC fixture is: the fold rules only show themselves past 96 rows, and a
 * fixture that can never reach them is a fold nobody ever checks.
 */
export interface MockIcebergStructureFixture {
  overview: IcebergTableOverview;
  /** The bound Snapshot's manifests, which are the ribbon's second head. */
  manifests: readonly IcebergManifestOccurrence[];
  /** Every manifest entry of those manifests, live and deleted alike. */
  entries: readonly IcebergManifestEntryItem[];
}

/** The Session's own inventory, read through the same pages its Structure views read. */
export function mockIcebergQuickLookFixture(
  overview: IcebergTableOverview,
): MockIcebergStructureFixture {
  const allParquet = overview.query.status === "available";
  const manifests = mockIcebergPage(
    { kind: "manifestOccurrences", parentRef: null, offset: 0, limit: 256 },
    allParquet,
  ).items.filter(
    (item): item is IcebergManifestOccurrence => item.kind === "manifestOccurrence",
  );
  const entries = manifests.flatMap((manifest) => mockIcebergPage(
    { kind: "manifestEntries", parentRef: manifest.manifestRef, offset: 0, limit: 256 },
    allParquet,
  ).items.filter(
    (item): item is IcebergManifestEntryItem => item.kind === "manifestEntry",
  ));
  return { overview, manifests, entries };
}

/**
 * One typed partition value, printed as the value it is.
 *
 * Never through the catalog: a head label is verbatim evidence the projection
 * minted, so a value that changed with the reader's language would be a reading
 * that changed with it too. `NULL` is the word Iceberg's own metadata prints
 * for an absent partition value, and the two bound sentinels are real readings
 * from the spec rather than missing values.
 */
function icebergValueText(value: IcebergTypedValue): string {
  switch (value.kind) {
    case "null":
      return "NULL";
    case "boolean":
      return String(value.value);
    case "decimal":
    case "float":
    case "text":
    case "unsupported":
      return value.value;
    case "binaryBase64":
      // The payload alone, as the native prints it.
      return value.value;
    case "aboveMax":
      return "ABOVE_MAX";
    case "belowMin":
      return "BELOW_MIN";
  }
}

/** The partition tuple one entry was written under: `field=VALUE / field=VALUE`. */
function icebergPartitionLabel(values: readonly IcebergPartitionValue[]): string {
  // An unpartitioned table writes one tuple with no fields, and `()` says that
  // plainly where an empty string would read as a label the account lost.
  if (values.length === 0) return "()";
  return boundedLabel(
    values.map((value) => `${value.name}=${icebergValueText(value.value)}`).join(" / "),
  );
}

/** The class a delete file falls in, as the column head prints it. */
const ICEBERG_DELETE_CLASS = "delete files";

/**
 * What the band rule names in Iceberg's own words. Verbatim from
 * `prisena_iceberg::quick_look`, so the caption a reader sees in the Browser
 * Mock is the caption the native read prints.
 */
const BANDED_ICEBERG_LEAVES = "This Snapshot's live data files";

/**
 * Partition tuples × file classes, one cell holding that partition's files of
 * that class.
 *
 * The row axis is native — a partition tuple is what the manifest entry
 * declares — and it is *not* a drill: Iceberg has a file listing and not a page
 * per partition (ADR-0087), so a row head is a head and carries no identity.
 * The column axis is this account's own classification of the leaves: the data
 * files' power-of-two size bands, then one class for the delete files when the
 * Snapshot carries any, and the card states it as a reading.
 *
 * A delete file's `recordCount` is deletions and not rows, so it lands in
 * `deleteRecords` and the delete column declares no rows at all. Summing the
 * two into one reading would make a Snapshot look like it holds more rows than
 * it does, which is the one thing this picture exists to answer.
 */
function icebergTargetAccount(
  fixture: MockIcebergStructureFixture,
  request: QuickLookRequest,
): QuickLookAccount {
  const live = fixture.entries.filter((entry) => entry.status !== "deleted");
  const isDelete = (entry: IcebergManifestEntryItem) => entry.content !== "data";
  const bands = sizeBands(
    live.filter((entry) => !isDelete(entry))
      .map((entry) => decimal(entry.fileSizeInBytes)),
    BANDED_ICEBERG_LEAVES,
  );
  const deleteColumn = live.some(isDelete) ? bands.labels.length : -1;
  const classes = deleteColumn === -1
    ? bands.labels
    : [...bands.labels, ICEBERG_DELETE_CLASS];

  // First-seen order, which is the order the Snapshot's manifests declare the
  // files in. "Heaviest first" is deliberately out of scope: the cap draws the
  // table's own order so the picture is a reading of it rather than a
  // leaderboard.
  const tuples: { label: string; entries: IcebergManifestEntryItem[] }[] = [];
  for (const entry of live) {
    const label = icebergPartitionLabel(entry.partition);
    const held = tuples.find((tuple) => tuple.label === label);
    if (held) held.entries.push(entry);
    else tuples.push({ label, entries: [entry] });
  }

  const cells: QuickLookCell[] = [];
  const rows: QuickLookHead[] = tuples.map((tuple, row) => {
    const entries = tuple.entries;
    for (const [column] of classes.entries()) {
      const files = column === deleteColumn
        ? entries.filter(isDelete)
        : entries.filter(
            (entry) => !isDelete(entry)
              && bands.bandOf(decimal(entry.fileSizeInBytes)) === column,
          );
      // A partition with no file in a class has no cell there. An empty one
      // would read as a class that cost nothing rather than as one this
      // partition never wrote.
      if (files.length === 0) continue;
      const records = files.reduce((total, entry) => total + decimal(entry.recordCount), 0);
      cells.push({
        row,
        column,
        load: {
          bytes: files.reduce((total, entry) => total + decimal(entry.fileSizeInBytes), 0),
          records: column === deleteColumn ? null : records,
          // A data file declares no deletes at all, which is a known zero
          // rather than an unknown one, so a partition's delete margin totals
          // instead of collapsing to null (the native rule).
          deleteRecords: column === deleteColumn ? records : 0,
          leaves: files.length,
        },
        // The contract carries no Iceberg identity, so no cell opens an
        // address; the file listing is where a reader reaches these files.
        identity: null,
        flags: column === deleteColumn ? ["deleteFile"] : [],
      });
    }
    return {
      key: `partition:${row}`,
      label: boundedLabel(tuple.label),
      short: boundedLabel(tuple.label),
      load: sumCells(cells.filter((cell) => cell.row === row).map((cell) => cell.load)),
      identity: null,
      folded: null,
    };
  });

  const columns: QuickLookHead[] = classes.map((label, column) => ({
    key: `fileClass:${column}`,
    label,
    short: label,
    load: sumCells(cells.filter((cell) => cell.column === column).map((cell) => cell.load)),
    // A class crossed with every partition is a reading, not a node with a page.
    identity: null,
    folded: null,
  }));

  const deleted = fixture.entries.length - live.length;
  return withDetail(
    {
      subject: { kind: "target" },
      detail: "all",
      rowKind: "partition",
      columnKind: "fileClass",
      rowsNative: true,
      columnsNative: false,
      leafKind: "file",
      recordWord: "rows",
      rows,
      columns,
      cells,
      ribbon: icebergRibbon(fixture),
      coverage: { kind: "complete", leaves: leafTotal(cells) },
      provenance: "accountDerived",
      notes: [
        ...bands.notes,
        ...(deleted > 0
          ? [`${deleted} manifest entries are deleted in this snapshot`]
          : []),
      ],
    },
    request,
    {
      rows: { word: "partitions", span: valueSpan },
      columns: { word: "file classes", span: valueSpan },
    },
  );
}

/** Table metadata → the Snapshot's manifests. */
function icebergRibbon(fixture: MockIcebergStructureFixture): QuickLookRibbonHead[] {
  const { overview } = fixture;
  const entryCount = (manifest: IcebergManifestOccurrence) => (
    decimal(manifest.addedFilesCount ?? "0")
      + decimal(manifest.existingFilesCount ?? "0")
      + decimal(manifest.deletedFilesCount ?? "0")
  );
  return [
    {
      key: "tableMetadata",
      kind: "tableMetadata",
      // The metadata JSON's own file name, and the Session's own size for it:
      // the Session is bound to that file, so its size is a read fact rather
      // than a number this account invented.
      label: boundedLabel(fileName(overview.metadataLocation)),
      lead: `snapshot ${overview.boundSnapshot.snapshotId}`,
      bytes: overview.fileSize,
      members: [],
      chain: true,
    },
    {
      key: "manifestGroup",
      kind: "manifestGroup",
      // The manifest list's own file name, as the native labels this head.
      label: boundedLabel(fileName(overview.boundSnapshot.manifestListLocation)),
      lead: `${fixture.manifests.length} manifests`,
      bytes: fixture.manifests.reduce(
        (total, manifest) => total + decimal(manifest.manifestLength),
        0,
      ),
      members: fixture.manifests
        .slice(0, QUICK_LOOK_LIMITS.ribbonMembers)
        .map((manifest) => ({
          key: manifest.occurrenceRef,
          label: boundedLabel(fileName(manifest.manifestLocation)),
          lead: `${entryCount(manifest)} entries`,
          bytes: decimal(manifest.manifestLength),
          identity: null,
          folded: null,
        })),
      chain: false,
    },
  ];
}

export function browserIcebergQuickLookAccount(
  fixture: MockIcebergStructureFixture,
  request: QuickLookRequest,
): QuickLookAccount {
  return request.subject.kind === "target"
    ? icebergTargetAccount(fixture, request)
    : foreignSubject();
}

// ---------------------------------------------------------------------------
// Delta
// ---------------------------------------------------------------------------

/** The retained Delta inventory one Browser Mock Session stands on. */
export interface MockDeltaStructureFixture {
  overview: DeltaTableOverview;
  /** The Version's log artifacts, which are the whole of the ribbon. */
  artifacts: readonly DeltaLogArtifact[];
  activeFiles: readonly DeltaLogicalFile[];
}

/** The Session's own inventory, read through the same pages its Structure views read. */
export function mockDeltaQuickLookFixture(
  overview: DeltaTableOverview,
): MockDeltaStructureFixture {
  const page = (kind: DeltaPageKind) => mockDeltaPage(
    { parentRef: overview.sections[kind], cursor: null, offset: 0, limit: 500 },
    kind,
  ).items;
  return {
    overview,
    artifacts: page("logArtifacts")
      .flatMap((item) => (item.kind === "logArtifact" ? [item.value] : [])),
    activeFiles: page("activeFiles")
      .flatMap((item) => (item.kind === "activeFile" ? [item.value] : [])),
  };
}

/**
 * The partition tuple one active file was written under.
 *
 * Ordered by the table's declared partition columns rather than by the object's
 * own key order, so two files of the same partition print one label: an `add`
 * action carries its partition values as a map, and a map has no order a reader
 * can rely on.
 */
function deltaPartitionLabel(values: unknown): string {
  const raw = values !== null && typeof values === "object" && !Array.isArray(values)
    ? values as Record<string, unknown>
    : {};
  // The retained `partitionValues` object's own order, as the native renders
  // it and as the Active Files page prints it.
  const names = Object.keys(raw);
  if (names.length === 0) return "()";
  return boundedLabel(names.map((name) => {
    const value = raw[name];
    return `${name}=${value === null || value === undefined ? "NULL" : String(value)}`;
  }).join(" / "));
}

/**
 * What the band rule names in Delta's own words, in the shape Avro's and
 * Iceberg's native projections already use ("This file's Data Blocks", "This
 * Snapshot's live data files"). Delta's native projection has not landed yet,
 * so this is the mock stating the sentence it expects rather than quoting one.
 */
const BANDED_DELTA_LEAVES = "This Version's active files";

/**
 * Partition tuples × size bands, one cell holding that partition's active files
 * in that band.
 *
 * The row axis is native and carries no identity, for the reason Iceberg's does:
 * Delta has an Active Files listing and not a page per partition. The column
 * axis is a classification the account computed, and the card says so.
 *
 * `records` is null-preserving: an `add` action may omit `numRecords`, and a
 * partition where one file counted its rows and another did not has exactly the
 * rows the first one counted — folding that to null would hide the only reading
 * in the row that exists.
 */
function deltaTargetAccount(
  fixture: MockDeltaStructureFixture,
  request: QuickLookRequest,
): QuickLookAccount {
  const bands = sizeBands(
    fixture.activeFiles.map((file) => decimal(file.declaredBytes)),
    BANDED_DELTA_LEAVES,
  );

  const tuples: { label: string; files: DeltaLogicalFile[] }[] = [];
  for (const file of fixture.activeFiles) {
    const label = deltaPartitionLabel(file.partitionValues);
    const held = tuples.find((tuple) => tuple.label === label);
    if (held) held.files.push(file);
    else tuples.push({ label, files: [file] });
  }

  const cells: QuickLookCell[] = [];
  const rows: QuickLookHead[] = tuples.map((tuple, row) => {
    const files = tuple.files;
    for (const [column] of bands.labels.entries()) {
      const inBand = files.filter(
        (file) => bands.bandOf(decimal(file.declaredBytes)) === column,
      );
      if (inBand.length === 0) continue;
      cells.push({
        row,
        column,
        load: sumCells(inBand.map((file) => ({
          bytes: decimal(file.declaredBytes),
          records: file.numRecords === null ? null : decimal(file.numRecords),
          deleteRecords: null,
          leaves: 1,
        }))),
        identity: null,
        flags: inBand.some((file) => file.deletionVector !== null)
          ? ["deletionVector"]
          : [],
      });
    }
    return {
      key: `partition:${row}`,
      label: boundedLabel(tuple.label),
      short: boundedLabel(tuple.label),
      load: sumCells(cells.filter((cell) => cell.row === row).map((cell) => cell.load)),
      identity: null,
      folded: null,
    };
  });

  const columns: QuickLookHead[] = bands.labels.map((label, column) => ({
    key: `sizeBand:${column}`,
    label,
    short: label,
    load: sumCells(cells.filter((cell) => cell.column === column).map((cell) => cell.load)),
    identity: null,
    folded: null,
  }));

  return withDetail(
    {
      subject: { kind: "target" },
      detail: "all",
      rowKind: "partition",
      columnKind: "sizeBand",
      rowsNative: true,
      columnsNative: false,
      leafKind: "file",
      recordWord: "rows",
      rows,
      columns,
      cells,
      ribbon: deltaRibbon(fixture),
      coverage: { kind: "complete", leaves: leafTotal(cells) },
      provenance: "accountDerived",
      notes: bands.notes,
    },
    request,
    {
      rows: { word: "partitions", span: valueSpan },
      columns: { word: "size bands", span: valueSpan },
    },
  );
}

/**
 * `_last_checkpoint` → the checkpoints → the JSON commits.
 *
 * The pointer is stated even when the log carries none, because "this Version
 * has no checkpoint pointer" is the first thing a reader of a Delta log wants
 * to know; the two groups are omitted when empty, since a group of nothing is
 * not a link in the lineage.
 */
function deltaRibbon(fixture: MockDeltaStructureFixture): QuickLookRibbonHead[] {
  const of = (kind: DeltaLogArtifact["kind"]) => fixture.artifacts.filter(
    (artifact) => artifact.kind === kind,
  );
  const pointer = of("lastCheckpoint")[0];
  const bytes = (artifacts: readonly DeltaLogArtifact[]) => artifacts.reduce(
    (total, artifact) => total + decimal(artifact.observedBytes),
    0,
  );
  const members = (artifacts: readonly DeltaLogArtifact[]): QuickLookRibbonMember[] => (
    artifacts.slice(0, QUICK_LOOK_LIMITS.ribbonMembers).map((artifact) => ({
      key: artifact.reference,
      label: boundedLabel(fileName(artifact.path)),
      lead: artifact.version === null ? artifact.kind : `v${artifact.version}`,
      bytes: decimal(artifact.observedBytes),
      identity: null,
      folded: null,
    }))
  );
  const checkpoints = of("checkpoint");
  const commits = of("jsonCommit");
  const heads: QuickLookRibbonHead[] = [{
    key: "pointer",
    kind: "pointer",
    label: "_last_checkpoint",
    lead: pointer === undefined ? "not present" : `v${pointer.version ?? "0"}`,
    bytes: pointer === undefined ? 0 : decimal(pointer.observedBytes),
    members: [],
    chain: true,
  }];
  if (checkpoints.length > 0) {
    heads.push({
      key: "checkpointGroup",
      kind: "checkpointGroup",
      label: "Checkpoints",
      lead: `${checkpoints.length} parts`,
      bytes: bytes(checkpoints),
      members: members(checkpoints),
      chain: false,
    });
  }
  if (commits.length > 0) {
    heads.push({
      key: "commitGroup",
      kind: "commitGroup",
      label: "Commits",
      lead: `${commits.length} commits`,
      bytes: bytes(commits),
      members: members(commits),
      chain: false,
    });
  }
  return heads.slice(0, QUICK_LOOK_LIMITS.ribbonHeads);
}

export function browserDeltaQuickLookAccount(
  fixture: MockDeltaStructureFixture,
  request: QuickLookRequest,
): QuickLookAccount {
  return request.subject.kind === "target"
    ? deltaTargetAccount(fixture, request)
    : foreignSubject();
}

// ---------------------------------------------------------------------------
// Hudi
// ---------------------------------------------------------------------------

/** The retained Hudi inventory one Browser Mock Session stands on. */
export interface MockHudiStructureFixture {
  overview: HudiTableOverview;
  partitions: readonly HudiPartition[];
  fileGroups: readonly HudiFileGroup[];
  fileSlices: readonly HudiFileSlice[];
  artifacts: readonly HudiArtifact[];
  timeline: readonly HudiTimelineOccurrence[];
}

/** The Session's own inventory, read through the same pages its Structure views read. */
export function mockHudiQuickLookFixture(
  overview: HudiTableOverview,
): MockHudiStructureFixture {
  const page = (kind: HudiPageKind) => mockHudiPage(
    { kind, parentRef: null, offset: 0, limit: 500 },
  ).items;
  return {
    overview,
    partitions: page("partitions")
      .flatMap((item) => (item.kind === "partition" ? [item] : [])),
    fileGroups: page("fileGroups")
      .flatMap((item) => (item.kind === "fileGroup" ? [item] : [])),
    fileSlices: page("fileSlices")
      .flatMap((item) => (item.kind === "fileSlice" ? [item] : [])),
    artifacts: page("artifacts")
      .flatMap((item) => (item.kind === "artifact" ? [item] : [])),
    timeline: page("timelineOccurrences")
      .flatMap((item) => (item.kind === "timelineOccurrence" ? [item] : [])),
  };
}

/** The three roles a partition's files are read in, in the order they are written. */
const HUDI_FILE_ROLES = ["base", "log", "previous"] as const;
type HudiFileRole = typeof HUDI_FILE_ROLES[number];

/**
 * Partition paths × file roles, one cell holding that partition's files in that
 * role.
 *
 * The row axis is the partition path exactly as the table wrote it, and it
 * carries no identity for the reason Iceberg's and Delta's do not. The column
 * axis is this account's reading of the leaves: which slice of its file group a
 * file belongs to — the active slice's base file, the active slice's log files,
 * or a file of a slice the active one superseded.
 *
 * Every cell's `records` is null. A Hudi artifact declares its stored size and
 * never a row count — the Instant's commit metadata does, for the whole write —
 * so the picture states bytes and files and says in a note whose count is
 * missing, exactly as ORC's does for a stream.
 */
function hudiTargetAccount(
  fixture: MockHudiStructureFixture,
  request: QuickLookRequest,
): QuickLookAccount {
  const artifactOf = (nodeRef: string | null) => (
    nodeRef === null
      ? undefined
      : fixture.artifacts.find((artifact) => artifact.nodeRef === nodeRef)
  );
  const sliceOf = (nodeRef: string) => fixture.fileSlices.find(
    (slice) => slice.nodeRef === nodeRef,
  );
  const filesOfSlice = (slice: HudiFileSlice, role: HudiFileRole) => {
    const base = role === "log" ? [] : [artifactOf(slice.baseArtifactRef)];
    const logs = role === "base" ? [] : slice.logArtifactRefs.map(artifactOf);
    return [...base, ...logs].flatMap((artifact) => (artifact ? [artifact] : []));
  };
  /** A pending clean is one the timeline has recorded and not completed. */
  const pendingCleans = fixture.timeline.filter(
    (instant) => instant.action === "clean" && instant.state !== "completed",
  );
  /**
   * Whether a pending clean names this file group — by its file id, or by the
   * partition it sits in, which are the two ways a `clean` instant's own path
   * says what it is about to remove.
   *
   * An unpartitioned table writes an empty path, and every string contains the
   * empty one: without the guard a single pending clean would flag the whole
   * table, which is the loudest thing this picture can say and the least true.
   */
  const cleanNames = (group: HudiFileGroup) => pendingCleans.some(
    (instant) => instant.relativePath.includes(group.fileId)
      || (
        group.partitionPath.length > 0
          && instant.relativePath.includes(group.partitionPath)
      ),
  );

  const filesOfGroup = (group: HudiFileGroup, role: HudiFileRole) => {
    const active = sliceOf(group.activeSliceRef);
    const slices = fixture.fileSlices.filter(
      (slice) => slice.partitionPath === group.partitionPath
        && slice.fileId === group.fileId,
    );
    if (role === "previous") {
      return slices
        .filter((slice) => slice.nodeRef !== group.activeSliceRef)
        .flatMap((slice) => [
          ...filesOfSlice(slice, "base"),
          ...filesOfSlice(slice, "log"),
        ]);
    }
    return active === undefined ? [] : filesOfSlice(active, role);
  };

  // Only the roles this table's own files were written in. A role nothing
  // reached is a column of empty cells, which reads as a gap in the table
  // rather than as a role it never wrote.
  const roles = HUDI_FILE_ROLES.filter((role) => fixture.fileGroups.some(
    (group) => filesOfGroup(group, role).length > 0,
  ));

  const cells: QuickLookCell[] = [];
  const rows: QuickLookHead[] = fixture.partitions.map((partition, row) => {
    const groups = fixture.fileGroups.filter(
      (group) => partition.path === group.partitionPath,
    );
    for (const [column, role] of roles.entries()) {
      const files = groups.flatMap((group) => filesOfGroup(group, role));
      if (files.length === 0) continue;
      cells.push({
        row,
        column,
        load: {
          bytes: files.reduce((total, artifact) => total + decimal(artifact.bytes), 0),
          records: null,
          deleteRecords: null,
          leaves: files.length,
        },
        identity: null,
        flags: groups.some(
          (group) => cleanNames(group) && filesOfGroup(group, role).length > 0,
        )
          ? ["pendingClean"]
          : [],
      });
    }
    return {
      key: `partition:${row}`,
      label: boundedLabel(partition.path),
      short: boundedLabel(partition.path),
      load: sumCells(cells.filter((cell) => cell.row === row).map((cell) => cell.load)),
      identity: null,
      folded: null,
    };
  });

  const columns: QuickLookHead[] = roles.map((role, column) => ({
    key: `fileRole:${role}`,
    label: role,
    short: role,
    load: sumCells(cells.filter((cell) => cell.column === column).map((cell) => cell.load)),
    // A role crossed with every partition is a reading, not a node with a page.
    identity: null,
    folded: null,
  }));

  return withDetail(
    {
      subject: { kind: "target" },
      detail: "all",
      rowKind: "partition",
      columnKind: "fileRole",
      rowsNative: true,
      columnsNative: false,
      leafKind: "file",
      recordWord: "rows",
      rows,
      columns,
      cells,
      ribbon: hudiRibbon(fixture),
      coverage: { kind: "complete", leaves: leafTotal(cells) },
      provenance: "accountDerived",
      notes: [
        "an artifact declares no row count, so this picture omits rows",
        ...(pendingCleans.length === 0
          ? ["the retained timeline declares no pending clean, so no file is flagged"]
          : []),
      ],
    },
    request,
    {
      rows: { word: "partitions", span: valueSpan },
      columns: { word: "file roles", span: valueSpan },
    },
  );
}

/** The timeline, the table properties, and the metadata table when one is retained. */
function hudiRibbon(fixture: MockHudiStructureFixture): QuickLookRibbonHead[] {
  const { overview } = fixture;
  const inventory = overview.providerInventory.entries;
  const properties = inventory.filter(
    (entry) => fileName(entry.relativePath) === "hoodie.properties",
  );
  const metadataTable = inventory.filter(
    (entry) => entry.relativePath.includes(".hoodie/metadata/"),
  );
  const heads: QuickLookRibbonHead[] = [
    {
      key: "timeline",
      kind: "timeline",
      label: "Timeline",
      lead: overview.boundInstant.requestedTime,
      bytes: fixture.timeline.reduce(
        (total, instant) => total + decimal(instant.bytes),
        0,
      ),
      members: fixture.timeline
        .slice(0, QUICK_LOOK_LIMITS.ribbonMembers)
        .map((instant) => ({
          key: instant.nodeRef,
          label: boundedLabel(fileName(instant.relativePath)),
          lead: instant.action,
          bytes: decimal(instant.bytes),
          identity: null,
          folded: null,
        })),
      chain: false,
    },
    {
      key: "properties",
      kind: "properties",
      label: "hoodie.properties",
      lead: overview.tableContract.tableType,
      // Zero when the retained provider inventory never measured the file: the
      // fingerprint proves it was read, and no reading of its size exists to
      // invent one from.
      bytes: properties.reduce((total, entry) => total + decimal(entry.bytes), 0),
      members: [],
      chain: true,
    },
  ];
  if (metadataTable.length > 0) {
    heads.push({
      key: "metadataTable",
      kind: "metadataTable",
      label: ".hoodie/metadata",
      lead: `${metadataTable.length} files`,
      bytes: metadataTable.reduce((total, entry) => total + decimal(entry.bytes), 0),
      members: [],
      chain: true,
    });
  }
  return heads.slice(0, QUICK_LOOK_LIMITS.ribbonHeads);
}

export function browserHudiQuickLookAccount(
  fixture: MockHudiStructureFixture,
  request: QuickLookRequest,
): QuickLookAccount {
  return request.subject.kind === "target"
    ? hudiTargetAccount(fixture, request)
    : foreignSubject();
}

/**
 * A subject the Browser Mock draws no picture for, with the mock's own reason.
 *
 * The reason states the Browser Mock's own cut, so no reader can take "no
 * picture here" as a claim about the format itself.
 */
export function browserAbsentQuickLookAccount(
  request: QuickLookRequest,
  reason: string,
): QuickLookAccount {
  return absent(request.subject, request.detail, reason);
}
