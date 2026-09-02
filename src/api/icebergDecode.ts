import type {
  IcebergBoundSnapshot,
  IcebergColumnBound,
  IcebergColumnCount,
  IcebergFileIdentityItem,
  IcebergManifestArtifactItem,
  IcebergManifestEntryItem,
  IcebergManifestOccurrence,
  IcebergManifestPartitionSummary,
  IcebergMetricSummary,
  IcebergPage,
  IcebergPageItem,
  IcebergPageKind,
  IcebergPageRequest,
  IcebergPartitionField,
  IcebergPartitionSpecItem,
  IcebergPartitionValue,
  IcebergQueryAvailability,
  IcebergRetainedValueRequest,
  IcebergRetainedValueSummaryItem,
  IcebergRetainedValueWindow,
  IcebergRevisionRoot,
  IcebergSchemaFieldItem,
  IcebergSchemaSummary,
  IcebergSectionSummary,
  IcebergSnapshotSummaryItem,
  IcebergSortField,
  IcebergSortOrderItem,
  IcebergTableOverview,
  IcebergTypedValue,
} from "../types";

export const ICEBERG_PAGE_KINDS = [
  "snapshotSummary",
  "schemaFields",
  "partitionSpecs",
  "sortOrders",
  "manifestOccurrences",
  "manifestArtifacts",
  "manifestEntries",
  "fileIdentities",
  "retainedValues",
] as const satisfies readonly IcebergPageKind[];

type ReferenceNamespace =
  | "manifest-occurrence"
  | "manifest"
  | "entry"
  | "identity"
  | "retained-value";

function object(value: unknown, label: string): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new Error(`Iceberg ${label} must be an object`);
  }
  return value as Record<string, unknown>;
}

function exactKeys(
  value: Record<string, unknown>,
  keys: readonly string[],
  label: string,
): void {
  const expected = new Set(keys);
  const actual = Object.keys(value);
  if (actual.length !== expected.size || actual.some((key) => !expected.has(key))) {
    throw new Error(`Iceberg ${label} contains an unknown or missing field`);
  }
}

function list(value: unknown, label: string): unknown[] {
  if (!Array.isArray(value)) throw new Error(`Iceberg ${label} must be an array`);
  return value;
}

function string(value: unknown, label: string): string {
  if (typeof value !== "string" || value.length === 0) {
    throw new Error(`Iceberg ${label} must be a non-empty string`);
  }
  return value;
}

function plainString(value: unknown, label: string): string {
  if (typeof value !== "string") throw new Error(`Iceberg ${label} must be a string`);
  return value;
}

function canonicalDecimal(value: unknown, label: string): string {
  const candidate = string(value, label);
  if (!/^(0|[1-9][0-9]*)$/.test(candidate)) {
    throw new Error(`Iceberg ${label} must be a canonical non-negative decimal string`);
  }
  return candidate;
}

function optionalDecimal(value: unknown, label: string): string | null {
  return value === null ? null : canonicalDecimal(value, label);
}

function signedDecimal(value: unknown, label: string): string {
  const candidate = string(value, label);
  if (!/^(0|-?[1-9][0-9]*)$/.test(candidate)) {
    throw new Error(`Iceberg ${label} must be a canonical signed decimal string`);
  }
  return candidate;
}

function integer(value: unknown, label: string): number {
  if (!Number.isSafeInteger(value) || (value as number) < 0) {
    throw new Error(`Iceberg ${label} must be a non-negative safe integer`);
  }
  return value as number;
}

function boolean(value: unknown, label: string): boolean {
  if (typeof value !== "boolean") throw new Error(`Iceberg ${label} must be a boolean`);
  return value;
}

function optionalBoolean(value: unknown, label: string): boolean | null {
  return value === null ? null : boolean(value, label);
}

function enumValue<const Values extends readonly string[]>(
  value: unknown,
  values: Values,
  label: string,
): Values[number] {
  if (typeof value !== "string" || !values.includes(value)) {
    throw new Error(`Iceberg ${label} is unsupported`);
  }
  return value as Values[number];
}

function sha256(value: unknown, label: string): string {
  const candidate = string(value, label);
  if (!/^[0-9a-f]{64}$/.test(candidate)) {
    throw new Error(`Iceberg ${label} must be a lowercase SHA-256 digest`);
  }
  return candidate;
}

function uuid(value: unknown, label: string): string {
  const candidate = string(value, label);
  if (!/^[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i.test(candidate)) {
    throw new Error(`Iceberg ${label} must be a UUID`);
  }
  return candidate.toLowerCase();
}

function base64(value: unknown, label: string, nullable = false): string | null {
  if (nullable && value === null) return null;
  if (typeof value !== "string") throw new Error(`Iceberg ${label} must be base64`);
  if (!/^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?$/.test(value)) {
    throw new Error(`Iceberg ${label} must be canonical base64`);
  }
  return value;
}

function decodedBase64Length(value: string): number {
  if (value.length === 0) return 0;
  const padding = value.endsWith("==") ? 2 : value.endsWith("=") ? 1 : 0;
  return (value.length / 4) * 3 - padding;
}

function reference(
  value: unknown,
  namespace: ReferenceNamespace,
  label: string,
): string {
  const candidate = string(value, label);
  const pattern = new RegExp(`^iceberg-[0-9a-f]{24}:${namespace}:(0|[1-9][0-9]*)$`);
  if (!pattern.test(candidate)) {
    throw new Error(`Iceberg ${label} must be a ${namespace} reference`);
  }
  return candidate;
}

function fileReference(value: unknown, label: string): string {
  const candidate = string(value, label);
  if (!/^iceberg-[0-9a-f]{24}:identity:(0|[1-9][0-9]*):file$/.test(candidate)) {
    throw new Error(`Iceberg ${label} must be a member File Reference`);
  }
  return candidate;
}

function jsonValue(value: unknown, label: string): unknown {
  if (value === null || typeof value === "string" || typeof value === "boolean") return value;
  if (typeof value === "number" && Number.isFinite(value)) return value;
  if (Array.isArray(value)) return value.map((item) => jsonValue(item, label));
  if (value && typeof value === "object") {
    return Object.fromEntries(Object.entries(value).map(([key, item]) => [
      key,
      jsonValue(item, label),
    ]));
  }
  throw new Error(`Iceberg ${label} must be a JSON value`);
}

function queryAvailability(value: unknown): IcebergQueryAvailability {
  const raw = object(value, "query availability");
  if (raw.status === "available") {
    exactKeys(raw, [
      "status",
      "providerRevision",
      "workspaceDatafusion",
      "exactSnapshot",
      "positionDeletes",
      "equalityDeletes",
    ], "available Query contract");
    if (
      raw.providerRevision !== "1203f2c43166fbc3c0b28114aaec8a927e2a706e"
      || raw.workspaceDatafusion !== "54.1.0"
      || raw.exactSnapshot !== true
      || raw.positionDeletes !== true
      || raw.equalityDeletes !== true
    ) {
      throw new Error("Iceberg available Query contract does not match the exact provider");
    }
    return {
      status: "available",
      providerRevision: "1203f2c43166fbc3c0b28114aaec8a927e2a706e",
      workspaceDatafusion: "54.1.0",
      exactSnapshot: true,
      positionDeletes: true,
      equalityDeletes: true,
    };
  }
  if (raw.status === "disabled") {
    exactKeys(raw, ["status", "code", "reason"], "disabled Query contract");
    if (raw.code !== "icebergNonParquetQueryUnsupported") {
      throw new Error("Iceberg disabled Query contract returned an unsupported code");
    }
    return {
      status: "disabled",
      code: "icebergNonParquetQueryUnsupported",
      reason: string(raw.reason, "Query gate reason"),
    };
  }
  throw new Error("Iceberg Query availability returned an unsupported status");
}

function boundSnapshot(value: unknown): IcebergBoundSnapshot {
  const raw = object(value, "Bound Snapshot");
  exactKeys(raw, ["metadataSha256", "tableUuid", "reference", "snapshotId", "parentSnapshotId", "sequenceNumber", "timestampMs", "schemaId", "manifestListLocation", "operation", "summaryEntries"], "Bound Snapshot");
  return {
    metadataSha256: sha256(raw.metadataSha256, "metadata SHA-256"),
    tableUuid: uuid(raw.tableUuid, "table UUID"),
    reference: enumValue(raw.reference, ["main"] as const, "Snapshot reference"),
    snapshotId: canonicalDecimal(raw.snapshotId, "snapshotId"),
    parentSnapshotId: optionalDecimal(raw.parentSnapshotId, "parentSnapshotId"),
    sequenceNumber: canonicalDecimal(raw.sequenceNumber, "sequenceNumber"),
    timestampMs: canonicalDecimal(raw.timestampMs, "timestampMs"),
    schemaId: integer(raw.schemaId, "schemaId"),
    manifestListLocation: string(raw.manifestListLocation, "manifest-list location"),
    operation: string(raw.operation, "Snapshot operation"),
    summaryEntries: canonicalDecimal(raw.summaryEntries, "summaryEntries"),
  };
}

function schemaSummary(value: unknown): IcebergSchemaSummary {
  const raw = object(value, "Schema summary");
  exactKeys(raw, ["schemaId", "fieldCount", "identifierFieldCount"], "Schema summary");
  const summary = {
    schemaId: integer(raw.schemaId, "Schema summary schemaId"),
    fieldCount: canonicalDecimal(raw.fieldCount, "Schema fieldCount"),
    identifierFieldCount: canonicalDecimal(
      raw.identifierFieldCount,
      "Schema identifierFieldCount",
    ),
  };
  if (BigInt(summary.identifierFieldCount) > BigInt(summary.fieldCount)) {
    throw new Error("Iceberg Schema identifier count exceeds its field count");
  }
  return summary;
}

function sectionSummary(value: unknown): IcebergSectionSummary {
  const raw = object(value, "section summary");
  exactKeys(raw, ["kind", "count"], "section summary");
  return {
    kind: enumValue(raw.kind, ICEBERG_PAGE_KINDS, "section kind"),
    count: canonicalDecimal(raw.count, "section count"),
  };
}

export function normalizeIcebergRevisionRoot(value: unknown): IcebergRevisionRoot {
  const raw = object(value, "Revision root");
  exactKeys(raw, ["boundSnapshot", "selectedSchema", "partitionSpecCount", "sortOrderCount", "sections", "retainedValueCount", "query"], "Revision root");
  const snapshot = boundSnapshot(raw.boundSnapshot);
  const schema = schemaSummary(raw.selectedSchema);
  if (schema.schemaId !== snapshot.schemaId) {
    throw new Error("Iceberg selected Schema does not match the Bound Snapshot");
  }
  const sections = list(raw.sections, "sections").map(sectionSummary);
  if (
    sections.length !== ICEBERG_PAGE_KINDS.length
    || new Set(sections.map((section) => section.kind)).size !== ICEBERG_PAGE_KINDS.length
    || ICEBERG_PAGE_KINDS.some((kind) => !sections.some((section) => section.kind === kind))
  ) {
    throw new Error("Iceberg sections must contain every page kind exactly once");
  }
  const partitionSpecCount = canonicalDecimal(raw.partitionSpecCount, "partitionSpecCount");
  const sortOrderCount = canonicalDecimal(raw.sortOrderCount, "sortOrderCount");
  const retainedValueCount = canonicalDecimal(raw.retainedValueCount, "retainedValueCount");
  const sectionCount = (kind: IcebergPageKind) => (
    sections.find((section) => section.kind === kind)?.count
  );
  if (
    sectionCount("snapshotSummary") !== snapshot.summaryEntries
    || sectionCount("schemaFields") !== schema.fieldCount
    || sectionCount("partitionSpecs") !== partitionSpecCount
    || sectionCount("sortOrders") !== sortOrderCount
    || sectionCount("retainedValues") !== retainedValueCount
  ) {
    throw new Error("Iceberg root counts disagree with their bounded section totals");
  }
  return {
    boundSnapshot: snapshot,
    selectedSchema: schema,
    partitionSpecCount,
    sortOrderCount,
    sections,
    retainedValueCount,
    query: queryAvailability(raw.query),
  };
}

export type IcebergOverviewFields = Pick<
  IcebergTableOverview,
  | "formatVersion"
  | "metadataLocation"
  | "tableLocation"
  | "boundSnapshot"
  | "manifestOccurrences"
  | "manifestArtifacts"
  | "manifestEntries"
  | "fileIdentities"
  | "activeDataFiles"
  | "activeDeleteFiles"
  | "query"
>;

export function normalizeIcebergOverviewFields(value: unknown): IcebergOverviewFields {
  const raw = object(value, "Overview");
  const formatVersion = integer(raw.formatVersion, "formatVersion");
  if (formatVersion !== 1 && formatVersion !== 2) {
    throw new Error("Iceberg Overview formatVersion is not admitted");
  }
  return {
    formatVersion,
    metadataLocation: string(raw.metadataLocation, "metadataLocation"),
    tableLocation: string(raw.tableLocation, "tableLocation"),
    boundSnapshot: boundSnapshot(raw.boundSnapshot),
    manifestOccurrences: canonicalDecimal(raw.manifestOccurrences, "manifestOccurrences"),
    manifestArtifacts: canonicalDecimal(raw.manifestArtifacts, "manifestArtifacts"),
    manifestEntries: canonicalDecimal(raw.manifestEntries, "manifestEntries"),
    fileIdentities: canonicalDecimal(raw.fileIdentities, "fileIdentities"),
    activeDataFiles: canonicalDecimal(raw.activeDataFiles, "activeDataFiles"),
    activeDeleteFiles: canonicalDecimal(raw.activeDeleteFiles, "activeDeleteFiles"),
    query: queryAvailability(raw.query),
  };
}

function partitionSummary(value: unknown): IcebergManifestPartitionSummary {
  const raw = object(value, "Manifest partition summary");
  exactKeys(raw, ["ordinal", "containsNull", "containsNan", "lowerBoundBase64", "upperBoundBase64"], "Manifest partition summary");
  return {
    ordinal: canonicalDecimal(raw.ordinal, "Manifest partition ordinal"),
    containsNull: boolean(raw.containsNull, "Manifest partition containsNull"),
    containsNan: optionalBoolean(raw.containsNan, "Manifest partition containsNan"),
    lowerBoundBase64: base64(raw.lowerBoundBase64, "Manifest partition lower bound", true),
    upperBoundBase64: base64(raw.upperBoundBase64, "Manifest partition upper bound", true),
  };
}

function optionalCount(value: unknown, label: string): string | null {
  return value === null ? null : canonicalDecimal(value, label);
}

function manifestOccurrence(value: unknown): IcebergManifestOccurrence {
  const raw = object(value, "Manifest occurrence");
  exactKeys(raw, ["kind", "occurrenceRef", "ordinal", "manifestRef", "manifestLocation", "manifestLength", "partitionSpecId", "content", "sequenceNumber", "minSequenceNumber", "addedSnapshotId", "addedFilesCount", "existingFilesCount", "deletedFilesCount", "addedRowsCount", "existingRowsCount", "deletedRowsCount", "partitions"], "Manifest occurrence");
  if (raw.kind !== "manifestOccurrence") {
    throw new Error("Iceberg Manifest occurrence item has the wrong kind");
  }
  return {
    kind: "manifestOccurrence",
    occurrenceRef: reference(
      raw.occurrenceRef,
      "manifest-occurrence",
      "manifest-occurrence reference",
    ),
    ordinal: canonicalDecimal(raw.ordinal, "Manifest occurrence ordinal"),
    manifestRef: reference(raw.manifestRef, "manifest", "Manifest reference"),
    manifestLocation: string(raw.manifestLocation, "Manifest location"),
    manifestLength: canonicalDecimal(raw.manifestLength, "Manifest length"),
    partitionSpecId: integer(raw.partitionSpecId, "Manifest partitionSpecId"),
    content: enumValue(raw.content, ["data", "deletes"] as const, "Manifest content"),
    sequenceNumber: canonicalDecimal(raw.sequenceNumber, "Manifest sequenceNumber"),
    minSequenceNumber: canonicalDecimal(raw.minSequenceNumber, "Manifest minSequenceNumber"),
    addedSnapshotId: canonicalDecimal(raw.addedSnapshotId, "Manifest addedSnapshotId"),
    addedFilesCount: optionalCount(raw.addedFilesCount, "Manifest addedFilesCount"),
    existingFilesCount: optionalCount(raw.existingFilesCount, "Manifest existingFilesCount"),
    deletedFilesCount: optionalCount(raw.deletedFilesCount, "Manifest deletedFilesCount"),
    addedRowsCount: optionalCount(raw.addedRowsCount, "Manifest addedRowsCount"),
    existingRowsCount: optionalCount(raw.existingRowsCount, "Manifest existingRowsCount"),
    deletedRowsCount: optionalCount(raw.deletedRowsCount, "Manifest deletedRowsCount"),
    partitions: list(raw.partitions, "Manifest partition summaries").map(partitionSummary),
  };
}

function snapshotSummaryItem(value: unknown): IcebergSnapshotSummaryItem {
  const raw = object(value, "Snapshot summary item");
  exactKeys(raw, ["kind", "key", "value"], "Snapshot summary item");
  if (raw.kind !== "snapshotSummary") {
    throw new Error("Iceberg Snapshot summary item has the wrong kind");
  }
  return {
    kind: "snapshotSummary",
    key: string(raw.key, "Snapshot summary key"),
    value: plainString(raw.value, "Snapshot summary value"),
  };
}

function schemaFieldItem(value: unknown): IcebergSchemaFieldItem {
  const raw = object(value, "Schema field item");
  exactKeys(raw, ["kind", "fieldId", "name", "required", "fieldType", "doc", "identifier"], "Schema field item");
  if (raw.kind !== "schemaField") throw new Error("Iceberg Schema field item has the wrong kind");
  return {
    kind: "schemaField",
    fieldId: integer(raw.fieldId, "Schema fieldId"),
    name: string(raw.name, "Schema field name"),
    required: boolean(raw.required, "Schema field required"),
    fieldType: jsonValue(raw.fieldType, "Schema field type"),
    doc: raw.doc === null ? null : plainString(raw.doc, "Schema field doc"),
    identifier: boolean(raw.identifier, "Schema field identifier"),
  };
}

function partitionField(value: unknown): IcebergPartitionField {
  const raw = object(value, "partition field");
  exactKeys(raw, ["sourceId", "fieldId", "name", "transform"], "partition field");
  return {
    sourceId: integer(raw.sourceId, "partition sourceId"),
    fieldId: integer(raw.fieldId, "partition fieldId"),
    name: string(raw.name, "partition field name"),
    transform: string(raw.transform, "partition transform"),
  };
}

function partitionSpecItem(value: unknown): IcebergPartitionSpecItem {
  const raw = object(value, "partition spec item");
  exactKeys(raw, ["kind", "specId", "isDefault", "fields"], "partition spec item");
  if (raw.kind !== "partitionSpec") {
    throw new Error("Iceberg Partition Spec item has the wrong kind");
  }
  return {
    kind: "partitionSpec",
    specId: integer(raw.specId, "partition specId"),
    isDefault: boolean(raw.isDefault, "partition spec default state"),
    fields: list(raw.fields, "partition fields").map(partitionField),
  };
}

function sortField(value: unknown): IcebergSortField {
  const raw = object(value, "sort field");
  exactKeys(raw, ["sourceId", "transform", "direction", "nullOrder"], "sort field");
  return {
    sourceId: integer(raw.sourceId, "sort sourceId"),
    transform: string(raw.transform, "sort transform"),
    direction: enumValue(raw.direction, ["asc", "desc"] as const, "sort direction"),
    nullOrder: enumValue(
      raw.nullOrder,
      ["nulls-first", "nulls-last"] as const,
      "sort null order",
    ),
  };
}

function sortOrderItem(value: unknown): IcebergSortOrderItem {
  const raw = object(value, "sort order item");
  exactKeys(raw, ["kind", "orderId", "isDefault", "fields"], "sort order item");
  if (raw.kind !== "sortOrder") throw new Error("Iceberg Sort Order item has the wrong kind");
  return {
    kind: "sortOrder",
    orderId: canonicalDecimal(raw.orderId, "sort orderId"),
    isDefault: boolean(raw.isDefault, "sort order default state"),
    fields: list(raw.fields, "sort fields").map(sortField),
  };
}

function manifestArtifactItem(value: unknown): IcebergManifestArtifactItem {
  const raw = object(value, "Manifest artifact item");
  exactKeys(raw, ["kind", "manifestRef", "manifestLocation", "sha256", "byteLength", "schemaId", "partitionSpecId", "content", "entryCount", "retainedValueRef"], "Manifest artifact item");
  if (raw.kind !== "manifestArtifact") {
    throw new Error("Iceberg Manifest artifact item has the wrong kind");
  }
  return {
    kind: "manifestArtifact",
    manifestRef: reference(raw.manifestRef, "manifest", "Manifest reference"),
    manifestLocation: string(raw.manifestLocation, "Manifest location"),
    sha256: sha256(raw.sha256, "Manifest SHA-256"),
    byteLength: canonicalDecimal(raw.byteLength, "Manifest byteLength"),
    schemaId: integer(raw.schemaId, "Manifest schemaId"),
    partitionSpecId: integer(raw.partitionSpecId, "Manifest partitionSpecId"),
    content: enumValue(raw.content, ["data", "deletes"] as const, "Manifest content"),
    entryCount: canonicalDecimal(raw.entryCount, "Manifest entryCount"),
    retainedValueRef: reference(
      raw.retainedValueRef,
      "retained-value",
      "Manifest retained-value reference",
    ),
  };
}

function typedValue(value: unknown): IcebergTypedValue {
  const raw = object(value, "partition value");
  const kind = enumValue(raw.kind, [
    "null",
    "boolean",
    "decimal",
    "float",
    "text",
    "binaryBase64",
    "aboveMax",
    "belowMin",
    "unsupported",
  ] as const, "partition value kind");
  switch (kind) {
    case "null":
    case "aboveMax":
    case "belowMin":
      exactKeys(raw, ["kind"], `${kind} partition value`);
      return { kind };
    case "boolean":
      exactKeys(raw, ["kind", "value"], "boolean partition value");
      return { kind, value: boolean(raw.value, "boolean partition value") };
    case "decimal":
      exactKeys(raw, ["kind", "value"], "decimal partition value");
      return { kind, value: signedDecimal(raw.value, "decimal partition value") };
    case "float":
      exactKeys(raw, ["kind", "value"], "float partition value");
      return { kind, value: string(raw.value, "float partition value") };
    case "text":
      exactKeys(raw, ["kind", "value"], "text partition value");
      return { kind, value: plainString(raw.value, "text partition value") };
    case "binaryBase64":
      exactKeys(raw, ["kind", "value"], "binary partition value");
      return { kind, value: base64(raw.value, "binary partition value") ?? "" };
    case "unsupported":
      exactKeys(raw, ["kind", "value"], "unsupported partition value");
      return { kind, value: string(raw.value, "unsupported partition value") };
  }
}

function partitionValue(value: unknown): IcebergPartitionValue {
  const raw = object(value, "partition tuple value");
  exactKeys(raw, ["fieldId", "name", "value"], "partition tuple value");
  return {
    fieldId: integer(raw.fieldId, "partition tuple fieldId"),
    name: string(raw.name, "partition tuple name"),
    value: typedValue(raw.value),
  };
}

function sortedUnique<T extends { fieldId: number }>(values: T[], label: string): T[] {
  if (values.some((value, index) => index > 0 && values[index - 1]!.fieldId >= value.fieldId)) {
    throw new Error(`Iceberg ${label} must be strictly ordered by fieldId`);
  }
  return values;
}

function columnCount(value: unknown): IcebergColumnCount {
  const raw = object(value, "column count");
  exactKeys(raw, ["fieldId", "count"], "column count");
  return {
    fieldId: integer(raw.fieldId, "column count fieldId"),
    count: canonicalDecimal(raw.count, "column count"),
  };
}

function columnBound(value: unknown): IcebergColumnBound {
  const raw = object(value, "column bound");
  exactKeys(raw, ["fieldId", "bytesBase64"], "column bound");
  return {
    fieldId: integer(raw.fieldId, "column bound fieldId"),
    bytesBase64: base64(raw.bytesBase64, "column bound bytes") ?? "",
  };
}

function metricSummary(value: unknown): IcebergMetricSummary {
  const raw = object(value, "metric summary");
  exactKeys(raw, ["columnSizes", "valueCounts", "nullValueCounts", "nanValueCounts", "lowerBounds", "upperBounds", "splitOffsets", "equalityIds", "sortOrderId"], "metric summary");
  const counts = (field: string) => sortedUnique(
    list(raw[field], `metric ${field}`).map(columnCount),
    `metric ${field}`,
  );
  const bounds = (field: string) => sortedUnique(
    list(raw[field], `metric ${field}`).map(columnBound),
    `metric ${field}`,
  );
  const equalityIds = list(raw.equalityIds, "metric equalityIds")
    .map((item) => integer(item, "metric equalityId"));
  if (new Set(equalityIds).size !== equalityIds.length) {
    throw new Error("Iceberg metric equalityIds contain duplicates");
  }
  return {
    columnSizes: counts("columnSizes"),
    valueCounts: counts("valueCounts"),
    nullValueCounts: counts("nullValueCounts"),
    nanValueCounts: counts("nanValueCounts"),
    lowerBounds: bounds("lowerBounds"),
    upperBounds: bounds("upperBounds"),
    splitOffsets: list(raw.splitOffsets, "metric splitOffsets")
      .map((item) => canonicalDecimal(item, "metric splitOffset")),
    equalityIds,
    sortOrderId: raw.sortOrderId === null
      ? null
      : integer(raw.sortOrderId, "metric sortOrderId"),
  };
}

function manifestEntryItem(value: unknown): IcebergManifestEntryItem {
  const raw = object(value, "Manifest entry item");
  exactKeys(raw, ["kind", "entryRef", "manifestRef", "ordinal", "status", "snapshotId", "sequenceNumber", "fileSequenceNumber", "fileIdentityRef", "content", "fileFormat", "recordCount", "fileSizeInBytes", "partition", "metrics"], "Manifest entry item");
  if (raw.kind !== "manifestEntry") {
    throw new Error("Iceberg Manifest entry item has the wrong kind");
  }
  return {
    kind: "manifestEntry",
    entryRef: reference(raw.entryRef, "entry", "Manifest Entry reference"),
    manifestRef: reference(raw.manifestRef, "manifest", "Manifest reference"),
    ordinal: canonicalDecimal(raw.ordinal, "Manifest Entry ordinal"),
    status: enumValue(raw.status, ["added", "existing", "deleted"] as const, "entry status"),
    snapshotId: optionalDecimal(raw.snapshotId, "Manifest Entry snapshotId"),
    sequenceNumber: optionalDecimal(raw.sequenceNumber, "Manifest Entry sequenceNumber"),
    fileSequenceNumber: optionalDecimal(
      raw.fileSequenceNumber,
      "Manifest Entry fileSequenceNumber",
    ),
    fileIdentityRef: reference(raw.fileIdentityRef, "identity", "file identity reference"),
    content: enumValue(
      raw.content,
      ["data", "positionDeletes", "equalityDeletes"] as const,
      "file content",
    ),
    fileFormat: enumValue(
      raw.fileFormat,
      ["parquet", "orc", "avro", "puffin"] as const,
      "file format",
    ),
    recordCount: canonicalDecimal(raw.recordCount, "file recordCount"),
    fileSizeInBytes: canonicalDecimal(raw.fileSizeInBytes, "fileSizeInBytes"),
    partition: list(raw.partition, "partition tuple").map(partitionValue),
    metrics: metricSummary(raw.metrics),
  };
}

function fileIdentityItem(value: unknown): IcebergFileIdentityItem {
  const raw = object(value, "file identity item");
  exactKeys(raw, ["kind", "fileIdentityRef", "fileRef", "location", "content", "fileFormat", "membership", "liveOccurrences", "deletedOccurrences", "recordCount", "fileSizeInBytes", "referencedDataFile", "contentOffset", "contentSizeInBytes"], "file identity item");
  if (raw.kind !== "fileIdentity") throw new Error("Iceberg File Identity item has the wrong kind");
  const fileIdentityRef = reference(raw.fileIdentityRef, "identity", "file identity reference");
  const fileRef = raw.fileRef === null ? null : fileReference(raw.fileRef, "File Reference");
  if (fileRef !== null && !fileRef.startsWith(`${fileIdentityRef}:`)) {
    throw new Error("Iceberg File Reference does not belong to its identity");
  }
  const membership = enumValue(
    raw.membership,
    ["active", "deletedOnly", "conflict"] as const,
    "file membership",
  );
  const liveOccurrences = canonicalDecimal(raw.liveOccurrences, "liveOccurrences");
  const deletedOccurrences = canonicalDecimal(raw.deletedOccurrences, "deletedOccurrences");
  if (
    (membership === "active" && (BigInt(liveOccurrences) === 0n || BigInt(deletedOccurrences) !== 0n || fileRef === null))
    || (membership === "deletedOnly" && (BigInt(liveOccurrences) !== 0n || fileRef !== null))
    || (membership === "conflict" && (BigInt(liveOccurrences) === 0n || BigInt(deletedOccurrences) === 0n || fileRef === null))
  ) {
    throw new Error("Iceberg File Identity membership contradicts its occurrences or File Reference");
  }
  return {
    kind: "fileIdentity",
    fileIdentityRef,
    fileRef,
    location: string(raw.location, "file identity location"),
    content: enumValue(
      raw.content,
      ["data", "positionDeletes", "equalityDeletes"] as const,
      "file identity content",
    ),
    fileFormat: enumValue(
      raw.fileFormat,
      ["parquet", "orc", "avro", "puffin"] as const,
      "file identity format",
    ),
    membership,
    liveOccurrences,
    deletedOccurrences,
    recordCount: canonicalDecimal(raw.recordCount, "file identity recordCount"),
    fileSizeInBytes: canonicalDecimal(raw.fileSizeInBytes, "file identity fileSizeInBytes"),
    referencedDataFile: raw.referencedDataFile === null
      ? null
      : string(raw.referencedDataFile, "referenced data file"),
    contentOffset: optionalDecimal(raw.contentOffset, "file identity contentOffset"),
    contentSizeInBytes: optionalDecimal(
      raw.contentSizeInBytes,
      "file identity contentSizeInBytes",
    ),
  };
}

function retainedValueItem(value: unknown): IcebergRetainedValueSummaryItem {
  const raw = object(value, "retained-value summary item");
  exactKeys(raw, ["kind", "valueRef", "label", "mediaType", "byteLength", "sha256"], "retained-value summary item");
  if (raw.kind !== "retainedValue") {
    throw new Error("Iceberg Retained Value item has the wrong kind");
  }
  return {
    kind: "retainedValue",
    valueRef: reference(raw.valueRef, "retained-value", "retained-value reference"),
    label: string(raw.label, "retained-value label"),
    mediaType: string(raw.mediaType, "retained-value mediaType"),
    byteLength: canonicalDecimal(raw.byteLength, "retained-value byteLength"),
    sha256: sha256(raw.sha256, "retained-value SHA-256"),
  };
}

function pageItem(value: unknown, kind: IcebergPageKind): IcebergPageItem {
  switch (kind) {
    case "snapshotSummary": return snapshotSummaryItem(value);
    case "schemaFields": return schemaFieldItem(value);
    case "partitionSpecs": return partitionSpecItem(value);
    case "sortOrders": return sortOrderItem(value);
    case "manifestOccurrences": return manifestOccurrence(value);
    case "manifestArtifacts": return manifestArtifactItem(value);
    case "manifestEntries": return manifestEntryItem(value);
    case "fileIdentities": return fileIdentityItem(value);
    case "retainedValues": return retainedValueItem(value);
  }
}

export function normalizeIcebergPage(
  value: unknown,
  request: IcebergPageRequest,
): IcebergPage {
  validateIcebergPageRequest(request);
  const raw = object(value, "page");
  exactKeys(raw, ["kind", "parentRef", "offset", "nextOffset", "total", "items"], "page");
  const kind = enumValue(raw.kind, ICEBERG_PAGE_KINDS, "page kind");
  if (kind !== request.kind) throw new Error("Iceberg page response does not match request kind");
  const expectedParent = request.parentRef;
  const parentRef = raw.parentRef === null
    ? null
    : reference(raw.parentRef, "manifest", "page parent reference");
  if (parentRef !== expectedParent) {
    throw new Error("Iceberg page response does not match request parent");
  }
  const total = canonicalDecimal(raw.total, "page total");
  const offset = canonicalDecimal(raw.offset, "page offset");
  const expectedOffset = BigInt(request.offset) > BigInt(total)
    ? BigInt(total)
    : BigInt(request.offset);
  if (BigInt(offset) !== expectedOffset) {
    throw new Error("Iceberg page response offset does not match the request window");
  }
  const items = list(raw.items, "page items").map((item) => pageItem(item, kind));
  if (items.length > request.limit || BigInt(offset) + BigInt(items.length) > BigInt(total)) {
    throw new Error("Iceberg page items exceed the requested or declared window");
  }
  const expectedEnd = BigInt(offset) + BigInt(items.length);
  const nextOffset = raw.nextOffset === null
    ? null
    : canonicalDecimal(raw.nextOffset, "page nextOffset");
  if (
    (expectedEnd < BigInt(total) && BigInt(nextOffset ?? "-1") !== expectedEnd)
    || (expectedEnd >= BigInt(total) && nextOffset !== null)
  ) {
    throw new Error("Iceberg page nextOffset is inconsistent with its retained window");
  }
  return { kind, parentRef, offset, nextOffset, total, items };
}

export function validateIcebergPageRequest(request: IcebergPageRequest): void {
  if (!ICEBERG_PAGE_KINDS.includes(request.kind)) {
    throw new Error("Iceberg page request kind is unsupported");
  }
  if (!Number.isSafeInteger(request.offset) || request.offset < 0) {
    throw new Error("Iceberg page request offset is invalid");
  }
  if (!Number.isSafeInteger(request.limit) || request.limit < 1 || request.limit > 256) {
    throw new Error("Iceberg page request limit is invalid");
  }
  if ((request.kind === "manifestEntries") !== (request.parentRef !== null)) {
    throw new Error("Iceberg page parent is invalid for its kind");
  }
  if (request.parentRef !== null) {
    reference(request.parentRef, "manifest", "page request parent reference");
  }
}

export function normalizeIcebergRetainedValueWindow(
  value: unknown,
  request: IcebergRetainedValueRequest,
): IcebergRetainedValueWindow {
  validateIcebergRetainedValueRequest(request);
  const raw = object(value, "retained-value window");
  exactKeys(raw, ["valueRef", "label", "mediaType", "offset", "nextOffset", "totalBytes", "bytesBase64"], "retained-value window");
  const valueRef = reference(raw.valueRef, "retained-value", "retained-value reference");
  if (valueRef !== request.valueRef) {
    throw new Error("Iceberg retained-value response does not match request reference");
  }
  const totalBytes = canonicalDecimal(raw.totalBytes, "retained-value totalBytes");
  const offset = canonicalDecimal(raw.offset, "retained-value offset");
  const expectedOffset = BigInt(request.offset) > BigInt(totalBytes)
    ? BigInt(totalBytes)
    : BigInt(request.offset);
  if (BigInt(offset) !== expectedOffset) {
    throw new Error("Iceberg retained-value response does not match request offset");
  }
  const bytesBase64 = base64(raw.bytesBase64, "retained-value bytes") ?? "";
  const decodedLength = decodedBase64Length(bytesBase64);
  if (decodedLength > request.length) {
    throw new Error("Iceberg retained-value bytes exceed the requested window");
  }
  const end = BigInt(offset) + BigInt(decodedLength);
  if (end > BigInt(totalBytes)) {
    throw new Error("Iceberg retained-value bytes exceed the declared total");
  }
  const nextOffset = raw.nextOffset === null
    ? null
    : canonicalDecimal(raw.nextOffset, "retained-value nextOffset");
  if (
    (end < BigInt(totalBytes) && BigInt(nextOffset ?? "-1") !== end)
    || (end >= BigInt(totalBytes) && nextOffset !== null)
  ) {
    throw new Error("Iceberg retained-value nextOffset is inconsistent with its bytes");
  }
  return {
    valueRef,
    label: string(raw.label, "retained-value label"),
    mediaType: string(raw.mediaType, "retained-value mediaType"),
    offset,
    nextOffset,
    totalBytes,
    bytesBase64,
  };
}

export function validateIcebergRetainedValueRequest(
  request: IcebergRetainedValueRequest,
): void {
  if (!Number.isSafeInteger(request.offset) || request.offset < 0) {
    throw new Error("Iceberg retained-value request offset is invalid");
  }
  if (!Number.isSafeInteger(request.length) || request.length < 1 || request.length > 65_536) {
    throw new Error("Iceberg retained-value request length is invalid");
  }
  reference(request.valueRef, "retained-value", "retained-value request reference");
}
