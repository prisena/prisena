// PROTOTYPE / THROWAWAY. One in-memory Paimon table for the quick-look spike:
// the bound revision's metadata lineage (snapshot, schema, manifest lists,
// manifests, index manifest) and its data side (partition -> bucket -> data
// file), every node carrying the load a Current Revision Account already
// reports — bytes, physical records, delete records, file count.
// Browser Mock only: no native bridge, decoder, source, or remote request.

import type { Formatters } from "../../src/format";

export type LoadMetric = "bytes" | "records" | "files";
export type LoadScale = "linear" | "sqrt";

export interface Load {
  bytes: number;
  /** Physical records, never logical table rows (a Paimon causal limit). */
  records: number;
  deleteRecords: number;
  fileCount: number;
}

export interface QuickLookFile extends Load {
  kind: "file";
  id: string;
  name: string;
  partitionId: string;
  bucketId: number;
  level: number;
  schemaId: number;
  deletionVector: { bytes: number; cardinality: number } | null;
}

export interface QuickLookBucket extends Load {
  kind: "bucket";
  id: string;
  partitionId: string;
  bucketId: number;
  files: QuickLookFile[];
  minLevel: number;
  maxLevel: number;
}

export interface QuickLookPartition extends Load {
  kind: "partition";
  id: string;
  /** `dt=2026-08-24` */
  label: string;
  value: string;
  buckets: QuickLookBucket[];
}

export interface QuickLookManifest extends Load {
  kind: "manifest";
  id: string;
  name: string;
  role: "base" | "delta";
  entries: number;
  addedFiles: number;
  deletedFiles: number;
}

export interface QuickLookManifestList extends Load {
  kind: "manifestList";
  id: string;
  name: string;
  role: "base" | "delta";
  manifests: QuickLookManifest[];
}

export interface QuickLookIndexFile extends Load {
  kind: "indexFile";
  id: string;
  name: string;
  indexType: "DELETION_VECTORS";
  partitionId: string;
  bucketId: number;
  cardinality: number;
}

export interface QuickLookArtifact extends Load {
  kind: "artifact";
  id: string;
  name: string;
  role: "snapshot" | "schema" | "indexManifest";
  detail: string;
  indexFiles: QuickLookIndexFile[];
}

export type QuickLookNode =
  | QuickLookPartition
  | QuickLookBucket
  | QuickLookFile
  | QuickLookManifestList
  | QuickLookManifest
  | QuickLookIndexFile
  | QuickLookArtifact;

export interface QuickLookTable {
  name: string;
  branch: string;
  snapshotId: number;
  schemaId: number;
  commitKind: string;
  commitTime: string;
  partitionKey: string;
  primaryKeys: string[];
  bucketCount: number;
  fieldCount: number;
  snapshot: QuickLookArtifact;
  schema: QuickLookArtifact;
  manifestLists: QuickLookManifestList[];
  indexManifest: QuickLookArtifact | null;
  partitions: QuickLookPartition[];
  /** Totals over active data files. */
  data: Load;
  /** Totals over metadata artifacts (bytes are the only honest reading). */
  metadata: Load;
}

export interface QuickLookCase {
  id: string;
  tabLabel: string;
  statusLine: string;
  table: QuickLookTable;
}

export const METRIC_LABEL: Record<LoadMetric, string> = {
  bytes: "Bytes",
  records: "Physical records",
  files: "Data files",
};

/** Six steps: past ~7 classes adjacent steps blur (dataviz anti-pattern). */
export const RAMP_STEPS = 6;

export function loadOf(node: Load, metric: LoadMetric): number {
  switch (metric) {
    case "bytes":
      return node.bytes;
    case "records":
      return node.records;
    case "files":
      return node.fileCount;
  }
}

export function maxLoad(nodes: readonly Load[], metric: LoadMetric): number {
  let max = 0;
  for (const node of nodes) max = Math.max(max, loadOf(node, metric));
  return max;
}

/** 0 = nothing there (drawn as surface); 1..RAMP_STEPS = the ramp. */
export function rampStep(value: number, max: number, scale: LoadScale): number {
  if (value <= 0 || max <= 0) return 0;
  let t = Math.min(1, value / max);
  if (scale === "sqrt") t = Math.sqrt(t);
  return Math.min(RAMP_STEPS, Math.max(1, Math.ceil(t * RAMP_STEPS)));
}

export function formatLoad(formats: Formatters, metric: LoadMetric, value: number): string {
  switch (metric) {
    case "bytes":
      return formats.bytes(value);
    case "records":
      return formats.compact(value);
    case "files":
      return formats.number(value);
  }
}

export function emptyLoad(): Load {
  return { bytes: 0, records: 0, deleteRecords: 0, fileCount: 0 };
}

export function sumLoad(items: readonly Load[]): Load {
  const total = emptyLoad();
  for (const item of items) {
    total.bytes += item.bytes;
    total.records += item.records;
    total.deleteRecords += item.deleteRecords;
    total.fileCount += item.fileCount;
  }
  return total;
}

export function bucketsOf(table: QuickLookTable): QuickLookBucket[] {
  return table.partitions.flatMap((partition) => partition.buckets);
}

export function filesOf(table: QuickLookTable): QuickLookFile[] {
  return bucketsOf(table).flatMap((bucket) => bucket.files);
}

export function manifestsOf(table: QuickLookTable): QuickLookManifest[] {
  return table.manifestLists.flatMap((list) => list.manifests);
}

export function partitionById(
  table: QuickLookTable,
  id: string,
): QuickLookPartition | undefined {
  return table.partitions.find((partition) => partition.id === id);
}

export function indexNodes(table: QuickLookTable): Map<string, QuickLookNode> {
  const nodes = new Map<string, QuickLookNode>();
  const put = (node: QuickLookNode) => {
    nodes.set(node.id, node);
  };
  put(table.snapshot);
  put(table.schema);
  for (const list of table.manifestLists) {
    put(list);
    list.manifests.forEach(put);
  }
  if (table.indexManifest) {
    put(table.indexManifest);
    table.indexManifest.indexFiles.forEach(put);
  }
  for (const partition of table.partitions) {
    put(partition);
    for (const bucket of partition.buckets) {
      put(bucket);
      bucket.files.forEach(put);
    }
  }
  return nodes;
}

export function childrenOf(node: QuickLookNode): QuickLookNode[] {
  switch (node.kind) {
    case "partition":
      return node.buckets;
    case "bucket":
      return node.files;
    case "manifestList":
      return node.manifests;
    case "artifact":
      return node.indexFiles;
    case "file":
    case "manifest":
    case "indexFile":
      return [];
  }
}

export function parentOf(table: QuickLookTable, node: QuickLookNode): QuickLookNode | null {
  switch (node.kind) {
    case "file":
      return partitionById(table, node.partitionId)
        ?.buckets.find((bucket) => bucket.bucketId === node.bucketId) ?? null;
    case "bucket":
      return partitionById(table, node.partitionId) ?? null;
    case "manifest":
      return table.manifestLists.find((list) => list.manifests.includes(node)) ?? null;
    case "indexFile":
      return table.indexManifest;
    case "partition":
    case "manifestList":
    case "artifact":
      return null;
  }
}

// ---- deterministic mock ------------------------------------------------------

export function mulberry32(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function hex(rng: () => number, length: number): string {
  let out = "";
  for (let i = 0; i < length; i += 1) out += Math.floor(rng() * 16).toString(16);
  return out;
}

export function uuid(rng: () => number): string {
  return `${hex(rng, 8)}-${hex(rng, 4)}-4${hex(rng, 3)}-${hex(rng, 4)}-${hex(rng, 12)}`;
}

export interface BuildOptions {
  name: string;
  branch: string;
  snapshotId: number;
  schemaId: number;
  commitKind: string;
  commitTime: string;
  partitionKey: string;
  partitionValues: string[];
  primaryKeys: string[];
  bucketCount: number;
  fieldCount: number;
  /** `warehouse` is a busy production-shaped table; `fixture` mirrors test-data. */
  profile: "warehouse" | "fixture";
  seed: number;
}

const MiB = 1024 * 1024;
/** Bucket 5 is hot (skewed key), bucket 2 is cold. */
const BUCKET_WEIGHTS = [1, 1, 0.5, 1, 1, 2.2, 1, 1.1];
/** How the settled partitions were grouped into base manifests. */
const BASE_MANIFEST_GROUPS = [3, 1, 3, 2, 1, 1];
/** Data files per (partition, bucket) in the fixture-sized table. */
const FIXTURE_FILES = [
  [2, 1],
  [1, 3],
];

interface FilePlan {
  level: number;
  share: number;
}

function spread(rng: () => number, count: number, total: number): number[] {
  const weights = Array.from({ length: count }, () => 0.5 + rng());
  const sum = weights.reduce((a, b) => a + b, 0);
  return weights.map((weight) => (weight / sum) * total);
}

/**
 * Older days grew ~6%/day for the first month and ~1%/day after (compound
 * growth over two years would overflow any honest number); day 3 was a
 * backfill; the head day is partial.
 */
function warehouseDayBytes(d: number, n: number): number {
  let bytes = 360 * MiB * 1.06 ** Math.min(d, 30) * (1 + Math.max(0, d - 30) * 0.01);
  if (d === 3) bytes *= 3.2;
  if (d === n - 1) bytes *= 0.45;
  return bytes;
}

function warehousePlan(
  rng: () => number,
  d: number,
  n: number,
  bucket: number,
): FilePlan[] | null {
  const smalls = (count: number, level: number, total: number): FilePlan[] =>
    spread(rng, count, total).map((share) => ({ level, share }));
  if (d === n - 1) {
    // Streaming head: two buckets have not been written yet, the rest are L0.
    if (bucket === 6 || bucket === 7) return null;
    const count = 3 + Math.floor(rng() * 4);
    return rng() < 0.35
      ? [{ level: 1, share: 0.4 }, ...smalls(count, 0, 0.6)]
      : smalls(count, 0, 1);
  }
  if (d === n - 2) {
    return [
      { level: 5, share: 0.7 },
      { level: 2, share: 0.12 },
      ...smalls(2 + Math.floor(rng() * 3), 0, 0.18),
    ];
  }
  if (d === n - 3) {
    return [{ level: 5, share: 0.8 }, ...smalls(1 + Math.floor(rng() * 2), 0, 0.2)];
  }
  if (d >= n - 5) return [{ level: 5, share: 0.85 }, { level: 4, share: 0.15 }];
  return rng() < 0.25
    ? [{ level: 5, share: 0.88 }, { level: 4, share: 0.12 }]
    : [{ level: 5, share: 1 }];
}

function fixturePlan(d: number, bucket: number): FilePlan[] | null {
  const count = FIXTURE_FILES[d]?.[bucket] ?? 0;
  if (count === 0) return null;
  return Array.from({ length: count }, () => ({ level: 0, share: 1 / count }));
}

export function buildQuickLookTable(options: BuildOptions): QuickLookTable {
  const rng = mulberry32(options.seed);
  const n = options.partitionValues.length;
  const warehouse = options.profile === "warehouse";
  const bucketWeight = (b: number) => BUCKET_WEIGHTS[b % BUCKET_WEIGHTS.length];
  const weightSum = Array.from({ length: options.bucketCount }, (_, b) => bucketWeight(b))
    .reduce((a, b) => a + b, 0);

  const partitions: QuickLookPartition[] = options.partitionValues.map((value, d) => {
    const partitionId = `partition:${value}`;
    const dayBytes = warehouse ? warehouseDayBytes(d, n) : 0;
    const buckets: QuickLookBucket[] = [];
    for (let b = 0; b < options.bucketCount; b += 1) {
      const plan = warehouse ? warehousePlan(rng, d, n, b) : fixturePlan(d, b);
      if (!plan) continue;
      const bucketBytes = warehouse
        ? (dayBytes * bucketWeight(b)) / weightSum
        : plan.length * 1_380;
      const topLevel = Math.max(...plan.map((item) => item.level));
      const files: QuickLookFile[] = plan.map((item, index) => {
        const jitter = warehouse ? 0 : (rng() - 0.5) * 120;
        const bytes = Math.max(1_024, Math.round(bucketBytes * item.share + jitter));
        const bytesPerRecord = warehouse ? 98 + rng() * 28 : 460;
        const records = Math.max(1, Math.round(bytes / bytesPerRecord));
        const carriesVector = warehouse
          && d >= n - 5
          && d < n - 1
          && [0, 3, 5].includes(b)
          && item.level === topLevel
          && index === 0;
        const cardinality = carriesVector
          ? Math.max(1, Math.round(records * (0.004 + rng() * 0.02)))
          : 0;
        return {
          kind: "file",
          id: `file:${value}:${b}:${index}`,
          name: `data-${uuid(rng)}-0.parquet`,
          partitionId,
          bucketId: b,
          level: item.level,
          schemaId: warehouse && d < 4 ? options.schemaId - 1 : options.schemaId,
          deletionVector: carriesVector
            ? { cardinality, bytes: 80 + Math.ceil(cardinality / 8) }
            : null,
          bytes,
          records,
          deleteRecords: cardinality,
          fileCount: 1,
        };
      });
      buckets.push({
        kind: "bucket",
        id: `bucket:${value}:${b}`,
        partitionId,
        bucketId: b,
        files,
        minLevel: Math.min(...files.map((file) => file.level)),
        maxLevel: Math.max(...files.map((file) => file.level)),
        ...sumLoad(files),
      });
    }
    return {
      kind: "partition",
      id: partitionId,
      label: `${options.partitionKey}=${value}`,
      value,
      buckets,
      ...sumLoad(buckets),
    };
  });

  const manifestFor = (
    role: "base" | "delta",
    ordinal: number,
    added: number,
    deleted: number,
  ): QuickLookManifest => {
    const entries = added + deleted;
    return {
      kind: "manifest",
      id: `manifest:${role}:${ordinal}`,
      name: `manifest-${uuid(rng)}-0`,
      role,
      entries,
      addedFiles: added,
      deletedFiles: deleted,
      bytes: 212 + entries * 286 + Math.floor(rng() * 90),
      records: 0,
      deleteRecords: 0,
      fileCount: 1,
    };
  };

  const settled = partitions.slice(0, -1);
  const baseManifests: QuickLookManifest[] = [];
  const groups = warehouse ? BASE_MANIFEST_GROUPS : settled.map(() => 1);
  let cursor = 0;
  for (const size of groups) {
    const group = settled.slice(cursor, cursor + size);
    if (group.length === 0) break;
    cursor += group.length;
    baseManifests.push(manifestFor(
      "base",
      baseManifests.length,
      group.reduce((sum, partition) => sum + partition.fileCount, 0),
      0,
    ));
  }
  // A table with years of partitions carries many base manifests, not one
  // giant leftover: every further 24 settled partitions is another manifest.
  while (cursor < settled.length) {
    const group = settled.slice(cursor, cursor + 24);
    cursor += group.length;
    baseManifests.push(manifestFor(
      "base",
      baseManifests.length,
      group.reduce((sum, partition) => sum + partition.fileCount, 0),
      0,
    ));
  }
  const head = partitions[partitions.length - 1];
  const deltaManifests: QuickLookManifest[] = [manifestFor("delta", 0, head?.fileCount ?? 0, 0)];
  if (warehouse) {
    const compacted = partitions[partitions.length - 2];
    const level2 = compacted
      ? compacted.buckets.reduce(
          (sum, bucket) => sum + bucket.files.filter((file) => file.level === 2).length,
          0,
        )
      : 0;
    deltaManifests.push(manifestFor("delta", 1, level2, 19));
  }
  const listUuid = uuid(rng);
  const listFor = (
    role: "base" | "delta",
    suffix: number,
    manifests: QuickLookManifest[],
  ): QuickLookManifestList => ({
    kind: "manifestList",
    id: `manifest-list:${role}`,
    name: `manifest-list-${listUuid}-${suffix}`,
    role,
    manifests,
    bytes: 212 + manifests.length * 198,
    records: 0,
    deleteRecords: 0,
    fileCount: 1,
  });
  const manifestLists = [listFor("base", 0, baseManifests), listFor("delta", 1, deltaManifests)];

  const indexFiles: QuickLookIndexFile[] = [];
  for (const partition of partitions) {
    for (const bucket of partition.buckets) {
      const vectors = bucket.files.filter((file) => file.deletionVector);
      if (vectors.length === 0) continue;
      const cardinality = vectors.reduce(
        (sum, file) => sum + (file.deletionVector?.cardinality ?? 0),
        0,
      );
      const bytes = 64 + vectors.reduce((sum, file) => sum + (file.deletionVector?.bytes ?? 0), 0);
      indexFiles.push({
        kind: "indexFile",
        id: `index:${bucket.id}`,
        name: `index-${uuid(rng)}-0`,
        indexType: "DELETION_VECTORS",
        partitionId: partition.id,
        bucketId: bucket.bucketId,
        cardinality,
        bytes,
        records: 0,
        deleteRecords: cardinality,
        fileCount: 1,
      });
    }
  }
  const indexManifest: QuickLookArtifact | null = indexFiles.length === 0
    ? null
    : {
        kind: "artifact",
        id: "index-manifest",
        name: `index-manifest-${uuid(rng)}-0`,
        role: "indexManifest",
        detail: `${indexFiles.length} deletion-vector index files`,
        indexFiles,
        bytes: 190 + indexFiles.length * 84,
        records: 0,
        deleteRecords: 0,
        fileCount: 1,
      };

  const data = sumLoad(partitions);
  const snapshot: QuickLookArtifact = {
    kind: "artifact",
    id: "snapshot",
    name: `snapshot-${options.snapshotId}`,
    role: "snapshot",
    detail: `${options.commitKind} · ${data.records.toLocaleString("en-US")} physical records`,
    indexFiles: [],
    bytes: warehouse ? 724 : 593,
    records: 0,
    deleteRecords: 0,
    fileCount: 1,
  };
  const schema: QuickLookArtifact = {
    kind: "artifact",
    id: "schema",
    name: `schema-${options.schemaId}`,
    role: "schema",
    detail: `${options.fieldCount} fields · partition ${options.partitionKey} · bucket ${options.bucketCount}`,
    indexFiles: [],
    bytes: warehouse ? 1_312 : 507,
    records: 0,
    deleteRecords: 0,
    fileCount: 1,
  };
  const metadataNodes: Load[] = [
    snapshot,
    schema,
    ...manifestLists,
    ...baseManifests,
    ...deltaManifests,
    ...(indexManifest ? [indexManifest, ...indexFiles] : []),
  ];

  return {
    name: options.name,
    branch: options.branch,
    snapshotId: options.snapshotId,
    schemaId: options.schemaId,
    commitKind: options.commitKind,
    commitTime: options.commitTime,
    partitionKey: options.partitionKey,
    primaryKeys: options.primaryKeys,
    bucketCount: options.bucketCount,
    fieldCount: options.fieldCount,
    snapshot,
    schema,
    manifestLists,
    indexManifest,
    partitions,
    data,
    metadata: sumLoad(metadataNodes),
  };
}

const DAYS = Array.from({ length: 12 }, (_, i) =>
  new Date(Date.UTC(2026, 7, 21 + i)).toISOString().slice(0, 10));

export const QUICK_LOOK_CASES: QuickLookCase[] = [
  {
    id: "orders",
    tabLabel: "orders",
    statusLine: "12 partitions · 8 buckets · main @ snapshot-12",
    table: buildQuickLookTable({
      name: "orders",
      branch: "main",
      snapshotId: 12,
      schemaId: 2,
      commitKind: "COMPACT",
      commitTime: "2026-09-01T14:22:07.000Z",
      partitionKey: "dt",
      partitionValues: DAYS,
      primaryKeys: ["dt", "order_id"],
      bucketCount: 8,
      fieldCount: 9,
      profile: "warehouse",
      seed: 20260902,
    }),
  },
  {
    id: "partitioned_buckets",
    tabLabel: "partitioned_buckets",
    statusLine: "fixture-sized · 2 partitions · 2 buckets",
    table: buildQuickLookTable({
      name: "partitioned_buckets",
      branch: "main",
      snapshotId: 3,
      schemaId: 0,
      commitKind: "APPEND",
      commitTime: "2026-08-21T18:41:24.000Z",
      partitionKey: "region",
      partitionValues: ["east", "west"],
      primaryKeys: ["region", "id"],
      bucketCount: 2,
      fieldCount: 3,
      profile: "fixture",
      seed: 7,
    }),
  },
];
