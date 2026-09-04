import {
  useEffect,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import type { PrototypeVariant } from "../PrototypeSwitcher";
import { PrototypeHarness, useSurfaceTone } from "../harness/PrototypeHarness";

// Three radically different reviews of one current-five Structure Role model,
// switchable through ?variant=A|B|C on /data-format-icons-prototype.html.
// PROTOTYPE ONLY: static fixtures, local SVGs, and Codicons; no native bridge,
// source read, persistence, support claim, or product mutation.

type VariantKey = "A" | "B" | "C";
type CurrentFormatId = "parquet" | "orc" | "avro" | "csv" | "paimon" | "iceberg" | "deltaLake" | "hudi";
type FutureFormatId =
  | "lanceDb"
  | "vortex"
  | "nimble"
  | "velox"
  | "levelDb"
  | "rocksDb";
type FormatId = CurrentFormatId | FutureFormatId;
type TargetStatus = "current" | "future";
type TargetGlyphShape = "file" | "table" | "database" | "engine" | "kvStore";
type StructureRoleId =
  | "schema-contract"
  | "revision"
  | "metadata-inventory"
  | "data-artifact"
  | "layout-coordinate"
  | "physical-group"
  | "field-segment"
  | "encoded-unit"
  | "pruning-structure"
  | "deletion-vector"
  | "stored-payload"
  | "other";
type EvidenceState = "complete" | "partial" | "retained" | "unloaded";
type NodePlacement = "retained-object" | "live-route-child" | "product-contract";

interface TargetMeta {
  readonly id: FormatId;
  readonly status: TargetStatus;
  readonly glyphShape: TargetGlyphShape;
  readonly label: string;
  readonly fileName: string;
  readonly typeLabel: string;
  readonly accentDark: string;
  readonly accentLight: string;
  readonly summary: string;
  readonly facts: readonly [string, string, string];
}

interface StructureRoleMeta {
  readonly id: StructureRoleId;
  readonly label: string;
  readonly semanticId: `structure.role.${StructureRoleId}`;
  readonly colorDark: string;
  readonly colorLight: string;
  readonly description: string;
}

interface StructureNode {
  readonly id: string;
  readonly format: CurrentFormatId;
  readonly role: StructureRoleId;
  readonly nativeKind: string;
  readonly term: string;
  readonly detail: string;
  readonly glyphId: string;
  readonly depth: number;
  readonly placement: NodePlacement;
  readonly evidence: EvidenceState;
}

const VARIANTS: ReadonlyArray<PrototypeVariant<VariantKey>> = [
  {
    key: "A",
    name: "Workbench Tree",
    stance: "A real-density current-five Outline where depth, selection, and evidence never own role color",
  },
  {
    key: "B",
    name: "Role Atlas",
    stance: "A role-first atlas and five-format mapping matrix with exact native terms and glyph asset IDs",
  },
  {
    key: "C",
    name: "Stress Lab",
    stance: "A label-hidden collision, state, scale, and diagnostic-monochrome test for the current mapping",
  },
];

export const ROLE_ORDER: readonly Exclude<StructureRoleId, "other">[] = [
  "schema-contract",
  "revision",
  "metadata-inventory",
  "data-artifact",
  "layout-coordinate",
  "physical-group",
  "field-segment",
  "encoded-unit",
  "pruning-structure",
  "deletion-vector",
  "stored-payload",
];

export const ROLES: Record<StructureRoleId, StructureRoleMeta> = {
  "schema-contract": {
    id: "schema-contract",
    label: "Schema contract",
    semanticId: "structure.role.schema-contract",
    colorDark: "#c7a0f4",
    colorLight: "#7145a1",
    description: "Source schema objects or an explicit product Read Contract that define interpretation.",
  },
  revision: {
    id: "revision",
    label: "Revision",
    semanticId: "structure.role.revision",
    colorDark: "#df9bbb",
    colorLight: "#94516f",
    description: "The exact table revision anchor selected for the Inspection Target.",
  },
  "metadata-inventory": {
    id: "metadata-inventory",
    label: "Metadata inventory",
    semanticId: "structure.role.metadata-inventory",
    colorDark: "#b8a6f2",
    colorLight: "#6855a6",
    description: "Headers, manifest identities/claims, changelog occurrences, and statistics inventory.",
  },
  "data-artifact": {
    id: "data-artifact",
    label: "Data artifact",
    semanticId: "structure.role.data-artifact",
    colorDark: "#f09b6d",
    colorLight: "#a44f24",
    description: "A revision-retained material data-file identity; membership, activity, readability, and File Reference remain separate facts.",
  },
  "layout-coordinate": {
    id: "layout-coordinate",
    label: "Layout coordinate",
    semanticId: "structure.role.layout-coordinate",
    colorDark: "#67d3bd",
    colorLight: "#147a6b",
    description: "Partition identities and bucket coordinates; native account objects, not invented tree levels.",
  },
  "physical-group": {
    id: "physical-group",
    label: "Physical group",
    semanticId: "structure.role.physical-group",
    colorDark: "#e1b45f",
    colorLight: "#895b0a",
    description: "A bounded native record group: Row Group, Stripe, or Avro Data Block.",
  },
  "field-segment": {
    id: "field-segment",
    label: "Field segment",
    semanticId: "structure.role.field-segment",
    colorDark: "#6ccdf2",
    colorLight: "#0a719c",
    description: "A field-scoped physical segment such as a Parquet Column Chunk or ORC Column.",
  },
  "encoded-unit": {
    id: "encoded-unit",
    label: "Encoded unit",
    semanticId: "structure.role.encoded-unit",
    colorDark: "#7eb8ff",
    colorLight: "#2866ae",
    description: "A physical Page or data-bearing ORC Stream whose values/bytes are encoded.",
  },
  "pruning-structure": {
    id: "pruning-structure",
    label: "Pruning structure",
    semanticId: "structure.role.pruning-structure",
    colorDark: "#d7c96c",
    colorLight: "#756618",
    description: "Index and Bloom structures intended to support pruning; presence or coverage never proves query use or a pruning result.",
  },
  "deletion-vector": {
    id: "deletion-vector",
    label: "Deletion vector",
    semanticId: "structure.role.deletion-vector",
    colorDark: "#d9a77d",
    colorLight: "#8c5c31",
    description: "A deletion-vector declaration; categorical identity, never danger/status red.",
  },
  "stored-payload": {
    id: "stored-payload",
    label: "Stored payload",
    semanticId: "structure.role.stored-payload",
    colorDark: "#a9bece",
    colorLight: "#506c7d",
    description: "A typed live-detail route child that re-presents retained bytes; not an Open-time node.",
  },
  other: {
    id: "other",
    label: "Other",
    semanticId: "structure.role.other",
    colorDark: "#a7aab2",
    colorLight: "#666a72",
    description: "Neutral fallback reserved only for a retained, genuinely unknown native kind.",
  },
};

const TARGETS: readonly TargetMeta[] = [
  {
    id: "parquet",
    status: "current",
    glyphShape: "file",
    label: "Parquet",
    fileName: "sales_2026.parquet",
    typeLabel: "Columnar file",
    accentDark: "#75beff",
    accentLight: "#1a85d6",
    summary: "Column-oriented file with independently addressable Row Groups, Column Chunks, and physical Pages.",
    facts: ["128 Row Groups", "14 physical leaves", "ZSTD"],
  },
  {
    id: "orc",
    status: "current",
    glyphShape: "file",
    label: "ORC",
    fileName: "events.orc",
    typeLabel: "Columnar file",
    accentDark: "#e7a65c",
    accentLight: "#9a6219",
    summary: "Type-aware columnar file whose Stripes own Columns, encodings, and physical Streams.",
    facts: ["24 Stripes", "18 Columns", "ZLIB"],
  },
  {
    id: "avro",
    status: "current",
    glyphShape: "file",
    label: "Avro",
    fileName: "clicks.avro",
    typeLabel: "Object container file",
    accentDark: "#9b8bd7",
    accentLight: "#6f55b1",
    summary: "Object container file with Header metadata, a Writer Schema graph, and independently framed Data Blocks.",
    facts: ["Writer Schema", "438 Data Blocks", "Snappy"],
  },
  {
    id: "csv",
    status: "current",
    glyphShape: "file",
    label: "CSV",
    fileName: "inventory.csv",
    typeLabel: "Delimited text file",
    accentDark: "#5fb87d",
    accentLight: "#2c7d52",
    summary: "A csv-standard-v1 Read Contract over logical rows; no invented block, page, or physical-group hierarchy.",
    facts: ["UTF-8", "Header present", "Comma delimiter"],
  },
  {
    id: "paimon",
    status: "current",
    glyphShape: "table",
    label: "Paimon",
    fileName: "orders",
    typeLabel: "Table format target",
    accentDark: "#4ec9b0",
    accentLight: "#14847c",
    summary: "One bound table revision from Snapshot and Schema through membership claims to physical artifacts.",
    facts: ["Snapshot 42", "Schema 7", "36 active files"],
  },
  {
    id: "iceberg",
    status: "future",
    glyphShape: "table",
    label: "Iceberg",
    fileName: "iceberg_orders",
    typeLabel: "Table format candidate",
    accentDark: "#8bb8c9",
    accentLight: "#306f86",
    summary: "Future identity context only.",
    facts: ["IB", "Table", "No adapter"],
  },
  {
    id: "hudi",
    status: "future",
    glyphShape: "table",
    label: "Hudi",
    fileName: "hudi_orders",
    typeLabel: "Table format candidate",
    accentDark: "#d89a76",
    accentLight: "#8c5634",
    summary: "Future identity context only.",
    facts: ["HU", "Table", "No adapter"],
  },
  {
    id: "deltaLake",
    status: "future",
    glyphShape: "table",
    label: "Delta Lake",
    fileName: "delta_events",
    typeLabel: "Table format candidate",
    accentDark: "#a8a4da",
    accentLight: "#625d9b",
    summary: "Future identity context only.",
    facts: ["DL", "Table", "No adapter"],
  },
  {
    id: "lanceDb",
    status: "future",
    glyphShape: "database",
    label: "LanceDB",
    fileName: "lancedb_vectors",
    typeLabel: "Database candidate",
    accentDark: "#d99cc0",
    accentLight: "#944d77",
    summary: "Future identity context only.",
    facts: ["LA", "Database", "No adapter"],
  },
  {
    id: "vortex",
    status: "future",
    glyphShape: "file",
    label: "Vortex",
    fileName: "events.vortex",
    typeLabel: "Columnar format candidate",
    accentDark: "#73c3c9",
    accentLight: "#267a80",
    summary: "Future identity context only.",
    facts: ["VX", "File", "No adapter"],
  },
  {
    id: "nimble",
    status: "future",
    glyphShape: "file",
    label: "Nimble",
    fileName: "events.nimble",
    typeLabel: "Columnar format candidate",
    accentDark: "#d5be72",
    accentLight: "#77651f",
    summary: "Future identity context only.",
    facts: ["NM", "File", "No adapter"],
  },
  {
    id: "velox",
    status: "future",
    glyphShape: "engine",
    label: "Velox",
    fileName: "velox_pipeline",
    typeLabel: "Execution engine candidate",
    accentDark: "#91aed4",
    accentLight: "#4e6990",
    summary: "Future identity context only.",
    facts: ["VL", "Engine", "No adapter"],
  },
  {
    id: "levelDb",
    status: "future",
    glyphShape: "kvStore",
    label: "LevelDB",
    fileName: "leveldb_store",
    typeLabel: "KV store candidate",
    accentDark: "#afb3bc",
    accentLight: "#5d646e",
    summary: "Future identity context only.",
    facts: ["LD", "KV store", "No adapter"],
  },
  {
    id: "rocksDb",
    status: "future",
    glyphShape: "kvStore",
    label: "RocksDB",
    fileName: "rocksdb_store",
    typeLabel: "KV store candidate",
    accentDark: "#aabc78",
    accentLight: "#607331",
    summary: "Future identity context only.",
    facts: ["RK", "KV store", "No adapter"],
  },
];

const CURRENT_FORMAT_IDS: readonly CurrentFormatId[] = [
  "parquet", "orc", "avro", "csv", "paimon", "iceberg", "deltaLake", "hudi",
];

const CURRENT_STRUCTURE_BY_FORMAT: Record<CurrentFormatId, readonly StructureNode[]> = {
  parquet: [
    { id: "parquet.schema-field", format: "parquet", role: "schema-contract", nativeKind: "parquet.SchemaField", term: "customer_id", detail: "Retained physical schema leaf", glyphId: "codicon:symbol-field", depth: 0, placement: "retained-object", evidence: "complete" },
    { id: "parquet.row-group", format: "parquet", role: "physical-group", nativeKind: "parquet.RowGroup", term: "Row Group 0", detail: "65,536 rows", glyphId: "local:row-group", depth: 0, placement: "retained-object", evidence: "complete" },
    { id: "parquet.column-chunk", format: "parquet", role: "field-segment", nativeKind: "parquet.ColumnChunk", term: "Column Chunk 3", detail: "customer_id field segment", glyphId: "local:column-chunk", depth: 1, placement: "retained-object", evidence: "complete" },
    { id: "parquet.dictionary-page", format: "parquet", role: "encoded-unit", nativeKind: "parquet.Page.dictionary", term: "Dictionary Page 0", detail: "Dictionary is an encoded physical Page, not an index", glyphId: "local:dictionary-page", depth: 2, placement: "retained-object", evidence: "complete" },
    { id: "parquet.data-page-v1", format: "parquet", role: "encoded-unit", nativeKind: "parquet.Page.dataPageV1", term: "Data Page V1", detail: "Exact retained Page kind", glyphId: "local:data-page-v1", depth: 2, placement: "retained-object", evidence: "complete" },
    { id: "parquet.data-page-v2", format: "parquet", role: "encoded-unit", nativeKind: "parquet.Page.dataPageV2", term: "Data Page V2", detail: "Exact retained Page kind", glyphId: "local:data-page-v2", depth: 2, placement: "retained-object", evidence: "complete" },
    { id: "parquet.index-page", format: "parquet", role: "pruning-structure", nativeKind: "parquet.Page.index", term: "Index Page", detail: "Physical INDEX_PAGE; distinct from Column/Offset Index evidence", glyphId: "local:page-index", depth: 2, placement: "retained-object", evidence: "partial" },
    { id: "parquet.unknown-page", format: "parquet", role: "encoded-unit", nativeKind: "parquet.Page.unknown", term: "Unknown Page", detail: "Retained Page with unknown exact Page kind", glyphId: "local:unknown-page", depth: 2, placement: "retained-object", evidence: "partial" },
    { id: "parquet.stored-payload", format: "parquet", role: "stored-payload", nativeKind: "parquet.page-stored-payload", term: "Stored payload", detail: "Typed Live Detail route child; 64-byte retained sample", glyphId: "local:stored-payload", depth: 3, placement: "live-route-child", evidence: "retained" },
  ],
  orc: [
    { id: "orc.schema-node", format: "orc", role: "schema-contract", nativeKind: "orc.SchemaNode", term: "STRUCT · orders", detail: "Retained ORC type-graph node", glyphId: "codicon:symbol-interface", depth: 0, placement: "retained-object", evidence: "complete" },
    { id: "orc.stripe", format: "orc", role: "physical-group", nativeKind: "orc.Stripe", term: "Stripe 0", detail: "8,192 rows", glyphId: "local:stripe", depth: 0, placement: "retained-object", evidence: "complete" },
    { id: "orc.column", format: "orc", role: "field-segment", nativeKind: "orc.Column", term: "Column 4 · customer_id", detail: "Stripe-scoped physical field segment", glyphId: "codicon:symbol-variable", depth: 1, placement: "retained-object", evidence: "complete" },
    { id: "orc.stream-present", format: "orc", role: "encoded-unit", nativeKind: "orc.Stream.PRESENT", term: "Stream PRESENT", detail: "Exact Stream.Kind token", glyphId: "local:stream-present", depth: 2, placement: "retained-object", evidence: "complete" },
    { id: "orc.stream-data", format: "orc", role: "encoded-unit", nativeKind: "orc.Stream.DATA", term: "Stream DATA", detail: "Exact Stream.Kind token", glyphId: "local:stream-data", depth: 2, placement: "retained-object", evidence: "complete" },
    { id: "orc.stream-length", format: "orc", role: "encoded-unit", nativeKind: "orc.Stream.LENGTH", term: "Stream LENGTH", detail: "Exact Stream.Kind token", glyphId: "local:stream-length", depth: 2, placement: "retained-object", evidence: "complete" },
    { id: "orc.stream-dictionary-data", format: "orc", role: "encoded-unit", nativeKind: "orc.Stream.DICTIONARY_DATA", term: "Stream DICTIONARY_DATA", detail: "Dictionary is a qualifier; this remains encoded data", glyphId: "local:stream-dictionary-data", depth: 2, placement: "retained-object", evidence: "complete" },
    { id: "orc.stream-dictionary-count", format: "orc", role: "encoded-unit", nativeKind: "orc.Stream.DICTIONARY_COUNT", term: "Stream DICTIONARY_COUNT", detail: "Dictionary is a qualifier; this remains encoded data", glyphId: "local:stream-dictionary-count", depth: 2, placement: "retained-object", evidence: "complete" },
    { id: "orc.stream-secondary", format: "orc", role: "encoded-unit", nativeKind: "orc.Stream.SECONDARY", term: "Stream SECONDARY", detail: "Exact Stream.Kind token", glyphId: "local:stream-secondary", depth: 2, placement: "retained-object", evidence: "complete" },
    { id: "orc.stream-encrypted-data", format: "orc", role: "encoded-unit", nativeKind: "orc.Stream.ENCRYPTED_DATA", term: "Stream ENCRYPTED_DATA", detail: "Pinned enum; currently missing dedicated UI copy", glyphId: "local:stream-encrypted-data", depth: 2, placement: "retained-object", evidence: "complete" },
    { id: "orc.stream-row-index", format: "orc", role: "pruning-structure", nativeKind: "orc.Stream.ROW_INDEX", term: "Stream ROW_INDEX", detail: "Index-section structure; no query-use claim", glyphId: "local:stream-row-index", depth: 2, placement: "retained-object", evidence: "complete" },
    { id: "orc.stream-bloom-filter", format: "orc", role: "pruning-structure", nativeKind: "orc.Stream.BLOOM_FILTER", term: "Stream BLOOM_FILTER", detail: "Index-section structure; no query-use claim", glyphId: "local:stream-bloom-filter", depth: 2, placement: "retained-object", evidence: "complete" },
    { id: "orc.stream-bloom-filter-utf8", format: "orc", role: "pruning-structure", nativeKind: "orc.Stream.BLOOM_FILTER_UTF8", term: "Stream BLOOM_FILTER_UTF8", detail: "Index-section structure; no query-use claim", glyphId: "local:stream-bloom-filter-utf8", depth: 2, placement: "retained-object", evidence: "complete" },
    { id: "orc.stream-encrypted-index", format: "orc", role: "pruning-structure", nativeKind: "orc.Stream.ENCRYPTED_INDEX", term: "Stream ENCRYPTED_INDEX", detail: "Pinned enum; currently missing dedicated UI copy", glyphId: "local:stream-encrypted-index", depth: 2, placement: "retained-object", evidence: "complete" },
    { id: "orc.stream-stripe-statistics", format: "orc", role: "metadata-inventory", nativeKind: "orc.Stream.STRIPE_STATISTICS", term: "Stream STRIPE_STATISTICS", detail: "Pinned enum; metadata inventory, not data encoding", glyphId: "local:stream-stripe-statistics", depth: 2, placement: "retained-object", evidence: "complete" },
    { id: "orc.stream-file-statistics", format: "orc", role: "metadata-inventory", nativeKind: "orc.Stream.FILE_STATISTICS", term: "Stream FILE_STATISTICS", detail: "Pinned enum; metadata inventory, not data encoding", glyphId: "local:stream-file-statistics", depth: 2, placement: "retained-object", evidence: "complete" },
    { id: "orc.stored-payload", format: "orc", role: "stored-payload", nativeKind: "orc.stream-stored-payload", term: "Stored payload", detail: "Typed Live Detail route child; 64-byte retained sample", glyphId: "local:stream-payload", depth: 3, placement: "live-route-child", evidence: "retained" },
  ],
  avro: [
    { id: "avro.header", format: "avro", role: "metadata-inventory", nativeKind: "avro.Header", term: "Header", detail: "Magic, metadata, codec, and sync marker", glyphId: "local:avro-header", depth: 0, placement: "retained-object", evidence: "complete" },
    { id: "avro.schema-node", format: "avro", role: "schema-contract", nativeKind: "avro.SchemaNode", term: "Writer Schema · customer_id", detail: "Retained Writer Schema graph node", glyphId: "codicon:symbol-class", depth: 1, placement: "retained-object", evidence: "complete" },
    { id: "avro.data-block", format: "avro", role: "physical-group", nativeKind: "avro.DataBlock", term: "Data Block 7", detail: "1,024 framed objects", glyphId: "local:avro-block", depth: 0, placement: "retained-object", evidence: "complete" },
    { id: "avro.stored-payload", format: "avro", role: "stored-payload", nativeKind: "avro.block-stored-payload", term: "Stored payload", detail: "Typed Live Detail route child; 64-byte retained sample", glyphId: "local:block-payload", depth: 1, placement: "live-route-child", evidence: "retained" },
  ],
  csv: [
    { id: "csv.read-contract", format: "csv", role: "schema-contract", nativeKind: "csv.ReadContract", term: "Read Contract", detail: "csv-standard-v1 product contract; the only current CSV structural route", glyphId: "codicon:bracket-dot", depth: 0, placement: "product-contract", evidence: "complete" },
  ],
  paimon: [
    { id: "paimon.snapshot", format: "paimon", role: "revision", nativeKind: "paimon.Snapshot", term: "Snapshot 42", detail: "Bound main-branch revision", glyphId: "codicon:history", depth: 0, placement: "retained-object", evidence: "complete" },
    { id: "paimon.schema", format: "paimon", role: "schema-contract", nativeKind: "paimon.Schema", term: "Bound Schema 7", detail: "Revision-scoped source schema", glyphId: "codicon:symbol-namespace", depth: 1, placement: "retained-object", evidence: "complete" },
    { id: "paimon.field", format: "paimon", role: "schema-contract", nativeKind: "paimon.Field", term: "Field 4 · customer_id", detail: "Bound Schema field", glyphId: "codicon:symbol-property", depth: 2, placement: "retained-object", evidence: "complete" },
    { id: "paimon.manifest-occurrence", format: "paimon", role: "metadata-inventory", nativeKind: "paimon.ManifestOccurrence", term: "Manifest occurrence 0", detail: "Revision-scoped occurrence identity", glyphId: "codicon:list-unordered", depth: 1, placement: "retained-object", evidence: "complete" },
    { id: "paimon.manifest-artifact", format: "paimon", role: "metadata-inventory", nativeKind: "paimon.ManifestArtifact", term: "Manifest artifact · manifest-0", detail: "Shared artifact identity", glyphId: "local:manifest-artifact", depth: 1, placement: "retained-object", evidence: "complete" },
    { id: "paimon.manifest-entry", format: "paimon", role: "metadata-inventory", nativeKind: "paimon.ManifestEntryOccurrence", term: "Manifest Entry occurrence 12", detail: "ADD membership claim", glyphId: "codicon:list-ordered", depth: 2, placement: "retained-object", evidence: "partial" },
    { id: "paimon.data-file", format: "paimon", role: "data-artifact", nativeKind: "paimon.DataFileIdentity", term: "Data File · part-0007.parquet", detail: "Revision-retained material identity; activity and readability are separate", glyphId: "local:data-file", depth: 3, placement: "retained-object", evidence: "complete" },
    { id: "paimon.partition", format: "paimon", role: "layout-coordinate", nativeKind: "paimon.PartitionIdentity", term: "Partition · dt=2026-08-27", detail: "Current Revision Account object; not a hierarchy level", glyphId: "local:partition", depth: 1, placement: "retained-object", evidence: "complete" },
    { id: "paimon.bucket", format: "paimon", role: "layout-coordinate", nativeKind: "paimon.BucketCoordinate", term: "Bucket 2", detail: "Current Revision Account object; not a hierarchy level", glyphId: "codicon:package", depth: 1, placement: "retained-object", evidence: "complete" },
    { id: "paimon.changelog-entry", format: "paimon", role: "metadata-inventory", nativeKind: "paimon.ChangelogEntryOccurrence", term: "Changelog Entry 4", detail: "Changelog membership occurrence", glyphId: "local:changelog-entry", depth: 1, placement: "retained-object", evidence: "partial" },
    { id: "paimon.index-entry", format: "paimon", role: "pruning-structure", nativeKind: "paimon.IndexEntryOccurrence", term: "Index Entry · bloom", detail: "Index account occurrence", glyphId: "local:table-index", depth: 1, placement: "retained-object", evidence: "partial" },
    { id: "paimon.deletion-vector", format: "paimon", role: "deletion-vector", nativeKind: "paimon.DeletionVectorDeclaration", term: "Deletion Vector declaration", detail: "Qualification reached through Indexes", glyphId: "local:deletion-vector", depth: 2, placement: "retained-object", evidence: "partial" },
  ],
  // Iceberg, Delta and Hudi below share silhouettes with Paimon wherever they
  // share a concept, which is most of the time. A Snapshot is a Snapshot; the
  // format is carried by the Target Icon in the tab and the breadcrumb, and
  // ADR-0095 already decided the structure mark spends no hue on identity. Two
  // structure nodes from different formats are never siblings in one tree, so a
  // shared drawing costs a reader nothing and saves the vocabulary the thing it
  // is shortest of — separation. What is NOT allowed is two node kinds of the
  // SAME format sharing a drawing, because those do stand side by side.
  iceberg: [
    { id: "iceberg.snapshot-summary", format: "iceberg", role: "revision", nativeKind: "iceberg.SnapshotSummary", term: "Snapshot 3821…", detail: "Bound table snapshot", glyphId: "codicon:history", depth: 0, placement: "retained-object", evidence: "complete" },
    { id: "iceberg.schema-fields", format: "iceberg", role: "schema-contract", nativeKind: "iceberg.SchemaField", term: "Field 4 · customer_id", detail: "Snapshot-bound schema field", glyphId: "codicon:symbol-property", depth: 1, placement: "retained-object", evidence: "complete" },
    { id: "iceberg.partition-specs", format: "iceberg", role: "layout-coordinate", nativeKind: "iceberg.PartitionSpec", term: "Partition spec 0", detail: "The rule that assigns rows to partitions, not a partition", glyphId: "local:partition-spec", depth: 1, placement: "retained-object", evidence: "complete" },
    { id: "iceberg.sort-orders", format: "iceberg", role: "layout-coordinate", nativeKind: "iceberg.SortOrder", term: "Sort order 1", detail: "Declared ordering within a partition", glyphId: "local:sort-order", depth: 1, placement: "retained-object", evidence: "complete" },
    { id: "iceberg.manifest-occurrences", format: "iceberg", role: "metadata-inventory", nativeKind: "iceberg.ManifestOccurrence", term: "Manifest occurrence 0", detail: "Snapshot-scoped occurrence identity", glyphId: "codicon:list-unordered", depth: 1, placement: "retained-object", evidence: "complete" },
    { id: "iceberg.manifest-artifacts", format: "iceberg", role: "metadata-inventory", nativeKind: "iceberg.ManifestArtifact", term: "Manifest artifact · m0.avro", detail: "Shared artifact identity", glyphId: "local:manifest-artifact", depth: 1, placement: "retained-object", evidence: "complete" },
    { id: "iceberg.manifest-entries", format: "iceberg", role: "metadata-inventory", nativeKind: "iceberg.ManifestEntry", term: "Manifest Entry 12", detail: "ADDED membership claim", glyphId: "codicon:list-ordered", depth: 2, placement: "retained-object", evidence: "partial" },
    { id: "iceberg.file-identities", format: "iceberg", role: "data-artifact", nativeKind: "iceberg.FileIdentity", term: "Data File · 00007.parquet", detail: "Snapshot-retained material identity", glyphId: "local:data-file", depth: 3, placement: "retained-object", evidence: "complete" },
    { id: "iceberg.retained-values", format: "iceberg", role: "stored-payload", nativeKind: "iceberg.retained-values", term: "Retained values", detail: "Typed Live Detail route child; 64-byte retained sample", glyphId: "local:stored-payload", depth: 4, placement: "live-route-child", evidence: "retained" },
  ],
  deltaLake: [
    { id: "delta.log-artifacts", format: "deltaLake", role: "metadata-inventory", nativeKind: "delta.LogArtifact", term: "00000000000000000042.json", detail: "One file of the _delta_log", glyphId: "local:manifest-artifact", depth: 0, placement: "retained-object", evidence: "complete" },
    { id: "delta.action-occurrences", format: "deltaLake", role: "metadata-inventory", nativeKind: "delta.ActionOccurrence", term: "add · ordinal 3", detail: "One action inside a commit, in file order", glyphId: "codicon:list-ordered", depth: 1, placement: "retained-object", evidence: "complete" },
    { id: "delta.active-files", format: "deltaLake", role: "data-artifact", nativeKind: "delta.ActiveFile", term: "Data File · part-00007.parquet", detail: "Version-retained material identity", glyphId: "local:data-file", depth: 1, placement: "retained-object", evidence: "complete" },
    { id: "delta.tombstones", format: "deltaLake", role: "data-artifact", nativeKind: "delta.Tombstone", term: "Tombstone · part-00002.parquet", detail: "A file the version removed; the identity survives, the membership does not", glyphId: "local:tombstone", depth: 1, placement: "retained-object", evidence: "partial" },
    { id: "delta.provider-inventory", format: "deltaLake", role: "metadata-inventory", nativeKind: "delta.ProviderInventory", term: "Provider inventory", detail: "What the reader found on disk, by role", glyphId: "codicon:list-unordered", depth: 0, placement: "retained-object", evidence: "complete" },
  ],
  hudi: [
    { id: "hudi.timeline-occurrences", format: "hudi", role: "revision", nativeKind: "hudi.TimelineOccurrence", term: "Instant · 20260828120000", detail: "One completed instant on the timeline", glyphId: "codicon:history", depth: 0, placement: "retained-object", evidence: "complete" },
    { id: "hudi.instant-metadata", format: "hudi", role: "metadata-inventory", nativeKind: "hudi.InstantMetadata", term: "Instant metadata", detail: "The commit record the instant points at", glyphId: "local:manifest-artifact", depth: 1, placement: "retained-object", evidence: "complete" },
    { id: "hudi.partitions", format: "hudi", role: "layout-coordinate", nativeKind: "hudi.Partition", term: "Partition · dt=2026-08-27", detail: "Instant-scoped partition path", glyphId: "local:partition", depth: 1, placement: "retained-object", evidence: "complete" },
    { id: "hudi.file-groups", format: "hudi", role: "physical-group", nativeKind: "hudi.FileGroup", term: "File Group · fg-0004", detail: "Every slice that shares one file ID", glyphId: "local:file-group", depth: 2, placement: "retained-object", evidence: "complete" },
    { id: "hudi.file-slices", format: "hudi", role: "physical-group", nativeKind: "hudi.FileSlice", term: "File Slice @ 2026…0000", detail: "One base file and the log files written after it", glyphId: "local:file-slice", depth: 3, placement: "retained-object", evidence: "complete" },
    { id: "hudi.artifacts", format: "hudi", role: "data-artifact", nativeKind: "hudi.Artifact", term: "Artifacts · 1 base, 3 log", detail: "Every physical file the slice is made of", glyphId: "local:artifact-bundle", depth: 4, placement: "retained-object", evidence: "partial" },
    { id: "hudi.active-base-files", format: "hudi", role: "data-artifact", nativeKind: "hudi.ActiveBaseFile", term: "Base File · …_0_1.parquet", detail: "The columnar file a slice reads from", glyphId: "local:data-file", depth: 4, placement: "retained-object", evidence: "complete" },
    { id: "hudi.log-blocks", format: "hudi", role: "encoded-unit", nativeKind: "hudi.LogBlock", term: "Log Block 2 · AVRO", detail: "One framed block inside a log file", glyphId: "local:log-block", depth: 5, placement: "retained-object", evidence: "complete" },
    { id: "hudi.raw-values", format: "hudi", role: "stored-payload", nativeKind: "hudi.raw-values", term: "Raw values", detail: "Typed Live Detail route child; 64-byte retained sample", glyphId: "local:stored-payload", depth: 6, placement: "live-route-child", evidence: "retained" },
  ],
};

export const ALL_CURRENT_NODES = CURRENT_FORMAT_IDS.flatMap((format) => CURRENT_STRUCTURE_BY_FORMAT[format]);

const PRESENTATION_ONLY_ITEMS = [
  "Overview",
  "Row Groups / Stripes / Blocks collection routes",
  "Manifest List and other collection headings",
  "Current Revision / Metadata lineage / Current state gateways",
  "CSV Header Fields / Logical Rows / Text Envelope readings",
  "Preview / Physical entries / Run results",
] as const;

const PAIMON_LEAF_REUSED_ROLES = new Set<StructureRoleId>([
  "schema-contract",
  "physical-group",
  "field-segment",
  "encoded-unit",
  "pruning-structure",
  "stored-payload",
]);

const STRESS_GROUPS: ReadonlyArray<{
  readonly title: string;
  readonly question: string;
  readonly nodeIds: readonly string[];
}> = [
  {
    title: "Schema contract is not one generic document",
    question: "Can four source-schema objects and the CSV product contract remain exact under one role color?",
    nodeIds: ["parquet.schema-field", "orc.schema-node", "avro.schema-node", "csv.read-contract", "paimon.schema", "paimon.field"],
  },
  {
    title: "Physical group silhouettes",
    question: "Can Row Group, Stripe, and Data Block survive with labels hidden?",
    nodeIds: ["parquet.row-group", "orc.stripe", "avro.data-block"],
  },
  {
    title: "Field segment scope",
    question: "Can a contiguous Parquet Column Chunk and an ORC Column retain different native meaning under one field-segment color?",
    nodeIds: ["parquet.column-chunk", "orc.column"],
  },
  {
    title: "Encoded unit collisions",
    question: "Can every exact Parquet data-Page and ORC data-Stream kind survive at 12–16px?",
    nodeIds: [
      "parquet.dictionary-page",
      "parquet.data-page-v1",
      "parquet.data-page-v2",
      "parquet.unknown-page",
      "orc.stream-present",
      "orc.stream-data",
      "orc.stream-length",
      "orc.stream-dictionary-data",
      "orc.stream-dictionary-count",
      "orc.stream-secondary",
      "orc.stream-encrypted-data",
    ],
  },
  {
    title: "Pruning scope collisions",
    question: "Can Page Index, ORC index/Bloom Streams, and Paimon Index Entry retain distinct scope?",
    nodeIds: ["parquet.index-page", "orc.stream-row-index", "orc.stream-bloom-filter", "orc.stream-bloom-filter-utf8", "orc.stream-encrypted-index", "paimon.index-entry"],
  },
  {
    title: "Metadata inventory collisions",
    question: "Can Header, ORC statistics, and Paimon inventory occurrences stay distinct?",
    nodeIds: ["avro.header", "orc.stream-stripe-statistics", "orc.stream-file-statistics", "paimon.manifest-occurrence", "paimon.manifest-artifact", "paimon.manifest-entry", "paimon.changelog-entry"],
  },
  {
    title: "Material versus retained versus removed",
    question: "Can Data File, three payload contexts, and Deletion Vector remain unambiguous?",
    nodeIds: ["paimon.data-file", "parquet.stored-payload", "orc.stored-payload", "avro.stored-payload", "paimon.deletion-vector"],
  },
  {
    title: "Revision and layout coordinates",
    question: "Can Snapshot, Partition Identity, and Bucket Coordinate remain categorical without implying tree ancestry?",
    nodeIds: ["paimon.snapshot", "paimon.partition", "paimon.bucket"],
  },
];

const STRESS_NODE_IDS = STRESS_GROUPS.flatMap((group) => group.nodeIds);
const STRESS_COVERAGE = new Set(STRESS_NODE_IDS).size;

const ROLE_NEIGHBOR_PAIRS: ReadonlyArray<{
  readonly first: StructureRoleId;
  readonly second: StructureRoleId;
  readonly question: string;
}> = [
  { first: "schema-contract", second: "metadata-inventory", question: "Definition versus metadata envelope" },
  { first: "physical-group", second: "pruning-structure", question: "Stored grouping versus pruning structure" },
  { first: "data-artifact", second: "deletion-vector", question: "Material identity versus deletion declaration" },
  { first: "other", second: "stored-payload", question: "Retained unknown fallback versus stored payload" },
];

const FORMAT_ABBREVIATION: Record<FormatId, string> = {
  parquet: "PQ",
  orc: "OR",
  avro: "AV",
  csv: "CS",
  paimon: "PM",
  iceberg: "IB",
  hudi: "HU",
  deltaLake: "DL",
  lanceDb: "LA",
  vortex: "VX",
  nimble: "NM",
  velox: "VL",
  levelDb: "LD",
  rocksDb: "RK",
};

function targetById(id: FormatId): TargetMeta {
  const target = TARGETS.find((candidate) => candidate.id === id);
  if (!target) throw new Error(`unknown target ${id}`);
  return target;
}

function nodeById(id: string): StructureNode {
  const node = ALL_CURRENT_NODES.find((candidate) => candidate.id === id);
  if (!node) throw new Error(`unknown Structure Node fixture ${id}`);
  return node;
}

function targetStyle(target: TargetMeta): CSSProperties {
  return {
    "--dfi-format-dark": target.accentDark,
    "--dfi-format-light": target.accentLight,
  } as CSSProperties;
}

function roleStyle(role: StructureRoleId): CSSProperties {
  const meta = ROLES[role];
  return {
    "--dfi-role-dark": meta.colorDark,
    "--dfi-role-light": meta.colorLight,
  } as CSSProperties;
}

function TargetGlyphSilhouette({ shape }: { shape: TargetGlyphShape }): ReactNode {
  if (shape === "file") return <path d="M2 2h8.2L14 5.8V14H2z" fill="currentColor" />;
  if (shape === "table") return <rect x="1.75" y="2" width="12.5" height="12" rx="2" fill="currentColor" />;
  if (shape === "database") {
    return (
      <>
        <path d="M2 4.1c0-1.55 2.7-2.55 6-2.55s6 1 6 2.55v7.8c0 1.55-2.7 2.55-6 2.55s-6-1-6-2.55z" fill="currentColor" />
        <path d="M2.4 4.15c.65 1.05 2.85 1.65 5.6 1.65s4.95-.6 5.6-1.65" fill="none" stroke="var(--dfi-format-letter, #101115)" strokeOpacity="0.35" strokeWidth="0.8" />
      </>
    );
  }
  if (shape === "engine") return <path d="M4 1.75h8L15 8l-3 6.25H4L1 8z" fill="currentColor" />;
  return (
    <>
      <rect x="3.5" y="2" width="10.25" height="9" rx="1.25" fill="currentColor" fillOpacity="0.42" />
      <rect x="2.25" y="5" width="11.5" height="9" rx="1.25" fill="currentColor" />
    </>
  );
}

function TargetGlyph({ format, size = 16 }: { format: FormatId; size?: number }): ReactNode {
  const target = targetById(format);
  return (
    <svg
      className={`dfi-format-glyph is-${format}`}
      style={{ ...targetStyle(target), width: size, height: size }}
      viewBox="0 0 16 16"
      aria-hidden="true"
      focusable="false"
    >
      <TargetGlyphSilhouette shape={target.glyphShape} />
      <text
        x="8"
        y="10.45"
        fill="var(--dfi-format-letter, #101115)"
        fontFamily="ui-monospace, SFMono-Regular, Menlo, monospace"
        fontSize="5.15"
        fontWeight="900"
        letterSpacing="-0.1"
        textAnchor="middle"
      >
        {FORMAT_ABBREVIATION[format]}
      </text>
    </svg>
  );
}

export function OrcStreamKindGlyph({ glyph }: { glyph: string }): ReactNode {
  if (glyph === "stream-present") return <><rect x="2.5" y="2.5" width="11" height="11" rx="1" /><path d="M4.75 8.1 7 10.25l4.3-4.5" /></>;
  if (glyph === "stream-data") return <><path d="M4.25 2.25v9.5m0 0-1.6-1.6m1.6 1.6 1.6-1.6" /><path d="M10.75 2.25v9.5m0 0-1.6-1.6m1.6 1.6 1.6-1.6" /></>;
  if (glyph === "stream-length") return <><path d="M2.5 5v6M13.5 5v6M2.5 8h11" /><path d="m4.5 6-2 2 2 2M11.5 6l2 2-2 2" /></>;
  if (glyph === "stream-dictionary-data") return <><rect x="2.5" y="2.5" width="11" height="11" rx="1" /><path d="M5 5h3.5a2 2 0 0 1 0 4H5zM5 5v6M5 9h4a2 2 0 0 1 0 4" transform="translate(0 -1) scale(.9)" /></>;
  if (glyph === "stream-dictionary-count") return <><rect x="2.5" y="2.5" width="11" height="11" rx="1" /><path d="M5 5.5h5.5M5 8h4M5 10.5h2.5" /><circle cx="4" cy="5.5" r=".4" fill="currentColor" stroke="none" /><circle cx="4" cy="8" r=".4" fill="currentColor" stroke="none" /><circle cx="4" cy="10.5" r=".4" fill="currentColor" stroke="none" /></>;
  if (glyph === "stream-secondary") return <><path d="M3 2.5v11M8 2.5v11M13 2.5v11" /><path d="m6 5 2-2 2 2M6 11l2 2 2-2" /></>;
  if (glyph === "stream-encrypted-data") return <><rect x="3" y="7" width="10" height="7" rx="1" /><path d="M5 7V5a3 3 0 0 1 6 0v2M8 9.5v2" /></>;
  if (glyph === "stream-row-index") return <><rect x="2.5" y="2.5" width="11" height="11" rx="1" /><path d="M2.5 6h11M2.5 9.5h11M6 2.5v11" /></>;
  if (glyph === "stream-bloom-filter") return <><circle cx="8" cy="8" r="5.5" /><circle cx="5.5" cy="6" r="1" /><circle cx="9.5" cy="5.5" r="1" /><circle cx="10.5" cy="9.5" r="1" /><circle cx="6.25" cy="10.25" r="1" /></>;
  if (glyph === "stream-bloom-filter-utf8") return <><circle cx="8" cy="8" r="5.5" /><path d="M5.25 11 8 4.75 10.75 11M6.3 8.6h3.4" /></>;
  if (glyph === "stream-encrypted-index") return <><path d="M2.5 4h6M2.5 7h5M2.5 10h4" /><rect x="8" y="8" width="6" height="5.5" rx="1" /><path d="M9.5 8V6.75a1.5 1.5 0 0 1 3 0V8" /></>;
  if (glyph === "stream-stripe-statistics") return <><path d="M2.5 4h11M2.5 8h11M2.5 12h11" /><path d="M4 11V8M7 11V5M10 11V6.5M13 11V3" /></>;
  return <><path d="M3 2.25h6l4 4v7.5H3zM9 2.25v4h4" /><path d="M5 11V8.5M8 11V6.5M11 11V9.5" /></>;
}

export function LocalStructureGlyph({ glyph }: { glyph: string }): ReactNode {
  if (glyph === "row-group") return <><rect x="2.5" y="2.75" width="11" height="10.5" rx="1" /><path d="M2.5 6.25h11M2.5 9.75h11" /></>;
  if (glyph === "stripe") {
    return <><rect x="2.25" y="2.25" width="11.5" height="2.5" rx="0.65" fill="currentColor" fillOpacity="0.18" /><rect x="2.25" y="6.75" width="11.5" height="2.5" rx="0.65" fill="currentColor" fillOpacity="0.18" /><rect x="2.25" y="11.25" width="11.5" height="2.5" rx="0.65" fill="currentColor" fillOpacity="0.18" /></>;
  }
  if (glyph === "column-chunk") return <><rect x="5.25" y="2.25" width="5.5" height="11.5" rx="1" /><path d="M5.25 6h5.5M5.25 9.75h5.5" /></>;
  if (glyph.startsWith("stream-") && glyph !== "stream-payload") return <OrcStreamKindGlyph glyph={glyph} />;
  // V1 keeps levels and values interleaved, so its content is one undivided
  // block. Filled rather than ruled: a 1.25 stroke at 12px loses most of its
  // weight to antialiasing, so area carries what more lines could not.
  if (glyph === "data-page-v1") return <><rect x="3" y="2.25" width="10" height="11.5" rx="1" /><path d="M3 5.5h10" /><path d="M4.8 7.2h6.4v5H4.8z" fill="currentColor" stroke="none" /></>;
  // V2 moves the repetition and definition levels out of the compressed data
  // and into the page header, so its header is occupied where V1's is empty and
  // its payload is shorter by what left it. Both halves matter: the first draft
  // only added the band, which made V1 a strict subset of V2, and a subset can
  // only be told from its superset by the superset's extra part. That part was
  // 1.7 units — 1.275px at the compact size — so the pair measured 10% apart at
  // 12px against a 25% floor. Thickening the band was measured and moved it
  // under a point, because a superset stays a superset. Shortening the body is
  // what makes the difference mutual: V1 now owns 2.7 units of block that V2
  // does not have.
  //
  // Chosen from 25 candidates measured at every profile size against all 43
  // silhouettes. It is the only one that clears the floor without touching V1,
  // which is the far more common kind in real files, and it holds flat —
  // 34/35/34/35% at 12/16/24/32. The header bar is inset 0.675 units from the
  // frame rather than flush to it, so it reads as a bar on a page instead of a
  // filled header block, which is what keeps it clear of avro-header and
  // row-group. Its lower edge lands on y5.5 and supplies the family's division
  // as an edge, so V2 does not draw the rule.
  if (glyph === "data-page-v2") return <><rect x="3" y="2.25" width="10" height="11.5" rx="1" /><rect x="4.3" y="3" width="7.4" height="2.5" rx="0.5" fill="currentColor" stroke="none" /><path d="M4.8 9.9h6.4v2.3H4.8z" fill="currentColor" stroke="none" /></>;
  // The one kind that carries no structure still has to carry weight, or it
  // reads as an empty page. Solid rather than hairline, and centred on the
  // page interior rather than sitting low in it.
  if (glyph === "unknown-page") return <><rect x="3" y="2.25" width="10" height="11.5" rx="1" /><path d="M8 4.1a2.35 2.35 0 0 1 1.3 4.3c-.5.35-.62.6-.62 1.1h-1.36c0-.98.28-1.42.95-1.88a1 1 0 1 0-1.52-.86H5.4A2.6 2.6 0 0 1 8 4.1z" fill="currentColor" stroke="none" /><circle cx="8" cy="11" r=".72" fill="currentColor" stroke="none" /></>;
  // A dictionary page holds a set of distinct values, so the set is drawn as
  // countable solid chips. Three more hairlines said the same thing and were
  // not legible saying it.
  if (glyph === "dictionary-page") return <><rect x="3" y="2.25" width="10" height="11.5" rx="1" /><path d="M4.6 4.6h2.4v2.2H4.6zM4.6 7.9h2.4v2.2H4.6zM4.6 11.2h2.4v1.6H4.6z" fill="currentColor" stroke="none" /><path d="M8.4 5.7h3.2M8.4 9h3.2M8.4 12h3.2" /></>;
  // The corner mark is a closed pennant rather than two strokes. As an L of
  // 1.25-weight strokes it carried 5.3% of the glyph's ink at 12px and was
  // effectively absent; lengthening it did not help, because a thin stroke at
  // that size loses most of its weight to antialiasing however long it is.
  // Enclosing the same corner more than doubles it to 11.5% while separation
  // from the sibling Page kinds holds at 39% against the previous 40%.
  // Bounds for skipping. The corner mark is a closed pennant rather than two
  // strokes: as an L it carried 5.3% of the glyph's ink at 12px, and
  // lengthening it did not help. The rules drop to two so the pennant is the
  // primary feature rather than something perched above the content.
  if (glyph === "page-index") return <><rect x="3" y="2.25" width="10" height="11.5" rx="1" /><path d="M5 8.4h6M5 11.4h6" /><path d="M4.3 2.9h3.4v4.2l-1.7-1.3-1.7 1.3z" fill="currentColor" stroke="none" /></>;
  // The seven concepts Iceberg, Delta and Hudi bring that nothing else in the
  // vocabulary already means. Everything else those three formats need is drawn
  // by a mark that already exists, because a Snapshot is a Snapshot whichever
  // table wrote it.
  //
  // A partition spec is not a partition. Paimon's `partition` mark is one
  // concrete coordinate, `dt=2026-08-27`; this is the rule that produces them,
  // so it is drawn as a rail with two unequal chips beside it — an input axis
  // and the uneven buckets it sorts rows into.
  if (glyph === "partition-spec") return <><path d="M3.4 2.9v10.2" /><path d="M5.9 4.3h6.7v2.4H5.9z" fill="currentColor" stroke="none" /><path d="M5.9 9.3h4.1v2.4H5.9z" fill="currentColor" stroke="none" /></>;
  // A declared ordering: three bars shortening downward. Solid rather than
  // ruled, because at 12px three hairlines of different length are three
  // hairlines. It keeps clear of `stripe`, which is three bars of equal full
  // width, by never having two rows the same length.
  if (glyph === "sort-order") return <><path d="M3.3 3.5h9.4v2.1H3.3z" fill="currentColor" stroke="none" /><path d="M3.3 7h6.6v2.1H3.3z" fill="currentColor" stroke="none" /><path d="M3.3 10.5h3.8v2.1H3.3z" fill="currentColor" stroke="none" /></>;
  // A tombstone is a file identity the version removed, so the mark keeps the
  // document's head — the identity survives — and replaces its body with a
  // solid bar.
  //
  // The first draft was the whole data-file outline with a bar struck across
  // it, and it measured 19% from data-file: an overlay adds ink without taking
  // any away, which is the near-subset failure that cost the Data Page pair its
  // separation. Cutting the document at the bar makes the difference mutual —
  // this loses the lower half data-file has and gains a bar data-file lacks —
  // and it goes to 43% at 32px and 50% at 12px against every other silhouette.
  if (glyph === "tombstone") return <><path d="M3.25 1.75h5.2l4.3 4.3v3.1h-9.5zM8.45 1.75v4.3h4.3" /><path d="M2.6 9.1h10.8v2.4H2.6z" fill="currentColor" stroke="none" /></>;
  // A File Group is every slice that shares one file ID, so it is drawn as a
  // container holding countable members: two brackets around two chips. The
  // brackets are what separate it from `avro-block`, which is two offset panes.
  if (glyph === "file-group") return <><path d="M4.7 2.7h-1.7v10.6h1.7M11.3 2.7h1.7v10.6h-1.7" /><path d="M5.7 4.5h4.6v2.3H5.7z" fill="currentColor" stroke="none" /><path d="M5.7 9.2h4.6v2.3H5.7z" fill="currentColor" stroke="none" /></>;
  // A File Slice is one base file and the log files written after it: a solid
  // mass with two outlined followers under it. The weight difference carries
  // base-versus-log, which is the whole of what a slice is.
  //
  // The followers sit below rather than beside. Laid out in a row the mark was
  // a run of vertical bars, which is what `deletion-vector` already is, and the
  // two merged at 12px — 41% apart at 32 and 20% at 12. Stacking separates them
  // on the axis the compact size keeps, and takes the pair to 47%.
  if (glyph === "file-slice") return <><path d="M2.6 3.2h10.8v4.4H2.6z" fill="currentColor" stroke="none" /><rect x="2.6" y="9.2" width="4.8" height="3.4" rx="0.4" /><rect x="8.6" y="9.2" width="4.8" height="3.4" rx="0.4" /></>;
  // Every physical file a slice is made of: one document in front of another.
  // It differs from `data-file` — a single document — by the second sheet, and
  // from `manifest-artifact` by keeping the fold that says "file".
  if (glyph === "artifact-bundle") return <><path d="M5.6 2.2h3.9l3 3v6.9h-6.9zM9.5 2.2v3h3" /><path d="M3.4 5.1v8.7h7" /></>;
  // One framed block inside a log file. The solid body is the block; the
  // chevron off its right edge is the file continuing past it, which is what
  // makes this a block *in a stream* rather than a standalone unit.
  if (glyph === "log-block") return <><path d="M2.7 4.2h8.1v7.6H2.7z" fill="currentColor" stroke="none" /><path d="m12 4.4 1.9 3.6-1.9 3.6" /></>;
  if (glyph === "table-index") return <><circle cx="4" cy="8" r="1.1" /><circle cx="11.5" cy="3.5" r="1.1" /><circle cx="11.5" cy="8" r="1.1" /><circle cx="11.5" cy="12.5" r="1.1" /><path d="M5.1 8h2.4M7.5 3.5v9M7.5 3.5h2.9M7.5 8h2.9M7.5 12.5h2.9" /></>;
  if (glyph === "data-file") return <><path d="M3.25 1.75h5.2l4.3 4.3v8.2h-9.5zM8.45 1.75v4.3h4.3" /><circle cx="5.65" cy="8.2" r="0.6" fill="currentColor" stroke="none" /><path d="M7.6 8.2h2.7M5.1 10.75h5.2" /></>;
  if (glyph === "manifest-artifact") return <><path d="M2.5 3h7.5l3.5 3.5V13h-11zM10 3v3.5h3.5" /><path d="M5 8h6M5 10.5h4.5" /></>;
  if (glyph === "changelog-entry") return <><path d="M3 4h7M3 8h7M3 12h7" /><path d="m11 3 2 1-2 1M11 7l2 1-2 1M11 11l2 1-2 1" /></>;
  if (glyph === "stored-payload") return <><rect x="2.25" y="3.25" width="2.6" height="2.6" rx="0.4" fill="currentColor" fillOpacity="0.35" /><rect x="6.7" y="3.25" width="2.6" height="2.6" rx="0.4" /><rect x="11.15" y="3.25" width="2.6" height="2.6" rx="0.4" fill="currentColor" fillOpacity="0.35" /><rect x="2.25" y="10.15" width="2.6" height="2.6" rx="0.4" /><rect x="6.7" y="10.15" width="2.6" height="2.6" rx="0.4" fill="currentColor" fillOpacity="0.35" /><rect x="11.15" y="10.15" width="2.6" height="2.6" rx="0.4" /></>;
  if (glyph === "stream-payload") return <><path d="M3 2.25v3.5M8 2.25v3.5M13 2.25v3.5" /><rect x="1.75" y="8" width="2.5" height="3.75" rx="0.4" /><rect x="6.75" y="8" width="2.5" height="3.75" rx="0.4" fill="currentColor" fillOpacity="0.3" /><rect x="11.75" y="8" width="2.5" height="3.75" rx="0.4" /></>;
  if (glyph === "avro-header") return <><rect x="2.5" y="3" width="11" height="10" rx="1" /><path d="M2.5 6.5h11" /><circle cx="4.5" cy="4.75" r="0.5" fill="currentColor" stroke="none" /><circle cx="6.5" cy="4.75" r="0.5" fill="currentColor" stroke="none" /></>;
  if (glyph === "avro-block") return <><rect x="2.5" y="3" width="8" height="8" rx="0.75" /><rect x="5.5" y="5" width="8" height="8" rx="0.75" /><path d="M5.5 8.25h8" /></>;
  if (glyph === "block-payload") return <><rect x="2.5" y="2.5" width="11" height="11" rx="1" /><path d="M2.5 6h11" /><circle cx="5" cy="9.5" r="1" /><circle cx="8" cy="9.5" r="1" fill="currentColor" fillOpacity="0.3" /><circle cx="11" cy="9.5" r="1" /></>;
  if (glyph === "partition") return <><rect x="2.5" y="2.5" width="11" height="11" rx="1" /><path d="M7 2.5v11M7 7h6.5" /></>;
  if (glyph === "deletion-vector") return <><rect x="2" y="5" width="2" height="6" rx="0.4" /><rect x="4.5" y="5" width="2" height="6" rx="0.4" fill="currentColor" fillOpacity="0.4" /><rect x="7" y="5" width="2" height="6" rx="0.4" /><rect x="9.5" y="5" width="2" height="6" rx="0.4" fill="currentColor" fillOpacity="0.4" /><rect x="12" y="5" width="2" height="6" rx="0.4" /></>;
  // structure.role.other: a node really retained from the file whose Native Kind
  // is not in the vocabulary. Three solid dots, borrowed rather than invented —
  // the ellipsis is already the notation for "and others", it carries no hazard
  // or interrogative geometry, and dots are area rather than line so they hold at
  // 12px. Measured against all 43 silhouettes at their real rendered size, the
  // nearest is orc.Stream.LENGTH at 68%; the next best candidate managed 44%.
  if (glyph === "role-other") {
    return <><circle cx="4" cy="8" r="1.35" fill="currentColor" stroke="none" /><circle cx="8" cy="8" r="1.35" fill="currentColor" stroke="none" /><circle cx="12" cy="8" r="1.35" fill="currentColor" stroke="none" /></>;
  }
  // Not a semantic mark. Reaching here means a glyphId has no authored rendition,
  // which ADR-0094 forbids outright, so it should read as the bug it is. This is
  // the shape `role-other` used to fall through to, and conflating the two is
  // what made an unrecognised-but-retained node look broken.
  return <><circle cx="8" cy="8" r="5" /><path d="M8 5.5v3M8 11h.01" /></>;
}

export function StructureGlyph({
  node,
  size = 16,
  monochrome = false,
}: {
  node: StructureNode;
  size?: number;
  monochrome?: boolean;
}): ReactNode {
  const classes = `dfi-structure-glyph is-role-${node.role}${monochrome ? " is-monochrome" : ""}`;
  if (node.glyphId.startsWith("local:")) {
    return (
      <svg
        className={`${classes} is-local`}
        style={{ ...roleStyle(node.role), width: size, height: size }}
        viewBox="0 0 16 16"
        aria-hidden="true"
        focusable="false"
      >
        <g fill="none" stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" strokeWidth="1.25">
          <LocalStructureGlyph glyph={node.glyphId.slice("local:".length)} />
        </g>
      </svg>
    );
  }
  const codicon = node.glyphId.startsWith("codicon:") ? node.glyphId.slice("codicon:".length) : "question";
  return (
    <span
      className={`${classes} codicon codicon-${codicon}`}
      style={{ ...roleStyle(node.role), fontSize: size, width: size, height: size }}
      aria-hidden="true"
    />
  );
}

function RoleSwatch({ role, pair = false }: { role: StructureRoleId; pair?: boolean }): ReactNode {
  return (
    <span className={`dfi-role-swatch${pair ? " is-pair" : ""}`} style={roleStyle(role)} aria-hidden="true">
      <i className="is-light" />
      {pair && <i className="is-dark" />}
    </span>
  );
}

function EvidenceBadge({ state }: { state: EvidenceState }): ReactNode {
  return <span className={`dfi-evidence-badge is-${state}`}><i aria-hidden="true" />{state}</span>;
}

export function DataFormatIconsPrototype(): ReactNode {
  return (
    <PrototypeHarness variants={VARIANTS} defaultTone="dark" switcherClassName="dfi-prototype-switcher">
      {(variant) => <PrototypeShell variant={variant} />}
    </PrototypeHarness>
  );
}

// The page shell carries the tone too: a light specimen judged inside a
// permanently dark surround is judged under simultaneous contrast, which is the
// one viewing condition that biases the hues this prototype exists to choose.
function PrototypeShell({ variant }: { variant: VariantKey }): ReactNode {
  const { tone } = useSurfaceTone();
  const [selectedFormat, setSelectedFormat] = useState<CurrentFormatId>("parquet");
  const [labelsVisible, setLabelsVisible] = useState(false);
  const current = VARIANTS.find((candidate) => candidate.key === variant) ?? VARIANTS[0]!;
  const evaluationState = variant === "A"
    ? ["surface=real Workbench tree", `target=${selectedFormat}`, "mapping=current five", "invariant=role owns color"]
    : variant === "B"
      ? ["surface=role-first atlas", `roles=${ROLE_ORDER.length}`, `native specimens=${ALL_CURRENT_NODES.length}`, "future=identity only"]
      : ["surface=collision stress", `coverage=${STRESS_COVERAGE}/${ALL_CURRENT_NODES.length}`, `labels=${labelsVisible ? "revealed" : "hidden"}`, "states=separate"];

  return (
    <div className={`dfi-prototype is-${tone} is-variant-${variant.toLowerCase()}`}>
      <header className="dfi-prototype-header">
        <div className="dfi-prototype-heading">
          <span>THROWAWAY PROTOTYPE · STATIC FIXTURE · TICKET #209</span>
          <h1>Structure Role system</h1>
          <p>Can one cross-format role color coexist with exact native glyphs and visible source terms?</p>
        </div>
        <div className="dfi-evaluation-state" aria-label="Current prototype state">
          <strong>{current.key} · {current.name}</strong>
          <div>{evaluationState.map((item) => <code key={item}>{item}</code>)}</div>
        </div>
      </header>
      <main className="dfi-variant-host">
        {variant === "A" && <VariantA selected={selectedFormat} onSelect={setSelectedFormat} />}
        {variant === "B" && <VariantB />}
        {variant === "C" && (
          <VariantC labelsVisible={labelsVisible} onToggleLabels={() => setLabelsVisible((value) => !value)} />
        )}
      </main>
    </div>
  );
}

export function VariantA({
  selected,
  onSelect,
}: {
  selected: CurrentFormatId;
  onSelect(format: CurrentFormatId): void;
}): ReactNode {
  const { tone, setTone } = useSurfaceTone();
  const nodes = CURRENT_STRUCTURE_BY_FORMAT[selected];
  const [selectedNodeId, setSelectedNodeId] = useState(nodes[0]!.id);

  useEffect(() => setSelectedNodeId(nodes[0]!.id), [nodes]);

  const selectedNode = nodes.find((node) => node.id === selectedNodeId) ?? nodes[0]!;
  const target = targetById(selected);

  return (
    <section className="dfi-variant dfi-variant-a" aria-labelledby="dfi-variant-a-title">
      <VariantIntro
        kicker="Context-first review"
        title="A · Real Workbench tree"
        id="dfi-variant-a-title"
        copy="Review the formal mapping at actual Outline density. Target identity stays in Explorer and Tabs; Structure Role owns glyph color inside the tree."
      >
        <div className="dfi-tone-switch" aria-label="Workbench appearance">
          {(["light", "dark"] as const).map((candidate) => (
            <button key={candidate} type="button" aria-pressed={tone === candidate} className={tone === candidate ? "is-active" : undefined} onClick={() => setTone(candidate)}>{candidate}</button>
          ))}
        </div>
      </VariantIntro>

      <div className={`dfi-workbench dfi-surface is-${tone}`}>
        <div className="dfi-workbench-titlebar">
          <div className="dfi-traffic-lights" aria-hidden="true"><i /><i /><i /></div>
          <strong>Prisena — Structure Role review</strong>
          <span>{tone} · prototype</span>
        </div>
        <div className="dfi-workbench-body">
          <aside className="dfi-workbench-explorer">
            <header><strong>Explorer</strong><span>Targets</span></header>
            <div className="dfi-explorer-root"><i className="codicon codicon-folder-opened" />fixtures</div>
            <div className="dfi-current-target-list">
              <small>Current · formal mapping</small>
              {CURRENT_FORMAT_IDS.map((format) => {
                const meta = targetById(format);
                return (
                  <button key={format} type="button" aria-pressed={selected === format} className={selected === format ? "is-selected" : undefined} style={targetStyle(meta)} onClick={() => onSelect(format)}>
                    <TargetGlyph format={format} /><span>{meta.fileName}</span>
                  </button>
                );
              })}
            </div>
            <FutureIdentityContext compact />
          </aside>

          <section className="dfi-workbench-editor">
            <div className="dfi-workbench-tabs" style={targetStyle(target)}><span><TargetGlyph format={selected} />{target.fileName}</span><i className="codicon codicon-close" /></div>
            <nav className="dfi-workbench-breadcrumb" aria-label="Prototype breadcrumb">
              <span><TargetGlyph format={selected} />{target.fileName}</span>
              <i className="codicon codicon-chevron-right" />
              <span><StructureGlyph node={selectedNode} />{selectedNode.term}</span>
            </nav>
            <div className="dfi-editor-summary">
              <div className="dfi-target-title" style={targetStyle(target)}>
                <i><TargetGlyph format={selected} size={30} /></i>
                <span><small>{target.typeLabel}</small><strong>{target.fileName}</strong></span>
              </div>
              <p>{target.summary}</p>
              <div className="dfi-target-facts">{target.facts.map((fact) => <span key={fact}>{fact}</span>)}</div>
            </div>
            <div className="dfi-tree-header">
              <span>Outline projection</span>
              <span>Role color</span>
              <span>Evidence</span>
            </div>
            <div className="dfi-structure-tree">
              {nodes.map((node, index) => {
                // The twisty is a disclosure affordance, not a second depth
                // channel: only a node the fixture actually nests under gets
                // one, and nothing here collapses, so it is always expanded.
                const hasChildren = (nodes[index + 1]?.depth ?? node.depth) > node.depth;
                return (
                  <button
                    key={node.id}
                    type="button"
                    aria-pressed={selectedNode.id === node.id}
                    className={`${selectedNode.id === node.id ? "is-selected" : ""} is-${node.placement}`}
                    style={{ "--dfi-node-depth": node.depth } as CSSProperties}
                    onClick={() => setSelectedNodeId(node.id)}
                  >
                    {hasChildren ? <i className="codicon codicon-chevron-down" aria-hidden="true" /> : <i aria-hidden="true" />}
                    <StructureGlyph node={node} />
                    <span className="dfi-tree-term"><strong>{node.term}</strong><small>{node.nativeKind}</small></span>
                    <code style={roleStyle(node.role)}>{ROLES[node.role].semanticId}</code>
                    <EvidenceBadge state={node.evidence} />
                  </button>
                );
              })}
            </div>
          </section>

          <aside className="dfi-node-inspector">
            <header><strong>Semantic mark</strong><span>Selected Node</span></header>
            <div className="dfi-inspector-glyph" style={roleStyle(selectedNode.role)}><StructureGlyph node={selectedNode} size={28} /><span><small>Visible native term</small><strong>{selectedNode.term}</strong></span></div>
            <dl>
              <ContractField term="Role ID"><code>{ROLES[selectedNode.role].semanticId}</code></ContractField>
              <ContractField term="Native Kind"><code>{selectedNode.nativeKind}</code></ContractField>
              <ContractField term="Format"><span>{target.label} · {selectedNode.format}</span></ContractField>
              <ContractField term="Glyph asset ID"><code>{selectedNode.glyphId}</code></ContractField>
              <ContractField term="Placement"><span>{selectedNode.placement}</span></ContractField>
              <ContractField term="Evidence"><EvidenceBadge state={selectedNode.evidence} /></ContractField>
            </dl>
            <div className="dfi-inspector-rule"><RoleSwatch role={selectedNode.role} pair /><span><strong>Same role, same color.</strong><small>Selection uses background; evidence uses its own badge; depth changes only indentation.</small></span></div>
          </aside>
        </div>
        <footer className="dfi-workbench-status"><span>Prototype</span><span>{target.label}</span><span>{ALL_CURRENT_NODES.length} native specimens</span><i /><span>role → color · native kind → glyph + term</span></footer>
      </div>
    </section>
  );
}

function VariantIntro({
  kicker,
  title,
  id,
  copy,
  children,
}: {
  kicker: string;
  title: string;
  id: string;
  copy: string;
  children?: ReactNode;
}): ReactNode {
  return (
    <div className="dfi-variant-intro">
      <div><span className="dfi-kicker">{kicker}</span><h2 id={id}>{title}</h2></div>
      <p>{copy}</p>
      {children}
    </div>
  );
}

function ContractField({ term, children }: { term: string; children: ReactNode }): ReactNode {
  return <div><dt>{term}</dt><dd>{children}</dd></div>;
}

function FutureIdentityContext({ compact = false }: { compact?: boolean }): ReactNode {
  const futureTargets = TARGETS.filter((target) => target.status === "future");
  return (
    <section className={`dfi-future-context${compact ? " is-compact" : ""}`} aria-label="Future target identity context">
      <header><span>Future identity context</span><small>No role mapping · no support claim</small></header>
      <div>
        {futureTargets.map((target) => (
          <span key={target.id} style={targetStyle(target)} title={`${target.label}: identity context only`}>
            <TargetGlyph format={target.id} />{!compact && <b>{target.label}</b>}
          </span>
        ))}
      </div>
    </section>
  );
}

export function VariantB(): ReactNode {
  const { tone, setTone } = useSurfaceTone();
  return (
    <section className="dfi-variant dfi-variant-b" aria-labelledby="dfi-variant-b-title">
      <VariantIntro
        kicker="Vocabulary-first review"
        title="B · Role atlas and mapping matrix"
        id="dfi-variant-b-title"
        copy="Start from the cross-format Role, then audit every table-native Kind, visible term, glyph asset, and explicit nested-file bridge. Empty cells are deliberate—not a fallback."
      >
        <div className="dfi-tone-switch" aria-label="Atlas appearance">
          {(["light", "dark"] as const).map((candidate) => (
            <button key={candidate} type="button" aria-pressed={tone === candidate} className={tone === candidate ? "is-active" : undefined} onClick={() => setTone(candidate)}>{candidate}</button>
          ))}
        </div>
      </VariantIntro>

      <div className="dfi-atlas-summary">
        <div><strong>{ROLE_ORDER.length}</strong><span>role IDs</span></div>
        <div><strong>{ALL_CURRENT_NODES.length}</strong><span>native specimens</span></div>
        <div><strong>1</strong><span>color owner per role</span></div>
        <div><strong>0</strong><span>current unknown fallbacks</span></div>
        <p><i className="codicon codicon-info" /> Parquet Dictionary and Index are modeled as exact physical <strong>Page kinds</strong>; Paimon Partition/Bucket remain <strong>entry attributes</strong>, not invented tree levels; nested Paimon data files reuse their Parquet, ORC, or Avro mapping without recoloring it.</p>
      </div>

      <div className="dfi-matrix" role="table" aria-label="Current Adapter Native Kind to Structure Role mapping">
        <div className="dfi-matrix-head" role="row"><span role="columnheader">Structure Role</span>{CURRENT_FORMAT_IDS.map((format) => <span key={format} role="columnheader"><TargetGlyph format={format} />{targetById(format).label}</span>)}</div>
        {ROLE_ORDER.map((role) => <RoleMatrixRow key={role} role={role} />)}
        <RoleMatrixRow role="other" />
      </div>

      <section className="dfi-presentation-boundary" aria-labelledby="dfi-presentation-boundary-title">
        <header>
          <div><i className="codicon codicon-symbol-misc" /><strong id="dfi-presentation-boundary-title">Presentation-only — no Structure Role</strong></div>
          <p>These headings, readings, and Tool projections may use neutral navigation or Action marks. They are not Adapter Native Kinds and must not acquire a categorical Structure Role color.</p>
        </header>
        <div>{PRESENTATION_ONLY_ITEMS.map((item) => <span key={item}>{item}</span>)}</div>
      </section>

      <FutureIdentityContext />
      <aside className="dfi-atlas-rule"><i className="codicon codicon-lock" /><strong>Formal boundary:</strong><span>only the five current adapters participate in this mapping. Future marks preserve target-identity review context without speculative anatomy.</span></aside>
    </section>
  );
}

function RoleMatrixRow({ role }: { role: StructureRoleId }): ReactNode {
  const meta = ROLES[role];
  const count = ALL_CURRENT_NODES.filter((node) => node.role === role).length;
  return (
    <article className={`dfi-matrix-row is-role-${role}`} style={roleStyle(role)} role="row">
      <header role="rowheader">
        <div><RoleSwatch role={role} pair /><span><strong>{meta.label}</strong><code>{meta.semanticId}</code></span></div>
        <p>{meta.description}</p>
        <small>{count === 0 ? "reserved · retained unknown only" : `${count} current specimen${count === 1 ? "" : "s"}`}</small>
      </header>
      {CURRENT_FORMAT_IDS.map((format) => {
        const nodes = CURRENT_STRUCTURE_BY_FORMAT[format].filter((node) => node.role === role);
        const reusesLeafMapping = format === "paimon"
          && PAIMON_LEAF_REUSED_ROLES.has(role);
        return (
          <div key={format} className="dfi-matrix-cell" role="cell">
            {nodes.map((node) => <MatrixNode key={node.id} node={node} />)}
            {reusesLeafMapping && <span className="dfi-inherited-cell"><i className="codicon codicon-references" />File Reference child<br />reuses leaf-format mapping</span>}
            {nodes.length === 0 && !reusesLeafMapping && <span className="dfi-empty-cell">no native kind<br />in this format</span>}
          </div>
        );
      })}
    </article>
  );
}

function MatrixNode({ node }: { node: StructureNode }): ReactNode {
  return (
    <div className="dfi-matrix-node">
      <StructureGlyph node={node} />
      <span><strong>{node.term}</strong><code>{node.nativeKind}</code><code>{node.glyphId}</code></span>
      <small>{node.placement}</small>
    </div>
  );
}

export function VariantC({
  labelsVisible,
  onToggleLabels,
}: {
  labelsVisible: boolean;
  onToggleLabels(): void;
}): ReactNode {
  const { tone, setTone } = useSurfaceTone();
  return (
    <section className="dfi-variant dfi-variant-c" aria-labelledby="dfi-variant-c-title">
      <VariantIntro
        kicker="Recognition pressure test"
        title="C · Collision, state, and monochrome lab"
        id="dfi-variant-c-title"
        copy="Hide adjacent terms and inspect shape first. Product states use border, background, and evidence badges; only the explicitly diagnostic column removes role color."
      >
        <div className="dfi-stress-controls">
          <div className="dfi-tone-switch" aria-label="Stress-lab appearance">
            {(["light", "dark"] as const).map((candidate) => (
              <button key={candidate} type="button" aria-pressed={tone === candidate} className={tone === candidate ? "is-active" : undefined} onClick={() => setTone(candidate)}>{candidate}</button>
            ))}
          </div>
          <button type="button" className="dfi-reveal-button" aria-pressed={labelsVisible} onClick={onToggleLabels}>
            <i className={`codicon codicon-${labelsVisible ? "eye-closed" : "eye"}`} aria-hidden="true" />
            {labelsVisible ? "Hide labels" : "Reveal contract"}
          </button>
        </div>
      </VariantIntro>

      <div className={`dfi-stress-surface dfi-surface is-${tone}`}>
        <div className="dfi-stress-legend">
          <span><i className="codicon codicon-symbol-color" />Color = Structure Role</span>
          <span><i className="codicon codicon-selection" />Selection = background + border</span>
          <span><i className="codicon codicon-target" />Focus = ring only, never fill</span>
          <span><i className="codicon codicon-circle-half-full" />Evidence = separate badge</span>
          <span><i className="codicon codicon-symbol-ruler" />Depth = indentation only</span>
          <span><i className="codicon codicon-eye-closed" />Monochrome = diagnostic override</span>
        </div>

        <section className="dfi-role-neighbor-strip" aria-label="Nearest candidate role colors">
          <header><strong>Cross-role adjacency check</strong><span>Candidate hues only · final color distance and CVD thresholds belong to the complete topology prototype.</span></header>
          <div>
            {ROLE_NEIGHBOR_PAIRS.map((pair) => (
              <article key={`${pair.first}-${pair.second}`}>
                <span><RoleSwatch role={pair.first} /><code>{pair.first}</code></span>
                <i className="codicon codicon-arrow-swap" aria-hidden="true" />
                <span><RoleSwatch role={pair.second} /><code>{pair.second}</code></span>
                <small>{pair.question}</small>
              </article>
            ))}
          </div>
        </section>

        <div className="dfi-stress-groups">
          {STRESS_GROUPS.map((group) => <StressGroup key={group.title} group={group} labelsVisible={labelsVisible} />)}
        </div>

        <aside className="dfi-collision-rule"><i className="codicon codicon-info" /><strong>Invariant under pressure:</strong><span>role ID and role color never derive from format, tree depth, selection, availability, or evidence. Exact Native Kind remains visible text whenever labels are enabled.</span></aside>
      </div>
    </section>
  );
}

function StressGroup({
  group,
  labelsVisible,
}: {
  group: (typeof STRESS_GROUPS)[number];
  labelsVisible: boolean;
}): ReactNode {
  const nodes = group.nodeIds.map(nodeById);
  const roles = [...new Set(nodes.map((node) => node.role))];
  return (
    <article className="dfi-stress-group" role="table" aria-label={`${group.title}: ${group.question}`}>
      <header>
        <div><span className="dfi-stress-role-stack">{roles.map((role) => <RoleSwatch key={role} role={role} />)}</span><strong>{group.title}</strong></div>
        <p>{group.question}</p>
      </header>
      <div className="dfi-stress-column-head" role="row"><span role="columnheader">Identity</span><span role="columnheader">Idle</span><span role="columnheader">Hover</span><span role="columnheader">Focus</span><span role="columnheader">Selected</span><span role="columnheader">Partial evidence</span><span role="columnheader">Monochrome</span><span role="columnheader">12px</span></div>
      {nodes.map((node) => <StressRow key={node.id} node={node} labelsVisible={labelsVisible} />)}
    </article>
  );
}

function StressRow({ node, labelsVisible }: { node: StructureNode; labelsVisible: boolean }): ReactNode {
  const target = targetById(node.format);
  const states = ["idle", "hover", "focus", "selected", "partial", "monochrome", "small"] as const;
  return (
    <div className={`dfi-stress-row${labelsVisible ? " has-labels" : ""}`} role="row">
      <div className="dfi-stress-identity" style={targetStyle(target)} role="rowheader" aria-label={`${target.label} — ${node.term}`}>
        <TargetGlyph format={node.format} />
        {labelsVisible ? <span><strong>{target.label}</strong><small>{node.term}</small></span> : <span className="dfi-hidden-label" aria-hidden="true">?</span>}
      </div>
      {states.map((state) => (
        <div key={state} className={`dfi-stress-sample is-${state}`} role="cell" aria-label={`${node.term}, ${state}`}>
          <StructureGlyph node={node} size={state === "small" ? 12 : 16} monochrome={state === "monochrome"} />
          {state === "partial" && <span className="dfi-evidence-dot" title="Partial evidence">◐</span>}
          {labelsVisible && state === "idle" && <b>{node.term}</b>}
        </div>
      ))}
      {labelsVisible && (
        <div className="dfi-stress-contract">
          <code>{ROLES[node.role].semanticId}</code>
          <code>{node.nativeKind}</code>
          <code>{node.format}</code>
          <code>{node.glyphId}</code>
        </div>
      )}
    </div>
  );
}
