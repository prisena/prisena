import type {
  HudiAccountPage,
  HudiArenaRoot,
  HudiPageItem,
  HudiPageKind,
  HudiPageRequest,
  HudiRawRequest,
  HudiRawWindow,
} from "../types";

const PAGE_KINDS = [
  "timelineOccurrences",
  "instantMetadata",
  "partitions",
  "fileGroups",
  "fileSlices",
  "artifacts",
  "logBlocks",
  "activeBaseFiles",
  "rawValues",
] as const;
const PROVIDER_REVISION = "apache-hudi-rs-pr698-c3e4009-df54-audited-vendor";
function object(value: unknown, label: string): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new Error(`Hudi ${label} must be an object`);
  }
  return value as Record<string, unknown>;
}
function exact(raw: Record<string, unknown>, keys: readonly string[],
               label: string) {
  const expected = new Set(keys);
  if (Object.keys(raw).length !== expected.size ||
      Object.keys(raw).some((key) => !expected.has(key))) {
    throw new Error(`Hudi ${label} has unknown or missing field`);
  }
}
function text(value: unknown, label: string): string {
  if (typeof value !== "string" || !value.length)
    throw new Error(`Hudi ${label} must be non-empty text`);
  return value;
}
function plain(value: unknown, label: string): string {
  if (typeof value !== "string")
    throw new Error(`Hudi ${label} must be text`);
  return value;
}
const optional = (value: unknown, label: string) =>
    value === null ? null : text(value, label);
function decimal(value: unknown, label: string): string {
  const result = text(value, label);
  if (!/^(0|[1-9][0-9]*)$/.test(result))
    throw new Error(`Hudi ${label} must be canonical decimal`);
  return result;
}
function sha(value: unknown, label: string): string {
  const result = text(value, label);
  if (!/^[0-9a-f]{64}$/.test(result))
    throw new Error(`Hudi ${label} must be SHA-256`);
  return result;
}
function reference(value: unknown, label: string): string {
  const result = text(value, label);
  if (!/^hudi·[0-9a-f]{64}$/.test(result))
    throw new Error(`Hudi ${label} has invalid reference`);
  return result;
}
function boolean(value: unknown, label: string): boolean {
  if (typeof value !== "boolean")
    throw new Error(`Hudi ${label} must be boolean`);
  return value;
}
function array(value: unknown, label: string): unknown[] {
  if (!Array.isArray(value))
    throw new Error(`Hudi ${label} must be array`);
  return value;
}
const strings = (value: unknown, label: string) =>
    array(value, label).map((item) => text(item, label));
function enumValue<T extends string>(value: unknown, values: readonly T[],
                                     label: string): T {
  if (typeof value !== "string" || !values.includes(value as T))
    throw new Error(`Hudi ${label} unsupported`);
  return value as T;
}
const optionalDecimal = (value: unknown, label: string) =>
    value === null ? null : decimal(value, label);
const optionalReference = (value: unknown, label: string) =>
    value === null ? null : reference(value, label);

export function normalizeHudiArenaRoot(value: unknown): HudiArenaRoot {
  const raw = object(value, "root");
  exact(raw,
        [
          "arenaId", "boundInstant", "fingerprints", "tableContract",
          "operations", "capabilities", "providerInventory", "resourceAccount",
          "metadataSourceReadBytes", "sections", "query"
        ],
        "root");
  const bound = object(raw.boundInstant, "Bound Instant");
  exact(bound,
        [
          "requestedTime", "completionTime", "action", "tableVersion",
          "timelineLayoutVersion"
        ],
        "Bound Instant");
  const fingerprints = object(raw.fingerprints, "fingerprints");
  exact(fingerprints,
        [ "propertiesSha256", "timelineSha256", "logSha256", "closureSha256" ],
        "fingerprints");
  const contract = object(raw.tableContract, "table contract");
  exact(contract,
        [
          "tableName", "databaseName", "tableType", "tableVersion",
          "timelineLayoutVersion", "baseFileFormat", "recordKeys",
          "partitionFields", "precombineField", "recordMergeMode",
          "keyGenerator", "createSchemaSha256"
        ],
        "table contract");
  const operationKeys = [
    "commits", "deltaCommits", "replaceCommits", "rollbacks", "cleans",
    "compactions", "logCompactions", "clusterings", "rollbackCommandBlocks",
    "compactedSourceReferences"
  ] as const;
  const operations = object(raw.operations, "operations");
  exact(operations, operationKeys, "operations");
  const inventory = object(raw.providerInventory, "provider inventory");
  exact(inventory, [ "closureSha256", "entries" ], "provider inventory");
  const resource = object(raw.resourceAccount, "resource account");
  exact(resource, [ "numeric", "agrees", "values", "vectorSha256" ],
        "resource account");
  const axes = [
    "retainedBytes", "retainedStringBytes", "collectionAllocationBytes",
    "rawValueBytes", "witnessedSubjects", "providerPaths", "opaqueHandles",
    "timelineOccurrences", "fileSlices", "logBlocks", "activeBaseFiles"
  ] as const;
  const numeric = object(resource.numeric, "numeric vector");
  exact(numeric, axes, "numeric vector");
  const queryRaw = object(raw.query, "query");
  const query =
      queryRaw.status === "available"
          ? (() => {
              exact(queryRaw,
                    [
                      "status", "providerRevision", "workspaceDatafusion",
                      "tableType", "readerVersion", "exactInstant",
                      "morExecution"
                    ],
                    "available query");
              const tableType =
                  enumValue(queryRaw.tableType,
                            [ "COPY_ON_WRITE", "MERGE_ON_READ" ] as const,
                            "query table type");
              const morExecution =
                  boolean(queryRaw.morExecution, "MOR execution");
              if (queryRaw.providerRevision !== PROVIDER_REVISION ||
                  queryRaw.workspaceDatafusion !== "54.1.0" ||
                  queryRaw.readerVersion !== "2" ||
                  queryRaw.exactInstant !== true ||
                  morExecution !== (tableType === "MERGE_ON_READ"))
                throw new Error(
                    "Hudi available query contract is inconsistent");
              return {
                status : "available" as const,
                providerRevision : PROVIDER_REVISION,
                workspaceDatafusion : "54.1.0",
                tableType,
                readerVersion : "2",
                exactInstant : true as const,
                morExecution
              };
            })()
          : (() => {
              exact(queryRaw, [ "status", "code", "reason" ], "disabled query");
              if (queryRaw.status !== "disabled")
                throw new Error("Hudi query status unsupported");
              return {
                status : "disabled" as const,
                code : text(queryRaw.code, "query code"),
                reason : text(queryRaw.reason, "query reason")
              };
            })();
  const result: HudiArenaRoot = {
    arenaId : sha(raw.arenaId, "arena ID"),
    boundInstant : {
      requestedTime : text(bound.requestedTime, "requested time"),
      completionTime : optional(bound.completionTime, "completion time"),
      action : text(bound.action, "action"),
      tableVersion : text(bound.tableVersion, "table version"),
      timelineLayoutVersion :
          text(bound.timelineLayoutVersion, "layout version")
    },
    fingerprints : {
      propertiesSha256 : sha(fingerprints.propertiesSha256, "properties"),
      timelineSha256 : sha(fingerprints.timelineSha256, "timeline"),
      logSha256 : sha(fingerprints.logSha256, "log"),
      closureSha256 : sha(fingerprints.closureSha256, "closure")
    },
    tableContract : {
      tableName : text(contract.tableName, "table name"),
      databaseName : optional(contract.databaseName, "database"),
      tableType : enumValue(contract.tableType, [ "COPY_ON_WRITE", "MERGE_ON_READ" ] as const, "table type"),
      tableVersion : text(contract.tableVersion, "table version"),
      timelineLayoutVersion :
          text(contract.timelineLayoutVersion, "layout version"),
      baseFileFormat : text(contract.baseFileFormat, "base format"),
      recordKeys : strings(contract.recordKeys, "record key"),
      partitionFields : strings(contract.partitionFields, "partition field"),
      precombineField : optional(contract.precombineField, "precombine"),
      recordMergeMode : optional(contract.recordMergeMode, "merge mode"),
      keyGenerator : optional(contract.keyGenerator, "key generator"),
      createSchemaSha256 : contract.createSchemaSha256 === null
                               ? null
                               : sha(contract.createSchemaSha256, "schema")
    },
    operations : Object.fromEntries(
        operationKeys.map((key) => [key, decimal(operations[key], key)])),
    capabilities : array(raw.capabilities, "capabilities").map((item) => {
      const capability = object(item, "capability");
      exact(capability, [ "family", "disposition", "reason" ], "capability");
      return {
        family : text(capability.family, "family"),
        disposition : enumValue(
            capability.disposition,
            [ "supported", "conditional", "unsupported", "notApplicable" ] as
                const,
            "disposition"),
        reason : text(capability.reason, "reason")
      };
    }),
    providerInventory : {
      closureSha256 : sha(inventory.closureSha256, "inventory closure"),
      entries : array(inventory.entries, "inventory entries").map((item) => {
        const entry = object(item, "inventory entry");
        exact(entry, [ "relativePath", "bytes", "revision" ],
              "inventory entry");
        return {
          relativePath : text(entry.relativePath, "path"),
          bytes : decimal(entry.bytes, "bytes"),
          revision : text(entry.revision, "revision")
        };
      })
    },
    resourceAccount : {
      numeric : Object.fromEntries(axes.map((axis) => {
        const observation = numeric[axis];
        if (!Number.isSafeInteger(observation) || Number(observation) < 0)
          throw new Error(`Hudi numeric ${axis} invalid`);
        return [ axis, observation ];
      })) as HudiArenaRoot["resourceAccount"]["numeric"],
      agrees : boolean(resource.agrees, "resource agreement"),
      values : Object.fromEntries(
          Object.entries(object(resource.values, "resource values"))
              .map(([ key, item ]) => [key, text(item, "resource value")])),
      vectorSha256 : sha(resource.vectorSha256, "resource vector")
    },
    metadataSourceReadBytes :
        decimal(raw.metadataSourceReadBytes, "metadata source bytes"),
    sections : array(raw.sections, "sections").map((item) => {
      const section = object(item, "section");
      exact(section, [ "kind", "count" ], "section");
      return {
        kind : enumValue(section.kind, PAGE_KINDS, "page kind"),
        count : decimal(section.count, "count")
      };
    }),
    query,
  };
  if (result.boundInstant.tableVersion !== result.tableContract.tableVersion || result.boundInstant.timelineLayoutVersion !== result.tableContract.timelineLayoutVersion) throw new Error("Hudi Bound Instant and table contract versions disagree");
  if (result.query.status === "available" && result.query.tableType !== result.tableContract.tableType) throw new Error("Hudi Query and table contract types disagree");
  if (result.providerInventory.closureSha256 !== result.fingerprints.closureSha256) throw new Error("Hudi provider inventory and retained closure disagree");
  if (!result.resourceAccount.agrees) throw new Error("Hudi retained resource account does not agree");
  if (result.sections.length !== PAGE_KINDS.length || new Set(result.sections.map((section) => section.kind)).size !== PAGE_KINDS.length || PAGE_KINDS.some((kind) => !result.sections.some((section) => section.kind === kind))) throw new Error("Hudi sections must contain every page kind exactly once");
  return result;
}

export function validateHudiPageRequest(request: HudiPageRequest) {
  if (!PAGE_KINDS.includes(request.kind) || request.parentRef !== null ||
      !Number.isSafeInteger(request.offset) || request.offset < 0 ||
      !Number.isSafeInteger(request.limit) || request.limit < 1 ||
      request.limit > 500)
    throw new Error("Hudi page request invalid");
}
function decodeItem(value: unknown, expected: HudiPageKind): HudiPageItem {
  const raw = object(value, "page item");
  const kind = text(raw.kind, "item kind");
  const pageByItem: Record<string, HudiPageKind> = {
    timelineOccurrence : "timelineOccurrences",
    instantMetadata : "instantMetadata",
    partition : "partitions",
    fileGroup : "fileGroups",
    fileSlice : "fileSlices",
    artifact : "artifacts",
    logBlock : "logBlocks",
    activeBaseFile : "activeBaseFiles",
    rawValue : "rawValues"
  };
  if (pageByItem[kind] !== expected)
    throw new Error("Hudi item kind does not match page");
  switch (kind) {
  case "timelineOccurrence":
    exact(raw,
          [
            "kind", "nodeRef", "relativePath", "requestedTime",
            "completionTime", "action", "state", "source", "bytes", "sha256"
          ],
          kind);
    return {
      kind,
      nodeRef : reference(raw.nodeRef, "node"),
      relativePath : text(raw.relativePath, "path"),
      requestedTime : text(raw.requestedTime, "requested time"),
      completionTime : optional(raw.completionTime, "completion"),
      action : text(raw.action, "action"),
      state :
          enumValue(raw.state,
                    [ "requested", "inflight", "completed" ] as const, "state"),
      source :
          enumValue(raw.source, [ "active", "history" ] as const, "source"),
      bytes : decimal(raw.bytes, "bytes"),
      sha256 : sha(raw.sha256, "digest")
    };
  case "instantMetadata":
    exact(raw,
          [
            "kind", "occurrenceRef", "operationType", "totalRecordsWritten",
            "totalRecordsDeleted", "partitionWriteStatGroups", "rawValueRef"
          ],
          kind);
    return {
      kind,
      occurrenceRef : reference(raw.occurrenceRef, "occurrence"),
      operationType : optional(raw.operationType, "operation"),
      totalRecordsWritten : optionalDecimal(raw.totalRecordsWritten, "written"),
      totalRecordsDeleted : optionalDecimal(raw.totalRecordsDeleted, "deleted"),
      partitionWriteStatGroups :
          decimal(raw.partitionWriteStatGroups, "groups"),
      rawValueRef : optionalReference(raw.rawValueRef, "raw")
    };
  case "partition":
    exact(raw, [ "kind", "nodeRef", "path", "fileGroupCount" ], kind);
    return {
      kind,
      nodeRef : reference(raw.nodeRef, "node"),
      path : plain(raw.path, "path"),
      fileGroupCount : decimal(raw.fileGroupCount, "groups")
    };
  case "fileGroup":
    exact(raw,
          [ "kind", "nodeRef", "partitionPath", "fileId", "activeSliceRef" ],
          kind);
    return {
      kind,
      nodeRef : reference(raw.nodeRef, "node"),
      partitionPath : plain(raw.partitionPath, "partition"),
      fileId : text(raw.fileId, "file ID"),
      activeSliceRef : reference(raw.activeSliceRef, "slice")
    };
  case "fileSlice":
    exact(raw,
          [
            "kind", "nodeRef", "partitionPath", "fileId", "creationInstant",
            "baseArtifactRef", "logArtifactRefs"
          ],
          kind);
    return {
      kind,
      nodeRef : reference(raw.nodeRef, "node"),
      partitionPath : plain(raw.partitionPath, "partition"),
      fileId : text(raw.fileId, "file ID"),
      creationInstant : text(raw.creationInstant, "instant"),
      baseArtifactRef : optionalReference(raw.baseArtifactRef, "base artifact"),
      logArtifactRefs : array(raw.logArtifactRefs, "log refs")
                            .map((item) => reference(item, "log artifact"))
    };
  case "artifact":
    exact(raw,
          [
            "kind", "nodeRef", "artifactKind", "relativePath", "fileId",
            "extension", "bytes", "revision"
          ],
          kind);
    return {
      kind,
      nodeRef : reference(raw.nodeRef, "node"),
      artifactKind :
          enumValue(raw.artifactKind, [ "baseFile", "logFile" ] as const,
                    "artifact kind"),
      relativePath : text(raw.relativePath, "path"),
      fileId : text(raw.fileId, "file ID"),
      extension : text(raw.extension, "extension"),
      bytes : decimal(raw.bytes, "bytes"),
      revision : text(raw.revision, "revision")
    };
  case "logBlock":
    exact(raw,
          [
            "kind", "nodeRef", "logArtifactRef", "ordinal", "fileFormatVersion",
            "blockType", "instantTime", "targetInstantTime",
            "compactedBlockTimes", "blockIdentifier", "isPartial",
            "contentBytes", "headerEntries", "footerEntries"
          ],
          kind);
    return {
      kind,
      nodeRef : reference(raw.nodeRef, "node"),
      logArtifactRef : reference(raw.logArtifactRef, "artifact"),
      ordinal : decimal(raw.ordinal, "ordinal"),
      fileFormatVersion : text(raw.fileFormatVersion, "format version"),
      blockType : text(raw.blockType, "block type"),
      instantTime : optional(raw.instantTime, "instant"),
      targetInstantTime : optional(raw.targetInstantTime, "target instant"),
      compactedBlockTimes : strings(raw.compactedBlockTimes, "compacted time"),
      blockIdentifier : optional(raw.blockIdentifier, "identifier"),
      isPartial : optional(raw.isPartial, "partial"),
      contentBytes : decimal(raw.contentBytes, "content bytes"),
      headerEntries : decimal(raw.headerEntries, "headers"),
      footerEntries : decimal(raw.footerEntries, "footers")
    };
  case "activeBaseFile":
    exact(
        raw,
        [ "kind", "fileRef", "artifactRef", "relativePath", "bytes", "format" ],
        kind);
    return {
      kind,
      fileRef : reference(raw.fileRef, "file"),
      artifactRef : reference(raw.artifactRef, "artifact"),
      relativePath : text(raw.relativePath, "path"),
      bytes : decimal(raw.bytes, "bytes"),
      format : enumValue(raw.format, [ "parquet" ] as const, "format")
    };
  case "rawValue":
    exact(raw,
          [
            "kind", "valueRef", "label", "utf8Prefix", "retainedBytes",
            "sourceBytes", "truncated", "sha256"
          ],
          kind);
    return {
      kind,
      valueRef : reference(raw.valueRef, "value"),
      label : text(raw.label, "label"),
      utf8Prefix : plain(raw.utf8Prefix, "prefix"),
      retainedBytes : decimal(raw.retainedBytes, "retained bytes"),
      sourceBytes : decimal(raw.sourceBytes, "source bytes"),
      truncated : boolean(raw.truncated, "truncated"),
      sha256 : sha(raw.sha256, "digest")
    };
  default:
    throw new Error("Hudi item kind unsupported");
  }
}
export function normalizeHudiPage(value: unknown,
                                  request: HudiPageRequest): HudiAccountPage {
  validateHudiPageRequest(request);
  const raw = object(value, "page");
  exact(raw, [ "kind", "parentRef", "offset", "nextOffset", "total", "items" ],
        "page");
  if (raw.kind !== request.kind || raw.parentRef !== null ||
      raw.offset !== String(request.offset))
    throw new Error("Hudi page request mismatch");
  const offset = decimal(raw.offset, "offset");
  const nextOffset = raw.nextOffset === null ? null : decimal(raw.nextOffset, "next offset");
  const total = decimal(raw.total, "total");
  const items = array(raw.items, "items").map((item) => decodeItem(item, request.kind));
  const end = BigInt(offset) + BigInt(items.length);
  if (items.length > request.limit || BigInt(offset) > BigInt(total) || end > BigInt(total) || (nextOffset === null ? end !== BigInt(total) : BigInt(nextOffset) !== end || BigInt(nextOffset) >= BigInt(total))) throw new Error("Hudi page returned impossible bounds");
  return {
    kind : request.kind,
    parentRef : null,
    offset,
    nextOffset,
    total,
    items,
  };
}
export function validateHudiRawRequest(request: HudiRawRequest) {
  reference(request.valueRef, "value");
  if (!Number.isSafeInteger(request.offset) || request.offset < 0 ||
      !Number.isSafeInteger(request.length) || request.length < 1 ||
      request.length > 65_536)
    throw new Error("Hudi raw request invalid");
}
export function normalizeHudiRaw(value: unknown,
                                 request: HudiRawRequest): HudiRawWindow {
  validateHudiRawRequest(request);
  const raw = object(value, "raw window");
  exact(raw,
        [
          "valueRef", "label", "offset", "returnedBytes", "retainedBytes",
          "sourceBytes", "nextOffset", "truncated", "utf8", "sha256"
        ],
        "raw window");
  if (raw.valueRef !== request.valueRef) throw new Error("Hudi raw request mismatch");
  const offset = decimal(raw.offset, "offset");
  const returnedBytes = decimal(raw.returnedBytes, "returned bytes");
  const retainedBytes = decimal(raw.retainedBytes, "retained bytes");
  const sourceBytes = decimal(raw.sourceBytes, "source bytes");
  const nextOffset = raw.nextOffset === null ? null : decimal(raw.nextOffset, "next offset");
  const truncated = boolean(raw.truncated, "truncated");
  const expectedOffset = BigInt(request.offset) > BigInt(retainedBytes) ? retainedBytes : String(request.offset);
  const end = BigInt(offset) + BigInt(returnedBytes);
  if (offset !== expectedOffset || BigInt(returnedBytes) > BigInt(request.length) || end > BigInt(retainedBytes) || BigInt(retainedBytes) > BigInt(sourceBytes) || truncated !== (BigInt(retainedBytes) < BigInt(sourceBytes)) || (nextOffset === null ? end !== BigInt(retainedBytes) : BigInt(nextOffset) !== end || BigInt(nextOffset) >= BigInt(retainedBytes))) throw new Error("Hudi raw window returned impossible bounds");
  return {
    valueRef : reference(raw.valueRef, "value"),
    label : text(raw.label, "label"),
    offset,
    returnedBytes,
    retainedBytes,
    sourceBytes,
    nextOffset,
    truncated,
    utf8 : plain(raw.utf8, "utf8"),
    sha256 : sha(raw.sha256, "digest")
  };
}
