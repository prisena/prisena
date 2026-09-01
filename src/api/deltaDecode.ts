import type {
  DeltaActionCoverage,
  DeltaActionOccurrence,
  DeltaArenaRoot,
  DeltaArenaSections,
  DeltaBoundVersion,
  DeltaCapabilities,
  DeltaCapabilityStatus,
  DeltaDeletionVectorEvidence,
  DeltaLogicalFile,
  DeltaLogArtifact,
  DeltaMetadataEvidence,
  DeltaPage,
  DeltaPageItem,
  DeltaPageKind,
  DeltaPageRequest,
  DeltaProtocolEvidence,
  DeltaProviderInventoryEntry,
  DeltaRetainedAudit,
  DeltaRetainedRawRequest,
  DeltaRetainedRawWindow,
  DeltaTableOverview,
  DeltaTombstone,
} from "../types";

const PAGE_KINDS = ["logArtifacts", "actionOccurrences", "activeFiles", "tombstones", "providerInventory"] as const;
const CAPABILITIES = ["available", "notPresent", "unsupported"] as const;
const NS = "[0-9a-f]{20}";

function object(value: unknown, label: string): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) throw new Error(`Delta ${label} must be an object`);
  return value as Record<string, unknown>;
}
function exact(raw: Record<string, unknown>, keys: readonly string[], label: string) {
  const expected = new Set(keys);
  if (Object.keys(raw).length !== expected.size || Object.keys(raw).some((key) => !expected.has(key))) {
    throw new Error(`Delta ${label} contains an unknown or missing field`);
  }
}
function text(value: unknown, label: string): string {
  if (typeof value !== "string" || value.length === 0) throw new Error(`Delta ${label} must be a non-empty string`);
  return value;
}
function optionalText(value: unknown, label: string): string | null {
  return value === null ? null : text(value, label);
}
function decimal(value: unknown, label: string): string {
  const result = text(value, label);
  if (!/^(0|[1-9][0-9]*)$/.test(result)) throw new Error(`Delta ${label} must be a canonical decimal string`);
  return result;
}
function integer(value: unknown, label: string): number {
  if (!Number.isSafeInteger(value) || (value as number) < 0) throw new Error(`Delta ${label} must be a non-negative safe integer`);
  return value as number;
}
function bool(value: unknown, label: string): boolean {
  if (typeof value !== "boolean") throw new Error(`Delta ${label} must be a boolean`);
  return value;
}
function list(value: unknown, label: string): unknown[] {
  if (!Array.isArray(value)) throw new Error(`Delta ${label} must be an array`);
  return value;
}
function stringList(value: unknown, label: string): string[] {
  return list(value, label).map((item) => text(item, label));
}
function enumeration<T extends string>(value: unknown, admitted: readonly T[], label: string): T {
  if (typeof value !== "string" || !admitted.includes(value as T)) throw new Error(`Delta ${label} is unsupported`);
  return value as T;
}
function sha(value: unknown, label: string): string {
  const result = text(value, label);
  if (!/^[0-9a-f]{64}$/.test(result)) throw new Error(`Delta ${label} must be a SHA-256 value`);
  return result;
}
function taggedSha(value: unknown, label: string): string {
  const result = text(value, label);
  if (!/^sha256:[0-9a-f]{64}$/.test(result)) throw new Error(`Delta ${label} must be a tagged SHA-256 value`);
  return result;
}
function json(value: unknown, label: string): unknown {
  if (value === null || typeof value === "string" || typeof value === "boolean") return value;
  if (typeof value === "number" && Number.isFinite(value)) return value;
  if (Array.isArray(value)) return value.map((item) => json(item, label));
  if (value && typeof value === "object") return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, json(item, label)]));
  throw new Error(`Delta ${label} must be JSON`);
}
function reference(value: unknown, kind: "artifact" | "action" | "file" | "cdf" | "tombstone" | "inventory", label: string): string {
  const result = text(value, label);
  const suffix = kind === "action" ? "-[0-9a-f]+-[0-9a-f]+" : "-[0-9a-f]+";
  if (!new RegExp(`^delta-${kind}-${NS}${suffix}$`).test(result)) throw new Error(`Delta ${label} has the wrong reference namespace`);
  return result;
}
function sectionReference(value: unknown, kind: DeltaPageKind): string {
  const prefix = { logArtifacts: "log", actionOccurrences: "actions", activeFiles: "active", tombstones: "tombstones", providerInventory: "inventory" }[kind];
  const result = text(value, `${kind} section reference`);
  if (!new RegExp(`^delta-${prefix}-${NS}$`).test(result)) throw new Error(`Delta ${kind} section reference has the wrong namespace`);
  return result;
}

function boundVersion(value: unknown): DeltaBoundVersion {
  const raw = object(value, "Bound Version");
  exact(raw, ["version", "logFingerprint", "tableId", "tableName", "createdTimeMs"], "Bound Version");
  return { version: decimal(raw.version, "version"), logFingerprint: taggedSha(raw.logFingerprint, "log fingerprint"), tableId: text(raw.tableId, "table ID"), tableName: optionalText(raw.tableName, "table name"), createdTimeMs: raw.createdTimeMs === null ? null : decimal(raw.createdTimeMs, "created time") };
}
function protocol(value: unknown): DeltaProtocolEvidence {
  const raw = object(value, "Protocol");
  exact(raw, ["minReaderVersion", "minWriterVersion", "readerFeatures", "writerFeatures", "raw"], "Protocol");
  return { minReaderVersion: decimal(raw.minReaderVersion, "minimum reader version"), minWriterVersion: decimal(raw.minWriterVersion, "minimum writer version"), readerFeatures: stringList(raw.readerFeatures, "reader feature"), writerFeatures: stringList(raw.writerFeatures, "writer feature"), raw: json(raw.raw, "Protocol raw evidence") };
}
function metadata(value: unknown): DeltaMetadataEvidence {
  const raw = object(value, "Metadata");
  exact(raw, ["description", "partitionColumns", "configuration", "schema", "raw"], "Metadata");
  return { description: optionalText(raw.description, "description"), partitionColumns: stringList(raw.partitionColumns, "partition column"), configuration: list(raw.configuration, "configuration").map((item) => { const pair = object(item, "configuration item"); exact(pair, ["key", "value"], "configuration item"); return { key: text(pair.key, "configuration key"), value: text(pair.value, "configuration value") }; }), schema: json(raw.schema, "schema"), raw: json(raw.raw, "Metadata raw evidence") };
}
function capability(value: unknown, label: string): DeltaCapabilityStatus { return enumeration(value, CAPABILITIES, label); }
function capabilities(value: unknown): DeltaCapabilities {
  const raw = object(value, "Capabilities");
  exact(raw, ["query", "deletionVectors", "columnMapping", "changeDataFeed", "catalogManaged"], "Capabilities");
  return { query: capability(raw.query, "Query capability"), deletionVectors: capability(raw.deletionVectors, "DV capability"), columnMapping: capability(raw.columnMapping, "column mapping capability"), changeDataFeed: capability(raw.changeDataFeed, "CDF capability"), catalogManaged: capability(raw.catalogManaged, "catalog capability") };
}
function coverage(value: unknown): DeltaActionCoverage {
  const raw = object(value, "Action coverage");
  exact(raw, ["status", "jsonVersions", "checkpointArtifacts", "reason"], "Action coverage");
  const status = enumeration(raw.status, ["jsonComplete", "checkpointOccurrencesUnavailable", "logCompactionOccurrencesUnavailable"] as const, "Action coverage status");
  const reason = optionalText(raw.reason, "Action coverage reason");
  if ((status === "jsonComplete") !== (reason === null)) throw new Error("Delta Action occurrence terminal is inconsistent");
  return { status, jsonVersions: decimal(raw.jsonVersions, "JSON version count"), checkpointArtifacts: decimal(raw.checkpointArtifacts, "checkpoint count"), reason };
}
function sections(value: unknown): DeltaArenaSections {
  const raw = object(value, "Sections");
  exact(raw, PAGE_KINDS, "Sections");
  return { logArtifacts: sectionReference(raw.logArtifacts, "logArtifacts"), actionOccurrences: sectionReference(raw.actionOccurrences, "actionOccurrences"), activeFiles: sectionReference(raw.activeFiles, "activeFiles"), tombstones: sectionReference(raw.tombstones, "tombstones"), providerInventory: sectionReference(raw.providerInventory, "providerInventory") };
}
function audit(value: unknown): DeltaRetainedAudit {
  const raw = object(value, "Retained Audit");
  const keys = ["retainedBytes", "logArtifacts", "actionOccurrences", "activeFiles", "tombstones", "deletionVectors", "providerInventoryEntries", "providerInventoryBytes", "readOperations", "distinctReadPaths", "observedReadBytes", "deniedMutations", "deniedUnadmittedReads", "deniedRevisionDrifts"] as const;
  exact(raw, keys, "Retained Audit");
  return Object.fromEntries(keys.map((key) => [key, decimal(raw[key], key)])) as unknown as DeltaRetainedAudit;
}

export function normalizeDeltaArenaRoot(value: unknown): DeltaArenaRoot {
  const raw = object(value, "Revision Account");
  exact(raw, ["boundVersion", "protocol", "metadata", "capabilities", "actionCoverage", "sections", "audit"], "Revision Account");
  const root = { boundVersion: boundVersion(raw.boundVersion), protocol: protocol(raw.protocol), metadata: metadata(raw.metadata), capabilities: capabilities(raw.capabilities), actionCoverage: coverage(raw.actionCoverage), sections: sections(raw.sections), audit: audit(raw.audit) };
  if (root.audit.logArtifacts !== root.sections.logArtifacts && false) throw new Error("unreachable");
  return root;
}

export function normalizeDeltaOverviewFields(value: unknown): Omit<DeltaTableOverview, keyof import("../types").InspectionTargetIdentity | "targetKind"> {
  return normalizeDeltaArenaRoot(value);
}

function logArtifact(value: unknown): DeltaLogArtifact {
  const raw = object(value, "Log Artifact");
  exact(raw, ["reference", "path", "kind", "version", "observedBytes", "sha256", "rawEncoding"], "Log Artifact");
  const rawEncoding = enumeration(raw.rawEncoding, ["utf8", "base64"] as const, "raw encoding");
  return { reference: reference(raw.reference, "artifact", "artifact"), path: text(raw.path, "artifact path"), kind: enumeration(raw.kind, ["jsonCommit", "checkpoint", "logCompaction", "lastCheckpoint", "checksum", "other"] as const, "artifact kind"), version: raw.version === null ? null : decimal(raw.version, "artifact version"), observedBytes: decimal(raw.observedBytes, "artifact bytes"), sha256: sha(raw.sha256, "artifact digest"), rawEncoding };
}

export function validateDeltaRetainedRawRequest(request: DeltaRetainedRawRequest): void { reference(request.artifactRef, "artifact", "raw artifact"); if (!Number.isSafeInteger(request.offset) || request.offset < 0) throw new Error("Delta raw offset is invalid"); if (!Number.isSafeInteger(request.length) || request.length < 1 || request.length > 65_536) throw new Error("Delta raw length is invalid"); }
export function normalizeDeltaRetainedRawWindow(value: unknown, request: DeltaRetainedRawRequest): DeltaRetainedRawWindow {
  validateDeltaRetainedRawRequest(request);
  const raw = object(value, "Retained Raw Window"); exact(raw, ["artifactReference", "sourceEncoding", "offset", "length", "totalBytes", "dataBase64"], "Retained Raw Window");
  const artifactReference = reference(raw.artifactReference, "artifact", "raw artifact");
  if (artifactReference !== request.artifactRef) throw new Error("Delta raw window does not match request artifact");
  const offset = decimal(raw.offset, "raw offset");
  const length = decimal(raw.length, "raw length");
  const totalBytes = decimal(raw.totalBytes, "raw total bytes");
  const expectedOffset = BigInt(request.offset) > BigInt(totalBytes) ? totalBytes : String(request.offset);
  if (offset !== expectedOffset || BigInt(length) > BigInt(request.length) || BigInt(offset) + BigInt(length) > BigInt(totalBytes)) throw new Error("Delta raw window does not match request bounds");
  if (typeof raw.dataBase64 !== "string") throw new Error("Delta raw data must be canonical base64");
  const dataBase64 = raw.dataBase64;
  if (!/^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?$/.test(dataBase64)) throw new Error("Delta raw data must be canonical base64");
  let decodedLength: number;
  try { decodedLength = atob(dataBase64).length; } catch { throw new Error("Delta raw data must be canonical base64"); }
  if (BigInt(decodedLength) !== BigInt(length)) throw new Error("Delta raw data length disagrees with its byte account");
  return { artifactReference, sourceEncoding: enumeration(raw.sourceEncoding, ["utf8", "base64"] as const, "source encoding"), offset, length, totalBytes, dataBase64 };
}
function action(value: unknown): DeltaActionOccurrence {
  const raw = object(value, "Action Occurrence");
  exact(raw, ["reference", "version", "ordinal", "kind", "path", "logicalFileReference", "raw"], "Action Occurrence");
  const kind = enumeration(raw.kind, ["protocol", "metadata", "add", "remove", "addCdcFile", "transaction", "commitInfo", "domainMetadata", "unknown"] as const, "action kind");
  const logicalFileReference = kind === "addCdcFile"
    ? reference(raw.logicalFileReference, "cdf", "CDF file")
    : raw.logicalFileReference === null ? null : reference(raw.logicalFileReference, "file", "logical file");
  return { reference: reference(raw.reference, "action", "action"), version: decimal(raw.version, "action version"), ordinal: decimal(raw.ordinal, "action ordinal"), kind, path: optionalText(raw.path, "action path"), logicalFileReference, raw: json(raw.raw, "action raw evidence") };
}
function deletionVector(value: unknown): DeltaDeletionVectorEvidence {
  const raw = object(value, "Deletion Vector");
  exact(raw, ["storageType", "pathOrInlineDv", "offset", "sizeInBytes", "cardinality", "inventoryPath"], "Deletion Vector");
  return { storageType: text(raw.storageType, "DV storage type"), pathOrInlineDv: text(raw.pathOrInlineDv, "DV descriptor"), offset: raw.offset === null ? null : decimal(raw.offset, "DV offset"), sizeInBytes: decimal(raw.sizeInBytes, "DV size"), cardinality: decimal(raw.cardinality, "DV cardinality"), inventoryPath: optionalText(raw.inventoryPath, "DV inventory path") };
}
function activeFile(value: unknown): DeltaLogicalFile {
  const raw = object(value, "Active File");
  exact(raw, ["fileReference", "path", "declaredBytes", "modificationTimeMs", "numRecords", "partitionValues", "statistics", "deletionVector"], "Active File");
  return { fileReference: reference(raw.fileReference, "file", "active file"), path: text(raw.path, "active file path"), declaredBytes: decimal(raw.declaredBytes, "declared bytes"), modificationTimeMs: decimal(raw.modificationTimeMs, "modification time"), numRecords: raw.numRecords === null ? null : decimal(raw.numRecords, "record count"), partitionValues: json(raw.partitionValues, "partition values"), statistics: raw.statistics === null ? null : json(raw.statistics, "statistics"), deletionVector: raw.deletionVector === null ? null : deletionVector(raw.deletionVector) };
}
function tombstone(value: unknown): DeltaTombstone {
  const raw = object(value, "Tombstone"); exact(raw, ["reference", "path", "deletionTimestampMs", "dataChange", "declaredBytes"], "Tombstone");
  return { reference: reference(raw.reference, "tombstone", "tombstone"), path: text(raw.path, "tombstone path"), deletionTimestampMs: raw.deletionTimestampMs === null ? null : decimal(raw.deletionTimestampMs, "deletion timestamp"), dataChange: bool(raw.dataChange, "dataChange"), declaredBytes: raw.declaredBytes === null ? null : decimal(raw.declaredBytes, "tombstone bytes") };
}
function inventory(value: unknown): DeltaProviderInventoryEntry {
  const raw = object(value, "Provider Inventory"); exact(raw, ["reference", "path", "role", "observedBytes", "revision"], "Provider Inventory");
  const role = enumeration(raw.role, ["log", "data", "changeDataFeed", "deletionVector"] as const, "inventory role");
  const revisionRaw = object(raw.revision, "provider revision");
  const revision = revisionRaw.kind === "contentSha256"
    ? (exact(revisionRaw, ["kind", "sha256"], "content revision"), { kind: "contentSha256" as const, sha256: sha(revisionRaw.sha256, "inventory digest") })
    : revisionRaw.kind === "localFileStamp"
      ? (exact(revisionRaw, ["kind", "modifiedNanos"], "file-stamp revision"), { kind: "localFileStamp" as const, modifiedNanos: decimal(revisionRaw.modifiedNanos, "modified nanos") })
      : revisionRaw.kind === "objectMeta"
        ? (() => {
            exact(revisionRaw, ["kind", "eTag", "version", "contentSha256"], "object metadata revision");
            const objectRevision = {
              kind: "objectMeta" as const,
              eTag: optionalText(revisionRaw.eTag, "object ETag"),
              version: optionalText(revisionRaw.version, "object version"),
              contentSha256: revisionRaw.contentSha256 === null ? null : sha(revisionRaw.contentSha256, "object content digest"),
            };
            if (objectRevision.eTag === null && objectRevision.version === null && objectRevision.contentSha256 === null) throw new Error("Delta object metadata revision has no guard");
            return objectRevision;
          })()
      : (() => { throw new Error("Delta provider revision kind is unsupported"); })();
  const isData = role === "data" || role === "changeDataFeed";
  if (revision.kind === "localFileStamp" && !isData) throw new Error("Delta provider role and revision guard disagree");
  if (revision.kind === "contentSha256" && isData) throw new Error("Delta provider role and revision guard disagree");
  if (revision.kind === "objectMeta") {
    if (isData && (revision.contentSha256 !== null || (revision.eTag === null && revision.version === null))) throw new Error("Delta provider role and revision guard disagree");
    if (!isData && revision.contentSha256 === null) throw new Error("Delta provider role and revision guard disagree");
  }
  return { reference: reference(raw.reference, "inventory", "inventory"), path: text(raw.path, "inventory path"), role, observedBytes: decimal(raw.observedBytes, "inventory bytes"), revision };
}

export function validateDeltaPageRequest(request: DeltaPageRequest): void {
  if (!PAGE_KINDS.some((kind) => new RegExp(`^delta-${{ logArtifacts: "log", actionOccurrences: "actions", activeFiles: "active", tombstones: "tombstones", providerInventory: "inventory" }[kind]}-${NS}$`).test(request.parentRef))) throw new Error("Delta page parent reference is invalid");
  if (request.cursor !== null && (typeof request.cursor !== "string" || request.cursor.length < 8 || request.cursor.length > 512 || request.cursor.includes("/") || request.cursor.includes("\\"))) throw new Error("Delta page cursor is invalid");
  if (!Number.isSafeInteger(request.limit) || request.limit < 1 || request.limit > 500) throw new Error("Delta page limit is invalid");
  if (request.offset !== undefined && (!Number.isSafeInteger(request.offset) || request.offset < 0)) throw new Error("Delta page offset is invalid");
}
export function deltaPageKindForParent(root: DeltaArenaRoot, parentRef: string): DeltaPageKind | null {
  return PAGE_KINDS.find((kind) => root.sections[kind] === parentRef) ?? null;
}
export function deltaPageKindFromParentReference(parentRef: string): DeltaPageKind | null {
  return PAGE_KINDS.find((kind) => {
    try { return sectionReference(parentRef, kind) === parentRef; } catch { return false; }
  }) ?? null;
}
export function normalizeDeltaPage(value: unknown, request: DeltaPageRequest, expectedKind: DeltaPageKind): DeltaPage {
  validateDeltaPageRequest(request);
  const raw = object(value, "Page"); exact(raw, ["kind", "items", "offset", "nextCursor", "totalItems"], "Page");
  if (raw.kind !== expectedKind) throw new Error("Delta page kind does not match its section request");
  const decode = { logArtifacts: ["logArtifact", logArtifact], actionOccurrences: ["actionOccurrence", action], activeFiles: ["activeFile", activeFile], tombstones: ["tombstone", tombstone], providerInventory: ["providerInventory", inventory] }[expectedKind] as unknown as readonly [DeltaPageItem["kind"], (value: unknown) => DeltaPageItem["value"]];
  const items = list(raw.items, "Page items").map((item) => { const tagged = object(item, "Page item"); exact(tagged, ["kind", "value"], "Page item"); if (tagged.kind !== decode[0]) throw new Error("Delta page item kind does not match its page"); return { kind: decode[0], value: decode[1](tagged.value) } as DeltaPageItem; });
  const totalItems = decimal(raw.totalItems, "page total");
  const offset = decimal(raw.offset, "page offset");
  if (items.length > request.limit || BigInt(items.length) > BigInt(totalItems)) throw new Error("Delta page exceeds its request or total");
  // A window cannot start past what the arena holds, and cannot claim more rows
  // than remain from where it started.
  if (BigInt(offset) > BigInt(totalItems)) throw new Error("Delta page offset exceeds its total");
  if (BigInt(offset) + BigInt(items.length) > BigInt(totalItems)) throw new Error("Delta page window exceeds its total");
  const nextCursor = raw.nextCursor === null ? null : text(raw.nextCursor, "next cursor");
  if (nextCursor !== null) {
    validateDeltaPageRequest({ ...request, cursor: nextCursor });
    if (nextCursor === request.cursor) throw new Error("Delta page cursor did not advance");
  }
  return { kind: expectedKind, items, offset, nextCursor, totalItems };
}
