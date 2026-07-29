export type SectionKey =
  | "overview"
  | "schema"
  | "row-groups"
  | "columns"
  | "query"
  | "plan"
  | "results"
  | "arrow";

export interface SchemaField {
  id: string;
  name: string;
  logicalType: string;
  physicalType: string;
  repetition: "REQUIRED" | "OPTIONAL" | "REPEATED";
  fieldId?: number;
  children?: SchemaField[];
}

export interface FileOverview {
  sessionId: string;
  sourceName: string;
  sourcePath: string;
  sourceRevision: string;
  fileSize: number;
  parquetVersion: string;
  createdBy: string;
  rowCount: number;
  rowGroupCount: number;
  leafColumnCount: number;
  compressedBytes: number;
  uncompressedBytes: number;
  footerBytes: number;
  modifiedAt: string;
  codecSummary: string[];
  hasColumnIndex: boolean;
  hasOffsetIndex: boolean;
  hasBloomFilter: boolean;
  schema: SchemaField[];
  warnings: string[];
}

export interface RowGroup {
  ordinal: number;
  rows: number;
  columns: number;
  compressedBytes: number;
  uncompressedBytes: number;
  offset: number;
  totalByteSize: number;
  indexCoverage: number;
  bloomCoverage: number;
  sortKey?: string;
}

export interface ColumnChunk {
  rowGroup: number;
  ordinal: number;
  path: string;
  physicalType: string;
  logicalType: string;
  codec: string;
  encodings: string[];
  values: number;
  nullCount: number | null;
  compressedBytes: number;
  uncompressedBytes: number;
  dataOffset: number;
  min: string;
  max: string;
  columnIndex: "Loaded" | "NotLoaded" | "NotPresent";
  offsetIndex: "Loaded" | "NotLoaded" | "NotPresent";
  bloomFilter: "Loaded" | "NotLoaded" | "NotPresent";
}

export interface ColumnChunkPage {
  offset: number;
  limit: number;
  total: number;
  items: ColumnChunk[];
}

export interface ResultColumn {
  name: string;
  type: string;
}

export interface ArrowBatchSummary {
  id: string;
  partition: number;
  sequence: number;
  rows: number;
  columns: number;
  logicalBytes: number;
  allocationBytes: number;
  nullCount: number;
  schemaFingerprint: string;
  layoutSignature: string;
}

export interface QueryResult {
  runId: string;
  status: "completed" | "failed" | "cancelled";
  durationMs: number;
  sql: string;
  logicalPlan: string;
  physicalPlan: string;
  metricsPlan: string;
  columns: ResultColumn[];
  rows: Array<Array<string | number | boolean | null>>;
  totalRows: number;
  totalBatches: number;
  batches: ArrowBatchSummary[];
}

export interface InspectorData {
  overview: FileOverview | null;
  rowGroups: RowGroup[];
  rowGroupOffset: number;
  rowGroupLimit: number;
  rowGroupTotal: number;
  columnChunks: Record<number, ColumnChunkPage>;
  query: QueryResult | null;
}

export interface InspectorActions {
  pickFile(): Promise<void>;
  selectSection(section: SectionKey): void;
  loadRowGroupPage(offset: number): Promise<void>;
  selectRowGroup(ordinal: number): Promise<void>;
  loadColumnChunkPage(rowGroup: number, offset: number): Promise<void>;
  selectColumn(column: ColumnChunk): void;
  runQuery(sql: string): Promise<void>;
}

export interface InspectorUiState {
  activeSection: SectionKey;
  selectedRowGroup: number | null;
  selectedColumn: ColumnChunk | null;
  busy: "opening" | "row-groups" | "columns" | "query" | null;
  error: string | null;
}

export interface WorkbenchProps {
  data: InspectorData;
  ui: InspectorUiState;
  actions: InspectorActions;
}
