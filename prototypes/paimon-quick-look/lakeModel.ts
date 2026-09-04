// PROTOTYPE / THROWAWAY. One format-agnostic tree for the icicle, and four
// generators that fill it with each lakehouse format's own hierarchy:
//
//   Paimon   table → partition → bucket → data file (LSM level, deletion vector)
//   Iceberg  table → partition → data file | delete file
//   Delta    table → partition → data file (deletion vector)
//   Hudi     table → partition → file group → file slice → base | log file
//
// Every node carries the same load vocabulary (bytes, physical records, delete
// records, file count), so one picture reads all four. Three sizes per format:
// the repository's fixtures, a busy production table, and a "huge" table with
// years of partitions and tens of thousands of files — the case the picture
// has to survive. Browser Mock only: nothing here was read from a source.

import { createFormatters } from "../../src/format";
import type { WorkbenchIconName } from "../../src/components/primitives/WorkbenchIcon";
import {
  QUICK_LOOK_CASES,
  buildQuickLookTable,
  loadOf,
  mulberry32,
  sumLoad,
  uuid,
  type Load,
  type LoadMetric,
  type QuickLookTable,
} from "./quickLookModel";

export type LakeFormat = "paimon" | "iceberg" | "delta" | "hudi";
export type FileFormat = "parquet" | "orc" | "avro" | "csv";
/** Every target the quick look draws, table-shaped or single-file. */
export type TargetKind = LakeFormat | FileFormat;
export type TargetFamily = "table" | "file";
export type LakeSize = "fixture" | "production" | "huge";

export const LAKE_FORMATS: ReadonlyArray<{ key: LakeFormat; label: string; icon: WorkbenchIconName }> = [
  { key: "paimon", label: "Paimon", icon: "paimon" },
  { key: "iceberg", label: "Iceberg", icon: "iceberg" },
  { key: "delta", label: "Delta Lake", icon: "delta" },
  { key: "hudi", label: "Hudi", icon: "hudi" },
];

export const LAKE_SIZES: ReadonlyArray<{ key: LakeSize; label: string; note: string }> = [
  { key: "fixture", label: "Fixture", note: "test-data sized: a handful of files" },
  { key: "production", label: "Production", note: "a busy table: months of partitions, thousands of files" },
  { key: "huge", label: "Huge", note: "years of partitions, tens of thousands of files, metadata to match" },
];

export interface LakeNode extends Load {
  id: string;
  /** The format's own word for this layer: Partition, Bucket, File group… */
  kind: string;
  /** Drawn on the node when it fits. */
  label: string;
  /** Drawn when only a sliver fits. */
  short: string;
  /** Full identity for the reading. */
  name: string;
  /** Readings beyond the load, for hover and the pinned strip. */
  facts: Array<[string, string]>;
  marks: string[];
  children: LakeNode[];
  /** A synthetic range of consecutive siblings, folded so the row stays drawable. */
  bin?: { count: number; first: string; last: string };
}

export interface LakeHead {
  node: LakeNode;
  members: LakeNode[];
}

export interface LakeTable {
  family: TargetFamily;
  format: TargetKind;
  name: string;
  sourcePath: string;
  /** "Snapshot" / "Version" / "Instant" — the format's word for the bound revision. */
  revisionKind: string;
  revisionValue: string;
  /** The bound revision's own identifier, as the format writes it. */
  revisionId: string;
  revision: string;
  committedAt: string;
  /** Paimon's numeric identifiers, for the production status bar. */
  snapshotId?: number;
  schemaId?: number;
  /** The card that states the bound revision, in the format's own words. */
  identityTitle: string;
  /** One sentence naming this format's containment, for the caption. */
  containment: string;
  /** What the countable leaf is: "Data file", "Page", "Stream", "Block". */
  leafKind: string;
  /**
   * What this format calls one record. A table format says "physical records"
   * because a physical record is never a logical row; a Parquet file says
   * "rows" because that is what its row groups declare; Avro says "objects".
   */
  recordWord: string;
  /**
   * Set when the format declares no physical substructure at all. There is
   * then no picture to draw, and saying so is the reading — CSV is flat, not
   * broken, so this is an absence with a reason rather than a failure.
   */
  absence?: { reason: string; detail: string };
  /** Gutter vocabulary by depth, depth 0 being the table itself. */
  layers: string[];
  root: LakeNode;
  metadata: { load: Load; heads: LakeHead[] };
  facts: Array<[string, string]>;
  shape: Array<[string, string]>;
}

const fmt = createFormatters("en");
const MiB = 1024 * 1024;
const KiB = 1024;

/** Compact bytes for a label that has to fit in a sliver: 128M, 3.2G, 900K. */
export function shortBytes(bytes: number): string {
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(bytes >= 10 * 1024 ** 3 ? 0 : 1)}G`;
  if (bytes >= MiB) return `${Math.round(bytes / MiB)}M`;
  if (bytes >= KiB) return `${Math.round(bytes / KiB)}K`;
  return `${bytes}B`;
}

/**
 * Consecutive siblings fold into ranges once a row has more members than can
 * be drawn: the same move the production Outline makes with its range nodes,
 * and count-based so the fold does not change with the pane's width and a
 * zoom path stays resolvable.
 */
export const RANGE_FANOUT = 96;

export function binChildren(parent: LakeNode): LakeNode[] {
  const kids = parent.children;
  if (kids.length <= RANGE_FANOUT) return kids;
  const size = Math.ceil(kids.length / RANGE_FANOUT);
  const bins: LakeNode[] = [];
  for (let start = 0; start < kids.length; start += size) {
    const slice = kids.slice(start, start + size);
    const first = slice[0];
    const last = slice[slice.length - 1];
    bins.push({
      id: `${parent.id}/range:${start}`,
      kind: `${first.kind} range`,
      label: `${slice.length} × ${first.kind.toLowerCase()}`,
      short: `×${slice.length}`,
      name: `${first.label} → ${last.label}`,
      facts: [
        ["Range", `${first.label} → ${last.label}`],
        ["Members", fmt.number(slice.length)],
      ],
      marks: ["range"],
      children: slice,
      bin: { count: slice.length, first: first.label, last: last.label },
      ...sumLoad(slice),
    });
  }
  return bins;
}

/** Walk a zoom path from the root through binned children; stops where it breaks. */
export function resolvePath(root: LakeNode, ids: readonly string[]): LakeNode[] {
  const path = [root];
  for (const id of ids) {
    const next = binChildren(path[path.length - 1]).find((child) => child.id === id);
    if (!next) break;
    path.push(next);
  }
  return path;
}

/** The largest reading of each kind within one subtree, bins included. */
export function maxByKindWithin(node: LakeNode, metric: LoadMetric): Map<string, number> {
  const max = new Map<string, number>();
  const visit = (current: LakeNode) => {
    for (const child of binChildren(current)) {
      max.set(child.kind, Math.max(max.get(child.kind) ?? 0, loadOf(child, metric)));
      if (child.bin) {
        for (const member of child.children) {
          max.set(member.kind, Math.max(max.get(member.kind) ?? 0, loadOf(member, metric)));
          visit(member);
        }
      } else {
        visit(child);
      }
    }
  };
  visit(node);
  return max;
}

export function countDescendants(node: LakeNode): number {
  let count = 0;
  const visit = (current: LakeNode) => {
    count += current.children.length;
    for (const child of current.children) visit(child);
  };
  visit(node);
  return count;
}

// ---- generators -----------------------------------------------------------------

export function daysEnding(count: number, end = Date.UTC(2026, 8, 1)): string[] {
  return Array.from({ length: count }, (_, index) =>
    new Date(end - (count - 1 - index) * 86_400_000).toISOString().slice(0, 10));
}

export type NodeSeed = Omit<LakeNode, "children" | "marks" | "facts" | "short"> & {
  short?: string;
  marks?: string[];
  facts?: Array<[string, string]>;
};

export function leaf(seed: NodeSeed): LakeNode {
  return { short: seed.label, marks: [], facts: [], ...seed, children: [] };
}

export type BranchSeed = Omit<NodeSeed, keyof Load>;

/**
 * A parent's readings, summed from its children unless it declares otherwise.
 *
 * `declare` exists because summing is wrong as often as it is right, and only
 * the format knows which: a Parquet Row Group's bytes ARE its column chunks'
 * bytes, but its rows are not their values — every chunk in the group holds
 * the same rows, so adding them multiplies the row count by the column count.
 * A layer that declares nothing of its own (an ORC Stream has no record count)
 * keeps the zero, and the picture draws it as surface rather than inventing a
 * reading for it.
 */
export function branch(
  seed: BranchSeed,
  children: LakeNode[],
  declare?: Partial<Load>,
): LakeNode {
  return {
    short: seed.label,
    marks: [],
    facts: [],
    ...seed,
    children,
    ...sumLoad(children),
    ...declare,
  };
}

export function metadataArtifact(
  id: string,
  kind: string,
  name: string,
  bytes: number,
  facts: Array<[string, string]> = [],
): LakeNode {
  return leaf({
    id,
    kind,
    label: name,
    short: shortBytes(bytes),
    name,
    facts,
    bytes,
    records: 0,
    deleteRecords: 0,
    fileCount: 1,
  });
}

// ---- Paimon: adapted from the round-one model --------------------------------------

function paimonLake(size: LakeSize): LakeTable {
  const source: QuickLookTable = size === "fixture"
    ? QUICK_LOOK_CASES[1].table
    : size === "production"
      ? QUICK_LOOK_CASES[0].table
      : buildQuickLookTable({
          name: "orders_2y",
          branch: "main",
          snapshotId: 4_812,
          schemaId: 2,
          commitKind: "COMPACT",
          commitTime: "2026-09-01T14:22:07.000Z",
          partitionKey: "dt",
          partitionValues: daysEnding(730),
          primaryKeys: ["dt", "order_id"],
          bucketCount: 32,
          fieldCount: 9,
          profile: "warehouse",
          seed: 730,
        });
  const root = branch(
    { id: "table", kind: "Table", label: source.name, name: source.name },
    source.partitions.map((partition) => branch(
      {
        id: partition.id,
        kind: "Partition",
        label: partition.label,
        short: partition.value.slice(5),
        name: partition.label,
        facts: [["Buckets", fmt.number(partition.buckets.length)]],
      },
      partition.buckets.map((bucket) => branch(
        {
          id: bucket.id,
          kind: "Bucket",
          label: `b${bucket.bucketId} · ${bucket.fileCount} files`,
          short: `b${bucket.bucketId}`,
          name: `${partition.label} · bucket ${bucket.bucketId}`,
          facts: [[
            "Levels",
            bucket.minLevel === bucket.maxLevel
              ? `L${bucket.minLevel}`
              : `L${bucket.minLevel}–L${bucket.maxLevel}`,
          ]],
          marks: bucket.files.some((file) => file.deletionVector) ? ["DV"] : [],
        },
        bucket.files.map((file) => leaf({
          id: file.id,
          kind: "Data file",
          label: `L${file.level} · ${shortBytes(file.bytes)}`,
          short: `L${file.level}`,
          name: file.name,
          facts: [
            ["Level", `L${file.level}`],
            ["Write schema", `schema-${file.schemaId}`],
            [
              "Deletion vector",
              file.deletionVector
                ? `${fmt.number(file.deletionVector.cardinality)} rows · ${fmt.bytes(file.deletionVector.bytes)}`
                : "none",
            ],
          ],
          marks: [`L${file.level}`, ...(file.deletionVector ? ["DV"] : [])],
          bytes: file.bytes,
          records: file.records,
          deleteRecords: file.deleteRecords,
          fileCount: 1,
        })),
      )),
    )),
  );
  const heads: LakeHead[] = [
    {
      node: metadataArtifact("snapshot", "Snapshot", source.snapshot.name, source.snapshot.bytes, [["Commit", source.commitKind]]),
      members: [],
    },
    {
      node: metadataArtifact("schema", "Schema", source.schema.name, source.schema.bytes, [["Fields", String(source.fieldCount)]]),
      members: [],
    },
    ...source.manifestLists.map((list) => ({
      node: metadataArtifact(list.id, "Manifest list", `${list.role} list · ${list.manifests.length}`, list.bytes, [["File", list.name]]),
      members: list.manifests.map((manifest) => metadataArtifact(
        manifest.id,
        "Manifest",
        manifest.name,
        manifest.bytes,
        [
          ["Entries", fmt.number(manifest.entries)],
          ["Added / deleted", `+${manifest.addedFiles} −${manifest.deletedFiles}`],
        ],
      )),
    })),
    ...(source.indexManifest
      ? [{
          node: metadataArtifact(
            "index-manifest",
            "Index manifest",
            `index manifest · ${source.indexManifest.indexFiles.length}`,
            source.indexManifest.bytes,
            [["File", source.indexManifest.name]],
          ),
          members: source.indexManifest.indexFiles.map((file) => metadataArtifact(
            file.id,
            "Index file",
            file.name,
            file.bytes,
            [["Deleted rows", fmt.number(file.cardinality)]],
          )),
        }]
      : []),
  ];
  const manifestCount = source.manifestLists.reduce((sum, list) => sum + list.manifests.length, 0);
  return {
    family: "table",
    format: "paimon",
    recordWord: "Physical records",
    identityTitle: "Bound revision",
    containment: "Paimon's partition › bucket › data file",
    leafKind: "Data file",
    name: source.name,
    sourcePath: size === "fixture"
      ? "/Users/you/Source/prisena/test-data/paimon/partitioned_buckets"
      : `/Users/you/Data/warehouse/sales.db/${source.name}`,
    revisionKind: "Snapshot",
    revisionValue: `#${fmt.number(source.snapshotId)}`,
    revisionId: String(source.snapshotId),
    revision: `${source.branch} @ snapshot-${source.snapshotId} · schema-${source.schemaId}`,
    committedAt: source.commitTime,
    snapshotId: source.snapshotId,
    schemaId: source.schemaId,
    layers: ["Table", "Partition", "Bucket", "Data file"],
    root,
    metadata: { load: source.metadata, heads },
    facts: [
      ["Branch", source.branch],
      ["Snapshot", `#${source.snapshotId} · ${source.commitKind}`],
      ["Schema", `schema-${source.schemaId}`],
      ["Committed", fmt.sourceDateTime(source.commitTime)],
      ["Manifests", fmt.number(manifestCount)],
      ["Index manifest", source.indexManifest ? `${source.indexManifest.indexFiles.length} DV index files` : "none"],
    ],
    shape: [
      ["Partition key", source.partitionKey],
      ["Buckets", `fixed · ${source.bucketCount}`],
      ["Primary keys", source.primaryKeys.join(", ")],
      ["Partitions", fmt.number(source.partitions.length)],
      ["Data files", fmt.number(source.data.fileCount)],
      ["file.format", "parquet"],
    ],
  };
}

// ---- Iceberg ----------------------------------------------------------------------

function icebergLake(size: LakeSize): LakeTable {
  const rng = mulberry32(size === "fixture" ? 11 : size === "production" ? 12 : 13);
  const dayCount = size === "fixture" ? 2 : size === "production" ? 120 : 1095;
  const days = daysEnding(dayCount);
  const fixture = size === "fixture";
  let deleteFiles = 0;
  const partitions = days.map((day, d) => {
    const recent = dayCount - d <= 7;
    const fileCount = fixture ? 3 : recent ? 40 + Math.floor(rng() * 50) : 16 + Math.floor(rng() * 16);
    const files: LakeNode[] = Array.from({ length: fileCount }, (_, index) => {
      const bytes = fixture
        ? Math.round(1_100 + rng() * 400)
        : Math.round((recent ? 8 + rng() * 32 : 96 + rng() * 64) * MiB);
      const records = Math.max(1, Math.round(bytes / (fixture ? 380 : 140)));
      return leaf({
        id: `ice:${day}:${index}`,
        kind: "Data file",
        label: shortBytes(bytes),
        name: `00${(index % 9) + 1}-${index}-${uuid(rng)}-0000${(index % 3) + 1}.parquet`,
        facts: [["Content", "data"], ["Spec", "spec-1 · dt = day(ts)"], ["Sort order", "1 · ts asc"]],
        bytes,
        records,
        deleteRecords: 0,
        fileCount: 1,
      });
    });
    const deletes: LakeNode[] = [];
    if (!fixture && dayCount - d <= 30 && rng() < 0.6) {
      const count = 1 + Math.floor(rng() * 3);
      const dayRecords = files.reduce((sum, file) => sum + file.records, 0);
      for (let index = 0; index < count; index += 1) {
        const bytes = Math.round((0.2 + rng() * 2.8) * MiB);
        const deleted = Math.max(1, Math.round(dayRecords * (0.002 + rng() * 0.02)));
        deleteFiles += 1;
        deletes.push(leaf({
          id: `ice:${day}:del:${index}`,
          kind: "Delete file",
          label: `deletes · ${shortBytes(bytes)}`,
          short: "del",
          name: `00${index + 1}-${index}-${uuid(rng)}-deletes.parquet`,
          facts: [["Content", "position deletes"], ["Deleted positions", fmt.number(deleted)]],
          marks: ["position deletes"],
          bytes,
          records: 0,
          deleteRecords: deleted,
          fileCount: 1,
        }));
      }
    }
    return branch(
      {
        id: `ice:${day}`,
        kind: "Partition",
        label: `dt=${day}`,
        short: day.slice(5),
        name: `dt=${day}`,
        facts: [["Spec", "spec-1 · dt = day(ts)"]],
        marks: deletes.length ? ["deletes"] : [],
      },
      [...files, ...deletes],
    );
  });
  const root = branch({ id: "table", kind: "Table", label: "events", name: "events" }, partitions);

  const snapshots = fixture ? 3 : size === "production" ? 240 : 2_000;
  const snapshotId = fixture ? 4_012_887_331_120_004 : 7_128_402_513_069_113;
  const version = fixture ? 3 : size === "production" ? 248 : 2_106;
  const dataFiles = root.fileCount - deleteFiles;
  const dataManifestCount = Math.max(1, Math.ceil(dataFiles / 600));
  const dataManifests = Array.from({ length: dataManifestCount }, (_, index) => {
    const entries = index === dataManifestCount - 1 ? dataFiles - 600 * index : 600;
    return metadataArtifact(
      `ice-manifest:${index}`,
      "Data manifest",
      `${uuid(rng)}-m${index}.avro`,
      400 + entries * 170 + Math.floor(rng() * 200),
      [["Entries", fmt.number(entries)], ["Content", "data"], ["Added by snapshot", String(snapshotId - index * 7)]],
    );
  });
  const deleteManifests = Array.from({ length: Math.ceil(deleteFiles / 200) }, (_, index) => {
    const entries = Math.min(200, deleteFiles - 200 * index);
    return metadataArtifact(
      `ice-delete-manifest:${index}`,
      "Delete manifest",
      `${uuid(rng)}-m${index}.avro`,
      400 + entries * 190,
      [["Entries", fmt.number(entries)], ["Content", "deletes"]],
    );
  });
  const metadataJson = metadataArtifact(
    "ice-metadata",
    "Table metadata",
    `v${version}.metadata.json`,
    6_000 + snapshots * 420,
    [["Snapshots retained", fmt.number(snapshots)], ["Format version", "2"]],
  );
  const manifestList = metadataArtifact(
    "ice-manifest-list",
    "Manifest list",
    `snap-${snapshotId}-1-${uuid(rng)}.avro`,
    240 + (dataManifests.length + deleteManifests.length) * 130,
    [["Manifests", fmt.number(dataManifests.length + deleteManifests.length)]],
  );
  const heads: LakeHead[] = [
    { node: metadataJson, members: [] },
    { node: manifestList, members: [] },
    {
      node: metadataArtifact(
        "ice-data-manifests",
        "Manifest group",
        `data manifests · ${dataManifests.length}`,
        dataManifests.reduce((sum, item) => sum + item.bytes, 0),
      ),
      members: dataManifests,
    },
    ...(deleteManifests.length
      ? [{
          node: metadataArtifact(
            "ice-delete-manifests",
            "Manifest group",
            `delete manifests · ${deleteManifests.length}`,
            deleteManifests.reduce((sum, item) => sum + item.bytes, 0),
          ),
          members: deleteManifests,
        }]
      : []),
  ];
  return {
    family: "table",
    format: "iceberg",
    recordWord: "Physical records",
    identityTitle: "Bound snapshot",
    containment: "Iceberg's partition › data or delete file",
    leafKind: "Data file",
    name: "events",
    sourcePath: fixture
      ? "/Users/you/Source/prisena/test-data/iceberg/materialized/events/metadata/v3.metadata.json"
      : `/Users/you/Data/warehouse/analytics.db/events/metadata/v${version}.metadata.json`,
    revisionKind: "Snapshot",
    revisionValue: `…${String(snapshotId).slice(-6)}`,
    revisionId: String(snapshotId),
    revision: `snapshot ${snapshotId} · sequence ${fmt.number(snapshots)} · schema 3`,
    committedAt: "2026-09-01T13:58:41.000Z",
    layers: ["Table", "Partition", "Data / delete file"],
    root,
    metadata: { load: sumLoad([metadataJson, manifestList, ...dataManifests, ...deleteManifests]), heads },
    facts: [
      ["Format version", "2"],
      ["Snapshot", String(snapshotId)],
      ["Sequence number", fmt.number(snapshots)],
      ["Operation", "append"],
      ["Schema", "schema 3 · 14 fields"],
      ["Partition spec", "spec 1 · dt = day(ts)"],
      ["Sort order", "order 1 · ts asc"],
    ],
    shape: [
      ["Partitions", fmt.number(partitions.length)],
      ["Active data files", fmt.number(dataFiles)],
      ["Active delete files", fmt.number(deleteFiles)],
      ["Physical records", fmt.number(root.records)],
      ["Manifests", fmt.number(dataManifests.length + deleteManifests.length)],
      ["Snapshots retained", fmt.number(snapshots)],
    ],
  };
}

// ---- Delta Lake -----------------------------------------------------------------------

function deltaLake(size: LakeSize): LakeTable {
  const rng = mulberry32(size === "fixture" ? 21 : size === "production" ? 22 : 23);
  const dayCount = size === "fixture" ? 2 : size === "production" ? 90 : 730;
  const days = daysEnding(dayCount);
  const fixture = size === "fixture";
  const huge = size === "huge";
  let vectors = 0;
  const partitions = days.map((day, d) => {
    const age = dayCount - d;
    // OPTIMIZE ran on everything older than two weeks; the huge table never ran it.
    const compacted = !fixture && !huge && age > 14;
    const fileCount = fixture ? 2 : compacted ? 4 + Math.floor(rng() * 5) : 40 + Math.floor(rng() * 80);
    const files: LakeNode[] = Array.from({ length: fileCount }, (_, index) => {
      const bytes = fixture
        ? Math.round(1_000 + rng() * 300)
        : Math.round((compacted ? 200 + rng() * 56 : 5 + rng() * 35) * MiB);
      const records = Math.max(1, Math.round(bytes / (fixture ? 340 : 120)));
      const carriesVector = !fixture && age <= 30 && rng() < 0.1;
      const cardinality = carriesVector ? Math.max(1, Math.round(records * (0.001 + rng() * 0.03))) : 0;
      if (carriesVector) vectors += 1;
      return leaf({
        id: `delta:${day}:${index}`,
        kind: "Data file",
        label: shortBytes(bytes),
        name: `part-${String(index).padStart(5, "0")}-${uuid(rng)}.c000.snappy.parquet`,
        facts: [
          ["Stats", `numRecords ${fmt.number(records)}`],
          ["Deletion vector", carriesVector ? `${fmt.number(cardinality)} rows · inline` : "none"],
        ],
        marks: carriesVector ? ["DV"] : [],
        bytes,
        records,
        deleteRecords: cardinality,
        fileCount: 1,
      });
    });
    return branch(
      {
        id: `delta:${day}`,
        kind: "Partition",
        label: `dt=${day}`,
        short: day.slice(5),
        name: `dt=${day}`,
        facts: [["Directory", `dt=${day}/`]],
        marks: compacted ? ["optimized"] : ["small files"],
      },
      files,
    );
  });
  const root = branch({ id: "table", kind: "Table", label: "transactions", name: "transactions" }, partitions);

  const commitsPerDay = fixture ? 1 : huge ? 96 : 24;
  const version = fixture ? 3 : huge ? 18_412 : 523;
  const retainedCommits = fixture ? version + 1 : Math.min(version + 1, 30 * commitsPerDay);
  const checkpointEvery = 10;
  const lastCheckpoint = Math.floor(version / checkpointEvery) * checkpointEvery;
  const commits = Array.from({ length: retainedCommits }, (_, index) => {
    const v = version - retainedCommits + 1 + index;
    const bytes = fixture ? 800 + Math.floor(rng() * 600) : Math.round((2 + rng() * 40) * KiB);
    return metadataArtifact(
      `delta-commit:${v}`,
      "Commit",
      `${String(v).padStart(20, "0")}.json`,
      bytes,
      [["Version", fmt.number(v)], ["Operation", v % 7 === 0 ? "OPTIMIZE" : "STREAMING UPDATE"]],
    );
  });
  const checkpointCount = fixture
    ? (version >= checkpointEvery ? 1 : 0)
    : Math.floor(retainedCommits / checkpointEvery);
  const checkpointBytes = Math.round(root.fileCount * 350 * (1.1 + rng() * 0.3));
  const checkpoints = Array.from({ length: checkpointCount }, (_, index) => {
    const v = lastCheckpoint - (checkpointCount - 1 - index) * checkpointEvery;
    return metadataArtifact(
      `delta-checkpoint:${v}`,
      "Checkpoint",
      `${String(v).padStart(20, "0")}.checkpoint.parquet`,
      Math.round(checkpointBytes * (0.85 + (index / Math.max(1, checkpointCount)) * 0.15)),
      [["Version", fmt.number(v)], ["Actions", fmt.number(root.fileCount + 2)]],
    );
  });
  const lastCheckpointFile = metadataArtifact(
    "delta-last-checkpoint",
    "Pointer",
    "_last_checkpoint",
    118,
    [["Version", fmt.number(lastCheckpoint)]],
  );
  const heads: LakeHead[] = [
    { node: lastCheckpointFile, members: [] },
    ...(checkpoints.length
      ? [{
          node: metadataArtifact(
            "delta-checkpoints",
            "Checkpoint group",
            `checkpoints · ${checkpoints.length}`,
            checkpoints.reduce((sum, item) => sum + item.bytes, 0),
            [["Cadence", `every ${checkpointEvery} versions`]],
          ),
          members: checkpoints,
        }]
      : []),
    {
      node: metadataArtifact(
        "delta-commits",
        "Commit group",
        `JSON commits · ${commits.length}`,
        commits.reduce((sum, item) => sum + item.bytes, 0),
        [["Retention", fixture ? "all" : "30 days"]],
      ),
      members: commits,
    },
  ];
  return {
    family: "table",
    format: "delta",
    recordWord: "Physical records",
    identityTitle: "Bound version",
    containment: "Delta's partition › data file",
    leafKind: "Data file",
    name: "transactions",
    sourcePath: fixture
      ? "/Users/you/Source/prisena/test-data/delta/table-with-dv-small"
      : "/Users/you/Data/warehouse/finance.db/transactions",
    revisionKind: "Version",
    revisionValue: `v${fmt.number(version)}`,
    revisionId: String(version),
    revision: `version ${fmt.number(version)} · checkpoint ${fmt.number(lastCheckpoint)}`,
    committedAt: "2026-09-01T14:05:12.000Z",
    layers: ["Table", "Partition", "Data file"],
    root,
    metadata: { load: sumLoad([lastCheckpointFile, ...checkpoints, ...commits]), heads },
    facts: [
      ["Version", fmt.number(version)],
      ["Protocol", "reader 3 · writer 7"],
      ["Features", "deletionVectors, columnMapping"],
      ["Last checkpoint", fmt.number(lastCheckpoint)],
      ["Log retention", fixture ? "all versions" : "30 days"],
      ["Committed", fmt.sourceDateTime("2026-09-01T14:05:12.000Z")],
    ],
    shape: [
      ["Partition columns", "dt"],
      ["Partitions", fmt.number(partitions.length)],
      ["Active files", fmt.number(root.fileCount)],
      ["Deletion vectors", fmt.number(vectors)],
      ["Physical records", fmt.number(root.records)],
      ["Log artifacts", fmt.number(commits.length + checkpoints.length + 1)],
    ],
  };
}

// ---- Hudi (merge-on-read) ---------------------------------------------------------------

function hudiLake(size: LakeSize): LakeTable {
  const rng = mulberry32(size === "fixture" ? 31 : size === "production" ? 32 : 33);
  const dayCount = size === "fixture" ? 2 : size === "production" ? 60 : 365;
  const days = daysEnding(dayCount);
  const fixture = size === "fixture";
  const instant = "20260901142207000";
  let sliceCount = 0;
  let groupCount = 0;
  const partitions = days.map((day, d) => {
    const age = dayCount - d;
    const groups = fixture
      ? 2
      : size === "production"
        ? 20 + Math.floor(rng() * 40)
        : 100 + Math.floor(rng() * 40);
    const fileGroups: LakeNode[] = Array.from({ length: groups }, (_, g) => {
      groupCount += 1;
      const fileId = uuid(rng);
      const sliceTotal = !fixture && age <= 10 && rng() < 0.3 ? 2 : 1;
      const slices: LakeNode[] = Array.from({ length: sliceTotal }, (_, s) => {
        sliceCount += 1;
        const latest = s === sliceTotal - 1;
        const sliceInstant = latest ? instant : `2026083${(g % 9) + 1}0${(s + 1) * 3}1502000`;
        const baseBytes = fixture ? Math.round(1_200 + rng() * 500) : Math.round((64 + rng() * 64) * MiB);
        const base = leaf({
          id: `hudi:${day}:${g}:${s}:base`,
          kind: "File",
          label: `base · ${shortBytes(baseBytes)}`,
          short: "base",
          name: `${fileId}_0-${g}-${g * 7}_${sliceInstant}.parquet`,
          facts: [["Role", "base file"], ["Write token", `0-${g}-${g * 7}`]],
          marks: ["base"],
          bytes: baseBytes,
          records: Math.max(1, Math.round(baseBytes / (fixture ? 400 : 110))),
          deleteRecords: 0,
          fileCount: 1,
        });
        const logCount = fixture
          ? 1
          : latest
            ? (age <= 14 ? 1 + Math.floor(rng() * 4) : Math.floor(rng() * 2))
            : 0;
        const logs = Array.from({ length: logCount }, (_, n) => {
          const bytes = fixture ? Math.round(600 + rng() * 300) : Math.round((0.5 + rng() * 23) * MiB);
          const records = Math.max(1, Math.round(bytes / (fixture ? 300 : 90)));
          const deletes = rng() < 0.4 ? Math.round(records * 0.05 * rng()) : 0;
          return leaf({
            id: `hudi:${day}:${g}:${s}:log:${n}`,
            kind: "File",
            label: `log.${n + 1} · ${shortBytes(bytes)}`,
            short: `log${n + 1}`,
            name: `.${fileId}_${sliceInstant}.log.${n + 1}_0-${g}-${g * 7}`,
            facts: [["Role", "log file"], ["Blocks", `${1 + Math.floor(rng() * 3)} data${deletes ? " · 1 delete" : ""}`]],
            marks: ["log"],
            bytes,
            records,
            deleteRecords: deletes,
            fileCount: 1,
          });
        });
        return branch(
          {
            id: `hudi:${day}:${g}:${s}`,
            kind: "File slice",
            label: `${latest ? "latest" : "previous"} slice · ${logCount} logs`,
            short: latest ? "latest" : "prev",
            name: `slice @ ${sliceInstant}`,
            facts: [["Base instant", sliceInstant], ["Pending compaction", latest && logCount > 2 ? "yes" : "no"]],
            marks: latest ? ["latest"] : ["pending clean"],
          },
          [base, ...logs],
        );
      });
      return branch(
        {
          id: `hudi:${day}:${g}`,
          kind: "File group",
          label: `group ${fileId.slice(0, 8)}`,
          short: fileId.slice(0, 4),
          name: `file group ${fileId}`,
          facts: [["File ID", fileId], ["Slices", String(sliceTotal)]],
        },
        slices,
      );
    });
    return branch(
      {
        id: `hudi:${day}`,
        kind: "Partition",
        label: `dt=${day}`,
        short: day.slice(5),
        name: `dt=${day}`,
        facts: [["File groups", fmt.number(groups)]],
      },
      fileGroups,
    );
  });
  const root = branch({ id: "table", kind: "Table", label: "trips", name: "trips" }, partitions);

  const instantCount = fixture ? 3 : size === "production" ? 48 : 60;
  const instants = Array.from({ length: instantCount }, (_, index) => {
    const kind = index % 8 === 7 ? "compaction.commit" : index % 5 === 4 ? "clean" : "deltacommit";
    const time = `202608${String(1 + Math.floor(index / 2)).padStart(2, "0")}${String(index % 24).padStart(2, "0")}1502${String(index).padStart(3, "0")}`;
    const bytes = fixture
      ? 900 + Math.floor(rng() * 800)
      : Math.round((kind === "clean" ? 5 + rng() * 25 : 20 + rng() * 60) * KiB);
    return metadataArtifact(
      `hudi-instant:${index}`,
      "Instant",
      `${time}.${kind}`,
      bytes,
      [["Action", kind], ["State", "completed"]],
    );
  });
  const properties = metadataArtifact(
    "hudi-properties",
    "Properties",
    "hoodie.properties",
    1_412,
    [["Table type", "MERGE_ON_READ"], ["Table version", "8"]],
  );
  const metadataTable = Array.from({ length: fixture ? 1 : 4 }, (_, index) => metadataArtifact(
    `hudi-mdt:${index}`,
    "Metadata table file",
    index === 0 ? "files-0000_….parquet" : `.files-0000_….log.${index}`,
    fixture ? 4_200 : Math.round((index === 0 ? 24 : 3) * MiB * (0.8 + rng() * 0.4)),
    [["Partition", "files"], ["Role", index === 0 ? "base" : "log"]],
  ));
  const heads: LakeHead[] = [
    { node: properties, members: [] },
    {
      node: metadataArtifact(
        "hudi-timeline",
        "Timeline",
        `active timeline · ${instants.length} instants`,
        instants.reduce((sum, item) => sum + item.bytes, 0),
        [["Archived", fixture ? "none" : "beyond 30 instants"]],
      ),
      members: instants,
    },
    {
      node: metadataArtifact(
        "hudi-mdt",
        "Metadata table",
        ".hoodie/metadata · files",
        metadataTable.reduce((sum, item) => sum + item.bytes, 0),
      ),
      members: metadataTable,
    },
  ];
  return {
    family: "table",
    format: "hudi",
    recordWord: "Physical records",
    identityTitle: "Bound instant",
    containment: "Hudi's partition › file group › file slice › base or log file",
    leafKind: "File",
    name: "trips",
    sourcePath: fixture
      ? "/Users/you/Source/prisena/test-data/hudi/materialized/v6_trips_8i1u"
      : "/Users/you/Data/warehouse/mobility.db/trips",
    revisionKind: "Instant",
    revisionValue: instant.slice(8, 14),
    revisionId: instant,
    revision: `instant ${instant} · deltacommit · completed`,
    committedAt: "2026-09-01T14:22:07.000Z",
    layers: ["Table", "Partition", "File group", "File slice", "File"],
    root,
    metadata: { load: sumLoad([properties, ...instants, ...metadataTable]), heads },
    facts: [
      ["Table type", "MERGE_ON_READ"],
      ["Table version", "8 · timeline layout 2"],
      ["Bound instant", instant],
      ["Action", "deltacommit · completed"],
      ["Record key", "trip_id"],
      ["Precombine", "updated_at"],
      ["Base file format", "parquet"],
    ],
    shape: [
      ["Partitions", fmt.number(partitions.length)],
      ["File groups", fmt.number(groupCount)],
      ["File slices", fmt.number(sliceCount)],
      ["Files", fmt.number(root.fileCount)],
      ["Physical records", fmt.number(root.records)],
      ["Active instants", fmt.number(instants.length)],
    ],
  };
}

const cache = new Map<string, LakeTable>();

/** Built on first use and kept: a huge table is a few hundred thousand nodes. */
export function lakeTable(format: LakeFormat, size: LakeSize): LakeTable {
  const key = `${format}:${size}`;
  const cached = cache.get(key);
  if (cached) return cached;
  const built = format === "paimon"
    ? paimonLake(size)
    : format === "iceberg"
      ? icebergLake(size)
      : format === "delta"
        ? deltaLake(size)
        : hudiLake(size);
  cache.set(key, built);
  return built;
}
