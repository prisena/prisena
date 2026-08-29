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

export interface SchemaField {
  id: string;
  name: string;
  logicalType: string;
  physicalType: string;
  repetition: "REQUIRED" | "OPTIONAL" | "REPEATED";
  fieldId?: number;
  children?: SchemaField[];
}

/**
 * Which kind of Inspection Target a Session resolved. Every payload that can
 * describe more than one kind carries it, and consumers switch on it. Never
 * infer a target's kind from which fields happen to be present.
 */
export type TargetKind = "parquetFile" | "orcFile" | "avroFile" | "csvFile" | "paimonTable";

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
}

export interface ParquetFileOverview extends InspectionTargetIdentity {
  targetKind: "parquetFile";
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

export type FileOverview = ParquetFileOverview | OrcFileOverview | AvroFileOverview | CsvFileOverview | PaimonTableOverview;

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
  metadataSourceReadBytes: number;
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
  status: "running" | "canceling" | "succeeded" | "failed" | "canceled";
  progress: OpenAttemptProgress;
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

export type ParquetPreviewSemantics =
  | "logicalRows"
  | "columnValues"
  | "pageRows"
  /**
   * The rows as one Paimon data file stores them, before merge, delete-marker
   * application, deletion-vector masking, or schema-evolution mapping, and
   * including Paimon system columns. Evidence about the file, not the table.
   */
  | "physicalFileRows";

export interface ParquetRowsPreview {
  kind: "rows";
  evidenceOrigin: "native" | "browserMock";
  semantics: ParquetPreviewSemantics;
  offset: number;
  limit: number;
  total: number;
  columns: ResultColumn[];
  rows: Array<Array<string | number | boolean | null>>;
  /** Native Row Group ownership for each retained row; not a projected data column. */
  rowGroupOrdinals: number[];
  /**
   * Physical Page ownership for each retained row. `null` means this Preview
   * scope does not carry a trustworthy Page-to-row mapping; it is never guessed.
   */
  pageOrdinals: Array<number | null>;
  /** Offset within the owning physical Page; null when ownership is unproven. */
  pageRowOffsets: Array<number | null>;
  capturedLeafColumns: number;
  totalLeafColumns: number;
  byteLimited: boolean;
  rowRangeSource?: ParquetPageRowRangeSource;
  warnings: string[];
  /** Replaced together with this Preview slot; never accumulated as history. */
  remoteReadSummary?: RemoteReadSummary;
}

export interface ParquetUnavailablePreview {
  kind: "unavailable";
  evidenceOrigin: "native" | "browserMock";
  code: string;
  message: string;
  warnings: string[];
  remoteReadSummary?: RemoteReadSummary;
}

export type ParquetDataPreview =
  | ParquetRowsPreview
  | ParquetUnavailablePreview;

export interface InspectionPreviewState {
  requestId: string;
  scope: ParquetPreviewScope;
  scopeKey: string;
  offset: number;
  limit: number;
  data: ParquetDataPreview | null;
  loading: boolean;
  error: string | null;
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
  /** Retains only the current Route's bounded inline data window. */
  preview: InspectionPreviewState | null;
  /** One replaceable detail snapshot projected by the current physical Page Route. */
  pageDetail: InspectionPageDetailState | null;
  query: QueryResult | null;
}

export interface OrcInspectorData {
  targetKind: "orcFile";
  overview: OrcFileOverview | null;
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
  currentRevisionPageError: string | null;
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
    | (Omit<OrcInspectorData, "targetKind" | "overview" | "query"> & {
        fileEvidence: OrcFileEvidence | null;
      })
    | null;
  /** One currently addressed Paimon-owned Avro subject's retained native arena. */
  nestedAvro:
    | (Omit<AvroInspectorData, "targetKind" | "overview" | "query"> & {
        fileEvidence: AvroFileEvidence | null;
      })
    | null;
  preview: InspectionPreviewState | null;
  pageDetail: InspectionPageDetailState | null;
  query: QueryResult | null;
}

export type InspectorData = ParquetInspectorData | OrcInspectorData | AvroInspectorData | CsvInspectorData | PaimonInspectorData;

/** What every target's inspector can do, whatever its kind. */
export interface SharedInspectorActions {
  selectSection(section: SectionKey): void;
  loadPreview(scope: ParquetPreviewScope, offset: number): Promise<void>;
  dismissPreview(): void;
  updateQueryDraft(sql: string): void;
  runQuery(sql: string): Promise<void>;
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

export interface OrcInspectorActions extends SharedInspectorActions {
  targetKind: "orcFile";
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

export interface AvroInspectorActions extends SharedInspectorActions {
  targetKind: "avroFile";
  loadAvroSchemaPage(offset: number): Promise<void>;
  loadAvroBlockPage(offset: number): Promise<void>;
  selectAvroBlock(block: AvroBlock): void;
  introspectAvroBlock(block: number): Promise<void>;
}

export interface CsvInspectorActions extends SharedInspectorActions {
  targetKind: "csvFile";
}

export interface PaimonInspectorActions
  extends SharedInspectorActions, ParquetLevelActions {
  targetKind: "paimonTable";
  loadCurrentRevisionRoot(): Promise<void>;
  loadCurrentRevisionPage(
    request: PaimonAccountPageRequest,
    owner?: "route" | "outline",
  ): Promise<void>;
  loadOutlineStructure(request: PaimonOutlineStructureRequest): Promise<void>;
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
  openManifestOccurrence(item: PaimonManifestOccurrenceItem): void;
  /** Replaces the retained page in place; a shared artifact has no page. */
  openManifestArtifact(item: PaimonManifestArtifactItem): void;
  openManifestEntry(item: PaimonManifestEntryItem): void;
  openDataFileIdentity(item: PaimonDataFileIdentityItem): void;
  openPartition(item: PaimonPartitionItem): void;
  openBucketCoordinate(item: PaimonBucketCoordinateItem): void;
  openChangelogEntry(item: PaimonChangelogEntryItem): void;
  openIndexEntry(item: PaimonIndexEntryItem): void;
  openDeletionVector(item: PaimonDeletionVectorItem): void;
  /**
   * Resolves the identity a Manifest claim names without leaving the claim:
   * the occurrence and the identity are separate evidence, and conflating them
   * is what the Current Revision account exists to prevent.
   */
  revealDataFileIdentity(
    dataFileIdentityReference: PaimonDataFileIdentityReference,
    source?: PaimonDataFileRevealSource,
  ): void;
}

export type InspectorActions =
  | ParquetInspectorActions
  | OrcInspectorActions
  | AvroInspectorActions
  | CsvInspectorActions
  | PaimonInspectorActions;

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
}

export type PaneId = string;

export type WorkspaceRootKind = "localDirectory" | "objectStore";

/** A discovery boundary. It never owns an Inspection Session or evidence. */
export interface WorkspaceRoot {
  kind: WorkspaceRootKind;
  rootId: string;
  displayName: string;
  displayPath: string;
}

export type WorkspaceStructuralKind = "directory" | "file";
export type WorkspaceCandidateKind = "parquet" | "orc" | "avro" | "csv" | "paimon";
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


export type FileRoute =
  | { kind: "parquetFile"; page: ParquetFileRoute }
  | { kind: "orcFile"; page: OrcFileRoute }
  | { kind: "avroFile"; page: AvroFileRoute }
  | { kind: "csvFile"; page: CsvFileRoute }
  | { kind: "paimonTable"; page: PaimonTableRoute };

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

export type InspectionRoute =
  | { root: "file"; file: FileRoute }
  | { root: "query" }
  | { root: "run"; page: RunRoutePage };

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
}

export type FileTabRoute = Exclude<InspectionRoute, { root: "run" }>;
export type RunTabRoute = Extract<InspectionRoute, { root: "run" }>;

export type InspectionTabBinding = InspectionSessionReference & {
  hasError: boolean;
  closing: boolean;
} & (
  | {
      tabId: string;
      kind: "file";
      route: FileTabRoute;
    }
  | {
      tabId: string;
      kind: "run";
      route: RunTabRoute;
      runId: string;
    }
);

export interface InspectionSessionBinding {
  tab: InspectionTabBinding;
  route: InspectionRoute;
  data: InspectorData;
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
  latestRun: QueryResult | null;
  ui: InspectorUiState;
  actions: InspectorActions;
}

export interface WorkspacePaneBinding {
  id: PaneId;
  tabs: InspectionTabBinding[];
  activeTabId: string | null;
  activeSession: InspectionSessionBinding | null;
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

export interface InspectorWorkspaceActions {
  openFile(): Promise<void>;
  openOrc(): Promise<void>;
  openAvro(): Promise<void>;
  openCsv(): Promise<void>;
  /** The picker entry point; the Explorer's is `activateWorkspaceEntry`. */
  openPaimonTable(): Promise<void>;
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
  cancelOpenAttempt(): Promise<void>;
  activatePane(paneId: PaneId): void;
  activateTab(paneId: PaneId, tabId: string): void;
  closeTab(tabId: string): Promise<void>;
  moveTab(tabId: string, targetPaneId: PaneId, targetIndex?: number): void;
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
  dismissError(sessionId?: string): void;
  navigate(tabId: string, route: InspectionRoute): void;
  setSplitRatio(splitId: string, ratio: number): void;
}

export interface WorkbenchProps {
  browserPreview?: boolean;
  workspaceRoot: WorkspaceRootBinding | null;
  panes: WorkspacePaneBinding[];
  layout: WorkspaceSplitNode;
  activePaneId: PaneId;
  opening: boolean;
  openAttempt: WorkspaceOpenAttempt | null;
  runningSessionId: string | null;
  error: string | null;
  errorCategory: InspectorErrorCategory | null;
  workspaceActions: InspectorWorkspaceActions;
}
