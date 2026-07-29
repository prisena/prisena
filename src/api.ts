import { invoke } from "@tauri-apps/api/core";
import {
  makeMockColumnChunks,
  mockDelay,
  mockOverview,
  mockQueryResult,
  mockRowGroups,
} from "./mockData";
import type {
  ArrowBatchSummary,
  ColumnChunk,
  FileOverview,
  QueryResult,
  ResultColumn,
  RowGroup,
  SchemaField,
} from "./types";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export interface Page<T> {
  offset: number;
  limit: number;
  total: number;
  items: T[];
}

export interface PickResult {
  canceled: boolean;
  file: FileOverview | null;
}

export const isTauri = () => Boolean(window.__TAURI_INTERNALS__);

const number = (value: unknown, fallback = 0) =>
  typeof value === "number" && Number.isFinite(value) ? value : fallback;

const text = (value: unknown, fallback = "") =>
  typeof value === "string" ? value : fallback;

const record = (value: unknown): Record<string, unknown> =>
  value && typeof value === "object" ? (value as Record<string, unknown>) : {};

const array = (value: unknown): unknown[] => (Array.isArray(value) ? value : []);

function normalizeSchemaField(value: unknown, prefix = "field"): SchemaField {
  const raw = record(value);
  const name = text(raw.name, prefix);
  const repetition = text(raw.repetition).toUpperCase();
  return {
    id: text(raw.id, `${prefix}.${name}`),
    name,
    logicalType: text(raw.dataType ?? raw.logicalType, "Unknown"),
    physicalType: text(raw.physicalType, "DERIVED"),
    repetition:
      repetition === "REQUIRED" || repetition === "REPEATED"
        ? repetition
        : raw.nullable === false
          ? "REQUIRED"
          : "OPTIONAL",
    fieldId: typeof raw.fieldId === "number" ? raw.fieldId : undefined,
    children: array(raw.children).map((child, index) =>
      normalizeSchemaField(child, `${prefix}.${index}`),
    ),
  };
}

function normalizeOverview(value: unknown): FileOverview | null {
  const envelope = record(value);
  if (envelope.canceled === true) return null;
  const raw = record(envelope.file ?? envelope.overview ?? value);
  if (Object.keys(raw).length === 0) return null;
  const path = text(raw.path ?? raw.sourcePath, "Local Parquet");
  const arrowSchema = array(raw.arrowSchema ?? raw.schema);
  return {
    sessionId: text(raw.sessionId, path),
    sourceName: text(raw.name ?? raw.sourceName, path.split("/").pop() ?? "Parquet source"),
    sourcePath: path,
    sourceRevision: text(raw.sourceRevision, "observed local revision"),
    fileSize: number(raw.sizeBytes ?? raw.fileSize),
    parquetVersion: text(raw.parquetVersion, "unknown"),
    createdBy: text(raw.createdBy, "unknown writer"),
    rowCount: number(raw.rowCount),
    rowGroupCount: number(raw.rowGroupCount),
    leafColumnCount: number(raw.leafColumnCount, arrowSchema.length),
    compressedBytes: number(raw.compressedBytes ?? raw.sizeBytes ?? raw.fileSize),
    uncompressedBytes: number(
      raw.uncompressedBytes,
      number(raw.sizeBytes ?? raw.fileSize),
    ),
    footerBytes: number(raw.footerBytes),
    modifiedAt: text(raw.modifiedAt, "observed now"),
    codecSummary: array(raw.codecSummary).map((item) => text(item)).filter(Boolean),
    hasColumnIndex: raw.hasColumnIndex !== false,
    hasOffsetIndex: raw.hasOffsetIndex !== false,
    hasBloomFilter: raw.hasBloomFilter === true,
    schema: arrowSchema.map((field, index) => normalizeSchemaField(field, `root.${index}`)),
    warnings: array(raw.warnings).map((item) => text(item)).filter(Boolean),
  };
}

function normalizeRowGroup(value: unknown): RowGroup {
  const raw = record(value);
  const compressedBytes = number(raw.compressedSize ?? raw.compressedBytes);
  const totalByteSize = number(raw.totalByteSize, compressedBytes);
  return {
    ordinal: number(raw.index ?? raw.ordinal),
    rows: number(raw.numRows ?? raw.rows),
    columns: number(raw.columnCount ?? raw.columns),
    compressedBytes,
    uncompressedBytes: number(raw.uncompressedBytes, totalByteSize),
    offset: number(raw.fileOffset ?? raw.offset),
    totalByteSize,
    indexCoverage: number(raw.indexCoverage, 1),
    bloomCoverage: number(raw.bloomCoverage),
    sortKey: text(raw.sortKey) || undefined,
  };
}

function availability(offset: unknown, length: unknown) {
  return number(offset, -1) >= 0 || number(length) > 0 ? "NotLoaded" : "NotPresent";
}

function normalizeAvailability(value: unknown, offset: unknown, length: unknown) {
  if (value === "Loaded" || value === "NotLoaded" || value === "NotPresent") {
    return value;
  }
  return availability(offset, length);
}

function normalizeColumnChunk(value: unknown, rowGroup: number): ColumnChunk {
  const raw = record(value);
  const stats = record(raw.statistics);
  return {
    rowGroup,
    ordinal: number(raw.index ?? raw.ordinal),
    path: text(raw.path, `column_${number(raw.index ?? raw.ordinal)}`),
    physicalType: text(raw.physicalType, "UNKNOWN"),
    logicalType: text(raw.logicalType, "—"),
    codec: text(raw.compression ?? raw.codec, "UNCOMPRESSED"),
    encodings: array(raw.encodings).map((item) => text(item)).filter(Boolean),
    values: number(raw.numValues ?? raw.values),
    nullCount:
      typeof stats.nullCount === "number"
        ? stats.nullCount
        : typeof raw.nullCount === "number"
          ? raw.nullCount
          : null,
    compressedBytes: number(raw.compressedSize ?? raw.compressedBytes),
    uncompressedBytes: number(raw.uncompressedSize ?? raw.uncompressedBytes),
    dataOffset: number(raw.dataPageOffset ?? raw.dataOffset ?? raw.byteStart),
    min: text(stats.min ?? raw.min, "—"),
    max: text(stats.max ?? raw.max, "—"),
    columnIndex: normalizeAvailability(
      raw.columnIndex,
      raw.columnIndexOffset,
      raw.columnIndexLength,
    ),
    offsetIndex: normalizeAvailability(
      raw.offsetIndex,
      raw.offsetIndexOffset,
      raw.offsetIndexLength,
    ),
    bloomFilter: normalizeAvailability(
      raw.bloomFilter,
      raw.bloomFilterOffset,
      raw.bloomFilterLength,
    ),
  };
}

function normalizeResultColumn(value: unknown): ResultColumn {
  const raw = record(value);
  return {
    name: text(raw.name, "column"),
    type: text(raw.dataType ?? raw.type, "Unknown"),
  };
}

function normalizeBatch(value: unknown): ArrowBatchSummary {
  const raw = record(value);
  const index = number(raw.index ?? raw.sequence);
  return {
    id: text(raw.id, `batch-${index}`),
    partition: number(raw.partition),
    sequence: index,
    rows: number(raw.rowCount ?? raw.rows),
    columns: number(raw.columnCount ?? raw.columns),
    logicalBytes: number(raw.logicalBytes ?? raw.memoryBytes),
    allocationBytes: number(raw.allocationBytes ?? raw.memoryBytes),
    nullCount: number(raw.nullCount),
    schemaFingerprint: text(raw.schemaFingerprint, "captured schema"),
    layoutSignature: text(raw.layoutSignature, `layout-${index}`),
  };
}

function normalizeQuery(value: unknown, sql: string): QueryResult {
  const raw = record(value);
  const preview = record(raw.preview);
  const batches = array(raw.batches).map(normalizeBatch);
  const rows = array(preview.rows ?? raw.rows).map((row) =>
    array(row).map((cell) =>
      typeof cell === "string" ||
      typeof cell === "number" ||
      typeof cell === "boolean" ||
      cell === null
        ? cell
        : JSON.stringify(cell),
    ),
  );
  return {
    runId: text(raw.runId, `run · ${new Date().toLocaleTimeString()}`),
    status: raw.status === "failed" || raw.status === "cancelled" ? raw.status : "completed",
    durationMs: number(raw.elapsedMs ?? raw.durationMs),
    sql: text(raw.sql, sql),
    logicalPlan: text(raw.optimizedLogicalPlan ?? raw.logicalPlan, "Logical plan unavailable"),
    physicalPlan: text(raw.physicalPlan, "Physical plan unavailable"),
    metricsPlan: text(raw.physicalPlanWithMetrics ?? raw.metricsPlan, "Metrics unavailable"),
    columns: array(preview.columns ?? raw.columns).map(normalizeResultColumn),
    rows,
    totalRows: number(raw.totalRows, rows.length),
    totalBatches: number(raw.totalBatches, batches.length),
    batches,
  };
}

export const inspectorApi = {
  async pickParquet(): Promise<PickResult> {
    if (!isTauri()) {
      return mockDelay({ canceled: false, file: mockOverview }, 340);
    }
    const raw = await invoke<unknown>("pick_parquet");
    const envelope = record(raw);
    return {
      canceled: envelope.canceled === true,
      file: normalizeOverview(raw),
    };
  },

  async getRowGroups(offset = 0, limit = 100): Promise<Page<RowGroup>> {
    if (!isTauri()) {
      return mockDelay({
        offset,
        limit,
        total: mockRowGroups.length,
        items: mockRowGroups.slice(offset, offset + limit),
      });
    }
    const raw = record(await invoke<unknown>("get_row_groups", { offset, limit }));
    return {
      offset: number(raw.offset, offset),
      limit: number(raw.limit, limit),
      total: number(raw.total),
      items: array(raw.items).map(normalizeRowGroup),
    };
  },

  async getColumnChunks(rowGroup: number, offset = 0, limit = 256): Promise<Page<ColumnChunk>> {
    if (!isTauri()) {
      const items = makeMockColumnChunks(rowGroup);
      return mockDelay({
        offset,
        limit,
        total: items.length,
        items: items.slice(offset, offset + limit),
      });
    }
    const raw = record(
      await invoke<unknown>("get_column_chunks", { rowGroup, offset, limit }),
    );
    return {
      offset: number(raw.offset, offset),
      limit: number(raw.limit, limit),
      total: number(raw.total),
      items: array(raw.items).map((item) => normalizeColumnChunk(item, rowGroup)),
    };
  },

  async runQuery(sql: string): Promise<QueryResult> {
    if (!isTauri()) return mockDelay({ ...mockQueryResult, sql }, 880);
    const raw = await invoke<unknown>("run_query", { sql, previewRows: 500 });
    return normalizeQuery(raw, sql);
  },
};
