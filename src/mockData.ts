import type {
  ArrowBatchSummary,
  ColumnChunk,
  FileOverview,
  QueryResult,
  RowGroup,
  SchemaField,
} from "./types";

const schema: SchemaField[] = [
  {
    id: "vendor_id",
    name: "vendor_id",
    logicalType: "Int32",
    physicalType: "INT32",
    repetition: "REQUIRED",
    fieldId: 1,
  },
  {
    id: "pickup_at",
    name: "pickup_at",
    logicalType: "Timestamp(Microsecond, UTC)",
    physicalType: "INT64",
    repetition: "REQUIRED",
    fieldId: 2,
  },
  {
    id: "dropoff_at",
    name: "dropoff_at",
    logicalType: "Timestamp(Microsecond, UTC)",
    physicalType: "INT64",
    repetition: "OPTIONAL",
    fieldId: 3,
  },
  {
    id: "passenger_count",
    name: "passenger_count",
    logicalType: "Int32",
    physicalType: "INT32",
    repetition: "OPTIONAL",
    fieldId: 4,
  },
  {
    id: "trip_distance",
    name: "trip_distance",
    logicalType: "Float64",
    physicalType: "DOUBLE",
    repetition: "REQUIRED",
    fieldId: 5,
  },
  {
    id: "fare_amount",
    name: "fare_amount",
    logicalType: "Decimal128(12, 2)",
    physicalType: "FIXED_LEN_BYTE_ARRAY(6)",
    repetition: "REQUIRED",
    fieldId: 6,
  },
  {
    id: "payment",
    name: "payment",
    logicalType: "Struct",
    physicalType: "GROUP",
    repetition: "OPTIONAL",
    fieldId: 7,
    children: [
      {
        id: "payment.type",
        name: "type",
        logicalType: "Dictionary(Int8, Utf8)",
        physicalType: "BYTE_ARRAY",
        repetition: "REQUIRED",
        fieldId: 8,
      },
      {
        id: "payment.tip_amount",
        name: "tip_amount",
        logicalType: "Decimal128(10, 2)",
        physicalType: "FIXED_LEN_BYTE_ARRAY(5)",
        repetition: "OPTIONAL",
        fieldId: 9,
      },
    ],
  },
  {
    id: "pickup_location",
    name: "pickup_location",
    logicalType: "Struct",
    physicalType: "GROUP",
    repetition: "REQUIRED",
    fieldId: 10,
    children: [
      {
        id: "pickup_location.zone_id",
        name: "zone_id",
        logicalType: "Int16",
        physicalType: "INT32",
        repetition: "REQUIRED",
        fieldId: 11,
      },
      {
        id: "pickup_location.borough",
        name: "borough",
        logicalType: "Utf8",
        physicalType: "BYTE_ARRAY",
        repetition: "OPTIONAL",
        fieldId: 12,
      },
    ],
  },
  {
    id: "route_segments",
    name: "route_segments",
    logicalType: "List<Utf8>",
    physicalType: "GROUP",
    repetition: "OPTIONAL",
    fieldId: 13,
    children: [
      {
        id: "route_segments.list.element",
        name: "element",
        logicalType: "Utf8",
        physicalType: "BYTE_ARRAY",
        repetition: "REPEATED",
        fieldId: 14,
      },
    ],
  },
];

export const mockOverview: FileOverview = {
  sessionId: "session_local_01",
  sourceName: "yellow_tripdata_2025-01.parquet",
  sourcePath: "/Users/you/Data/yellow_tripdata_2025-01.parquet",
  sourceRevision: "rev · 8f2a:35c1",
  fileSize: 9_842_319_221,
  parquetVersion: "2.6",
  createdBy: "parquet-rs 57.0.0",
  rowCount: 128_420_916,
  rowGroupCount: 320,
  leafColumnCount: 12,
  compressedBytes: 9_812_007_381,
  uncompressedBytes: 31_486_003_120,
  footerBytes: 482_116,
  modifiedAt: "2026-07-28 18:42:11",
  codecSummary: ["ZSTD", "RLE_DICTIONARY"],
  hasColumnIndex: true,
  hasOffsetIndex: true,
  hasBloomFilter: false,
  schema,
  warnings: ["Bloom filters are not present in 12/12 leaf columns"],
};

function wave(index: number, base: number, spread: number) {
  return Math.round(base + Math.sin(index * 0.73) * spread + (index % 7) * spread * 0.11);
}

export const mockRowGroups: RowGroup[] = Array.from({ length: 320 }, (_, ordinal) => {
  const rows = wave(ordinal, 401_315, 21_800);
  const compressedBytes = wave(ordinal, 30_580_000, 2_900_000);
  const uncompressedBytes = wave(ordinal, 98_200_000, 8_700_000);
  return {
    ordinal,
    rows,
    columns: 12,
    compressedBytes,
    uncompressedBytes,
    offset: 4 + ordinal * 30_650_000,
    totalByteSize: compressedBytes + 8_192,
    indexCoverage: ordinal % 17 === 0 ? 0.92 : 1,
    bloomCoverage: 0,
    sortKey: "pickup_at ASC",
  };
});

const leafFields = [
  ["vendor_id", "INT32", "Int32"],
  ["pickup_at", "INT64", "Timestamp(μs, UTC)"],
  ["dropoff_at", "INT64", "Timestamp(μs, UTC)"],
  ["passenger_count", "INT32", "Int32"],
  ["trip_distance", "DOUBLE", "Float64"],
  ["fare_amount", "FIXED_LEN_BYTE_ARRAY", "Decimal128(12,2)"],
  ["payment.type", "BYTE_ARRAY", "Dictionary(Int8, Utf8)"],
  ["payment.tip_amount", "FIXED_LEN_BYTE_ARRAY", "Decimal128(10,2)"],
  ["pickup_location.zone_id", "INT32", "Int16"],
  ["pickup_location.borough", "BYTE_ARRAY", "Utf8"],
  ["route_segments.list.element", "BYTE_ARRAY", "Utf8"],
  ["trip_id", "INT64", "UInt64"],
] as const;

export function makeMockColumnChunks(rowGroup: number): ColumnChunk[] {
  const group = mockRowGroups[rowGroup] ?? mockRowGroups[0];
  return leafFields.map(([path, physicalType, logicalType], ordinal) => {
    const share = 0.035 + ((ordinal * 13) % 17) * 0.006;
    const compressedBytes = Math.round(group.compressedBytes * share);
    const uncompressedBytes = Math.round(compressedBytes * (2.3 + (ordinal % 4) * 0.43));
    const isText = physicalType === "BYTE_ARRAY";
    return {
      rowGroup,
      ordinal,
      path,
      physicalType,
      logicalType,
      codec: "ZSTD",
      encodings: isText ? ["RLE", "RLE_DICTIONARY"] : ["RLE", "PLAIN"],
      values: group.rows + (path.includes("route") ? Math.round(group.rows * 0.84) : 0),
      nullCount: ordinal % 4 === 2 ? Math.round(group.rows * 0.013) : 0,
      compressedBytes,
      uncompressedBytes,
      dataOffset: group.offset + ordinal * Math.floor(group.compressedBytes / 12),
      min: minFor(path, rowGroup),
      max: maxFor(path, rowGroup),
      columnIndex: rowGroup % 17 === 0 && ordinal === 10 ? "NotPresent" : "NotLoaded",
      offsetIndex: "NotLoaded",
      bloomFilter: "NotPresent",
    };
  });
}

function minFor(path: string, group: number) {
  if (path.includes("pickup_at")) return `2025-01-${String(1 + (group % 28)).padStart(2, "0")} 00:00:02Z`;
  if (path.includes("distance")) return "0.0";
  if (path.includes("amount")) return "0.00";
  if (path.includes("borough")) return "Bronx";
  return String(group % 5);
}

function maxFor(path: string, group: number) {
  if (path.includes("pickup_at")) return `2025-01-${String(1 + (group % 28)).padStart(2, "0")} 01:08:41Z`;
  if (path.includes("distance")) return "83.42";
  if (path.includes("amount")) return "684.25";
  if (path.includes("borough")) return "Queens";
  return String(99 + (group % 19));
}

const boroughs = ["Manhattan", "Queens", "Brooklyn", "Bronx", "Staten Island"];

const resultRows = Array.from({ length: 1_200 }, (_, index) => {
  const borough = boroughs[index % boroughs.length];
  const trips = 2_814_332 - index * 1_173;
  const distance = (3.1 + (index % 29) * 0.071).toFixed(2);
  const p95 = (26.72 + (index % 31) * 0.14).toFixed(2);
  return [borough, `2025-01-${String(1 + (index % 28)).padStart(2, "0")}`, trips, distance, p95];
});

const batches: ArrowBatchSummary[] = Array.from({ length: 12 }, (_, index) => ({
  id: `batch-p${index % 4}-${String(index).padStart(3, "0")}`,
  partition: index % 4,
  sequence: Math.floor(index / 4),
  rows: index === 11 ? 80 : 128,
  columns: 5,
  logicalBytes: 10_448 + index * 192,
  allocationBytes: 12_288 + (index % 3) * 2_048,
  nullCount: index % 5,
  schemaFingerprint: "a19f·7c02·b911",
  layoutSignature: index % 5 === 0 ? "layout·dict-v2" : "layout·plain-v1",
}));

export const defaultSql = `SELECT
  pickup_location.borough AS borough,
  date_trunc('day', pickup_at) AS pickup_day,
  count(*) AS trips,
  avg(trip_distance) AS avg_distance,
  approx_percentile_cont(fare_amount, 0.95) AS fare_p95
FROM data
WHERE pickup_at >= timestamp '2025-01-01'
  AND pickup_at < timestamp '2025-02-01'
GROUP BY 1, 2
ORDER BY trips DESC`;

export const mockQueryResult: QueryResult = {
  runId: "run · 01JQ4Q7B",
  status: "completed",
  durationMs: 1_842,
  sql: defaultSql,
  logicalPlan: `Sort: count(*) DESC NULLS FIRST
  Projection: pickup_location.borough AS borough, date_trunc(Utf8(\"day\"), pickup_at) AS pickup_day, count(*) AS trips, avg(trip_distance) AS avg_distance, approx_percentile_cont(fare_amount, Float64(0.95)) AS fare_p95
    Aggregate: groupBy=[[pickup_location.borough, date_trunc(Utf8(\"day\"), pickup_at)]], aggr=[[count(*), avg(trip_distance), approx_percentile_cont(fare_amount, Float64(0.95))]]
      Filter: pickup_at >= TimestampMicrosecond(1735689600000000, Some(\"UTC\")) AND pickup_at < TimestampMicrosecond(1738368000000000, Some(\"UTC\"))
        TableScan: data projection=[pickup_at, trip_distance, fare_amount, pickup_location.borough]`,
  physicalPlan: `SortPreservingMergeExec: [trips@3 DESC], fetch=None
  SortExec: expr=[trips@3 DESC], preserve_partitioning=true
    ProjectionExec: expr=[borough@0, pickup_day@1, count(*)@2 AS trips, avg(trip_distance)@3 AS avg_distance, approx_percentile_cont(fare_amount)@4 AS fare_p95]
      AggregateExec: mode=FinalPartitioned, gby=[borough@0, pickup_day@1]
        CoalesceBatchesExec: target_batch_size=8192
          RepartitionExec: partitioning=Hash([borough@0, pickup_day@1], 8), input_partitions=8
            AggregateExec: mode=Partial, gby=[borough@3, date_trunc(day, pickup_at@0)]
              FilterExec: pickup_at@0 >= 1735689600000000 AND pickup_at@0 < 1738368000000000
                DataSourceExec: file_groups={8 groups: 320 files}, projection=[pickup_at, trip_distance, fare_amount, pickup_location.borough], file_type=parquet`,
  metricsPlan: `SortPreservingMergeExec  output_rows=1,200  elapsed_compute=3.8ms
  SortExec                 output_rows=1,200  spill_count=0  elapsed_compute=12.4ms
    ProjectionExec         output_rows=1,200  elapsed_compute=0.6ms
      AggregateExec        output_rows=1,200  peak_mem=6.4MiB  elapsed_compute=89.2ms
        CoalesceBatchesExec output_rows=38,104  elapsed_compute=5.2ms
          RepartitionExec  output_rows=38,104  send_time=18.7ms
            AggregateExec  output_rows=38,104  peak_mem=42.8MiB  elapsed_compute=228.1ms
              FilterExec   input_rows=128,420,916  output_rows=128,420,916  elapsed_compute=76.3ms
                DataSourceExec output_rows=128,420,916  bytes_scanned=9.14GiB  row_groups_pruned=0/320  elapsed_compute=1.37s`,
  columns: [
    { name: "borough", type: "Utf8" },
    { name: "pickup_day", type: "Timestamp(μs, UTC)" },
    { name: "trips", type: "Int64" },
    { name: "avg_distance", type: "Float64" },
    { name: "fare_p95", type: "Decimal128(12, 2)" },
  ],
  rows: resultRows,
  totalRows: resultRows.length,
  totalBatches: batches.length,
  batches,
};

export function mockDelay<T>(value: T, milliseconds = 220): Promise<T> {
  return new Promise((resolve) => window.setTimeout(() => resolve(value), milliseconds));
}
