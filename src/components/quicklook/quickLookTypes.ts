/**
 * The Quick Look Account contract as the Parquet plugin's `parquet.quick-look`
 * projection returns it (ADR-0087): one bounded zero-I/O picture of a
 * Session's already-retained structure. Private to the plugin's Quick Look
 * block and the picture components that draw it; the Workbench never reads
 * it.
 */

// One bounded zero-I/O projection of a Session's already-retained structure as
// two axes and their crossed cells, for one subject. The card that draws it
// knows no format: every word it prints and every address it opens comes from
// the account, which is why the axis words below are keys the catalog renders
// rather than sentences the projection wrote.

/** Which node of the Session's retained structure the picture is drawn for. */
export type QuickLookSubject =
  /**
   * The whole target, or the rows of it whose label holds `rowFilter`.
   *
   * The filter is part of the SUBJECT and never a state of one (the owner's
   * decision of 2026-09-12): a filtered target has its own folded/all pair, its
   * own remembered ask and its own bounds, so a picture is never both elided
   * and partially filtered — and a table whose whole `all` is refused has an
   * exit, because the bounds are computed on the rows that matched. Absent
   * rather than empty when nothing is filtered, so the request a Route sends is
   * the one it has always sent.
   */
  | { kind: "target"; rowFilter?: string }
  | { kind: "parquetRowGroup"; rowGroup: number }
  | { kind: "parquetColumnChunk"; rowGroup: number; column: number };

/**
 * How much of one subject's layer a picture draws.
 *
 * Exactly two states and never a third (ADR-0087, Phase 7): `folded` is the
 * whole layer in an elided form — an axis longer than the folded bounds becomes
 * that many ranges — and `all` is the whole layer with nothing elided on either
 * axis. A picture is never both elided and not fully loaded, which is why the
 * cap and the opened range that used to sit between these two are gone.
 */
export type QuickLookDetail = "folded" | "all";

export interface QuickLookRequest {
  subject: QuickLookSubject;
  detail: QuickLookDetail;
}

/** The format's own words, as keys the catalog renders. */
export type QuickLookAxisKind = "rowGroup" | "column" | "page" | "pagePosition";

export type QuickLookLeafKind = "page";
export type QuickLookRecordWord = "rows" | "values";

export interface QuickLookLoad {
  bytes: number;
  /** Null when this layer declares no such reading. */
  records: number | null;
  deleteRecords: number | null;
  leaves: number;
}

/** Typed identity of a node the picture can open. Never a route. */
export type QuickLookIdentity =
  | { kind: "parquetRowGroup"; rowGroup: number }
  | { kind: "parquetColumnChunk"; rowGroup: number; column: number }
  | { kind: "parquetPage"; rowGroup: number; column: number; page: number }
  /**
   * One leaf column of a Parquet target, across every Row Group (ADR-0087,
   * Phase 10). Not an arena node like the three above it — a column is not one
   * Column Chunk — but a column does have its own page, the Schema field page,
   * and `fieldId` is what addresses it: the leaf's dotted path, which is the
   * string the native mints `SchemaField.id` from. The ordinal is the axis
   * position the head was drawn at, so a reading can be told from an address.
   */
  | { kind: "parquetColumn"; column: number; fieldId: string };

export interface QuickLookHead {
  key: string;
  /** Verbatim evidence (a partition value, a column path, "p3"); never translated. */
  label: string;
  short: string;
  load: QuickLookLoad;
  identity: QuickLookIdentity | null;
  /**
   * Present on a folded range: how many heads it stands for. Only a `folded`
   * account carries any, and a folded head opens nothing — it has no identity
   * and no gesture, because the one way past a fold is the whole layer.
   */
  folded: number | null;
}

export type QuickLookFlag = "dictionary";

export interface QuickLookCell {
  row: number;
  column: number;
  load: QuickLookLoad;
  identity: QuickLookIdentity | null;
  flags: QuickLookFlag[];
  /**
   * A non-additive population beneath an exact cell, counted in one of the
   * account's own axis words; absent on folded cells and on any cell that
   * stands for more than one node, because a distinct count is neither summed
   * nor inherited from one member of a range.
   */
  nestedCount?: { kind: QuickLookAxisKind; count: number };
}

export interface QuickLookRibbonMember {
  key: string;
  label: string;
  /** The member's own lead reading, verbatim. */
  lead: string;
  bytes: number;
  identity: QuickLookIdentity | null;
  folded: number | null;
}

export interface QuickLookRibbonHead {
  key: string;
  kind: "footer" | "columnIndex" | "offsetIndex" | "bloomFilters";
  label: string;
  lead: string | null;
  bytes: number;
  members: QuickLookRibbonMember[];
  /** Consecutive memberless heads with `chain: true` are drawn joined by an arrow. */
  chain: boolean;
}

/**
 * What a filter kept, counted in members and before anything folded.
 *
 * Members rather than drawn heads: a filtered account that folded 300 matching
 * partitions into 24 ranges still matched 300 of them, and "24 of 5,000" would
 * state the bound where the reader asked about the table.
 */
export interface QuickLookRowFilter {
  /** The text the rows were matched against, trimmed as the subject carries it. */
  text: string;
  matched: number;
  of: number;
}

/**
 * The scale a filtered picture is coloured on: the WHOLE subject's load and the
 * crossings it is spread over (the owner's decision of 2026-09-12).
 *
 * A filtered picture that recomputed its even share over the rows that survived
 * would recolour every cell as the list shortened, and a coordinate that reads
 * red beside three peers and yellow beside five hundred is a reading of the
 * filter rather than of the table. `crossings` counts the crossings the whole
 * subject's cells occupy, which is what `evenShare` divides by.
 */
export interface QuickLookScale {
  load: QuickLookLoad;
  crossings: number;
}

export type QuickLookCoverage =
  | { kind: "complete"; leaves: number }
  | { kind: "notApplicable"; reason: string }
  | { kind: "notRetained"; axis: string; attempted: number; limit: number }
  | { kind: "unavailable"; reason: string };

export interface QuickLookAccount {
  subject: QuickLookSubject;
  /** Which of the two states this account is; it decides which bounds hold it. */
  detail: QuickLookDetail;
  rowKind: QuickLookAxisKind;
  columnKind: QuickLookAxisKind;
  rowsNative: boolean;
  columnsNative: boolean;
  leafKind: QuickLookLeafKind;
  recordWord: QuickLookRecordWord;
  rows: QuickLookHead[];
  columns: QuickLookHead[];
  cells: QuickLookCell[];
  /** Only on a `target` subject; a layer beneath it inherits nothing. */
  ribbon: QuickLookRibbonHead[] | null;
  /**
   * What the subject's row filter kept, and only when it carries one, so an
   * unfiltered account is the one this contract published before filters
   * existed.
   */
  rowFilter?: QuickLookRowFilter;
  /** The whole subject's scale, published under the same condition. */
  scale?: QuickLookScale;
  coverage: QuickLookCoverage;
  provenance: "accountDerived";
  /** Labels the account had to fold or omit, as terms the caption states. */
  notes: string[];
}

export interface QuickLookState {
  requestId: string;
  request: QuickLookRequest;
  data: QuickLookAccount | null;
  loading: boolean;
  error: string | null;
}
