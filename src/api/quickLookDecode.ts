/**
 * The strict decoder for one Quick Look Account (ADR-0087).
 *
 * A picture is a projection of what the Session already retained, so the
 * decoder's job is not to be lenient: an unknown axis word, a load that is not
 * a number, a cell that names a row the account does not carry, or an axis
 * longer than the projection is allowed to publish are all evidence that the
 * payload and this contract have drifted apart. Every one of them throws, in
 * the style `paimonDecode.ts` established — a half-decoded account would draw a
 * picture that looks complete and is not, which is the one failure the Account
 * Grid's coverage vocabulary cannot state.
 */
import type {
  PaimonBucketCoordinateReference,
  PaimonDataFileIdentityReference,
  PaimonPartitionReference,
  QuickLookAccount,
  QuickLookAxisKind,
  QuickLookCell,
  QuickLookCoverage,
  QuickLookDetail,
  QuickLookFlag,
  QuickLookHead,
  QuickLookIdentity,
  QuickLookLeafKind,
  QuickLookLoad,
  QuickLookRecordWord,
  QuickLookRequest,
  QuickLookRibbonHead,
  QuickLookRibbonMember,
  QuickLookSubject,
} from "../types";
import { normalizePaimonReference } from "./paimonDecode";

/**
 * The bounds one zero-I/O projection may publish, mirrored in
 * `docs/ARCHITECTURE.md` "Capacity and performance limits".
 *
 * They are here rather than in the native payload because they are the
 * contract, not a reading: a projection that exceeded one did not produce a
 * larger account, it produced an invalid one.
 *
 * Two sets, one per state of detail (ADR-0087, Phase 7). A `folded` account is
 * the whole layer elided into at most 24 × 48 ranges and never capped beneath
 * them; an `all` account elides nothing, so its bounds are the largest picture
 * a card will draw and beyond them the projection answers `notRetained` rather
 * than publishing a prefix.
 */
export const QUICK_LOOK_LIMITS = {
  foldedRows: 24,
  foldedColumns: 48,
  foldedCells: 1_152,
  allRows: 2_048,
  allColumns: 256,
  allCells: 32_768,
  ribbonHeads: 16,
  ribbonMembers: 12,
  /** UTF-8 bytes, because the field carries verbatim evidence. */
  labelBytes: 128,
  leadBytes: 64,
} as const;

/** The three bounds the account's own state of detail is held to. */
function boundsOf(detail: QuickLookDetail): {
  rows: number;
  columns: number;
  cells: number;
} {
  return detail === "folded"
    ? {
        rows: QUICK_LOOK_LIMITS.foldedRows,
        columns: QUICK_LOOK_LIMITS.foldedColumns,
        cells: QUICK_LOOK_LIMITS.foldedCells,
      }
    : {
        rows: QUICK_LOOK_LIMITS.allRows,
        columns: QUICK_LOOK_LIMITS.allColumns,
        cells: QUICK_LOOK_LIMITS.allCells,
      };
}

const DETAILS = ["folded", "all"] as const satisfies readonly QuickLookDetail[];

const AXIS_KINDS = [
  "rowGroup", "column", "page", "pagePosition",
  "stripe", "streamKind",
  "blockRange", "sizeBand",
  "partition", "bucket", "level",
  "fileClass", "fileRole",
] as const satisfies readonly QuickLookAxisKind[];

const LEAF_KINDS = [
  "dataFile", "page", "stream", "block", "file",
] as const satisfies readonly QuickLookLeafKind[];

const RECORD_WORDS = [
  "physicalRecords", "rows", "values", "objects",
] as const satisfies readonly QuickLookRecordWord[];

const FLAGS = [
  "deletionVector", "deleteFile", "pendingClean", "dictionary",
] as const satisfies readonly QuickLookFlag[];

const RIBBON_HEAD_KINDS = [
  "snapshot", "schema", "manifestList", "indexManifest",
  "footer", "columnIndex", "offsetIndex", "bloomFilters",
  "postscript", "fileFooter", "stripeStatistics", "stripeFooters",
  "header", "writerSchema",
  "tableMetadata", "manifestGroup",
  "pointer", "checkpointGroup", "commitGroup",
  "properties", "timeline", "metadataTable",
] as const satisfies readonly QuickLookRibbonHead["kind"][];

const SUBJECT_KINDS = [
  "target",
  "parquetRowGroup",
  "parquetColumnChunk",
  "orcStripe",
  "orcColumn",
  "paimonPartition",
  "paimonBucket",
] as const satisfies readonly QuickLookSubject["kind"][];

const IDENTITY_KINDS = [
  "parquetRowGroup", "parquetColumnChunk", "parquetPage", "parquetColumn",
  "orcStripe", "orcColumn", "orcStream",
  "avroBlock",
  "paimonPartition", "paimonBucket", "paimonDataFile",
] as const satisfies readonly QuickLookIdentity["kind"][];

const utf8 = new TextEncoder();

function object(value: unknown, label: string): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new Error(`Quick Look ${label} must be an object`);
  }
  return value as Record<string, unknown>;
}

function list(value: unknown, label: string): unknown[] {
  if (!Array.isArray(value)) throw new Error(`Quick Look ${label} must be an array`);
  return value;
}

function bounded(values: unknown[], limit: number, label: string): unknown[] {
  if (values.length > limit) {
    throw new Error(
      `Quick Look ${label} carries ${values.length} items beyond its ${limit} limit`,
    );
  }
  return values;
}

function string(value: unknown, label: string): string {
  if (typeof value !== "string" || value.length === 0) {
    throw new Error(`Quick Look ${label} must be a non-empty string`);
  }
  return value;
}

/** Verbatim evidence, bounded in the unit the contract states. */
function evidenceText(value: unknown, limitBytes: number, label: string): string {
  const text = string(value, label);
  if (utf8.encode(text).length > limitBytes) {
    throw new Error(`Quick Look ${label} exceeds ${limitBytes} UTF-8 bytes`);
  }
  return text;
}

function boolean(value: unknown, label: string): boolean {
  if (typeof value !== "boolean") throw new Error(`Quick Look ${label} must be boolean`);
  return value;
}

function unsignedInteger(value: unknown, label: string): number {
  if (!Number.isSafeInteger(value) || (value as number) < 0) {
    throw new Error(`Quick Look ${label} must be a non-negative safe integer`);
  }
  return value as number;
}

function nullableUnsignedInteger(value: unknown, label: string): number | null {
  return value === null || value === undefined ? null : unsignedInteger(value, label);
}

function enumValue<T extends string>(
  value: unknown,
  values: readonly T[],
  label: string,
): T {
  if (typeof value !== "string" || !values.includes(value as T)) {
    throw new Error(`Quick Look ${label} is unsupported`);
  }
  return value as T;
}

function partitionReference(value: unknown): PaimonPartitionReference {
  return normalizePaimonReference(value, "partition");
}

function bucketReference(value: unknown): PaimonBucketCoordinateReference {
  return normalizePaimonReference(value, "bucket-coordinate");
}

function dataFileReference(value: unknown): PaimonDataFileIdentityReference {
  return normalizePaimonReference(value, "data-file-identity");
}

export function normalizeQuickLookSubject(value: unknown): QuickLookSubject {
  const raw = object(value, "subject");
  const kind = enumValue(raw.kind, SUBJECT_KINDS, "subject kind");
  switch (kind) {
    case "target":
      return { kind };
    case "parquetRowGroup":
      return { kind, rowGroup: unsignedInteger(raw.rowGroup, "subject Row Group") };
    case "parquetColumnChunk":
      return {
        kind,
        rowGroup: unsignedInteger(raw.rowGroup, "subject Row Group"),
        column: unsignedInteger(raw.column, "subject column"),
      };
    case "orcStripe":
      return { kind, stripe: unsignedInteger(raw.stripe, "subject stripe") };
    case "orcColumn":
      return {
        kind,
        stripe: unsignedInteger(raw.stripe, "subject stripe"),
        column: unsignedInteger(raw.column, "subject column"),
      };
    case "paimonPartition":
      return { kind, partitionReference: partitionReference(raw.partitionReference) };
    case "paimonBucket":
      return {
        kind,
        bucketCoordinateReference: bucketReference(raw.bucketCoordinateReference),
      };
  }
}

function normalizeLoad(value: unknown, label: string): QuickLookLoad {
  const raw = object(value, `${label} load`);
  return {
    bytes: unsignedInteger(raw.bytes, `${label} bytes`),
    records: nullableUnsignedInteger(raw.records, `${label} records`),
    deleteRecords: nullableUnsignedInteger(raw.deleteRecords, `${label} delete records`),
    leaves: unsignedInteger(raw.leaves, `${label} leaves`),
  };
}

function normalizeIdentity(value: unknown): QuickLookIdentity | null {
  if (value === null || value === undefined) return null;
  const raw = object(value, "identity");
  const kind = enumValue(raw.kind, IDENTITY_KINDS, "identity kind");
  switch (kind) {
    case "parquetRowGroup":
      return { kind, rowGroup: unsignedInteger(raw.rowGroup, "identity Row Group") };
    case "parquetColumnChunk":
      return {
        kind,
        rowGroup: unsignedInteger(raw.rowGroup, "identity Row Group"),
        column: unsignedInteger(raw.column, "identity column"),
      };
    case "parquetPage":
      return {
        kind,
        rowGroup: unsignedInteger(raw.rowGroup, "identity Row Group"),
        column: unsignedInteger(raw.column, "identity column"),
        page: unsignedInteger(raw.page, "identity Page"),
      };
    // A leaf column's Schema field id is verbatim evidence — the column's own
    // dotted path — so it is bounded in the unit a label is bounded in rather
    // than left to whatever a deeply nested schema writes.
    case "parquetColumn":
      return {
        kind,
        column: unsignedInteger(raw.column, "identity column"),
        fieldId: evidenceText(
          raw.fieldId,
          QUICK_LOOK_LIMITS.labelBytes,
          "identity Schema field id",
        ),
      };
    case "orcStripe":
      return { kind, stripe: unsignedInteger(raw.stripe, "identity stripe") };
    case "orcColumn":
      return {
        kind,
        stripe: unsignedInteger(raw.stripe, "identity stripe"),
        column: unsignedInteger(raw.column, "identity column"),
      };
    case "orcStream":
      return {
        kind,
        stripe: unsignedInteger(raw.stripe, "identity stripe"),
        stream: unsignedInteger(raw.stream, "identity stream"),
      };
    case "avroBlock":
      return { kind, block: unsignedInteger(raw.block, "identity block") };
    case "paimonPartition":
      return {
        kind,
        partitionReference: partitionReference(raw.partitionReference),
        label: evidenceText(raw.label, QUICK_LOOK_LIMITS.labelBytes, "identity label"),
      };
    case "paimonBucket":
      return {
        kind,
        partitionReference: partitionReference(raw.partitionReference),
        bucketCoordinateReference: bucketReference(raw.bucketCoordinateReference),
        mode: enumValue(
          raw.mode,
          ["fixed", "dynamic", "unaware", "postpone"] as const,
          "identity bucket mode",
        ),
        bucketId: unsignedInteger(raw.bucketId, "identity bucket id"),
      };
    case "paimonDataFile":
      return {
        kind,
        dataFileIdentityReference: dataFileReference(raw.dataFileIdentityReference),
        fileName: evidenceText(
          raw.fileName,
          QUICK_LOOK_LIMITS.labelBytes,
          "identity file name",
        ),
      };
  }
}

function normalizeHead(
  value: unknown,
  axis: string,
  detail: QuickLookDetail,
): QuickLookHead {
  const raw = object(value, `${axis} head`);
  const folded = nullableUnsignedInteger(raw.folded, `${axis} folded count`);
  if (folded !== null && folded < 1) {
    throw new Error(`Quick Look ${axis} range stands for no heads`);
  }
  // The owner's rule (ADR-0087, Phase 7): once the reader has asked for all,
  // nothing may be elided any more. A fold on an `all` account is exactly the
  // mixed state the rule forbids, and it would draw as a head the reader has
  // no way past.
  if (folded !== null && detail === "all") {
    throw new Error(`Quick Look ${axis} axis folds a head on an account that elides nothing`);
  }
  const identity = normalizeIdentity(raw.identity);
  // A range stands for several heads, so it cannot carry one head's identity.
  // Publishing the first member's would make a fold silently openable as if it
  // were the thing it summarises.
  if (folded !== null && identity !== null) {
    throw new Error(`Quick Look ${axis} range carries a single head's identity`);
  }
  return {
    key: string(raw.key, `${axis} head key`),
    label: evidenceText(raw.label, QUICK_LOOK_LIMITS.labelBytes, `${axis} head label`),
    short: evidenceText(raw.short, QUICK_LOOK_LIMITS.labelBytes, `${axis} head short label`),
    load: normalizeLoad(raw.load, `${axis} head`),
    identity,
    folded,
  };
}

function normalizeCell(value: unknown, rows: number, columns: number): QuickLookCell {
  const raw = object(value, "cell");
  const row = unsignedInteger(raw.row, "cell row");
  const column = unsignedInteger(raw.column, "cell column");
  if (row >= rows || column >= columns) {
    throw new Error("Quick Look cell addresses an axis position this account does not carry");
  }
  const load = normalizeLoad(raw.load, "cell");
  const identity = normalizeIdentity(raw.identity);
  // The shape, not one format's reading of it: a nested count is a population
  // counted in one of the account's own axis words, beneath one cell that is
  // one node. It can never exceed the leaves that cell holds, it is zero
  // exactly when the cell holds nothing, and a cell that opens nothing stands
  // for more than one node — which is the case the contract has no count for.
  let nestedCount: QuickLookCell["nestedCount"];
  if (raw.nestedCount !== undefined) {
    const nested = object(raw.nestedCount, "cell nested count");
    const kind = enumValue(nested.kind, AXIS_KINDS, "cell nested axis kind");
    const count = unsignedInteger(nested.count, "cell nested count");
    if (identity === null || count > load.leaves || (count === 0) !== (load.leaves === 0)) {
      throw new Error("Quick Look nested count disagrees with the exact cell it counts");
    }
    nestedCount = { kind, count };
  }
  return {
    row,
    column,
    load,
    identity,
    flags: list(raw.flags, "cell flags").map((flag) => enumValue(flag, FLAGS, "cell flag")),
    ...(nestedCount ? { nestedCount } : {}),
  };
}

function normalizeRibbonMember(value: unknown): QuickLookRibbonMember {
  const raw = object(value, "ribbon member");
  const folded = nullableUnsignedInteger(raw.folded, "ribbon member folded count");
  if (folded !== null && folded < 1) {
    throw new Error("Quick Look ribbon range stands for no members");
  }
  return {
    key: string(raw.key, "ribbon member key"),
    label: evidenceText(raw.label, QUICK_LOOK_LIMITS.labelBytes, "ribbon member label"),
    lead: evidenceText(raw.lead, QUICK_LOOK_LIMITS.leadBytes, "ribbon member lead"),
    bytes: unsignedInteger(raw.bytes, "ribbon member bytes"),
    identity: normalizeIdentity(raw.identity),
    folded,
  };
}

function normalizeRibbonHead(value: unknown): QuickLookRibbonHead {
  const raw = object(value, "ribbon head");
  const members = bounded(
    list(raw.members, "ribbon head members"),
    QUICK_LOOK_LIMITS.ribbonMembers,
    "ribbon head members",
  );
  return {
    key: string(raw.key, "ribbon head key"),
    kind: enumValue(raw.kind, RIBBON_HEAD_KINDS, "ribbon head kind"),
    label: evidenceText(raw.label, QUICK_LOOK_LIMITS.labelBytes, "ribbon head label"),
    lead: raw.lead === null || raw.lead === undefined
      ? null
      : evidenceText(raw.lead, QUICK_LOOK_LIMITS.leadBytes, "ribbon head lead"),
    bytes: unsignedInteger(raw.bytes, "ribbon head bytes"),
    members: members.map(normalizeRibbonMember),
    chain: boolean(raw.chain, "ribbon head chain"),
  };
}

function normalizeCoverage(value: unknown): QuickLookCoverage {
  const raw = object(value, "coverage");
  const kind = enumValue(
    raw.kind,
    ["complete", "notApplicable", "notRetained", "unavailable"] as const,
    "coverage kind",
  );
  switch (kind) {
    case "complete":
      return { kind, leaves: unsignedInteger(raw.leaves, "coverage leaves") };
    case "notApplicable":
      return { kind, reason: string(raw.reason, "coverage reason") };
    case "notRetained":
      return {
        kind,
        axis: string(raw.axis, "coverage axis"),
        attempted: unsignedInteger(raw.attempted, "coverage attempted"),
        limit: unsignedInteger(raw.limit, "coverage limit"),
      };
    case "unavailable":
      return { kind, reason: string(raw.reason, "coverage reason") };
  }
}

export function normalizeQuickLookAccount(raw: unknown): QuickLookAccount {
  const value = object(raw, "account");
  const subject = normalizeQuickLookSubject(value.subject);
  // The account's own state of detail decides which bounds hold it: the folded
  // form is 24 × 48 by construction, the un-elided one is the largest picture a
  // card will draw. Validating against one set for both would either admit a
  // folded account nobody can draw or refuse an `all` account that is exactly
  // what the reader asked for.
  const detail = enumValue(value.detail, DETAILS, "detail");
  const bounds = boundsOf(detail);
  const rows = bounded(
    list(value.rows, "row axis"),
    bounds.rows,
    "row axis",
  ).map((head) => normalizeHead(head, "row", detail));
  const columns = bounded(
    list(value.columns, "column axis"),
    bounds.columns,
    "column axis",
  ).map((head) => normalizeHead(head, "column", detail));
  const cells = bounded(
    list(value.cells, "cells"),
    bounds.cells,
    "cells",
  ).map((cell) => normalizeCell(cell, rows.length, columns.length));
  // A count beneath a crossing either of whose heads is a range would be a
  // reading the fold invented: the cell stands for several members, and a
  // distinct population is neither summed nor inherited from one of them.
  for (const cell of cells) {
    if (cell.nestedCount
      && (rows[cell.row].folded !== null || columns[cell.column].folded !== null)) {
      throw new Error("Quick Look nested count cannot describe a folded crossing");
    }
  }
  // The ribbon is the target's own lineage. A layer beneath it inherits
  // nothing, so a ribbon arriving on one is a projection that lost track of
  // whose metadata it was reading.
  const ribbon = value.ribbon === null || value.ribbon === undefined
    ? null
    : bounded(
        list(value.ribbon, "ribbon"),
        QUICK_LOOK_LIMITS.ribbonHeads,
        "ribbon",
      ).map(normalizeRibbonHead);
  if (ribbon !== null && subject.kind !== "target") {
    throw new Error("Quick Look ribbon belongs to a target, not to a layer beneath it");
  }
  if (value.provenance !== "accountDerived") {
    throw new Error("Quick Look account provenance must be accountDerived");
  }
  return {
    subject,
    detail,
    rowKind: enumValue(value.rowKind, AXIS_KINDS, "row axis kind"),
    columnKind: enumValue(value.columnKind, AXIS_KINDS, "column axis kind"),
    rowsNative: boolean(value.rowsNative, "row axis nativeness"),
    columnsNative: boolean(value.columnsNative, "column axis nativeness"),
    leafKind: enumValue(value.leafKind, LEAF_KINDS, "leaf kind"),
    recordWord: enumValue(value.recordWord, RECORD_WORDS, "record word"),
    rows,
    columns,
    cells,
    ribbon,
    coverage: normalizeCoverage(value.coverage),
    provenance: "accountDerived",
    notes: list(value.notes, "notes").map((note) => string(note, "note")),
  };
}

/**
 * The stable key one account is held under, in the Session's `quickLook` map
 * and in the Tab's expanded set.
 *
 * Every variable-length part is length-prefixed rather than delimited, so two
 * different requests cannot collide by containing the separator: a File
 * Reference is an opaque string this module does not own the grammar of, and a
 * key that can collide is a picture drawn for the wrong subject.
 *
 * The detail is part of the key because the two states of one subject are two
 * accounts: the Route asks for `folded`, the strip asks for `all`, and both
 * live in the Session at once so the reader can be handed the elided picture
 * back without a second projection.
 */
export function quickLookKey(
  request: QuickLookRequest,
  fileReference?: string,
): string {
  const scope = fileReference === undefined ? "-" : sized(fileReference);
  return `${scope}|${subjectKey(request.subject)}|${request.detail}`;
}

function sized(value: string): string {
  return `${value.length}:${value}`;
}

function subjectKey(subject: QuickLookSubject): string {
  switch (subject.kind) {
    case "target":
      return "target";
    case "parquetRowGroup":
      return `parquetRowGroup:${subject.rowGroup}`;
    case "parquetColumnChunk":
      return `parquetColumnChunk:${subject.rowGroup}:${subject.column}`;
    case "orcStripe":
      return `orcStripe:${subject.stripe}`;
    case "orcColumn":
      return `orcColumn:${subject.stripe}:${subject.column}`;
    case "paimonPartition":
      return `paimonPartition:${sized(subject.partitionReference)}`;
    case "paimonBucket":
      return `paimonBucket:${sized(subject.bucketCoordinateReference)}`;
  }
}
