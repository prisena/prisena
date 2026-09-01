import type {
  HudiPageKind,
  HudiPageRequest,
  HudiRawRequest,
  HudiTableOverview,
} from "../types";
import { normalizeOverview } from "./decode";
import {
  normalizeHudiArenaRoot,
  normalizeHudiPage,
  normalizeHudiRaw,
} from "./hudiDecode";

const A = "a".repeat(64), B = "b".repeat(64), REF = `hudi·${"c".repeat(64)}`;
export const mockHudiFileRef = REF;
export const browserHudiOwnsFileReference = (value: string) => value === REF;

/** The member this reference names, for a stand-in tab that says so. */
export function browserHudiMemberIdentity(
  fileRef: string,
): { relativePath: string; format: string } | null {
  return fileRef === REF
    ? { relativePath: "region=west/base.parquet", format: "parquet" }
    : null;
}
export function mockHudiRootWire() {
  const counts = Object.fromEntries([
    "timelineOccurrences", "instantMetadata", "partitions", "fileGroups",
    "fileSlices", "artifacts", "logBlocks", "activeBaseFiles", "rawValues"
  ].map((kind) => [kind, "1"]));
  return {
    arenaId : A,
    boundInstant : {
      requestedTime : "20260830010101",
      completionTime : "20260830010202",
      action : "commit",
      tableVersion : "6",
      timelineLayoutVersion : "1"
    },
    fingerprints : {
      propertiesSha256 : A,
      timelineSha256 : B,
      logSha256 : A,
      closureSha256 : B
    },
    tableContract : {
      tableName : "orders_hudi",
      databaseName : "default",
      tableType : "COPY_ON_WRITE",
      tableVersion : "6",
      timelineLayoutVersion : "1",
      baseFileFormat : "PARQUET",
      recordKeys : [ "id" ],
      partitionFields : [ "region" ],
      precombineField : "ts",
      recordMergeMode : null,
      keyGenerator : "SIMPLE",
      createSchemaSha256 : A
    },
    operations : {
      commits : "1",
      deltaCommits : "0",
      replaceCommits : "0",
      rollbacks : "0",
      cleans : "0",
      compactions : "0",
      logCompactions : "0",
      clusterings : "0",
      rollbackCommandBlocks : "0",
      compactedSourceReferences : "0"
    },
    capabilities : [ {
      family : "query",
      disposition : "supported",
      reason : "Exact COW Instant provider is admitted."
    } ],
    providerInventory : {
      closureSha256 : B,
      entries : [ {
        relativePath : "region=west/base.parquet",
        bytes : "1024",
        revision : "stamp:1024:1720000000000000000"
      } ]
    },
    resourceAccount : {
      numeric : {
        retainedBytes : 4096,
        retainedStringBytes : 512,
        collectionAllocationBytes : 1024,
        rawValueBytes : 64,
        witnessedSubjects : 9,
        providerPaths : 1,
        opaqueHandles : 9,
        timelineOccurrences : 1,
        fileSlices : 1,
        logBlocks : 1,
        activeBaseFiles : 1
      },
      agrees : true,
      values : {arena : "4096"},
      vectorSha256 : A
    },
    metadataSourceReadBytes : "2048",
    sections : Object.entries(counts).map(([ kind, count ]) => ({kind, count})),
    query : {
      status : "available",
      providerRevision : "apache-hudi-rs-pr698-c3e4009-df54-audited-vendor",
      workspaceDatafusion : "54.1.0",
      tableType : "COPY_ON_WRITE",
      readerVersion : "2",
      exactInstant : true,
      morExecution : false
    },
  };
}
export function mockHudiOverviewWire(sessionId = "mock-hudi-session") {
  return {
    targetKind : "hudiTable",
    sessionId,
    sourceName : "orders_hudi",
    sourcePath : "/Users/you/Data/warehouse/analytics.db/orders_hudi",
    sourceRevision : "hudi·20260830010101·bbbbbbbbbbbb",
    fileSize : 4096,
    modifiedAt : "2026-08-30T01:02:02Z",
    warnings : [ "Browser Mock: illustrative Hudi evidence only." ],
    sourceAccess : {kind : "local"},
    ...mockHudiRootWire()
  };
}
export function mockHudiOverview(): HudiTableOverview {
  const overview = normalizeOverview(mockHudiOverviewWire());
  if (overview?.targetKind !== "hudiTable")
    throw new Error("Hudi fixture decode");
  return overview;
}
export function mockHudiMorOverview(): HudiTableOverview {
  const wire = mockHudiOverviewWire("mock-hudi-mor-session");
  const overview = normalizeOverview({
    ...wire,
    sourceName : "orders_hudi_mor",
    tableContract : {...wire.tableContract, tableType : "MERGE_ON_READ"},
    query : {...wire.query, tableType : "MERGE_ON_READ", morExecution : true},
  });
  if (overview?.targetKind !== "hudiTable")
    throw new Error("Hudi MOR fixture decode");
  return overview;
}
export function mockHudiDisabledOverview(): HudiTableOverview {
  const wire = mockHudiOverviewWire("mock-hudi-v8-disabled-session");
  const overview = normalizeOverview({
    ...wire,
    sourceName : "orders_hudi_v8_terminal",
    tableContract : {
      ...wire.tableContract,
      tableType : "MERGE_ON_READ",
      tableVersion : "8"
    },
    query : {
      status : "disabled",
      code : "hudiMorV8Unsupported",
      reason : "Hudi MOR table version 8 is a typed terminal."
    },
  });
  if (overview?.targetKind !== "hudiTable")
    throw new Error("Hudi disabled fixture decode");
  return overview;
}
const ITEMS: Record<HudiPageKind, unknown[]> = {
  timelineOccurrences : [ {
    kind : "timelineOccurrence",
    nodeRef : REF,
    relativePath : ".hoodie/20260830010101.commit",
    requestedTime : "20260830010101",
    completionTime : "20260830010202",
    action : "commit",
    state : "completed",
    source : "active",
    bytes : "256",
    sha256 : A
  } ],
  instantMetadata : [ {
    kind : "instantMetadata",
    occurrenceRef : REF,
    operationType : "UPSERT",
    totalRecordsWritten : "3",
    totalRecordsDeleted : "0",
    partitionWriteStatGroups : "1",
    rawValueRef : REF
  } ],
  partitions : [ {
    kind : "partition",
    nodeRef : REF,
    path : "region=west",
    fileGroupCount : "1"
  } ],
  fileGroups : [ {
    kind : "fileGroup",
    nodeRef : REF,
    partitionPath : "region=west",
    fileId : "file-1",
    activeSliceRef : REF
  } ],
  fileSlices : [ {
    kind : "fileSlice",
    nodeRef : REF,
    partitionPath : "region=west",
    fileId : "file-1",
    creationInstant : "20260830010101",
    baseArtifactRef : REF,
    logArtifactRefs : []
  } ],
  artifacts : [ {
    kind : "artifact",
    nodeRef : REF,
    artifactKind : "baseFile",
    relativePath : "region=west/base.parquet",
    fileId : "file-1",
    extension : "parquet",
    bytes : "1024",
    revision : "version:stamp:1024:1720000000000000000"
  } ],
  logBlocks : [ {
    kind : "logBlock",
    nodeRef : REF,
    logArtifactRef : REF,
    ordinal : "0",
    fileFormatVersion : "1",
    blockType : "avroData",
    instantTime : "20260830010101",
    targetInstantTime : null,
    compactedBlockTimes : [],
    blockIdentifier : null,
    isPartial : null,
    contentBytes : "64",
    headerEntries : "2",
    footerEntries : "0"
  } ],
  activeBaseFiles : [ {
    kind : "activeBaseFile",
    fileRef : REF,
    artifactRef : REF,
    relativePath : "region=west/base.parquet",
    bytes : "1024",
    format : "parquet"
  } ],
  rawValues : [ {
    kind : "rawValue",
    valueRef : REF,
    label : "commit metadata",
    utf8Prefix : "{\"operationType\":\"UPSERT\"}",
    retainedBytes : "26",
    sourceBytes : "26",
    truncated : false,
    sha256 : A
  } ],
};
export function mockHudiPageWire(request: HudiPageRequest) {
  const all = ITEMS[request.kind], start = Math.min(request.offset, all.length),
        items = all.slice(start, start + request.limit);
  return {
    kind : request.kind,
    parentRef : null,
    offset : String(start),
    nextOffset :
        start + items.length < all.length ? String(start + items.length) : null,
    total : String(all.length),
    items
  };
}
export const mockHudiPage = (request: HudiPageRequest) =>
    normalizeHudiPage(mockHudiPageWire(request), request);
export function mockHudiRawWire(request: HudiRawRequest) {
  const source = "{\"operationType\":\"UPSERT\"}";
  const offset = Math.min(request.offset, source.length);
  const utf8 = source.slice(offset, offset + request.length);
  const end = offset + utf8.length;
  return {
    valueRef : request.valueRef,
    label : "commit metadata",
    offset : String(offset),
    returnedBytes : String(utf8.length),
    retainedBytes : String(source.length),
    sourceBytes : String(source.length),
    nextOffset : end < source.length ? String(end) : null,
    truncated : false,
    utf8,
    sha256 : A
  };
}
export const mockHudiRaw = (request: HudiRawRequest) =>
    normalizeHudiRaw(mockHudiRawWire(request), request);
export const mockHudiRoot = () => normalizeHudiArenaRoot(mockHudiRootWire());
