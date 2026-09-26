import type { ManagedBuildFormatId } from "./buildSelection";
import type { GeneratorController } from "./generator/useGenerator";
import type { NativeWorkspaceTabDrag } from "./workbench/nativeWorkspaceTabDrag";

export type SectionKey =
  | "overview"
  | "schema"
  | "row-groups"
  | "columns"
  | "stripes"
  | "snapshot"
  | "manifests"
  | "query"
  | "plan"
  | "results"
  | "arrow";

export type InspectorErrorCategory =
  | "workspaceDiscovery"
  | "sourceOpen"
  | "metadata"
  | "preview"
  | "query"
  | "sessionLifecycle";

/**
 * The Data Type family a Format Adapter reports beside a rendered type label.
 *
 * These seven are the source identities the Semantic Mark Registry binds under
 * `storage.data-type` (`design/icon-system/bindings/storage.json`), and they
 * arrive from the Adapter as a typed fact: the Parquet, ORC, Avro and Paimon
 * crates classify their own type enums, and every preview classifies its Arrow
 * type. Nothing on this side reads a label to decide; a family the payload does
 * not state decodes as `other`, which is a real mark rather than a guess.
 */
export type DataTypeFamily =
  | "number"
  | "text"
  | "temporal"
  | "boolean"
  | "nested"
  | "binary"
  | "other";

export interface SchemaField {
  id: string;
  name: string;
  logicalType: string;
  logicalTypeFamily: DataTypeFamily;
  physicalType: string;
  physicalTypeFamily: DataTypeFamily;
  repetition: "REQUIRED" | "OPTIONAL" | "REPEATED";
  fieldId?: number;
  children?: SchemaField[];
}

/**
 * Which kind of Inspection Target a Session resolved. Every payload that can
 * describe more than one kind carries it, and consumers switch on it. Never
 * infer a target's kind from which fields happen to be present.
 */
export type TargetKind =
  | "parquetFile"
  | "orcFile"
  | "avroFile"
  | "csvFile"
  | "paimonTable"
  | "icebergTable"
  | "deltaTable"
  | "hudiTable";

export type RemoteGuardStrength = "versionQualified" | "etagConditioned";

export type SourceAccess =
  | { kind: "local" }
  | {
      kind: "remote";
      connectionId: string;
      connectionName: string;
      connectionRevision: string;
      transport: "httpsSystemTrust" | "httpCleartext";
      guardStrength: RemoteGuardStrength;
      revisionFingerprint: string;
      httpWarning: boolean;
      targetRevisionId: string;
    };

export type RemoteReadOperation =
  | "parquetOpen"
  | "fileOpen"
  | "paimonOpen"
  | "deltaOpen"
  | "icebergOpen"
  | "hudiOpen"
  | "liveRead"
  | "query"
  | "mountedRootCheck"
  | "bucketDiscovery"
  | "bucketRegionResolution";

export type RemoteReadLimitingAxis =
  | "operationDeadline"
  | "logicalRequests"
  | "httpAttempts"
  | "admittedSourceBytes"
  | "wireBodyBytes"
  | "uniqueObjects"
  | "listPages"
  | "listItems"
  | "concurrency"
  | "rangeBytes";

/** Bounded operation evidence, never a request log or raw provider payload. */
export interface RemoteReadSummary {
  policyVersion: number;
  operation: RemoteReadOperation;
  outcome: "succeeded" | "failed";
  logicalRequests: number;
  httpAttempts: number;
  retries: number;
  throttlingRetries: number;
  admittedSourceBytes: number;
  wireBodyBytes: number;
  coalescingOverreadBytes: number;
  discardedLateBodyBytes: number;
  listPages: number;
  listItems: number;
  uniqueObjects: number;
  cacheHitRequests: number;
  cacheHitBytes: number;
  cacheMissRequests: number;
  cacheJoins: number;
  cacheInsertions: number;
  cacheEvictions: number;
  cacheBypasses: number;
  limitingAxis?: RemoteReadLimitingAxis;
  byteLimited: boolean;
  warnings: string[];
  omittedWarningCount: number;
}

export type RemoteSessionOperation =
  | "open"
  | "preview"
  | "pageDetail"
  | "query"
  | "separateTarget";

export type RemoteAvailabilityEffect =
  | "none"
  | "fileReferenceUnavailable"
  | "queryUnavailable"
  | "sessionLiveReadsUnavailable";

export type RemoteNextAction =
  | "retrySameRevision"
  | "openLatestRevision"
  | "reopenFromCurrentRoot"
  | "none";

export type RemoteOperationErrorCode =
  | "invalidScope"
  | "credentialUnavailable"
  | "credentialExpired"
  | "revoked"
  | "permissionDenied"
  | "endpointUnavailable"
  | "timeout"
  | "throttled"
  | "remoteRequestBudgetExceeded"
  | "remoteByteBudgetExceeded"
  | "remoteObjectBudgetExceeded"
  | "revisionGuardUnavailable"
  | "revisionGuardUnsupported"
  | "objectChanged"
  | "objectMissing"
  | "objectVersionUnavailable"
  | "snapshotExpired"
  | "queryInputUnavailable"
  | "notInValidatedClosure"
  | "rangeUnsupported"
  | "readOnlyViolation"
  | "transportPolicyRejected"
  | "protocolViolation"
  | "canceled"
  | "formatFailure"
  | "admissionFailed"
  | "queryFailed";

export interface RemoteOperationErrorEnvelope {
  code: RemoteOperationErrorCode;
  operation: RemoteSessionOperation;
  scope: string;
  availabilityEffect: RemoteAvailabilityEffect;
  nextAction: RemoteNextAction;
  remoteReadSummary?: RemoteReadSummary;
  safeMessage: string;
}

/**
 * Safe correlation from a Session Presentation Record to its Worker entry and
 * exact epoch (ADR-0145). It is not the Host Session Handle, selects no
 * dispatch target and only lets the frontend mark the Session lost when that
 * epoch ends.
 */
export interface WorkerPresentationBinding {
  workerGroupId: string;
  entryReference: string;
  epochReference: string;
}

/**
 * Whether a Worker resource report is from the live matching epoch, the final
 * retained observation after loss, or was never delivered. Missing data never
 * becomes zero.
 */
export type SessionResourceReportState = "current" | "lastReported" | "notReported";

export type SessionPresentationState =
  | { state: "live" }
  | {
      state: "lost";
      entryReference: string;
      epochReference: string;
      /** The directory revision that proved the epoch ended. */
      directoryRevision: string;
    };

/** What every Inspection Target can say about itself, whatever its kind. */
export interface InspectionTargetIdentity {
  sessionId: string;
  sourceName: string;
  sourcePath: string;
  sourceRevision: string;
  fileSize: number;
  modifiedAt: string;
  warnings: string[];
  /** Older browser fixtures may omit this; normalized native payloads never do. */
  sourceAccess?: SourceAccess;
  remoteReadSummary?: RemoteReadSummary;
  /** Every native publication carries it; only producer-less Browser Mock and test seeds omit it. */
  worker?: WorkerPresentationBinding;
}

export interface ParquetFileOverview extends InspectionTargetIdentity {
  targetKind: "parquetFile";
  openEvidence?: "full";
  parquetVersion: string;
  createdBy: string;
  rowCount: number;
  rowGroupCount: number;
  leafColumnCount: number;
  compressedBytes: number;
  uncompressedBytes: number;
  footerBytes: number;
  codecSummary: string[];
  hasColumnIndex: boolean;
  hasOffsetIndex: boolean;
  hasBloomFilter: boolean;
  schema: SchemaField[];
}

export interface ParquetMinimumOverview extends InspectionTargetIdentity {
  targetKind: "parquetFile";
  openEvidence: "minimum";
}


/**
 * What an ORC decoder read from one file, with no Target identity attached.
 *
 * A data file inside a Paimon table is not an Inspection Target — it has no
 * session, no revision, and no path of its own — but the decoder's reading of
 * it is the same reading either way. Splitting the two lets one set of cards
 * serve both, and stops a nested file having to borrow a Target's identity in
 * order to be shown at all.
 *
 * Byte size is deliberately absent. It is a stat of the file rather than
 * anything the postscript records, so it belongs to whoever holds the file —
 * the Target above, or the Revision's Manifest.
 */
export interface OrcFileEvidence {
  rowCount: number;
  compression: string;
  compressionBlockSize: number;
  typeCount: number;
  stripeCount: number;
  streamCount: number;
  rowIndexStreams: number;
  bloomStreams: number;
  statisticRecords: number;
  rowIndexCoverageRecords: number;
  bloomCoverageRecords: number;
  normalizedRecords: number;
  userMetadataEntries: number;
  ownedStringBytes: number;
  formatVersion: number[];
}

export interface OrcFileOverview extends InspectionTargetIdentity, OrcFileEvidence {
  targetKind: "orcFile";
}

/** The Avro half of `OrcFileEvidence`, on the same terms. */
export interface AvroFileEvidence {
  headerBytes: number;
  codec: string;
  metadataEntryCount: number;
  schemaNodeCount: number;
  blockCount: number;
  objectCount: number;
  ownedStringBytes: number;
}

export interface AvroFileOverview extends InspectionTargetIdentity, AvroFileEvidence {
  targetKind: "avroFile";
}

export interface AvroHeaderEvidence {
  writerSchemaJson: string;
}

export interface AvroSchemaNode {
  pointer: string;
  kind: string;
  typeFamily: DataTypeFamily;
  name?: string;
}

export interface AvroBlock {
  blockReference: string;
  ordinal: number;
  framingOffset: number;
  payloadOffset: number;
  storedBytes: number;
  objectCount: number;
  syncOffset: number;
}

export interface AvroBlockDetail {
  block: AvroBlock;
  storedSampleBase64: string;
  sampledBytes: number;
  sampleTruncated: boolean;
  remoteReadSummary?: RemoteReadSummary;
}

export interface InspectionAvroBlockDetailState {
  requestId: string;
  subjectKey: string;
  block: number;
  data: AvroBlockDetail | null;
  loading: boolean;
  error: string | null;
}

export interface CsvReadContract {
  contractId: "csv-standard-v1";
  encoding: string;
  delimiter: string;
  quote: string;
  escape: string;
  header: string;
  comments: string;
  emptyField: string;
  schema: string;
}

export interface CsvFileOverview extends InspectionTargetIdentity {
  targetKind: "csvFile";
  rowCount: number;
  columnCount: number;
  bom: "present" | "absent";
  recordEnding: "CRLF" | "LF" | "none";
  contract: CsvReadContract;
  fields: string[];
}

export interface OrcSchemaNode {
  columnId: number;
  fieldName?: string;
  kind: string;
  typeFamily: DataTypeFamily;
  children: number[];
  maximumLength?: number;
  precision?: number;
  scale?: number;
}

export interface OrcStripe {
  stripeReference: string;
  ordinal: number;
  offset: number;
  indexBytes: number;
  dataBytes: number;
  footerBytes: number;
  rows: number;
  columnCount: number;
  streamCount: number;
}

export interface OrcColumn {
  columnReference: string;
  stripeOrdinal: number;
  columnId: number;
  encoding: string;
  dictionarySize?: number;
  bloomEncoding?: number;
}

export interface OrcStream {
  streamReference: string;
  stripeOrdinal: number;
  streamOrdinal: number;
  columnId: number;
  kind: string;
  offset: number;
  length: number;
  section: "index" | "data";
  retainedEntryCount?: number;
}

export interface OrcRowIndexEntry {
  ordinal: number;
  positions: number[];
  valueCount?: number;
  hasNull?: boolean;
  bytesOnDisk?: number;
}

export interface OrcBloomEntry {
  ordinal: number;
  hashFunctions?: number;
  bitsetWords: number;
  utf8BitsetBytes: number;
}

export type OrcStorageEntryKind =
  | "uncompressedExtent"
  | "originalChunk"
  | "compressedChunk";

export interface OrcStorageEntry {
  ordinal: number;
  kind: OrcStorageEntryKind;
  streamRelativeOffset: number;
  fileOffset: number;
  headerBytes: number;
  payloadBytes: number;
  storedBytes: number;
  decodedBytes?: number;
}

export interface OrcStreamDetail {
  stream: OrcStream;
  storedSampleBase64: string;
  sampledBytes: number;
  sampleTruncated: boolean;
  storageEntries: BoundedPage<OrcStorageEntry>;
  rowIndexEntries: BoundedPage<OrcRowIndexEntry>;
  bloomEntries: BoundedPage<OrcBloomEntry>;
  warnings: string[];
  remoteReadSummary?: RemoteReadSummary;
}

export interface InspectionOrcStreamDetailState {
  requestId: string;
  subjectKey: string;
  stripe: number;
  stream: number;
  offset: number;
  limit: number;
  data: OrcStreamDetail | null;
  loading: boolean;
  error: string | null;
}

/**
 * A bounded window over a sequence: where it starts, how wide it is, how long
 * the sequence is, and the items actually in hand. Nothing about it is any one
 * format's — ORC, Avro, and Paimon all page the same way — so the name says
 * what the shape is rather than which reader happened to introduce it.
 */
export interface BoundedPage<T> {
  offset: number;
  limit: number;
  total: number;
  items: T[];
}

export interface PaimonField {
  id: number;
  name: string;
  dataType: string;
  typeFamily: DataTypeFamily;
  nullable: boolean;
  description?: string;
  primaryKey: boolean;
  partitionKey: boolean;
}

export interface PaimonOption {
  key: string;
  value: string;
}

/** One path the validated walk refused to follow, shown verbatim as evidence. */
export interface ContainmentRejection {
  scope: string;
  origin: string;
  rejectedPath: string;
  reason: string;
}

export interface ContainmentReport {
  status: "clean" | "rejected" | "boundExceeded";
  validatedEntries: number;
  validatedBytes: number;
  truncatedRejections: boolean;
  rejections: ContainmentRejection[];
}

/**
 * Query availability is a property of the table, decided when it was opened.
 * It is never a failure of one query.
 */
export type QueryAvailability =
  | { status: "enabled" }
  | { status: "disabled"; reason: string };

export interface PaimonTableOverview extends InspectionTargetIdentity {
  targetKind: "paimonTable";
  branch: string;
  snapshotId?: number;
  schemaId: number;
  snapshotVersion?: number;
  commitKind?: string;
  commitUser?: string;
  commitIdentifier?: number;
  totalRecordCount?: number;
  deltaRecordCount?: number;
  changelogRecordCount?: number;
  manifestCount: number;
  manifestEntryCount: number;
  dataFileCount: number;
  primaryKeys: string[];
  partitionKeys: string[];
  fields: PaimonField[];
  options: PaimonOption[];
  /** The snapshot file's own JSON text. Authoritative raw evidence. */
  snapshotJson?: string;
  /** The schema file's own JSON text. Authoritative raw evidence. */
  schemaJson?: string;
  containment: ContainmentReport;
  query: QueryAvailability;
}

export interface IcebergTableOverview extends InspectionTargetIdentity {
  targetKind: "icebergTable";
  formatVersion: 1 | 2;
  metadataLocation: string;
  tableLocation: string;
  boundSnapshot: IcebergBoundSnapshot;
  manifestOccurrences: string;
  manifestArtifacts: string;
  manifestEntries: string;
  fileIdentities: string;
  activeDataFiles: string;
  activeDeleteFiles: string;
  query: IcebergQueryAvailability;
}

export type DeltaCapabilityStatus = "available" | "notPresent" | "unsupported";
export type DeltaLogArtifactKind = "jsonCommit" | "checkpoint" | "logCompaction" | "lastCheckpoint" | "checksum" | "other";
export type DeltaActionKind = "protocol" | "metadata" | "add" | "remove" | "addCdcFile"
  | "transaction" | "commitInfo" | "domainMetadata" | "unknown";
export type DeltaInventoryRole = "log" | "data" | "changeDataFeed" | "deletionVector";
export interface DeltaBoundVersion { version: string; logFingerprint: string; tableId: string; tableName: string | null; createdTimeMs: string | null }
export interface DeltaProtocolEvidence { minReaderVersion: string; minWriterVersion: string; readerFeatures: string[]; writerFeatures: string[]; raw: unknown }
export interface DeltaKeyValue { key: string; value: string }
export interface DeltaMetadataEvidence { description: string | null; partitionColumns: string[]; configuration: DeltaKeyValue[]; schema: unknown; raw: unknown }
export interface DeltaCapabilities { query: DeltaCapabilityStatus; deletionVectors: DeltaCapabilityStatus; columnMapping: DeltaCapabilityStatus; changeDataFeed: DeltaCapabilityStatus; catalogManaged: DeltaCapabilityStatus }
export interface DeltaActionCoverage { status: "jsonComplete" | "checkpointOccurrencesUnavailable" | "logCompactionOccurrencesUnavailable"; jsonVersions: string; checkpointArtifacts: string; reason: string | null }
export interface DeltaArenaSections { logArtifacts: string; actionOccurrences: string; activeFiles: string; tombstones: string; providerInventory: string }
export interface DeltaRetainedAudit { retainedBytes: string; logArtifacts: string; actionOccurrences: string; activeFiles: string; tombstones: string; deletionVectors: string; providerInventoryEntries: string; providerInventoryBytes: string; readOperations: string; distinctReadPaths: string; observedReadBytes: string; deniedMutations: string; deniedUnadmittedReads: string; deniedRevisionDrifts: string }
export interface DeltaArenaRoot { boundVersion: DeltaBoundVersion; protocol: DeltaProtocolEvidence; metadata: DeltaMetadataEvidence; capabilities: DeltaCapabilities; actionCoverage: DeltaActionCoverage; sections: DeltaArenaSections; audit: DeltaRetainedAudit }
export interface DeltaLogArtifact { reference: string; path: string; kind: DeltaLogArtifactKind; version: string | null; observedBytes: string; sha256: string; rawEncoding: string }
export interface DeltaRetainedRawRequest { artifactRef: string; offset: number; length: number }
export interface DeltaRetainedRawWindow { artifactReference: string; sourceEncoding: string; offset: string; length: string; totalBytes: string; dataBase64: string }
export interface DeltaActionOccurrence { reference: string; version: string; ordinal: string; kind: DeltaActionKind; path: string | null; logicalFileReference: string | null; raw: unknown }
export interface DeltaDeletionVectorEvidence { storageType: string; pathOrInlineDv: string; offset: string | null; sizeInBytes: string; cardinality: string; inventoryPath: string | null }
export interface DeltaLogicalFile { fileReference: string; path: string; declaredBytes: string; modificationTimeMs: string; numRecords: string | null; partitionValues: unknown; statistics: unknown | null; deletionVector: DeltaDeletionVectorEvidence | null }
export interface DeltaTombstone { reference: string; path: string; deletionTimestampMs: string | null; dataChange: boolean; declaredBytes: string | null }
export type DeltaProviderRevision =
  | { kind: "contentSha256"; sha256: string }
  | { kind: "localFileStamp"; modifiedNanos: string }
  | { kind: "objectMeta"; eTag: string | null; version: string | null; contentSha256: string | null };
export interface DeltaProviderInventoryEntry { reference: string; path: string; role: DeltaInventoryRole; observedBytes: string; revision: DeltaProviderRevision }
export type DeltaPageKind = "logArtifacts" | "actionOccurrences" | "activeFiles" | "tombstones" | "providerInventory";
/**
 * One bounded window of a Delta arena section.
 *
 * `cursor` is arena-minted and checksum-guarded, so the frontend can only ever
 * replay one it was handed; `offset` is a plain index into a vector the arena
 * already retained, which is what lets a Pager step backwards. A request that
 * carries both is answered by the cursor.
 */
export interface DeltaPageRequest {
  parentRef: string;
  cursor: string | null;
  offset?: number;
  limit: number;
}
export type DeltaPageItem = { kind: "logArtifact"; value: DeltaLogArtifact } | { kind: "actionOccurrence"; value: DeltaActionOccurrence } | { kind: "activeFile"; value: DeltaLogicalFile } | { kind: "tombstone"; value: DeltaTombstone } | { kind: "providerInventory"; value: DeltaProviderInventoryEntry };
export interface DeltaPage {
  kind: DeltaPageKind;
  items: DeltaPageItem[];
  /** Where the window landed, which is not the requested offset past the end. */
  offset: string;
  nextCursor: string | null;
  totalItems: string;
}
export interface DeltaTableOverview extends InspectionTargetIdentity, DeltaArenaRoot { targetKind: "deltaTable" }

export type HudiQueryAvailability =
  | { status: "available"; providerRevision: string; workspaceDatafusion: string; tableType: string; readerVersion: string; exactInstant: boolean; morExecution: boolean }
  | { status: "disabled"; code: string; reason: string };
export type HudiPageKind =
  | "timelineOccurrences" | "instantMetadata" | "partitions"
  | "fileGroups" | "fileSlices" | "artifacts" | "logBlocks"
  | "activeBaseFiles" | "rawValues";
export interface HudiBoundInstant {
  requestedTime: string;
  completionTime: string | null;
  action: string;
  tableVersion: string;
  timelineLayoutVersion: string;
}
export interface HudiFingerprints {
  propertiesSha256: string;
  timelineSha256: string;
  logSha256: string;
  closureSha256: string;
}
export interface HudiTableContract {
  tableName: string;
  databaseName: string | null;
  tableType: string;
  tableVersion: string;
  timelineLayoutVersion: string;
  baseFileFormat: string;
  recordKeys: string[];
  partitionFields: string[];
  precombineField: string | null;
  recordMergeMode: string | null;
  keyGenerator: string | null;
  createSchemaSha256: string | null;
}
export type HudiOperationEvidence = Record<string, string>;
export interface HudiCapability {
  family: string;
  disposition: "supported" | "conditional" | "unsupported" | "notApplicable";
  reason: string;
}
export interface HudiProviderInventoryEntry {
  relativePath: string;
  bytes: string;
  revision: string;
}
export interface HudiProviderInventory {
  closureSha256: string;
  entries: HudiProviderInventoryEntry[];
}
export interface HudiResourceAccount {
  numeric: Record<
    | "retainedBytes" | "retainedStringBytes" | "collectionAllocationBytes"
    | "rawValueBytes" | "witnessedSubjects" | "providerPaths"
    | "opaqueHandles" | "timelineOccurrences" | "fileSlices"
    | "logBlocks" | "activeBaseFiles",
    number
  >;
  agrees: boolean;
  values: Record<string, string>;
  vectorSha256: string;
}
export interface HudiSectionSummary { kind: HudiPageKind; count: string }
export interface HudiArenaRoot {
  arenaId: string;
  boundInstant: HudiBoundInstant;
  fingerprints: HudiFingerprints;
  tableContract: HudiTableContract;
  operations: HudiOperationEvidence;
  capabilities: HudiCapability[];
  providerInventory: HudiProviderInventory;
  resourceAccount: HudiResourceAccount;
  metadataSourceReadBytes: string;
  sections: HudiSectionSummary[];
  query: HudiQueryAvailability;
}
export interface HudiTimelineOccurrence { nodeRef: string; relativePath: string; requestedTime: string; completionTime: string | null; action: string; state: "requested" | "inflight" | "completed"; source: "active" | "history"; bytes: string; sha256: string }
export interface HudiInstantMetadata { occurrenceRef: string; operationType: string | null; totalRecordsWritten: string | null; totalRecordsDeleted: string | null; partitionWriteStatGroups: string; rawValueRef: string | null }
export interface HudiPartition { nodeRef: string; path: string; fileGroupCount: string }
export interface HudiFileGroup { nodeRef: string; partitionPath: string; fileId: string; activeSliceRef: string }
export interface HudiFileSlice { nodeRef: string; partitionPath: string; fileId: string; creationInstant: string; baseArtifactRef: string | null; logArtifactRefs: string[] }
export interface HudiArtifact { nodeRef: string; artifactKind: "baseFile" | "logFile"; relativePath: string; fileId: string; extension: string; bytes: string; revision: string }
export interface HudiLogBlock { nodeRef: string; logArtifactRef: string; ordinal: string; fileFormatVersion: string; blockType: string; instantTime: string | null; targetInstantTime: string | null; compactedBlockTimes: string[]; blockIdentifier: string | null; isPartial: string | null; contentBytes: string; headerEntries: string; footerEntries: string }
export interface HudiActiveBaseFile { fileRef: string; artifactRef: string; relativePath: string; bytes: string; format: string }
export interface HudiRawValue { valueRef: string; label: string; utf8Prefix: string; retainedBytes: string; sourceBytes: string; truncated: boolean; sha256: string }
export type HudiPageItem =
  | ({ kind: "timelineOccurrence" } & HudiTimelineOccurrence)
  | ({ kind: "instantMetadata" } & HudiInstantMetadata)
  | ({ kind: "partition" } & HudiPartition)
  | ({ kind: "fileGroup" } & HudiFileGroup)
  | ({ kind: "fileSlice" } & HudiFileSlice)
  | ({ kind: "artifact" } & HudiArtifact)
  | ({ kind: "logBlock" } & HudiLogBlock)
  | ({ kind: "activeBaseFile" } & HudiActiveBaseFile)
  | ({ kind: "rawValue" } & HudiRawValue);
export interface HudiPageRequest {
  kind: HudiPageKind;
  parentRef: null;
  offset: number;
  limit: number;
}
export interface HudiAccountPage {
  kind: HudiPageKind;
  parentRef: null;
  offset: string;
  nextOffset: string | null;
  total: string;
  items: HudiPageItem[];
}
export interface HudiRawRequest { valueRef: string; offset: number; length: number }
export interface HudiRawWindow {
  valueRef: string;
  label: string;
  offset: string;
  returnedBytes: string;
  retainedBytes: string;
  sourceBytes: string;
  nextOffset: string | null;
  truncated: boolean;
  utf8: string;
  sha256: string;
}
export interface HudiTableOverview extends InspectionTargetIdentity, HudiArenaRoot {
  targetKind: "hudiTable";
}

export type FileOverview =
  | ParquetFileOverview
  | ParquetMinimumOverview
  | OrcFileOverview
  | AvroFileOverview
  | CsvFileOverview
  | PaimonTableOverview
  | IcebergTableOverview
  | DeltaTableOverview
  | HudiTableOverview;

export type PaimonManifestRole = "base" | "delta" | "changelog" | "index";

/**
 * The Current Revision account walks manifest artifacts only, and an index
 * manifest is not one: it is reached off the snapshot rather than declared by a
 * manifest list, so it contributes no occurrence and no entry. The narrower
 * union is what makes `paimon.manifestRole.*` provably total over the roles
 * that can actually reach a label — widening these rows to
 * `PaimonManifestRole` would name a role the account can never carry.
 */
export type PaimonAccountManifestRole = Exclude<PaimonManifestRole, "index">;

export type PaimonEntryAvailability =
  | { status: "decoded" }
  | { status: "unavailable"; reason: string };

/**
 * Manifest records are decoder output at the dependency's pinned version, not
 * the file's own text. There is no human-meaningful raw form for Avro records,
 * so calling this raw would misstate its provenance.
 */
export interface PaimonManifest {
  reference: string;
  fileName: string;
  role: PaimonManifestRole;
  declaredFileSize?: number;
  observedFileSize: number;
  numAddedFiles?: number;
  numDeletedFiles?: number;
  schemaId?: number;
  version?: number;
  minBucket?: number;
  maxBucket?: number;
  minLevel?: number;
  maxLevel?: number;
  entryCount: number;
  entries: PaimonEntryAvailability;
}

export interface PaimonManifestPage {
  status: "available";
  offset: number;
  limit: number;
  total: number;
  items: PaimonManifest[];
}

export type PaimonDataFileFormat = "parquet" | "orc" | "avro" | "unknown";

/**
 * Whether one entry's data file can be opened as a nested Parquet route. The
 * File Reference exists only when it can, and only the validated walk mints one.
 */
export type PaimonDrillIn =
  | { status: "available"; fileReference: string }
  | { status: "unavailable"; fileReference: string; reason: string }
  | { status: "notImplemented"; reason: string }
  | { status: "rejected"; reason: string };

export interface PaimonManifestEntry {
  ordinal: number;
  kind: string;
  bucket: number;
  totalBuckets: number;
  level: number;
  fileName: string;
  fileFormat: PaimonDataFileFormat;
  fileSize: number;
  rowCount: number;
  deleteRowCount?: number;
  minSequenceNumber: number;
  maxSequenceNumber: number;
  schemaId: number;
  creationTime?: string;
  embeddedIndexBytes?: number;
  externalPath?: string;
  extraFiles?: string[];
  firstRowId?: number;
  valueStatsCols?: string[];
  /** Raw `BinaryRow` bytes as hex. Not decoded partition values. */
  partitionBinaryRow: string;
  partitionBytes: number;
  minKeyBytes?: number;
  maxKeyBytes?: number;
  retainedValueReference: string;
  nativeEntryBytes: number;
  nativeEntryPreviewHex: string;
  nativeEntryPreviewTruncated: boolean;
  drillIn: PaimonDrillIn;
}

export interface PaimonRetainedValueWindow {
  reference: string;
  kind: string;
  offset: number;
  limit: number;
  total: number;
  bytesBase64: string;
}

/**
 * Opaque references minted by one immutable Paimon arena. The brand is a
 * frontend compile-time aid only; `src/api/paimonDecode.ts` is the sole module
 * which may brand an unknown native string after validating its namespace.
 */
export type PaimonOpaqueReference<Namespace extends string> = string & {
  readonly __paimonReferenceNamespace: Namespace;
};

export type PaimonManifestOccurrenceReference = PaimonOpaqueReference<
  "manifest-occurrence"
>;
export type PaimonManifestArtifactReference = PaimonOpaqueReference<
  "manifest-artifact"
>;
export type PaimonManifestEntryReference = PaimonOpaqueReference<"manifest-entry">;
export type PaimonDataFileIdentityReference = PaimonOpaqueReference<
  "data-file-identity"
>;
export type PaimonPartitionReference = PaimonOpaqueReference<"partition">;
export type PaimonBucketCoordinateReference = PaimonOpaqueReference<
  "bucket-coordinate"
>;
export type PaimonIndexEntryReference = PaimonOpaqueReference<"index-entry">;
export type PaimonDeletionVectorReference = PaimonOpaqueReference<"deletion-vector">;
export type PaimonArtifactReference = PaimonOpaqueReference<"artifact">;
export type PaimonRetainedValueReference = PaimonOpaqueReference<"retained-value">;

export type PaimonEvidenceOrigin = "native" | "browserMock";
export type PaimonProvenanceClass =
  | "sourceArtifact"
  | "decoderNative"
  | "accountDerived"
  | "providerDerived"
  | "observedRead";

export interface PaimonEvidenceProvenance {
  class: PaimonProvenanceClass;
  producer: string;
  producerVersion: string;
  supportingReferences: string[];
}

export interface PaimonCompleteCoverage {
  status: "complete";
  examined: number;
  retained: number;
  omitted: 0;
  /** Run collections report a limit; complete Open collections may omit it. */
  limit: number | null;
}

export interface PaimonNotRetainedCoverage {
  status: "notRetained";
  policyVersion: string | null;
  phase: string | null;
  axis: string | null;
  attempted: number;
  limit: number | null;
  unit: string | null;
}

export interface PaimonUnavailableCoverage {
  status: "unavailable";
  code: string | null;
  reason: string | null;
}

export interface PaimonConflictCoverage {
  status: "conflict";
  code: string | null;
  reason: string | null;
}

export type PaimonAccountCoverage =
  | PaimonCompleteCoverage
  | PaimonNotRetainedCoverage
  | PaimonUnavailableCoverage
  | PaimonConflictCoverage;

export type CapabilityBasis =
  | "pinnedDependency"
  | "prisenaOwnedPinnedFormat"
  | "dependencyFeatureDisabled"
  | "newerUpstreamVocabulary";

export type CapabilityReason =
  | "surfaceNotApplicable"
  | "wholeTableQueryOnly"
  | "productCut"
  | "decoderAndFixtureMissing"
  | "familyAdmissionGateNotPassed"
  | "dependencyFeatureDisabled"
  | "newerUpstreamVocabulary"
  | "unclassifiedExtraFile";

export type PhysicalArtifactFamily =
  | "activeParquetData"
  | "orcData"
  | "avroData"
  | "parquetChangelog"
  | "orcChangelog"
  | "avroChangelog"
  | "indexManifestOccurrence"
  | "deletionVector"
  | "dynamicHash"
  | "fileIndexContainer"
  | "fileIndexFamilyPayload"
  | "dedicatedBlob"
  | "dedicatedVectorVortex"
  | "unclassifiedExtraFile"
  | "primaryKeyVector"
  | "primaryKeyFullText"
  | "sortedGlobalBtree"
  | "sortedGlobalBitmap"
  | "globalVectorLumina"
  | "globalVectorIvf"
  | "globalFullText"
  | "globalMultivalue";

export type PhysicalArtifactSurface =
  | "semantic"
  | "retainedStructure"
  | "liveDetail"
  | "physicalPreview"
  | "artifactQuery";

export interface PhysicalArtifactCapability {
  family: PhysicalArtifactFamily;
  surface: PhysicalArtifactSurface;
  support: "implemented" | "notImplemented";
  basis: CapabilityBasis;
  reason: CapabilityReason | null;
  dependencyRevision: string;
}

export type PaimonCurrentRevisionSectionStatus =
  | {
      status: "available";
      total: number;
      coverage: PaimonCompleteCoverage;
      provenance: PaimonEvidenceProvenance;
    }
  | {
      status: "notRetained";
      coverage: PaimonNotRetainedCoverage;
      provenance: PaimonEvidenceProvenance;
    }
  | {
      status: "unavailable";
      coverage: PaimonUnavailableCoverage;
      provenance: PaimonEvidenceProvenance;
    }
  | {
      status: "conflict";
      coverage: PaimonConflictCoverage;
      provenance: PaimonEvidenceProvenance;
    };

export type PaimonCurrentRevisionSectionKey =
  | "revisionRoots"
  | "manifestLedger"
  | "activeFiles"
  | "layout"
  | "changelog"
  | "indexes"
  | "deletionVectors"
  | "providerInventory";

export type PaimonProviderInventoryOutcome =
  | {
      status: "agrees";
      manifestIdentities: number;
      providerIdentities: number;
      coverage: PaimonCompleteCoverage;
    }
  | {
      status: "disagrees";
      manifestIdentities: number;
      providerIdentities: number;
      manifestOnlyIdentities: number;
      providerOnlyIdentities: number;
      coverage: PaimonConflictCoverage;
    }
  | {
      status: "unavailable";
      reason: string;
      coverage: PaimonUnavailableCoverage;
    };

export interface PaimonRetainedTextValue {
  retainedValueReference: PaimonRetainedValueReference;
  kind: "snapshotJson" | "schemaJson";
  totalBytes: number;
  previewUtf8: string;
  previewTruncated: boolean;
}

export interface PaimonCurrentRevisionRoot {
  accountSchemaVersion: 2;
  policyVersion: string;
  origin: PaimonEvidenceOrigin;
  targetRevision: {
    branch: string;
    snapshotId: string | null;
    schemaId: string;
    sourceRevision: string;
    snapshotValue: PaimonRetainedTextValue | null;
    schemaValue: PaimonRetainedTextValue;
  };
  sections: Record<
    PaimonCurrentRevisionSectionKey,
    PaimonCurrentRevisionSectionStatus
  >;
  layoutPopulations: {
    partitionIdentities: number | null;
    bucketCoordinates: number | null;
  };
  providerInventory: PaimonProviderInventoryOutcome;
  capabilities: PhysicalArtifactCapability[];
  causalLimits: PaimonCausalLimit[];
}

export type PaimonCausalLimit =
  | "currentMeansBoundRevision"
  | "physicalRecordsAreNotLogicalRows"
  | "indexPresenceIsNotIndexUse"
  | "noExactCompactionLineage"
  | "providerInventoryIsNotQueryExecution";

export type PaimonAccountPageKind =
  | "manifestOccurrences"
  | "manifestArtifacts"
  | "manifestEntries"
  | "dataFileIdentities"
  | "partitions"
  | "bucketCoordinates"
  | "changelogEntries"
  | "indexEntries"
  | "deletionVectors";

export type PaimonAccountPageParent =
  | null
  | {
      kind: "manifestArtifact";
      manifestArtifactReference: PaimonManifestArtifactReference;
    }
  | {
      kind: "partition";
      partitionReference: PaimonPartitionReference;
    }
  | {
      kind: "bucketCoordinate";
      bucketCoordinateReference: PaimonBucketCoordinateReference;
    }
  | {
      kind: "indexEntry";
      indexEntryReference: PaimonIndexEntryReference;
    };

export interface PaimonAccountPageRequest {
  kind: PaimonAccountPageKind;
  parent: PaimonAccountPageParent;
  offset: number;
  limit: number;
}

/**
 * Which window of one retained collection holds one exact reference.
 *
 * A caller holding a lineage member's reference has no ordinal to ask for, and
 * the answer is the very `PaimonAccountPage` the matching
 * `PaimonAccountPageRequest` would have returned at the aligned offset.
 */
export interface PaimonAccountItemLocationRequest {
  kind: PaimonAccountPageKind;
  parent: PaimonAccountPageParent;
  reference: string;
  limit: number;
}

/** An exact lineage member, reconciled against its retained declaring head. */
export type PaimonMetadataNavigationTarget =
  | {
      kind: "manifestOccurrence";
      reference: PaimonManifestOccurrenceReference;
      headKey: string;
    }
  | {
      kind: "indexEntry";
      reference: PaimonIndexEntryReference;
      headKey: string;
    };

/** One failed read of the Session's route-local Paimon Account page slot. */
export interface PaimonAccountPageFailure {
  request: PaimonAccountPageRequest;
  message: string;
}

export interface PaimonAccountItemEvidence {
  provenance: PaimonEvidenceProvenance;
  retainedValueReference?: PaimonRetainedValueReference;
  retainedValuePreview?: string;
  retainedValueBytes?: number;
  retainedValueTruncated?: boolean;
}

export interface PaimonManifestOccurrenceItem extends PaimonAccountItemEvidence {
  manifestOccurrenceReference: PaimonManifestOccurrenceReference;
  manifestArtifactReference: PaimonManifestArtifactReference;
  role: PaimonAccountManifestRole;
  declaringManifestList: string;
  sourceOrdinal: number;
  manifestFileName: string;
  declaredFileSize: string | null;
  observedFileSize: string;
  entryCount: number;
  addedFiles: number | null;
  deletedFiles: number | null;
}

export interface PaimonManifestArtifactItem extends PaimonAccountItemEvidence {
  manifestArtifactReference: PaimonManifestArtifactReference;
  manifestFileName: string;
  occurrenceCount: number;
  entryCount: number;
  observedBytes: string | null;
}

export type PaimonMembership = "active" | "inactive" | "conflict";

export type PaimonStatisticsDisposition =
  | {
      status: "available";
      writeSchemaId: string;
      rawRetainedValueReference: PaimonRetainedValueReference;
      typedFieldCount: number;
      typedFields: PaimonTypedStatistic[];
      provenance: PaimonEvidenceProvenance;
    }
  | {
      status: "absent";
      writeSchemaId: string;
      rawRetainedValueReference: PaimonRetainedValueReference;
      provenance: PaimonEvidenceProvenance;
    }
  | {
      status: "unknown";
      writeSchemaId: string;
      rawRetainedValueReference: PaimonRetainedValueReference;
      decodedFieldCount: number;
      typedFields: PaimonTypedStatistic[];
      reason: "typedBoundsIncomplete";
      provenance: PaimonEvidenceProvenance;
    }
  | {
      status: "unavailable";
      writeSchemaId: string;
      rawRetainedValueReference: PaimonRetainedValueReference;
      reason: "writeSchemaNotRetained";
      provenance: PaimonEvidenceProvenance;
    }
  | {
      status: "conflict";
      reason: "conflictingIdentityMetadata";
      provenance: PaimonEvidenceProvenance;
    };

export interface PaimonTypedStatistic {
  fieldId: number;
  fieldName: string;
  fieldType: string;
  minValue: string | null;
  maxValue: string | null;
  nullCount: string | null;
}

export interface PaimonManifestEntryItem extends PaimonAccountItemEvidence {
  manifestEntryReference: PaimonManifestEntryReference;
  manifestArtifactReference: PaimonManifestArtifactReference;
  sourceOrdinal: number;
  role: PaimonAccountManifestRole;
  changeKind: "add" | "delete" | "unknown";
  dataFileIdentityReference: PaimonDataFileIdentityReference | null;
  membership: PaimonMembership | null;
  fileName: string;
  fileFormat: PaimonDataFileFormat;
}

export interface PaimonDataFileIdentityItem extends PaimonAccountItemEvidence {
  dataFileIdentityReference: PaimonDataFileIdentityReference;
  manifestEntryReferences: PaimonManifestEntryReference[];
  manifestEntryKinds: Array<"add" | "delete" | "unknown">;
  membership: PaimonMembership;
  metadataStatus: "available" | "conflict";
  fileName: string;
  fileFormat: PaimonDataFileFormat;
  fileReference: string | null;
  partitionReference: PaimonPartitionReference | null;
  bucketCoordinateReference: PaimonBucketCoordinateReference | null;
  level: number;
  fileBytes: string | null;
  physicalRecords: string | null;
  declaredDeleteRecords: string | null;
  minSequenceNumber: string | null;
  maxSequenceNumber: string | null;
  writeSchemaId: string | null;
  statistics: PaimonStatisticsDisposition;
  providerReadability: "readable" | "notApplicable" | "unavailable";
  membershipProvenance: PaimonEvidenceProvenance;
  fileMetadataProvenance: PaimonEvidenceProvenance;
  providerReadabilityProvenance: PaimonEvidenceProvenance;
  structureProvenance: PaimonEvidenceProvenance;
  structureAvailability:
    | { status: "available" }
    | { status: "unavailable"; reason: string }
    | { status: "notImplemented"; basis: CapabilityBasis; reason: string }
    | { status: "notApplicable"; reason: string }
    | { status: "rejected"; reason: string };
}

export interface PaimonPartitionItem extends PaimonAccountItemEvidence {
  partitionReference: PaimonPartitionReference;
  rawBinaryRowHex: string;
  typedValues:
    | { status: "available"; values: PaimonTypedPartitionValue[] }
    | { status: "unavailable"; reason: string };
  activeFiles: number;
  fileBytes: string;
  physicalRecords: string;
  rawProvenance: PaimonEvidenceProvenance;
  typedProvenance: PaimonEvidenceProvenance;
  aggregateProvenance: PaimonEvidenceProvenance;
}

export interface PaimonTypedPartitionValue {
  fieldId: number;
  fieldName: string;
  fieldType: string;
  value: string;
  isNull: boolean;
}

export interface PaimonBucketCoordinateItem extends PaimonAccountItemEvidence {
  bucketCoordinateReference: PaimonBucketCoordinateReference;
  partitionReference: PaimonPartitionReference;
  mode: "fixed" | "dynamic" | "unaware" | "postpone";
  bucketId: number;
  fileWrittenTotalBuckets: number;
  activeFiles: number;
  fileBytes: string;
  physicalRecords: string;
  deleteRecords: string;
}

export interface PaimonChangelogEntryItem extends PaimonAccountItemEvidence {
  manifestEntryReference: PaimonManifestEntryReference;
  manifestArtifactReference: PaimonManifestArtifactReference;
  artifactReference: PaimonArtifactReference | null;
  changeKind: "add" | "delete" | "unknown";
  sourceOrdinal: number;
  fileName: string;
  fileFormat: PaimonDataFileFormat;
  physicalRecords: string;
}

export interface PaimonIndexEntryItem extends PaimonAccountItemEvidence {
  indexEntryReference: PaimonIndexEntryReference;
  artifactReference: PaimonArtifactReference | null;
  sourceOrdinal: number;
  changeKind: "add" | "delete" | "unknown";
  indexType: string;
  providerVisible: boolean;
  partitionReference: PaimonPartitionReference | null;
  bucketId: number;
  declarationCount: number;
  globalIndexMetadata: {
    rowRangeStart: string;
    rowRangeEnd: string;
    indexFieldId: number;
    extraFieldIds: number[];
    indexMetaBytes: number | null;
    sourceMetaBytes: number | null;
  } | null;
  indexManifestArtifactReference: string;
  indexManifestFileName: string;
  indexManifestObservedBytes: string;
  fileName: string;
  fileBytes: string;
  physicalRecords: string;
  version: number;
}

export interface PaimonDeletionVectorItem extends PaimonAccountItemEvidence {
  declarationReference: PaimonDeletionVectorReference;
  indexEntryReference: PaimonIndexEntryReference;
  artifactReference: PaimonArtifactReference | null;
  dataFileIdentityReference: PaimonDataFileIdentityReference | null;
  association: "exact" | "weakNameOnly" | "conflict";
  rangeOrdinal: number;
  declaredFileName: string;
  offset: string;
  length: string;
  cardinality: string | null;
}

/**
 * The typed Structure View path through which one Data File Identity was
 * reached. It is presentation address, not evidence identity, source authority,
 * or visit history; one identity may have several valid Reveal Paths.
 */
export type PaimonDataFileRevealPath =
  | { kind: "dataFileMembership" }
  | {
      kind: "bucketCoordinate";
      partitionReference: PaimonPartitionReference;
      partitionLabel: string;
      bucketCoordinateReference: PaimonBucketCoordinateReference;
      bucketMode: PaimonBucketCoordinateItem["mode"];
      bucketId: number;
    }
  | {
      kind: "manifestEntry";
      manifestRole: PaimonAccountManifestRole;
      declaringManifestList: string;
      manifestOccurrenceReference: PaimonManifestOccurrenceReference;
      manifestFileName: string;
      sourceOrdinal: number;
      manifestArtifactReference: PaimonManifestArtifactReference;
      manifestEntryReference: PaimonManifestEntryReference;
      changeKind: PaimonManifestEntryItem["changeKind"];
      entryFileName: string;
    }
  | {
      kind: "deletionVector";
      indexEntryReference: PaimonIndexEntryReference;
      indexLabel: string;
      declarationReference: PaimonDeletionVectorReference;
      declaredFileName: string;
    };

export type PaimonDataFileRevealSource =
  | { kind: "manifestEntry"; item: PaimonManifestEntryItem }
  | { kind: "deletionVector"; item: PaimonDeletionVectorItem };

export interface PaimonAccountPageItemsByKind {
  manifestOccurrences: PaimonManifestOccurrenceItem;
  manifestArtifacts: PaimonManifestArtifactItem;
  manifestEntries: PaimonManifestEntryItem;
  dataFileIdentities: PaimonDataFileIdentityItem;
  partitions: PaimonPartitionItem;
  bucketCoordinates: PaimonBucketCoordinateItem;
  changelogEntries: PaimonChangelogEntryItem;
  indexEntries: PaimonIndexEntryItem;
  deletionVectors: PaimonDeletionVectorItem;
}

export type PaimonAccountPage = {
  [Kind in PaimonAccountPageKind]: {
    kind: Kind;
    parent: PaimonAccountPageParent;
    offset: number;
    limit: number;
    total: number;
    status: "available" | "notRetained" | "unavailable" | "conflict";
    coverage: PaimonAccountCoverage;
    items: PaimonAccountPageItemsByKind[Kind][];
    origin: PaimonEvidenceOrigin;
    reason: string | null;
  };
}[PaimonAccountPageKind];

export type IcebergQueryAvailability =
  | {
      status: "available";
      providerRevision: "1203f2c43166fbc3c0b28114aaec8a927e2a706e";
      workspaceDatafusion: "54.1.0";
      exactSnapshot: true;
      positionDeletes: true;
      equalityDeletes: true;
    }
  | {
      status: "disabled";
      code: "icebergNonParquetQueryUnsupported";
      reason: string;
    };

export interface IcebergBoundSnapshot {
  metadataSha256: string;
  tableUuid: string;
  reference: "main";
  snapshotId: string;
  parentSnapshotId: string | null;
  sequenceNumber: string;
  timestampMs: string;
  schemaId: number;
  manifestListLocation: string;
  operation: string;
  summaryEntries: string;
}

export interface IcebergSchemaSummary {
  schemaId: number;
  fieldCount: string;
  identifierFieldCount: string;
}

export type IcebergPageKind =
  | "snapshotSummary"
  | "schemaFields"
  | "partitionSpecs"
  | "sortOrders"
  | "manifestOccurrences"
  | "manifestArtifacts"
  | "manifestEntries"
  | "fileIdentities"
  | "retainedValues";

export interface IcebergSectionSummary {
  kind: IcebergPageKind;
  count: string;
}

export interface IcebergRevisionRoot {
  boundSnapshot: IcebergBoundSnapshot;
  selectedSchema: IcebergSchemaSummary;
  partitionSpecCount: string;
  sortOrderCount: string;
  sections: IcebergSectionSummary[];
  retainedValueCount: string;
  query: IcebergQueryAvailability;
}

export interface IcebergPageRequest {
  kind: IcebergPageKind;
  parentRef: string | null;
  offset: number;
  limit: number;
}

export interface IcebergManifestPartitionSummary {
  ordinal: string;
  containsNull: boolean;
  containsNan: boolean | null;
  lowerBoundBase64: string | null;
  upperBoundBase64: string | null;
}

export interface IcebergManifestOccurrence {
  kind: "manifestOccurrence";
  occurrenceRef: string;
  ordinal: string;
  manifestRef: string;
  manifestLocation: string;
  manifestLength: string;
  partitionSpecId: number;
  content: "data" | "deletes";
  sequenceNumber: string;
  minSequenceNumber: string;
  addedSnapshotId: string;
  addedFilesCount: string | null;
  existingFilesCount: string | null;
  deletedFilesCount: string | null;
  addedRowsCount: string | null;
  existingRowsCount: string | null;
  deletedRowsCount: string | null;
  partitions: IcebergManifestPartitionSummary[];
}

export interface IcebergSnapshotSummaryItem {
  kind: "snapshotSummary";
  key: string;
  value: string;
}

export interface IcebergSchemaFieldItem {
  kind: "schemaField";
  fieldId: number;
  name: string;
  required: boolean;
  fieldType: unknown;
  doc: string | null;
  identifier: boolean;
}

export interface IcebergPartitionField {
  sourceId: number;
  fieldId: number;
  name: string;
  transform: string;
}

export interface IcebergPartitionSpecItem {
  kind: "partitionSpec";
  specId: number;
  isDefault: boolean;
  fields: IcebergPartitionField[];
}

export interface IcebergSortField {
  sourceId: number;
  transform: string;
  direction: string;
  nullOrder: string;
}

export interface IcebergSortOrderItem {
  kind: "sortOrder";
  orderId: string;
  isDefault: boolean;
  fields: IcebergSortField[];
}

export interface IcebergManifestArtifactItem {
  kind: "manifestArtifact";
  manifestRef: string;
  manifestLocation: string;
  sha256: string;
  byteLength: string;
  schemaId: number;
  partitionSpecId: number;
  content: "data" | "deletes";
  entryCount: string;
  retainedValueRef: string;
}

export type IcebergTypedValue =
  | { kind: "null" }
  | { kind: "boolean"; value: boolean }
  | { kind: "decimal"; value: string }
  | { kind: "float"; value: string }
  | { kind: "text"; value: string }
  | { kind: "binaryBase64"; value: string }
  | { kind: "aboveMax" }
  | { kind: "belowMin" }
  | { kind: "unsupported"; value: string };

export interface IcebergPartitionValue {
  fieldId: number;
  name: string;
  value: IcebergTypedValue;
}

export interface IcebergColumnCount {
  fieldId: number;
  count: string;
}

export interface IcebergColumnBound {
  fieldId: number;
  bytesBase64: string;
}

export interface IcebergMetricSummary {
  columnSizes: IcebergColumnCount[];
  valueCounts: IcebergColumnCount[];
  nullValueCounts: IcebergColumnCount[];
  nanValueCounts: IcebergColumnCount[];
  lowerBounds: IcebergColumnBound[];
  upperBounds: IcebergColumnBound[];
  splitOffsets: string[];
  equalityIds: number[];
  sortOrderId: number | null;
}

export interface IcebergManifestEntryItem {
  kind: "manifestEntry";
  entryRef: string;
  manifestRef: string;
  ordinal: string;
  status: "added" | "existing" | "deleted";
  snapshotId: string | null;
  sequenceNumber: string | null;
  fileSequenceNumber: string | null;
  fileIdentityRef: string;
  content: "data" | "positionDeletes" | "equalityDeletes";
  fileFormat: "parquet" | "orc" | "avro" | "puffin";
  recordCount: string;
  fileSizeInBytes: string;
  partition: IcebergPartitionValue[];
  metrics: IcebergMetricSummary;
}

export interface IcebergFileIdentityItem {
  kind: "fileIdentity";
  fileIdentityRef: string;
  fileRef: string | null;
  location: string;
  content: "data" | "positionDeletes" | "equalityDeletes";
  fileFormat: "parquet" | "orc" | "avro" | "puffin";
  membership: "active" | "deletedOnly" | "conflict";
  liveOccurrences: string;
  deletedOccurrences: string;
  recordCount: string;
  fileSizeInBytes: string;
  referencedDataFile: string | null;
  contentOffset: string | null;
  contentSizeInBytes: string | null;
}

export interface IcebergRetainedValueSummaryItem {
  kind: "retainedValue";
  valueRef: string;
  label: string;
  mediaType: string;
  byteLength: string;
  sha256: string;
}

export type IcebergPageItem =
  | IcebergSnapshotSummaryItem
  | IcebergSchemaFieldItem
  | IcebergPartitionSpecItem
  | IcebergSortOrderItem
  | IcebergManifestOccurrence
  | IcebergManifestArtifactItem
  | IcebergManifestEntryItem
  | IcebergFileIdentityItem
  | IcebergRetainedValueSummaryItem;

export interface IcebergPage {
  kind: IcebergPageKind;
  parentRef: string | null;
  offset: string;
  nextOffset: string | null;
  total: string;
  items: IcebergPageItem[];
}

export interface IcebergRetainedValueRequest {
  valueRef: string;
  offset: number;
  length: number;
}

export interface IcebergRetainedValueWindow {
  valueRef: string;
  label: string;
  mediaType: string;
  offset: string;
  nextOffset: string | null;
  totalBytes: string;
  bytesBase64: string;
}

export type OpenAttemptPhase =
  | "bindingRevision"
  | "capturingMetadata"
  | "capturingChildren"
  | "finalValidation"
  | "admission"
  | "publishing"
  | "canceling";

export interface PaimonResourceVector {
  currentRevisionRetainedBytes: number;
  dataFileIdentityReferences: number;
  partitionIdentities: number;
  bucketCoordinates: number;
  indexEntryOccurrences: number;
  deletionVectorDeclarations: number;
  artifactReferences: number;
  historyRetainedBytes: number;
  historyRawRootBytes: number;
  historyBranches: number;
  historySnapshots: number;
  historySchemas: number;
  historyTags: number;
  historyGapIntervals: number;
  historySelectorReferences: number;
  remoteClosureRetainedBytes: number;
  positiveObjectRevisions: number;
  negativeObservations: number;
  closureMembers: number;
  physicalStructureRetainedBytes: number;
  orcNormalizedRecords: number;
  avroBlocks: number;
}

export interface OpenAttemptProgress {
  phase: OpenAttemptPhase;
  completedUnits: number;
  totalUnits?: number;
  cancelRequested: boolean;
  deadlineExceeded: boolean;
  sealed: boolean;
  elapsedMillis: number;
  retainedBytes: number;
  reservedRetainedBytes: number;
  workingBytes: number;
  accountedHighWaterBytes: number;
  /** Source bytes the capture read for metadata; `null` while the Worker reports no ledger. */
  metadataSourceReadBytes: number | null;
  witnessedSubjects: number;
  providerPaths: number;
  opaqueHandles: number;
  paimonRetained: PaimonResourceVector;
  paimonReserved: PaimonResourceVector;
  paimonPhysicalWorkingBytes: number;
  inFlightBlockingTasks: number;
  openSubjects: number;
  outstandingReservations: number;
}

export interface RemoteReadProgressCounter {
  completed: number;
  limit?: number;
}

/** Current bounded remote ledger state; never an event or per-object history. */
export interface RemoteReadProgress {
  policyVersion: number;
  operation: RemoteReadOperation;
  logicalRequests: RemoteReadProgressCounter;
  httpAttempts: RemoteReadProgressCounter;
  admittedSourceBytes: RemoteReadProgressCounter;
  wireBodyBytes: RemoteReadProgressCounter;
  objectsObserved: RemoteReadProgressCounter;
  listPages: RemoteReadProgressCounter;
  listItems: RemoteReadProgressCounter;
  retries: number;
  cacheHitRequests: number;
  cacheHitBytes: number;
  elapsedMillis: number;
  deadlineMillis: number;
}

export interface OpenAttemptSnapshot {
  openRequestId: string;
  /** Selected compiled producer; absent while the picker/recognition is pending. */
  plugin?: { pluginId: string; workerGroupId: string };
  status: "selecting" | "queued" | "running" | "canceling" | "succeeded" | "failed" | "canceled";
  progress: OpenAttemptProgress | null;
  queuePosition?: number;
  waitingMillis?: number;
  waitReason?: "readers" | "query";
  deadlineMillis?: number;
  sourceName?: string;
  remoteReadProgress?: RemoteReadProgress;
  failure?: string;
}

export type OpenAttemptCancelRequest =
  | "idle"
  | "requesting"
  | "accepted"
  | "rejected";

/** Renderer-owned projection of one correlation-bound native Open Attempt. */
export interface WorkspaceOpenAttempt {
  openRequestId: string;
  snapshot: OpenAttemptSnapshot | null;
  cancelRequest: OpenAttemptCancelRequest;
  closeRequested?: boolean;
}

/**
 * How to ask for the same source again after a failed Open.
 *
 * Display hints cannot carry this: a name and a kind say *what* was being
 * opened, never *who* can open it. Each variant is exactly the arguments its
 * own command already takes, so a Retry re-enters the seam that failed rather
 * than a second one that would have to re-derive the same authority. A native
 * picker has nothing to replay — the dialog *is* the request — so its Open
 * carries `null` and its failed Tab offers no Retry rather than a Retry that
 * would silently reopen the picker on a different file.
 */
export type OpeningReplay =
  | {
      kind: "workspaceEntry";
      rootId: string;
      entryId: string;
      mode: WorkspaceEntryActivationOptions["mode"];
      openToSide: boolean;
      query?: "selectAll";
    }
  | { kind: "latestRevision"; sourceTabId: string; placement: "current" | "other-column" }
  | { kind: "generatedTarget"; jobId: string; outputId: string }
  | { kind: "tableMember"; sessionId: string; fileReference: string };

/**
 * The last phase count that said something, held against the request itself.
 *
 * ADR-0116 refuses to spend the metric band on a count that is trivially
 * satisfied. That rule needs a memory — the count to keep showing once the
 * meaningless ones start arriving — and the memory belongs to the request, not
 * to the page: the Opening page renders only while its Tab is its Pane's active
 * Tab, and the same ADR made Tab and Pane moves legal during an Open. A memory
 * whose lifetime is a component mount is dropped by exactly the gesture the ADR
 * set out to allow, and comes back as the `1 / 1` the rule bans.
 */
export interface OpeningPhaseUnits {
  completedUnits: number;
  totalUnits: number | null;
  /** Whether that count was of Parquet Row Groups, which the band names. */
  rowGroups: boolean;
}

/** Display hints only; neither a source authority nor a bound Revision. */
export interface OpeningTarget {
  sourceName: string | null;
  /**
   * Where the source sits, when the surface that asked already knew. Two
   * `part-00000.parquet` under different prefixes are one page without it, and
   * a failed Open states a native reason with nothing to attach it to.
   */
  sourcePath: string | null;
  targetKind: TargetKind | null;
  /**
   * Whether this Open reads a remote source.
   *
   * Declared by the caller rather than derived from the first snapshot's
   * `remoteReadProgress`: that field arrives late, so a page keyed on it draws
   * the local reading set first and then swaps both the metric band's shape and
   * the leading claim's quantity part-way through the same read.
   */
  remote: boolean;
  replay: OpeningReplay | null;
}

export interface PaimonManifestEntryPage {
  status: "available";
  manifest: string;
  manifestFileName: string;
  offset: number;
  limit: number;
  total: number;
  items: PaimonManifestEntry[];
  entries: PaimonEntryAvailability;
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
  physicalTypeFamily: DataTypeFamily;
  logicalType: string;
  logicalTypeFamily: DataTypeFamily;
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
  status: "available";
  offset: number;
  limit: number;
  total: number;
  items: ColumnChunk[];
}

export type ParquetPageKind =
  | "dictionary"
  | "dataPageV1"
  | "dataPageV2"
  | "index"
  | "unknown";

export type ParquetPageRowRangeSource =
  | "offsetIndex"
  | "pageHeader"
  | "flatValueCount"
  | "unknown";

/** One physical Page inside one revision-bound Parquet Column Chunk. */
export interface ParquetPage {
  rowGroup: number;
  column: number;
  /** Physical order, including Dictionary and Index Pages. */
  ordinal: number;
  /** Data-Page-only order used by the Parquet Offset Index. */
  dataPageOrdinal?: number;
  kind: ParquetPageKind;
  encoding?: string;
  offset: number;
  headerBytes: number;
  compressedBytes: number;
  uncompressedBytes: number;
  numValues?: number;
  numRows?: number;
  numNulls?: number;
  firstRowIndex?: number;
  rowCount?: number;
  rowRangeSource: ParquetPageRowRangeSource;
  previewAvailable: boolean;
  previewUnavailableReason?: string;
}

export interface ParquetPagePage {
  status: "available";
  rowGroup: number;
  column: number;
  offset: number;
  limit: number;
  total: number;
  items: ParquetPage[];
  warnings: string[];
}

export type ParquetPageLayoutKind =
  | "repetitionLevels"
  | "definitionLevels"
  | "encodedValues"
  | "dictionaryValues";

export interface ParquetPageHeaderDetail {
  kind: ParquetPageKind;
  fileOffset: number;
  headerBytes: number;
  compressedBytes: number;
  uncompressedBytes: number;
  crc?: number;
  valueEncoding?: string;
  definitionLevelEncoding?: string;
  repetitionLevelEncoding?: string;
  numValues?: number;
  numRows?: number;
  numNulls?: number;
  dictionarySorted?: boolean;
  v2ValuesCompressed?: boolean;
}

export interface ParquetPageStorageDetail {
  codec: string;
  compressionApplied: boolean;
  compressionRatio?: number;
  /** Bounded hexadecimal prefix of the bytes stored after the Page header. */
  onDiskPrefixHex: string;
  sampledBytes: number;
  sampleTruncated: boolean;
}

export interface ParquetPageLayoutSection {
  kind: ParquetPageLayoutKind;
  encoding?: string;
  /** Offset within the decompressed Page payload, never a caller-supplied file offset. */
  decompressedOffset: number;
  byteLength: number;
  encodedPrefixHex: string;
  sampledBytes: number;
  sampleTruncated: boolean;
}

export interface ParquetPageDecodedEntry {
  position: number;
  repetitionLevel?: number;
  definitionLevel?: number;
  /** Physical value ordinal when the native decoder can prove one exists. */
  physicalValueOrdinal?: number;
  physicalValuePresent: boolean;
  decodedPhysicalValue?: string;
  displayTruncated: boolean;
}

export type ParquetPageDecodedEntries =
  | {
      status: "available";
      total: number;
      items: ParquetPageDecodedEntry[];
      truncated: boolean;
      byteLimited: boolean;
    }
  | {
      status: "unavailable";
      code: string;
      message: string;
    };

/** Bounded native evidence loaded only for the currently addressed physical Page. */
export interface ParquetPageDetail {
  evidenceOrigin: "native" | "browserMock";
  rowGroup: number;
  column: number;
  page: number;
  columnPath: string;
  physicalType: string;
  physicalTypeFamily: DataTypeFamily;
  maxDefinitionLevel: number;
  maxRepetitionLevel: number;
  header: ParquetPageHeaderDetail;
  storage: ParquetPageStorageDetail;
  layout: { sections: ParquetPageLayoutSection[] };
  decodedEntries: ParquetPageDecodedEntries;
  warnings: string[];
  /** Present only when this exact committed snapshot used the guarded remote reader. */
  remoteReadSummary?: RemoteReadSummary;
}

export interface InspectionPageDetailState {
  requestId: string;
  subjectKey: string;
  rowGroup: number;
  column: number;
  page: number;
  data: ParquetPageDetail | null;
  loading: boolean;
  error: string | null;
}

/** Format-native target for an inline inspection preview, never a SQL Run. */
export type ParquetPreviewScope =
  | { kind: "file" }
  | { kind: "schemaField"; fieldPath: string }
  | { kind: "rowGroup"; rowGroup: number }
  | { kind: "columnChunk"; rowGroup: number; column: number }
  | {
      kind: "page";
      rowGroup: number;
      column: number;
      page: number;
    };

export type PaimonPreviewScope =
  | { kind: "table" }
  | { kind: "partition"; partitionReference: PaimonPartitionReference }
  | { kind: "bucket"; bucketReference: PaimonBucketCoordinateReference };

export type InspectionPreviewScope = ParquetPreviewScope
  | { kind: "paimon"; scope: PaimonPreviewScope };

export type InspectionPreviewSemantics =
  | "paimonLogicalRows"
  | "logicalRows"
  | "columnValues"
  | "pageRows"
  /**
   * Rows read directly from one table data file, before its parent table's
   * row-level changes or schema interpretation. Evidence about the file, not
   * resolved table rows; Paimon files can also expose Paimon system columns.
   */
  | "physicalFileRows";

interface InspectionRowsPreviewEnvelope {
  /** False when total is only a lower bound established by one lookahead row. */
  totalIsExact?: boolean;
  kind: "rows";
  evidenceOrigin: "native" | "browserMock";
  offset: number;
  limit: number;
  total: number;
  columns: ResultColumn[];
  rows: Array<Array<string | number | boolean | null>>;
  capturedColumns: number;
  totalColumns: number;
  byteLimited: boolean;
  warnings: string[];
  /** Replaced together with this Preview slot; never accumulated as history. */
  remoteReadSummary?: RemoteReadSummary;
}

export interface ParquetPreviewPositions {
  kind: "parquet";
  /** Native Row Group ownership for each retained row; not a projected data column. */
  rowGroupOrdinals: number[];
  /**
   * Physical Page ownership for each retained row. `null` means this Preview
   * scope does not carry a trustworthy Page-to-row mapping; it is never guessed.
   */
  pageOrdinals: Array<number | null>;
  /** Offset within the owning physical Page; null when ownership is unproven. */
  pageRowOffsets: Array<number | null>;
  rowRangeSource?: ParquetPageRowRangeSource;
}

export type InspectionPreviewPositions = { kind: "none" } | ParquetPreviewPositions;

export type InspectionRowsPreview = InspectionRowsPreviewEnvelope & (
  | { semantics: "paimonLogicalRows"; positions: { kind: "none" } }
  | { semantics: "logicalRows" | "physicalFileRows"; positions: InspectionPreviewPositions }
  | { semantics: "columnValues" | "pageRows"; positions: ParquetPreviewPositions }
);

export interface InspectionUnavailablePreview {
  kind: "unavailable";
  evidenceOrigin: "native" | "browserMock";
  code: string;
  message: string;
  warnings: string[];
  remoteReadSummary?: RemoteReadSummary;
}

export type InspectionDataPreview =
  | InspectionRowsPreview
  | InspectionUnavailablePreview;

/** Frozen presentation values, never a Partition or Bucket authority. */
export interface PaimonPreviewScopeDisplay {
  partitionLabel?: string;
  bucketId?: number;
}

export interface InspectionPreviewState {
  requestId: string;
  scope: InspectionPreviewScope;
  scopeKey: string;
  /** Display ancestry captured when this request starts; never evidence identity. */
  scopeDisplay?: PaimonPreviewScopeDisplay;
  offset: number;
  limit: number;
  /** Bounded successful offsets for navigation; no previous result windows. */
  navigationOffsets: readonly number[];
  data: InspectionDataPreview | null;
  loading: boolean;
  error: string | null;
}

export interface ResultColumn {
  name: string;
  type: string;
  typeFamily: DataTypeFamily;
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

export type PlanPhaseFamily = "logical" | "physical" | "runtime";
export type PlanCompleteness = "complete" | "truncated";

export interface PlanProducer {
  namespace: string;
  engineVersion: string;
}

export interface PlanEvidenceLimits {
  maxArtifacts: number;
  maxRawBytes: number;
  maxNodes: number;
  maxEdges: number;
  maxNodeKindBytes: number;
  maxNodeLabelBytes: number;
  maxAttributesPerNode: number;
  maxAttributeNameBytes: number;
  maxAttributeValueBytes: number;
  maxMetricsPerNode: number;
  maxMetricNameBytes: number;
  maxMetricValueBytes: number;
  maxMetricLabels: number;
  maxMetricLabelNameBytes: number;
  maxMetricLabelValueBytes: number;
  maxWarningsPerScope: number;
}

export interface PlanPhase {
  nativeId: string;
  nativeName: string;
  order: number;
  family: PlanPhaseFamily;
}

export interface RawPlanEvidence {
  mediaType: "text/plain";
  text: string;
  authoritative: true;
  completeness: PlanCompleteness;
  originalBytes: number;
  capturedBytes: number;
}

export interface PlanNodeAttribute {
  name: string;
  value: string;
}

export interface PlanMetricLabel {
  name: string;
  value: string;
}

export type PlanMetricUnit =
  | "rows"
  | "bytes"
  | "nanoseconds"
  | "count"
  | "timestamp"
  | "ratio"
  | "native";

export interface RunMetric {
  name: string;
  value: string;
  unit: PlanMetricUnit;
  mode: "actual";
  scope: "operator" | "operatorPartition";
  aggregation: "engineDefined";
  partition?: number;
  labels: PlanMetricLabel[];
}

export interface PlanProjectionNode {
  id: string;
  nativeKind: string;
  nativeLabel: string;
  attributes: PlanNodeAttribute[];
  metrics: RunMetric[];
}

export interface PlanProjectionEdge {
  source: string;
  target: string;
  kind: "input";
}

export interface PlanProjection {
  schema: {
    name: "prisena.operator-graph";
    version: 1;
  };
  derivedFrom: string;
  completeness: PlanCompleteness;
  roots: string[];
  nodes: PlanProjectionNode[];
  edges: PlanProjectionEdge[];
  warnings: string[];
}

export interface PlanArtifact {
  artifactId: string;
  phase: PlanPhase;
  executionBinding: "planOnly" | "sameExecutionInstance";
  availability: "available";
  raw: RawPlanEvidence;
  projections: PlanProjection[];
  warnings: string[];
}

export type PlanEvidenceDiagnostic =
  | { code: "invalidStructuredEnvelope" }
  | { code: "invalidPlanLimits" }
  | { code: "lossyStructuredEnvelope" }
  | { code: "droppedArtifact"; artifactIndex: number }
  | { code: "lossyArtifact"; artifactIndex: number }
  | {
      code: "droppedProjection";
      artifactIndex: number;
      projectionIndex: number;
    }
  | {
      code: "lossyProjection";
      artifactIndex: number;
      projectionIndex: number;
    }
  | { code: "noReadablePlanEvidence" };

/**
 * Normalized frontend plan contract. `origin` and `contract` are assigned by
 * src/api.ts (or an explicit browser fixture); all other fields mirror the
 * versioned native payload.
 */
export interface PlanEvidence {
  schemaVersion: 1;
  origin: "native" | "browserMock";
  contract: "structured" | "legacyText" | "unavailable";
  producer: PlanProducer;
  limits: PlanEvidenceLimits | null;
  artifacts: PlanArtifact[];
  warnings: string[];
  /** Frontend validation outcomes; never backend capture evidence. */
  normalizationDiagnostics?: PlanEvidenceDiagnostic[];
}

/**
 * What a Run read. A Run Tab is decoupled from the Session that produced it, so
 * the Run names its own Target Revision rather than borrowing one (ADR-0027).
 */
export type RunTargetBinding =
  | {
      targetKind: "parquetFile";
      sourceName: string;
      sourceRevision: string;
      sourceAccess?: SourceAccess;
    }
  | {
      targetKind: "orcFile";
      sourceName: string;
      sourceRevision: string;
      sourceAccess?: SourceAccess;
    }
  | {
      targetKind: "avroFile";
      sourceName: string;
      sourceRevision: string;
      sourceAccess?: SourceAccess;
    }
  | {
      targetKind: "csvFile";
      sourceName: string;
      sourceRevision: string;
      sourceAccess?: SourceAccess;
    }
  | {
      targetKind: "paimonTable";
      sourceName: string;
      sourceRevision: string;
      branch: string;
      snapshotId: number;
      schemaId: number;
      sourceAccess?: SourceAccess;
    }
  | {
      targetKind: "icebergTable";
      sourceName: string;
      sourceRevision: string;
      metadataSha256: string;
      reference: string;
      snapshotId: string;
      sequenceNumber: string;
      schemaId: number;
      sourceAccess?: SourceAccess;
    }
  | {
      targetKind: "deltaTable";
      sourceName: string;
      sourceRevision: string;
      version: string;
      logFingerprint: string;
      tableId: string;
      sourceAccess?: SourceAccess;
    }
  | {targetKind:"hudiTable";sourceName:string;sourceRevision:string;requestedTime:string;completionTime:string|null;action:string;tableType:string;tableVersion:string;timelineLayoutVersion:string;closureSha256:string;providerRevision:string;sourceAccess?:SourceAccess
    };

export type QueryScanAccountCapacityLimit =
  | {
      phase: "queryScanAccount";
      axis: "requiredCoreBytes" | "accountBytes";
      unit: "bytes";
    }
  | {
      phase: "queryScanAccount";
      axis: "scanInstances" | "optionalDecisionItems";
      unit: "items";
    }
  | {
      phase: "processAdmission";
      axis: "processAccountBytes";
      unit: "bytes";
    }
  | {
      phase: "processAdmission";
      axis: "processAccounts";
      unit: "items";
    };

export type QueryScanAccountAvailability =
  | { status: "noPaimonScan" }
  | {
      status: "notImplemented";
      reason: "samePassObserverUnavailable";
      dependencyRevision: string;
    }
  | {
      status: "available";
      accountSchemaVersion: number;
      policyVersion: string;
      paimonRunEvidenceLeaseReference: string;
      claimDeadlineMillis: 30_000;
    }
  | ({
      status: "notRetained";
      policyVersion: string;
      attempted: number;
      limit: number;
    } & QueryScanAccountCapacityLimit);

export interface QueryResult {
  runId: string;
  status: "completed" | "failed" | "cancelled";
  durationMs: number;
  sql: string;
  targetBinding: RunTargetBinding | null;
  planEvidence: PlanEvidence;
  columns: ResultColumn[];
  rows: Array<Array<string | number | boolean | null>>;
  totalRows: number;
  totalBatches: number;
  batches: ArrowBatchSummary[];
  queryScanAccountAvailability: QueryScanAccountAvailability;
  remoteReadSummary?: RemoteReadSummary;
}

/** Workbench-owned identity and lifecycle facts of one delivered Query Run. */
export interface RunEnvelope {
  readonly runId: string;
  readonly status: "completed";
  readonly durationMs: number;
  readonly sql: string;
  readonly targetBinding: RunTargetBinding | null;
}

/** One complete plugin's validated private result, carried without host decoding. */
export interface PluginRunSnapshot extends RunEnvelope {
  readonly kind: "plugin";
  readonly providerId: string;
  readonly privateResult: unknown;
  /** Original encoded private payload size, unavailable for unmeasured fixtures. */
  readonly encodedPayloadBytes?: number;
  readonly offeredRunPageKeys: readonly string[];
}

/** Development formats retain the V1 result until their explicit adapter migrates. */
export type RetainedRun = QueryResult | PluginRunSnapshot;

// ---------------------------------------------------------------------------
// Quick Look (ADR-0087)
//
// One bounded zero-I/O projection of a Session's already-retained structure as
// two axes and their crossed cells, for one subject. The card that draws it
// knows no format: every word it prints and every address it opens comes from
// the account, which is why the axis words below are keys the catalog renders
// rather than sentences the projection wrote.
// ---------------------------------------------------------------------------

/** Which node of the Session's retained structure the picture is drawn for. */
export type QuickLookSubject =
  /**
   * The whole target, or the rows of it whose label holds `rowFilter`.
   *
   * The filter is part of the SUBJECT and never a state of one (the owner's
   * decision of 2026-09-12): a filtered target has its own folded/all pair, its
   * own remembered ask and its own bounds, so a picture is never both elided
   * and partially filtered — and a table whose whole `all` is refused has an
   * exit, because the bounds are computed on the rows that matched. Absent
   * rather than empty when nothing is filtered, so the request a Route sends is
   * the one it has always sent.
   */
  | { kind: "target"; rowFilter?: string }
  | { kind: "parquetRowGroup"; rowGroup: number }
  | { kind: "parquetColumnChunk"; rowGroup: number; column: number }
  | { kind: "orcStripe"; stripe: number }
  | { kind: "orcColumn"; stripe: number; column: number }
  | { kind: "paimonPartition"; partitionReference: PaimonPartitionReference }
  | { kind: "paimonBucket"; bucketCoordinateReference: PaimonBucketCoordinateReference };

/**
 * How much of one subject's layer a picture draws.
 *
 * Exactly two states and never a third (ADR-0087, Phase 7): `folded` is the
 * whole layer in an elided form — an axis longer than the folded bounds becomes
 * that many ranges — and `all` is the whole layer with nothing elided on either
 * axis. A picture is never both elided and not fully loaded, which is why the
 * cap and the opened range that used to sit between these two are gone.
 */
export type QuickLookDetail = "folded" | "all";

export interface QuickLookRequest {
  subject: QuickLookSubject;
  detail: QuickLookDetail;
}

/** The format's own words, as keys the catalog renders. */
export type QuickLookAxisKind =
  | "rowGroup" | "column" | "page" | "pagePosition"
  | "stripe" | "streamKind"
  | "blockRange" | "sizeBand"
  | "partition" | "bucket" | "level"
  | "fileClass" | "fileRole";

export type QuickLookLeafKind = "dataFile" | "page" | "stream" | "block" | "file";
export type QuickLookRecordWord = "physicalRecords" | "rows" | "values" | "objects";

export interface QuickLookLoad {
  bytes: number;
  /** Null when this layer declares no such reading (an ORC stream, a Paimon bucket's rows). */
  records: number | null;
  deleteRecords: number | null;
  leaves: number;
}

/** Typed identity of a node the picture can open. Never a route. */
export type QuickLookIdentity =
  | { kind: "parquetRowGroup"; rowGroup: number }
  | { kind: "parquetColumnChunk"; rowGroup: number; column: number }
  | { kind: "parquetPage"; rowGroup: number; column: number; page: number }
  /**
   * One leaf column of a Parquet target, across every Row Group (ADR-0087,
   * Phase 10). Not an arena node like the three above it — a column is not one
   * Column Chunk — but a column does have its own page, the Schema field page,
   * and `fieldId` is what addresses it: the leaf's dotted path, which is the
   * string the native mints `SchemaField.id` from. The ordinal is the axis
   * position the head was drawn at, so a reading can be told from an address.
   */
  | { kind: "parquetColumn"; column: number; fieldId: string }
  | { kind: "orcStripe"; stripe: number }
  | { kind: "orcColumn"; stripe: number; column: number }
  | { kind: "orcStream"; stripe: number; stream: number }
  | { kind: "avroBlock"; block: number }
  | { kind: "paimonPartition"; partitionReference: PaimonPartitionReference; label: string }
  | {
      kind: "paimonBucket";
      partitionReference: PaimonPartitionReference;
      bucketCoordinateReference: PaimonBucketCoordinateReference;
      mode: PaimonBucketCoordinateItem["mode"];
      bucketId: number;
    }
  | {
      kind: "paimonDataFile";
      dataFileIdentityReference: PaimonDataFileIdentityReference;
      fileName: string;
    };

export interface QuickLookHead {
  key: string;
  /** Verbatim evidence (a partition value, a column path, "p3"); never translated. */
  label: string;
  short: string;
  load: QuickLookLoad;
  identity: QuickLookIdentity | null;
  /**
   * Present on a folded range: how many heads it stands for. Only a `folded`
   * account carries any, and a folded head opens nothing — it has no identity
   * and no gesture, because the one way past a fold is the whole layer.
   */
  folded: number | null;
}

export type QuickLookFlag = "deletionVector" | "deleteFile" | "pendingClean" | "dictionary";

export interface QuickLookCell {
  row: number;
  column: number;
  load: QuickLookLoad;
  identity: QuickLookIdentity | null;
  flags: QuickLookFlag[];
  /**
   * A non-additive population beneath an exact cell, counted in one of the
   * account's own axis words; absent on folded cells and on any cell that
   * stands for more than one node, because a distinct count is neither summed
   * nor inherited from one member of a range.
   */
  nestedCount?: { kind: QuickLookAxisKind; count: number };
}

export interface QuickLookRibbonMember {
  key: string;
  label: string;
  /** The member's own lead reading, verbatim ("29 entries", "v512", "deltacommit"). */
  lead: string;
  bytes: number;
  identity: QuickLookIdentity | null;
  folded: number | null;
}

export interface QuickLookRibbonHead {
  key: string;
  kind:
    | "snapshot" | "schema" | "manifestList" | "indexManifest"
    | "footer" | "columnIndex" | "offsetIndex" | "bloomFilters"
    | "postscript" | "fileFooter" | "stripeStatistics" | "stripeFooters"
    | "header" | "writerSchema"
    | "tableMetadata" | "manifestGroup"
    | "pointer" | "checkpointGroup" | "commitGroup"
    | "properties" | "timeline" | "metadataTable";
  label: string;
  lead: string | null;
  bytes: number;
  members: QuickLookRibbonMember[];
  /** Consecutive memberless heads with `chain: true` are drawn joined by an arrow. */
  chain: boolean;
}

/**
 * What a filter kept, counted in members and before anything folded.
 *
 * Members rather than drawn heads: a filtered account that folded 300 matching
 * partitions into 24 ranges still matched 300 of them, and "24 of 5,000" would
 * state the bound where the reader asked about the table.
 */
export interface QuickLookRowFilter {
  /** The text the rows were matched against, trimmed as the subject carries it. */
  text: string;
  matched: number;
  of: number;
}

/**
 * The scale a filtered picture is coloured on: the WHOLE subject's load and the
 * crossings it is spread over (the owner's decision of 2026-09-12).
 *
 * A filtered picture that recomputed its even share over the rows that survived
 * would recolour every cell as the list shortened, and a coordinate that reads
 * red beside three peers and yellow beside five hundred is a reading of the
 * filter rather than of the table. `crossings` counts the crossings the whole
 * subject's cells occupy, which is what `evenShare` divides by.
 */
export interface QuickLookScale {
  load: QuickLookLoad;
  crossings: number;
}

export type QuickLookCoverage =
  | { kind: "complete"; leaves: number }
  | { kind: "notApplicable"; reason: string }
  | { kind: "notRetained"; axis: string; attempted: number; limit: number }
  | { kind: "unavailable"; reason: string };

export interface QuickLookAccount {
  subject: QuickLookSubject;
  /** Which of the two states this account is; it decides which bounds hold it. */
  detail: QuickLookDetail;
  rowKind: QuickLookAxisKind;
  columnKind: QuickLookAxisKind;
  rowsNative: boolean;
  columnsNative: boolean;
  leafKind: QuickLookLeafKind;
  recordWord: QuickLookRecordWord;
  rows: QuickLookHead[];
  columns: QuickLookHead[];
  cells: QuickLookCell[];
  /** Only on a `target` subject; a layer beneath it inherits nothing. */
  ribbon: QuickLookRibbonHead[] | null;
  /**
   * What the subject's row filter kept, and only when it carries one, so an
   * unfiltered account is the one this contract published before filters
   * existed.
   */
  rowFilter?: QuickLookRowFilter;
  /** The whole subject's scale, published under the same condition. */
  scale?: QuickLookScale;
  coverage: QuickLookCoverage;
  provenance: "accountDerived";
  /** Labels the account had to fold or omit, as terms the caption states. */
  notes: string[];
}

export interface QuickLookState {
  requestId: string;
  request: QuickLookRequest;
  data: QuickLookAccount | null;
  loading: boolean;
  error: string | null;
}

/**
 * The bounded Parquet level windows for one physical file. A Parquet Session
 * owns one of these; a Paimon Session owns one for the data file it has drilled
 * into, which is how the same level components serve both.
 */
export interface ParquetLevels {
  rowGroups: RowGroup[];
  rowGroupOffset: number;
  rowGroupLimit: number;
  rowGroupTotal: number;
  /** Lightweight structural labels accumulated from bounded arena projections. */
  columnPaths: Record<number, string>;
  columnChunks: Record<number, ColumnChunkPage>;
  /** Retains only the currently reachable bounded Page metadata window. */
  pages: Record<string, ParquetPagePage>;
}

export interface ParquetInspectorData extends ParquetLevels {
  targetKind: "parquetFile";
  overview: ParquetFileOverview | null;
  /**
   * Quick Look accounts this Session has projected, keyed by
   * `quickLookKey(request, fileReference)` (ADR-0087). One bounded zero-I/O
   * projection per subject; the map lives with the Session so a route change
   * inside the Tab never re-asks for a picture the Session already holds.
   */
  quickLook: Record<string, QuickLookState>;

  /** Retains only the current Route's bounded inline data window. */
  preview: InspectionPreviewState | null;
  /** One replaceable detail snapshot projected by the current physical Page Route. */
  pageDetail: InspectionPageDetailState | null;
  query: QueryResult | null;
}

export interface OrcInspectorData {
  targetKind: "orcFile";
  overview: OrcFileOverview | null;
  /**
   * Quick Look accounts this Session has projected, keyed by
   * `quickLookKey(request, fileReference)` (ADR-0087). One bounded zero-I/O
   * projection per subject; the map lives with the Session so a route change
   * inside the Tab never re-asks for a picture the Session already holds.
   */
  quickLook: Record<string, QuickLookState>;

  schema: BoundedPage<OrcSchemaNode> | null;
  stripes: BoundedPage<OrcStripe> | null;
  columns: Record<number, BoundedPage<OrcColumn>>;
  streams: Record<string, BoundedPage<OrcStream>>;
  streamDetails: Record<string, OrcStreamDetail>;
  streamDetail: InspectionOrcStreamDetailState | null;
  preview: InspectionPreviewState | null;
  pageDetail: null;
  query: QueryResult | null;
}

export interface AvroInspectorData {
  targetKind: "avroFile";
  overview: AvroFileOverview | null;
  /**
   * Quick Look accounts this Session has projected, keyed by
   * `quickLookKey(request, fileReference)` (ADR-0087). One bounded zero-I/O
   * projection per subject; the map lives with the Session so a route change
   * inside the Tab never re-asks for a picture the Session already holds.
   */
  quickLook: Record<string, QuickLookState>;

  header: AvroHeaderEvidence | null;
  schema: BoundedPage<AvroSchemaNode> | null;
  blocks: BoundedPage<AvroBlock> | null;
  blockDetails: Record<number, AvroBlockDetail>;
  blockDetail: InspectionAvroBlockDetailState | null;
  preview: InspectionPreviewState | null;
  pageDetail: null;
  query: QueryResult | null;
}

export interface CsvInspectorData {
  targetKind: "csvFile";
  overview: CsvFileOverview | null;
  /**
   * Quick Look accounts this Session has projected, keyed by
   * `quickLookKey(request, fileReference)` (ADR-0087). One bounded zero-I/O
   * projection per subject; the map lives with the Session so a route change
   * inside the Tab never re-asks for a picture the Session already holds.
   */
  quickLook: Record<string, QuickLookState>;

  preview: InspectionPreviewState | null;
  pageDetail: null;
  query: QueryResult | null;
}

/**
 * One Current Revision data-file address retained for the Tab Outline.
 *
 * The required identity and File Reference make this narrower than the
 * historical `data-file` Route: only an admitted physical child can own a
 * stable Outline structure branch.
 */
export type PaimonOutlineDataFileRoute = Extract<
  PaimonTableRoute,
  { page: "data-file" }
> & {
  dataFileIdentityReference: PaimonDataFileIdentityReference;
  fileReference: string;
};

/** A route-independent, bounded request for one Paimon child structure. */
export type PaimonOutlineStructureRequest =
  | {
      kind: "parquetRowGroups";
      dataFile: PaimonOutlineDataFileRoute;
      offset: number;
    }
  | {
      kind: "parquetColumnChunks";
      dataFile: PaimonOutlineDataFileRoute;
      rowGroup: number;
      offset: number;
    }
  | {
      kind: "parquetPages";
      dataFile: PaimonOutlineDataFileRoute;
      rowGroup: number;
      column: number;
      offset: number;
    }
  | {
      kind: "orcSchema";
      dataFile: PaimonOutlineDataFileRoute;
      offset: number;
    }
  | {
      kind: "orcStripes";
      dataFile: PaimonOutlineDataFileRoute;
      offset: number;
    }
  | {
      kind: "orcColumns";
      dataFile: PaimonOutlineDataFileRoute;
      stripe: number;
      offset: number;
    }
  | {
      kind: "orcStreams";
      dataFile: PaimonOutlineDataFileRoute;
      stripe: number;
      column: number;
      offset: number;
    }
  | {
      kind: "avroSchema";
      dataFile: PaimonOutlineDataFileRoute;
      offset: number;
    }
  | {
      kind: "avroBlocks";
      dataFile: PaimonOutlineDataFileRoute;
      offset: number;
    };

export type PaimonOutlineDataFileStructure =
  | {
      kind: "parquetFile";
      rowGroupPages: readonly BoundedPage<RowGroup>[];
      columnChunkPages: readonly {
        rowGroup: number;
        page: ColumnChunkPage;
      }[];
      pagePages: readonly ParquetPagePage[];
    }
  | {
      kind: "orcFile";
      schemaPages: readonly BoundedPage<OrcSchemaNode>[];
      stripePages: readonly BoundedPage<OrcStripe>[];
      columnPages: readonly {
        stripe: number;
        page: BoundedPage<OrcColumn>;
      }[];
      streamPages: readonly {
        stripe: number;
        column: number;
        page: BoundedPage<OrcStream>;
      }[];
    }
  | {
      kind: "avroFile";
      schemaPages: readonly BoundedPage<AvroSchemaNode>[];
      blockPages: readonly BoundedPage<AvroBlock>[];
    };

export interface PaimonOutlineDataFileProjection {
  dataFile: PaimonOutlineDataFileRoute;
  structure: PaimonOutlineDataFileStructure;
}

/**
 * Session-owned structure windows for the Tab Outline. They are independent
 * from the File Tab's mutable Editor Route and its route-local live evidence.
 */
export interface PaimonOutlineStructureProjection {
  files: readonly PaimonOutlineDataFileProjection[];
  pending: readonly PaimonOutlineStructureRequest[];
  errors: Readonly<Record<string, string>>;
}

export interface PaimonSessionProjection {
  currentRevision: PaimonCurrentRevisionRoot | null;
  currentRevisionRootPending: boolean;
  currentRevisionRootError: string | null;
  currentRevisionPage: PaimonAccountPage | null;
  currentRevisionPagePending: {
    requestId: string;
    request: PaimonAccountPageRequest;
  } | null;
  currentRevisionPageError: PaimonAccountPageFailure | null;
  outlineAccountPages: Record<string, PaimonAccountPage>;
  outlineStructure: PaimonOutlineStructureProjection;
  retainedText: Record<"snapshotJson" | "schemaJson", {
    committed: string | null;
    pending: boolean;
    error: string | null;
  }>;
  currentRevisionRawValue: {
    reference: string;
    data: PaimonRetainedValueWindow | null;
    pending: boolean;
    error: string | null;
  } | null;
  /** Phase 2A remains terminal in the Phase 0/1 frontend cut. */
  history: null;
  /** Phase 3 remains terminal in the Phase 0/1 frontend cut. */
  nonParquetPhysicalStructure: null;
}

export interface PaimonInspectorData {
  targetKind: "paimonTable";
  overview: PaimonTableOverview | null;
  /**
   * Quick Look accounts this Session has projected, keyed by
   * `quickLookKey(request, fileReference)` (ADR-0087). One bounded zero-I/O
   * projection per subject; the map lives with the Session so a route change
   * inside the Tab never re-asks for a picture the Session already holds.
   */
  quickLook: Record<string, QuickLookState>;

  sessionProjection: PaimonSessionProjection;
  manifests: PaimonManifestPage | null;
  manifestEntries: Record<string, PaimonManifestEntryPage>;
  /** The nested Parquet windows for the data file currently drilled into. */
  nested: ParquetLevels | null;
  /**
   * One currently addressed Paimon-owned ORC subject's retained native arena.
   *
   * `overview` stays omitted because that type carries Target identity and a
   * nested file is not a Target. What the decoder read about the file is not
   * Target identity, and it arrives beside the arena as `fileEvidence`.
   */
  nestedOrc:
    | (Omit<OrcInspectorData, "targetKind" | "overview" | "query" | "quickLook"> & {
        fileEvidence: OrcFileEvidence | null;
      })
    | null;
  /** One currently addressed Paimon-owned Avro subject's retained native arena. */
  nestedAvro:
    | (Omit<AvroInspectorData, "targetKind" | "overview" | "query" | "quickLook"> & {
        fileEvidence: AvroFileEvidence | null;
      })
    | null;
  preview: InspectionPreviewState | null;
  pageDetail: InspectionPageDetailState | null;
  query: QueryResult | null;
}

export interface IcebergInspectorData {
  targetKind: "icebergTable";
  overview: IcebergTableOverview | null;
  /**
   * Quick Look accounts this Session has projected, keyed by
   * `quickLookKey(request, fileReference)` (ADR-0087). One bounded zero-I/O
   * projection per subject; the map lives with the Session so a route change
   * inside the Tab never re-asks for a picture the Session already holds.
   */
  quickLook: Record<string, QuickLookState>;

  revisionRoot: IcebergRevisionRoot | null;
  revisionRootPending: boolean;
  revisionRootError: string | null;
  currentPage: IcebergPage | null;
  currentPagePending: { requestId: string; request: IcebergPageRequest } | null;
  currentPageError: string | null;
  outlinePages: Readonly<Record<string, IcebergPage>>;
  retainedValue: IcebergRetainedValueWindow | null;
  retainedValuePending: boolean;
  retainedValueError: string | null;
  nested: ParquetLevels | null;
  nestedOrc:
    | (Omit<OrcInspectorData, "targetKind" | "overview" | "query" | "quickLook"> & {
        fileEvidence: OrcFileEvidence | null;
      })
    | null;
  nestedAvro:
    | (Omit<AvroInspectorData, "targetKind" | "overview" | "query" | "quickLook"> & {
        fileEvidence: AvroFileEvidence | null;
      })
    | null;
  preview: InspectionPreviewState | null;
  pageDetail: InspectionPageDetailState | null;
  query: QueryResult | null;
}
export interface DeltaInspectorData {
  targetKind: "deltaTable";
  overview: DeltaTableOverview | null;
  /**
   * Quick Look accounts this Session has projected, keyed by
   * `quickLookKey(request, fileReference)` (ADR-0087). One bounded zero-I/O
   * projection per subject; the map lives with the Session so a route change
   * inside the Tab never re-asks for a picture the Session already holds.
   */
  quickLook: Record<string, QuickLookState>;

  revisionRoot: DeltaArenaRoot | null;
  revisionRootPending: boolean;
  revisionRootError: string | null;
  currentPage: DeltaPage | null;
  currentPageRequest: DeltaPageRequest | null;
  currentPagePending: { requestId: string; request: DeltaPageRequest } | null;
  currentPageError: string | null;
  outlinePages: Readonly<Record<string, DeltaPage>>;
  retainedRaw?: DeltaRetainedRawWindow | null;
  retainedRawPending?: boolean;
  retainedRawError?: string | null;
  nested: ParquetLevels | null;
  preview: InspectionPreviewState | null;
  pageDetail: InspectionPageDetailState | null;
  query: QueryResult | null;
}
export interface HudiInspectorData { targetKind:"hudiTable";overview:HudiTableOverview|null;quickLook:Record<string,QuickLookState>;revisionRoot:HudiArenaRoot|null;revisionRootPending:boolean;revisionRootError:string|null;currentPage:HudiAccountPage|null;currentPageRequest:HudiPageRequest|null;currentPagePending:{requestId:string;request:HudiPageRequest}|null;currentPageError:string|null;outlinePages:Readonly<Record<string,HudiAccountPage>>;retainedRaw:HudiRawWindow|null;retainedRawPending:boolean;retainedRawError:string|null;nested:ParquetLevels|null;preview:InspectionPreviewState|null;pageDetail:InspectionPageDetailState|null;query:QueryResult|null}

export type InspectorData =
  | ParquetInspectorData
  | OrcInspectorData
  | AvroInspectorData
  | CsvInspectorData
  | PaimonInspectorData
  | IcebergInspectorData
  | DeltaInspectorData
  | HudiInspectorData;

/** What every target's inspector can do, whatever its kind. */
export interface SharedInspectorActions {
  selectSection(section: SectionKey): void;
  loadPreview(scope: InspectionPreviewScope, offset: number): Promise<void>;
  dismissPreview(): void;
  updateQueryDraft(sql: string): void;
  runQuery(sql: string): Promise<void>;
  /** Cancel only the unfinished Query owned by this File Tab. */
  cancelQuery?(): Promise<void>;
  /**
   * Asks the Session for one Quick Look Account (ADR-0087).
   *
   * A page never calls this on mount — the Route asks, in
   * `useInspectionSessionIO` — so the one caller here is a reader opening a
   * folded range in place, which is a gesture and not a route.
   */
  loadQuickLook(request: QuickLookRequest): Promise<void>;
  /** Asks this subject's picture for the rows its cap hid. Tab state. */
  expandQuickLook(key: string): void;
  /** Points the Tab at one picture node or Outline node, or at none. */
  setQuickLookHover(key: string | null): void;
  /**
   * Narrows one target's picture to the rows whose label holds `text`
   * (ADR-0087, Phase 13).
   *
   * The key is the route's own unfiltered folded key, and the text is what the
   * reader typed: the Tab holds it at once so the input never lags a keystroke,
   * and the host asks the Session for the filtered subject it names. An empty
   * text is the whole target again.
   */
  setQuickLookRowFilter(key: string, text: string): void;
}

/** Navigation inside one physical Parquet file's levels. */
export interface ParquetLevelActions {
  loadRowGroupPage(offset: number): Promise<void>;
  selectRowGroup(ordinal: number): Promise<void>;
  loadColumnChunkPage(
    rowGroup: number,
    offset: number,
    owner?: "route" | "outline",
  ): Promise<void>;
  selectColumn(column: ColumnChunk): void;
  loadParquetPagePage(
    rowGroup: number,
    column: number,
    offset: number,
    owner?: "route" | "outline",
  ): Promise<void>;
  selectParquetPage(page: ParquetPage): void;
  /** Explicitly loads the bounded physical evidence for the current Page. */
  loadParquetPageDetail(
    rowGroup: number,
    column: number,
    page: number,
  ): Promise<void>;
  /** Clears only the File Tab's retained Page Detail and derived Tool context. */
  dismissPageDetail(): void;
}

export interface ParquetInspectorActions
  extends SharedInspectorActions, ParquetLevelActions {
  targetKind: "parquetFile";
  pickFile(): Promise<void>;
}

export interface OrcLevelActions {
  loadSchemaPage(offset: number): Promise<void>;
  loadStripePage(offset: number): Promise<void>;
  /**
   * One Stripe's Column window, and one Column's Stream window, without moving.
   *
   * `selectStripe` and `selectOrcColumn` navigate. The Outline needs the same
   * windows filled while the reader stays where they are — the address tree is
   * the format's, and it expands wherever the file is being read from.
   */
  loadOrcColumnPage(stripe: number, offset: number): Promise<void>;
  loadOrcStreamPage(stripe: number, column: number): Promise<void>;
  selectStripe(stripe: OrcStripe): Promise<void>;
  selectOrcColumn(column: OrcColumn): Promise<void>;
  selectOrcStream(stream: OrcStream): void;
  introspectOrcStream(stripe: number, stream: number, offset?: number): Promise<void>;
  dismissOrcStreamDetail(): void;
}

export interface OrcInspectorActions extends SharedInspectorActions, OrcLevelActions {
  targetKind: "orcFile";
}

export interface AvroLevelActions {
  loadAvroSchemaPage(offset: number): Promise<void>;
  loadAvroBlockPage(offset: number): Promise<void>;
  selectAvroBlock(block: AvroBlock): void;
  introspectAvroBlock(block: number): Promise<void>;
}

export interface AvroInspectorActions extends SharedInspectorActions, AvroLevelActions {
  targetKind: "avroFile";
}

export interface CsvInspectorActions extends SharedInspectorActions {
  targetKind: "csvFile";
}

export interface PaimonLevelActions {
  loadCurrentRevisionRoot(): Promise<void>;
  loadCurrentRevisionPage(
    request: PaimonAccountPageRequest,
    owner?: "route" | "outline",
  ): Promise<void>;
  loadOutlineStructure(request: PaimonOutlineStructureRequest): Promise<void>;
  /** Resolves one exact retained lineage member only after explicit activation. */
  revealMetadata(target: PaimonMetadataNavigationTarget): Promise<void>;
  revealDataFileIdentity(
    dataFileIdentityReference: PaimonDataFileIdentityReference,
    revealPath: PaimonDataFileRevealPath,
  ): Promise<void>;
  loadCurrentRevisionRawValue(retainedValueReference: string): Promise<void>;
  loadCurrentRevisionText(kind: "snapshotJson" | "schemaJson"): Promise<void>;
  loadManifestPage(offset: number): Promise<void>;
  selectManifest(manifest: string): Promise<void>;
  loadManifestEntryPage(manifest: string, offset: number): Promise<void>;
  selectDataFile(manifest: string, entry: PaimonManifestEntry): Promise<void>;
  loadSchemaPage(offset: number): Promise<void>;
  loadStripePage(offset: number): Promise<void>;
  selectStripe(stripe: OrcStripe): Promise<void>;
  selectOrcColumn(column: OrcColumn): Promise<void>;
  selectOrcStream(stream: OrcStream): void;
  introspectOrcStream(stripe: number, stream: number, offset?: number): Promise<void>;
  dismissOrcStreamDetail(): void;
  selectAvroBlock(block: AvroBlock): void;
  loadAvroSchemaPage(offset: number): Promise<void>;
  loadAvroBlockPage(offset: number): Promise<void>;
  introspectAvroBlock(block: number): Promise<void>;
  /** Open this data file as its own standalone Parquet Target in a new tab. */
  openDataFileAsTarget(entry: PaimonManifestEntry): Promise<void>;
  /** Open one Current Revision identity through its walk-minted reference. */
  openDataFileReferenceAsTarget(fileReference: string): Promise<void>;
}

export interface PaimonInspectorActions
  extends SharedInspectorActions, ParquetLevelActions, PaimonLevelActions {
  targetKind: "paimonTable";
}

export interface IcebergLevelActions {
  loadRevisionRoot(): Promise<void>;
  loadRevisionPage(request: IcebergPageRequest, owner?: "route" | "outline"): Promise<void>;
  loadRetainedValue(request: IcebergRetainedValueRequest): Promise<void>;
  loadSchemaPage(offset: number): Promise<void>;
  loadStripePage(offset: number): Promise<void>;
  selectStripe(stripe: OrcStripe): Promise<void>;
  selectOrcColumn(column: OrcColumn): Promise<void>;
  selectOrcStream(stream: OrcStream): void;
  introspectOrcStream(stripe: number, stream: number, offset?: number): Promise<void>;
  dismissOrcStreamDetail(): void;
  selectAvroBlock(block: AvroBlock): void;
  loadAvroSchemaPage(offset: number): Promise<void>;
  loadAvroBlockPage(offset: number): Promise<void>;
  introspectAvroBlock(block: number): Promise<void>;
  openMemberAsTarget(fileReference: string): Promise<void>;
}

export interface IcebergInspectorActions
  extends SharedInspectorActions, ParquetLevelActions, IcebergLevelActions {
  targetKind: "icebergTable";
}
export interface DeltaLevelActions {
  loadRevisionRoot(): Promise<void>;
  loadRevisionPage(request: DeltaPageRequest, owner?: "route" | "outline"): Promise<void>;
  loadRetainedRaw(request: DeltaRetainedRawRequest): Promise<void>;
  openMemberAsTarget(fileReference: string): Promise<void>;
}
export interface DeltaInspectorActions extends SharedInspectorActions, ParquetLevelActions, DeltaLevelActions {
  targetKind: "deltaTable";
}
export interface HudiLevelActions {
  loadRevisionRoot(): Promise<void>;
  loadRevisionPage(request: HudiPageRequest, owner?: "route" | "outline"): Promise<void>;
  loadRetainedRaw(request: HudiRawRequest): Promise<void>;
  openMemberAsTarget(fileRef: string): Promise<void>;
}
export interface HudiInspectorActions extends SharedInspectorActions, ParquetLevelActions, HudiLevelActions {
  targetKind: "hudiTable";
}

/**
 * Where one retained Current Revision reading leads.
 *
 * These arrive separately from `PaimonInspectorActions` because nothing here
 * reads a source: each is a destination, and which Route shape a reading earns
 * — plus which bounded page has to travel with it so the destination can
 * restore the collection the reference was read from — is knowledge the
 * navigation layer holds. The account views take the item a reader activated
 * and hand it straight back, so no view has to name a Route to offer a drill.
 */
export interface PaimonAccountDrills {
  openManifestOccurrence?(item: PaimonManifestOccurrenceItem): void;
  /** Replaces the retained page in place; a shared artifact has no page. */
  openManifestArtifact?(item: PaimonManifestArtifactItem): void;
  openManifestEntry?(item: PaimonManifestEntryItem): void;
  openDataFileIdentity?(item: PaimonDataFileIdentityItem): void;
  openPartition?(item: PaimonPartitionItem): void;
  openBucketCoordinate?(item: PaimonBucketCoordinateItem): void;
  openChangelogEntry?(item: PaimonChangelogEntryItem): void;
  openIndexEntry?(item: PaimonIndexEntryItem): void;
  openDeletionVector?(item: PaimonDeletionVectorItem): void;
  /**
   * Resolves the identity a Manifest claim names without leaving the claim:
   * the occurrence and the identity are separate evidence, and conflating them
   * is what the Current Revision account exists to prevent.
   */
  revealDataFileIdentity?(
    dataFileIdentityReference: PaimonDataFileIdentityReference,
    source?: PaimonDataFileRevealSource,
  ): void;
}

export type InspectorActions =
  | ParquetInspectorActions
  | OrcInspectorActions
  | AvroInspectorActions
  | CsvInspectorActions
  | PaimonInspectorActions
  | IcebergInspectorActions
  | DeltaInspectorActions
  | HudiInspectorActions;

export interface InspectorUiState {
  activeSection: SectionKey;
  selectedRowGroup: number | null;
  selectedColumn: ColumnChunk | null;
  queryDraft: string;
  busy:
    | "opening"
    | "row-groups"
    | "columns"
    | "pages"
    | "manifests"
    | "outline-pages"
    | "preview"
    | "query"
    | null;
  error: string | null;
  errorCategory: InspectorErrorCategory | null;
  /**
   * The `folded` account keys whose subjects the reader asked to see in full
   * (ADR-0087). Tab state rather than Session state: which of the two states of
   * detail a subject is read at is a reading posture, so it survives every move
   * within the Tab and dies with it.
   */
  quickLookExpanded: string[];
  /**
   * The one node the Tab is pointing at — a Quick Look head or cell key, or an
   * Outline node id. One id, so the picture, the Outline and the page's
   * collection can only ever ring the same node.
   */
  quickLookHover: string | null;
  /**
   * What a target's picture is narrowed by, keyed by the route's own unfiltered
   * folded key (ADR-0087, Phase 13). Tab state like the two above: a filter is
   * which rows the reader is looking for, and the filtered subject it names is
   * what the host asks the Session for.
   */
  quickLookRowFilter: Record<string, string>;
}

export type PaneId = string;

export type WorkspaceRootKind = "localDirectory" | "objectStore";

/** The Connection an object-store Root was mounted under; never a credential. */
export interface WorkspaceRootRemoteFacts {
  mountId: string;
  connectionId: string;
  connectionName: string;
  connectionRevision: string;
  transport: "httpsSystemTrust" | "httpCleartext";
}

/** Window-owned test-data generation. IDs authorize native operations; paths are display-only. */
export type GenerationScaleFactor = "0.001" | "0.01" | "0.1" | "1";
export type GenerationTable = "region" | "nation" | "supplier" | "customer" | "part" | "partsupp" | "orders" | "lineitem";
export type GenerationFormat = "parquet" | "avro" | "csv" | "paimon" | "iceberg" | "delta";
export type GenerationPhase = "preparing" | "generating" | "finalizing" | "completed" | "canceling" | "canceled" | "failed";
export type GenerationDestination =
  | { kind: "workspace"; rootId: string }
  | { kind: "selected"; directoryId: string };
export interface GenerationDirectory { directoryId: string; displayPath: string }
export type GenerationParquetCompression = "none" | "snappy" | "zstd" | "gzip";
export type GenerationBloomColumns = "none" | "keys" | "all";
export interface GenerationParquetOptions {
  rowGroupRows: number;
  pageKiB: number;
  pageRows: number;
  compression: GenerationParquetCompression;
  dictionary: boolean;
  statistics: "none" | "chunk" | "page";
  offsetIndex: boolean;
  bloomColumns: GenerationBloomColumns;
  bloomFpp: number;
}
export interface GenerationAvroOptions { blockKiB: number; codec: "null" | "deflate" | "snappy" | "zstandard" }
export interface GenerationCsvOptions { lineEnding: "lf" | "crlf"; quoteStyle: "necessary" | "always" }
export interface GenerationPaimonOptions {
  targetFileMiB: number;
  parquetBufferMiB: number;
  bucketCount: number;
  compression: GenerationParquetCompression | "lz4";
  metadataStats: "none" | "counts" | "full";
}
export interface GenerationTableParquetOptions { dataFileRows: number; parquet: GenerationParquetOptions }
export interface GenerationFormatOptions {
  parquet: GenerationParquetOptions;
  avro: GenerationAvroOptions;
  csv: GenerationCsvOptions;
  paimon: GenerationPaimonOptions;
  iceberg: GenerationTableParquetOptions;
  delta: GenerationTableParquetOptions;
}
export interface GenerationRequest {
  destination: GenerationDestination;
  directoryName: string;
  scaleFactor: GenerationScaleFactor;
  tables: GenerationTable[];
  formats: GenerationFormat[];
  formatOptions: GenerationFormatOptions;
}
export type GenerationErrorCode = "invalidRequest" | "busy" | "directoryUnavailable" | "destinationChanged" | "nameConflict" | "runtimeUnavailable" | "writeFailed" | "canceled" | "cleanupFailed" | "notFound";
export interface GenerationFailure { code: GenerationErrorCode; message: string }
export interface GeneratedOutput {
  outputId: string;
  table: GenerationTable;
  format: GenerationFormat;
  rowCount: number;
  bytes: number;
  displayPath: string;
  targetKind: FileOverview["targetKind"];
}
export interface GenerationSnapshot {
  jobId: string;
  /** Frozen compiled frontend producer for an accepted plugin generation. */
  plugin?: { pluginId: string; workerGroupId: string };
  phase: GenerationPhase;
  scaleFactor: GenerationScaleFactor;
  tables: GenerationTable[];
  formats: GenerationFormat[];
  formatOptions: GenerationFormatOptions;
  directoryName: string;
  destinationDisplayPath: string;
  currentTable: GenerationTable | null;
  currentFormat: GenerationFormat | null;
  rowsWritten: number;
  completedOutputs: number;
  totalOutputs: number;
  outputs: GeneratedOutput[];
  error: GenerationFailure | null;
}

/** A discovery boundary. It never owns an Inspection Session or evidence. */
export interface WorkspaceRoot {
  kind: WorkspaceRootKind;
  rootId: string;
  displayName: string;
  displayPath: string;
  /** Present only for an object-store Root. */
  remote?: WorkspaceRootRemoteFacts;
}

export type WorkspaceStructuralKind = "directory" | "file";
export type WorkspaceCandidateKind = ManagedBuildFormatId;
export type WorkspaceEntryRecognition =
  | { status: "checking" }
  | { status: "candidate"; targetKind: WorkspaceCandidateKind }
  | { status: "notTarget" }
  | { status: "unavailable"; code: string; retryable: boolean };

/** Opaque, read-only discovery reference returned by a Workspace Root. */
export interface WorkspaceEntry {
  entryId: string;
  parentEntryId?: string;
  structuralKind: WorkspaceStructuralKind;
  recognition: WorkspaceEntryRecognition;
  name: string;
  relativeDisplayPath: string;
}

export interface WorkspaceEntryPage {
  rootId: string;
  parentEntryId?: string;
  generation: number;
  items: WorkspaceEntry[];
  nextCursor?: string;
  truncated: boolean;
}

export interface WorkspaceEntryRecognitionBatch {
  rootId: string;
  generation: number;
  items: WorkspaceEntry[];
  remaining: number;
}

export type WorkspaceActivation =
  | {
      kind: "existing";
      sessionIds: string[];
      sourceRevision: string;
    }
  | { kind: "opened"; overview: FileOverview };

export type WorkspaceEntryLoadStatus =
  | "idle"
  | "loading"
  | "loaded"
  | "error";

export interface WorkspaceEntryCollectionBinding {
  status: WorkspaceEntryLoadStatus;
  items: WorkspaceEntryBinding[];
  nextCursor?: string;
  truncated: boolean;
  error: string | null;
}

export interface WorkspaceEntryBinding extends WorkspaceEntry {
  /** Direct children for any directory, including a Paimon table's own. */
  children: WorkspaceEntryCollectionBinding | null;
}

export interface WorkspaceRootBinding extends WorkspaceRoot {
  removing: boolean;
  entries: WorkspaceEntryCollectionBinding;
}

export interface WorkspaceEntryActivationOptions {
  mode: "focusOrOpen" | "fresh";
  /** Captured when the action starts so an async completion cannot drift panes. */
  targetPaneId: PaneId;
  /** Opening to the other column always performs a fresh native read. */
  openToSide?: boolean;
  /** Execute one SELECT * Run after this exact source has opened or been resolved. */
  query?: "selectAll";
}

export type ParquetFileRoute =
  | { page: "overview" }
  | { page: "schema" }
  | { page: "schema-field"; fieldId: string }
  | { page: "row-groups" }
  | { page: "row-group"; rowGroup: number }
  | { page: "column-chunk"; rowGroup: number; column: number }
  | {
      page: "page";
      rowGroup: number;
      column: number;
      parquetPage: number;
    }
  | {
      /** Read-only viewer for the bounded payload sample already retained. */
      page: "page-stored-payload";
      rowGroup: number;
      column: number;
      parquetPage: number;
    };

/** Only standalone Parquet Sessions admit a compiled plugin's private page. */
export interface PluginParquetFileRoute {
  page: "plugin";
  providerId: string;
  key: string;
}
export type StandaloneParquetFileRoute = ParquetFileRoute | PluginParquetFileRoute;

/**
 * One Paimon Table Target's Overview, its revision-scoped metadata routes, and
 * the build-scoped capabilities peer. Partition and bucket are attributes of
 * an entry, not levels of the native snapshot-to-data-file route.
 */
export type PaimonTableRoute =
  | { page: "overview" }
  | { page: "snapshot" }
  | { page: "schema" }
  | { page: "current-revision" }
  | { page: "capabilities" }
  | { page: "data-files" }
  | { page: "manifests" }
  | {
      page: "manifest";
      manifestOccurrenceReference?: PaimonManifestOccurrenceReference;
      /** Display ancestry only; route identity is the opaque occurrence reference. */
      manifest: string;
      manifestRole?: PaimonAccountManifestRole;
      declaringManifestList?: string;
      sourceOrdinal?: number;
      manifestArtifactReference?: PaimonManifestArtifactReference;
      accountRequest?: PaimonAccountPageRequest;
    }
  | {
      page: "manifest-entry";
      manifestEntryReference: PaimonManifestEntryReference;
      dataFileRevealPath?: Extract<PaimonDataFileRevealPath, { kind: "manifestEntry" }>;
      accountRequest?: PaimonAccountPageRequest;
    }
  | {
      page: "data-file";
      dataFileIdentityReference?: PaimonDataFileIdentityReference;
      /** Display label retained with the Route; never evidence identity. */
      dataFileName?: string;
      /** Historical Outline ancestry only; new Current Revision routes omit it. */
      manifest?: string;
      entry?: number;
      /** Present only when the validated walk authorized reading this file. */
      fileReference: string | null;
      /** Drilling deeper nests the Parquet route rather than restating it. */
      within: ParquetFileRoute | null;
      /** ORC and Avro keep their format-native hierarchy beside Parquet. */
      physical?:
        | { kind: "orcFile"; page: OrcFileRoute }
        | { kind: "avroFile"; page: AvroFileRoute }
        | null;
      /** Safe bounded lookup hint; never evidence identity or source authority. */
      accountRequest?: PaimonAccountPageRequest;
      /** Active Structure View ancestry; never source authority or evidence ownership. */
      revealPath?: PaimonDataFileRevealPath;
    }
  | {
      page: "layout";
      partitionReference?: PaimonPartitionReference;
      /** Display ancestry only; identity remains the opaque Partition Reference. */
      partitionLabel?: string;
      bucketReference?: PaimonBucketCoordinateReference;
      /** Display ancestry only; Bucket identity remains its opaque Reference. */
      bucketMode?: PaimonBucketCoordinateItem["mode"];
      bucketId?: number;
      accountRequest?: PaimonAccountPageRequest;
    }
  | {
      page: "changelog";
      manifestEntryReference?: PaimonManifestEntryReference;
      accountRequest?: PaimonAccountPageRequest;
    }
  | {
      page: "index";
      indexEntryReference?: PaimonIndexEntryReference;
      /** Display ancestry only; identity remains the opaque Index Entry Reference. */
      indexLabel?: string;
      accountRequest?: PaimonAccountPageRequest;
    }
  | {
      page: "deletion-vector";
      declarationReference: PaimonDeletionVectorReference;
      indexEntryReference: PaimonIndexEntryReference;
      /** Display ancestry only; identity remains the opaque Index Entry Reference. */
      indexLabel?: string;
      /** Display ancestry only; declaration identity remains its opaque Reference. */
      declaredFileName?: string;
      accountRequest?: PaimonAccountPageRequest;
    };

export type IcebergTableRoute =
  | { page: "overview" }
  | { page: "bound-snapshot" }
  | { page: "schema" }
  | { page: "partition-specs" }
  | { page: "sort-orders" }
  | { page: "manifest-occurrences" }
  | { page: "manifest-artifacts" }
  | {
      page: "manifest-occurrence";
      occurrenceRef: string;
      manifestRef: string;
      accountRequest?: IcebergPageRequest;
    }
  | { page: "manifest"; manifestRef: string; accountRequest?: IcebergPageRequest }
  | {
      page: "manifest-entry";
      entryRef: string;
      manifestRef: string;
      accountRequest?: IcebergPageRequest;
    }
  | { page: "file-identities" }
  | {
      page: "file-identity";
      identityRef: string;
      fileRef: string | null;
      fileName?: string;
      fileFormat?: IcebergFileIdentityItem["fileFormat"];
      content?: IcebergFileIdentityItem["content"];
      within: ParquetFileRoute | null;
      physical:
        | { kind: "orcFile"; page: OrcFileRoute }
        | { kind: "avroFile"; page: AvroFileRoute }
        | null;
      accountRequest?: IcebergPageRequest;
    }
  | { page: "retained-value"; valueRef: string; accountRequest?: IcebergPageRequest };

export type DeltaTableRoute =
  | { page: "overview" }
  | { page: "bound-version" }
  | { page: "protocol" }
  | { page: "metadata" }
  | { page: "capabilities" }
  | { page: "log-artifacts"; request?: DeltaPageRequest }
  | { page: "log-artifact"; artifactRef: string; request: DeltaPageRequest }
  | { page: "retained-raw"; artifactRef: string; request: DeltaPageRequest }
  | { page: "action-occurrences"; request?: DeltaPageRequest }
  | { page: "action-occurrence"; actionRef: string; request: DeltaPageRequest }
  | { page: "cdf"; request?: DeltaPageRequest }
  | { page: "cdf-file"; actionRef: string; fileReference: string; fileName?: string; within: ParquetFileRoute | null; request: DeltaPageRequest }
  | { page: "active-files"; request?: DeltaPageRequest }
  | { page: "active-file"; fileReference: string; fileName?: string; within: ParquetFileRoute | null; request: DeltaPageRequest }
  | { page: "partition-values"; fileReference: string; request: DeltaPageRequest }
  | { page: "statistics"; fileReference: string; request: DeltaPageRequest }
  | { page: "deletion-vector"; fileReference: string; request: DeltaPageRequest }
  | { page: "tombstones"; request?: DeltaPageRequest }
  | { page: "tombstone"; tombstoneRef: string; request: DeltaPageRequest }
  | { page: "provider-inventory"; request?: DeltaPageRequest };
export type HudiTableRoute={page:"overview"}|{page:"bound-instant"}|{page:"table-contract"}|{page:"operations"}|{page:"capabilities"}|{page:"provider-inventory"}|{page:"resource-account"}|{page:"timeline";request?:HudiPageRequest}|{page:"instant-metadata";request?:HudiPageRequest}|{page:"partitions";request?:HudiPageRequest}|{page:"file-groups";request?:HudiPageRequest}|{page:"file-slices";request?:HudiPageRequest}|{page:"artifacts";request?:HudiPageRequest}|{page:"artifact";artifactRef:string;request:HudiPageRequest}|{page:"log-blocks";request?:HudiPageRequest}|{page:"active-base-files";request?:HudiPageRequest}|{page:"active-base-file";fileRef:string;fileName?:string;within:ParquetFileRoute|null;request:HudiPageRequest}|{page:"raw-values";request?:HudiPageRequest}|{page:"raw-value";valueRef:string;request:HudiPageRequest};


export type FileRoute =
  | { kind: "parquetFile"; page: StandaloneParquetFileRoute }
  | { kind: "orcFile"; page: OrcFileRoute }
  | { kind: "avroFile"; page: AvroFileRoute }
  | { kind: "csvFile"; page: CsvFileRoute }
  | { kind: "paimonTable"; page: PaimonTableRoute }
  | { kind: "icebergTable"; page: IcebergTableRoute }
  | { kind: "deltaTable"; page: DeltaTableRoute }
  | { kind: "hudiTable"; page: HudiTableRoute };

/**
 * Which family of per-entry framing a Stream entries page accounts for.
 *
 * Storage framing stays on the Stream page itself as its one deepest account;
 * these two are the families that had to leave it, because a page states one
 * most-detailed account and states it last (ADR-0077).
 */
export type OrcStreamEntryFamily = "rowIndex" | "bloom";

export type OrcFileRoute =
  | { page: "overview" }
  | { page: "schema" }
  | { page: "stripes" }
  | { page: "stripe"; stripe: number }
  | { page: "stripe-streams"; stripe: number }
  | { page: "column"; stripe: number; column: number }
  | { page: "stream"; stripe: number; stream: number }
  | { page: "stream-entries"; stripe: number; stream: number; family: OrcStreamEntryFamily }
  | { page: "stream-stored-payload"; stripe: number; stream: number };

export type AvroFileRoute =
  | { page: "overview" }
  | { page: "header" }
  | { page: "schema" }
  | { page: "blocks" }
  | { page: "block"; block: number }
  | { page: "block-stored-payload"; block: number };

export type CsvFileRoute = { page: "overview" } | { page: "contract" };

export type RunRoutePage =
  | "summary"
  | "plans"
  | "query-scan-account"
  | "results"
  | "arrow";

/** A complete plugin's own Run page; the host owns only producer-qualified addressing. */
export interface PluginRunRoute {
  root: "run";
  page: "plugin";
  providerId: string;
  key: string;
}

export type InspectionRoute =
  | { root: "file"; file: FileRoute }
  /**
   * What the Session is bound to, and how that binding was computed (ADR-0109).
   *
   * A root rather than a page under `file` because it is not a reading of the
   * target's structure: the same page answers for all eight target kinds, and
   * its subject is the Revision string itself — a Session-scoped fact the
   * identity bar already prints and nothing else explains.
   */
  | { root: "revision" }
  | { root: "query" }
  | { root: "run"; page: RunRoutePage }
  | PluginRunRoute;

export interface InspectionSessionReference {
  sessionId: string;
  targetKind: TargetKind;
  sourceName: string;
  sourcePath: string;
  sourceRevision: string;
  fileSize: number;
  modifiedAt: string;
  openedAt: string;
  duplicateOrdinal: number;
  /** Live, or lost once the directory proved this Session's Worker epoch ended. */
  presentation: SessionPresentationState;
  resourceReport: SessionResourceReportState;
}

export type FileTabRoute = Exclude<InspectionRoute, { root: "run" }>;
export type RunTabRoute = Extract<InspectionRoute, { root: "run" }>;

/** Accepted query input and a Window-local monotonic clock, not engine progress. */
export interface QueryExecutionProgress {
  /** The submitted statement, independent of later edits to the SQL draft. */
  sql: string | null;
  /** performance.now() at acceptance; null if only lifecycle status is known. */
  startedAtMillis: number | null;
  /** One local attempt identity fences late status and result callbacks. */
  attemptId?: string;
  /** Exact native state, without a synthetic percentage or ETA. */
  reading?: QueryExecutionReading;
  /** Intent is visible before the host has acknowledged cancellation. */
  cancelRequested?: boolean;
}

export interface QueryExecutionReading {
  state: "unseen" | "queued" | "running" | "awaitingCredentials" | "canceling";
  phase: string | null;
  completed: string | null;
  total: string | null;
}

export type InspectionTabBinding = InspectionSessionReference & {
  hasError: boolean;
  closing: boolean;
} & (
  | {
      tabId: string;
      kind: "file";
      route: FileTabRoute;
      /** Present only while this File Tab owns an executing query. */
      queryProgress?: QueryExecutionProgress;
    }
  | {
      tabId: string;
      kind: "run";
      route: RunTabRoute;
      runId: string;
      /** Exact producer retained by this immutable Run Tab. */
      producer: WorkerPresentationBinding | null;
    }
);

/**
 * A Window-owned test-data generation shown as its own Tab (ADR-0092).
 *
 * It references no Inspection Session: the Tab holds its own copy of the
 * bounded generation snapshot, the way a Run Tab holds one immutable
 * `QueryResult`. The copy keeps following the live generation until it ends
 * and is frozen from then on, so a later batch never rewrites an older Tab.
 */
export interface GenerationTabBinding {
  tabId: string;
  kind: "generation";
  jobId: string;
  snapshot: GenerationSnapshot;
  /** A failed generation is this Tab's error; nothing else can set one. */
  hasError: boolean;
  /** A generation Tab releases no native Session, so it never waits to close. */
  closing: false;
}

/** A source Open is not a Session until native publication succeeds. */
export interface OpeningTabBinding {
  tabId: string;
  kind: "opening";
  openRequestId: string;
  target: OpeningTarget;
  attempt: WorkspaceOpenAttempt | null;
  /**
   * The Open deadline native froze for this attempt at dispatch, in seconds.
   *
   * Reported by the snapshot rather than read from settings while rendering:
   * the setting is `nextOpen`, and a request can wait in the queue across an
   * edit, so the renderer inferring it from the current document would state a
   * bound native is not running under (ADR-0117). `null` until the first
   * snapshot that carries one — a queued request has no frozen policy yet —
   * which keeps elapsed a bare reading rather than one over a guessed whole.
   */
  deadlineSeconds: number | null;
  /** The held phase reading, or `null` before any count has meant something. */
  heldPhaseUnits: OpeningPhaseUnits | null;
  /**
   * Whether this Open can still be asked to stop.
   *
   * Derived once here so the page's own action and the Tab's ✕ cannot disagree
   * with the reducer about it — three separate expressions keyed on
   * `snapshot.status` are how both controls came to be dead for the whole
   * pre-first-poll window while the ✕ still announced itself as "Cancel".
   */
  cancellable: boolean;
  failure: string | null;
  hasError: boolean;
  closing: boolean;
}

export type WorkspaceTabBinding = InspectionTabBinding | GenerationTabBinding | OpeningTabBinding;

export interface InspectionSessionBinding {
  tab: InspectionTabBinding;
  route: InspectionRoute;
  data: InspectorData;
  /** Run Tab-owned immutable content, separate from Session data projection. */
  runSnapshot?: RetainedRun | null;
  /** Per-Run page keys, not the plugin's larger declaration. */
  runPages?: readonly string[] | null;
  /** Frozen producer, including minimum-Open plugins without a data overview. */
  producer?: WorkerPresentationBinding | null;
  /** Bounded Session evidence loaded lazily by the shared Outline. */
  outline?: {
    pages: Record<string, ParquetPagePage>;
    pendingColumn: {
      rowGroup: number;
      offset: number;
    } | null;
    pendingPage: {
      rowGroup: number;
      column: number;
      offset: number;
    } | null;
  };
  /** Session-owned latest successful Run; distinct from a Run Tab's snapshot. */
  latestRun: RetainedRun | null;
  ui: InspectorUiState;
  actions: InspectorActions;
}

export interface WorkspacePaneBinding {
  id: PaneId;
  tabs: WorkspaceTabBinding[];
  activeTabId: string | null;
  /** The active Tab's Session, when the active Tab is a File or Run Tab. */
  activeSession: InspectionSessionBinding | null;
  /** The active Tab itself, when it is a generation Tab. Never both. */
  activeGeneration: GenerationTabBinding | null;
}

export type WorkspaceSplitDirection = "up" | "down" | "left" | "right";

export type WorkspaceSplitNode =
  | { kind: "pane"; paneId: PaneId }
  | {
      kind: "split";
      id: string;
      orientation: "horizontal" | "vertical";
      ratio: number;
      first: WorkspaceSplitNode;
      second: WorkspaceSplitNode;
    };

/**
 * What an Open command needs to know about the window it was invoked from.
 * The Workspace owner runs every action, so an Editor Window's Command Center
 * states its own native window label and the native picker presents its sheet
 * there instead of on the owner (ADR-0121). Omitted, and in the Browser Mock,
 * the shell falls back to the calling window.
 */
export interface SourceOpenPresentation {
  presentingWindow?: string;
}

export interface InspectorWorkspaceActions {
  /** One drag transaction owner shared by this Workspace's presentation windows. */
  nativeTabDrag?: NativeWorkspaceTabDrag;
  openFormat(formatId: ManagedBuildFormatId, options?: SourceOpenPresentation): Promise<void>;
  openFile(options?: SourceOpenPresentation): Promise<void>;
  openOrc(options?: SourceOpenPresentation): Promise<void>;
  openAvro(options?: SourceOpenPresentation): Promise<void>;
  openCsv(options?: SourceOpenPresentation): Promise<void>;
  /** The picker entry point; the Explorer's is `activateWorkspaceEntry`. */
  openPaimonTable(options?: SourceOpenPresentation): Promise<void>;
  openIcebergTable(options?: SourceOpenPresentation): Promise<void>;
  openDeltaTable(options?: SourceOpenPresentation): Promise<void>;
  openHudiTable(options?: SourceOpenPresentation):Promise<void>;
  openGeneratedTarget(jobId: string, outputId: string): Promise<void>;
  /**
   * Show one generation as a Tab in the active Pane. A Tab already showing
   * that job is activated rather than duplicated.
   */
  openGenerationTab(snapshot: GenerationSnapshot): void;
  pickWorkspaceRoot(): Promise<void>;
  loadWorkspaceEntries(
    rootId: string,
    parentEntryId?: string,
    cursor?: string,
  ): Promise<void>;
  activateWorkspaceEntry(
    rootId: string,
    entryId: string,
    options: WorkspaceEntryActivationOptions,
  ): Promise<void>;
  removeWorkspaceRoot(rootId: string): Promise<boolean>;
  openMountedRoot(
    mountId: string,
    disposition: "focusOrOpen" | "newWindow",
  ): Promise<void>;
  cancelOpenAttempt(openRequestId: string): Promise<void>;
  /**
   * Ask for a failed Open's source again from its own Tab. A no-op for an Open
   * with no replayable origin — a native picker's request is its dialog.
   */
  retryFailedOpen(tabId: string): Promise<void>;
  activatePane(paneId: PaneId): void;
  activateTab(paneId: PaneId, tabId: string): void;
  closeTab(tabId: string): Promise<void>;
  moveTab(tabId: string, targetPaneId: PaneId, targetIndex?: number): void;
  /**
   * Tear one Tab off this window. The pointer is where the reader let go, in
   * screen coordinates; the Editor Window host decides from it whether that is
   * an existing window of this Workspace or a new one.
   */
  moveTabToNewWindow?(tabId: string, pointer?: { screenX: number; screenY: number }): void;
  /**
   * Resolve an unconsumed native drag using the OS cursor and window bounds.
   * The grab offset is where the reader held the Tab and how big it measured,
   * in CSS pixels from its top-left corner, so a new window's first Tab lands
   * under the ghost and the window grows out of it.
   */
  moveTabAtNativePointer?(
    tabId: string, grab?: { x: number; y: number; width: number; height: number },
  ): void;
  /** Offered only inside an Editor Window: one Tab back to the owner. */
  moveTabToMainWindow?(tabId: string): void;
  /** Offered only inside an Editor Window: every Tab back, and close it. */
  returnToMainWindow?(): void;
  splitTab(
    tabId: string,
    targetPaneId: PaneId,
    direction: WorkspaceSplitDirection,
  ): void;
  movePaneGroup(sourcePaneId: PaneId, targetPaneId: PaneId): void;
  splitPaneGroup(
    sourcePaneId: PaneId,
    targetPaneId: PaneId,
    direction: WorkspaceSplitDirection,
  ): void;
  openLatestRevision(
    tabId: string,
    target: "current" | "other-column",
  ): Promise<void>;
  /**
   * Replace a lost File Tab in its exact slot with a fresh Session of the same
   * source, keeping SQL and validated route intent only. Requestable only once
   * the Worker can take a request again; Worker retry alone reopens nothing.
   */
  reopenLostSession(tabId: string): Promise<void>;
  dismissError(sessionId?: string): void;
  navigate(tabId: string, route: InspectionRoute): void;
  setSplitRatio(splitId: string, ratio: number): void;
}

export interface WorkbenchProps {
  auxiliaryWindow?: boolean;
  /** The Workspace owner's one generation controller; children follow it. */
  generatorController: GeneratorController;
  browserPreview?: boolean;
  workspaceRoot: WorkspaceRootBinding | null;
  panes: WorkspacePaneBinding[];
  layout: WorkspaceSplitNode;
  activePaneId: PaneId;
  /** Root discovery is in flight; see `InspectorWorkspaceState`. */
  rootSelectionInFlight: boolean;
  runningSessionIds: readonly string[];
  error: string | null;
  errorCategory: InspectorErrorCategory | null;
  workspaceActions: InspectorWorkspaceActions;
}
