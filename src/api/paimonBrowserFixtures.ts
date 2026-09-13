import type {
  PaimonAccountItemLocationRequest,
  PaimonAccountPage,
  PaimonAccountPageKind,
  PaimonAccountPageParent,
  PaimonAccountPageRequest,
  PaimonCurrentRevisionRoot,
  PaimonTableOverview,
} from "../types";
import {
  normalizePaimonAccountPage,
  normalizePaimonCurrentRevisionRoot,
  normalizePaimonLocatedAccountPage,
  PAIMON_ARTIFACT_FAMILIES,
  PAIMON_ARTIFACT_SURFACES,
  PAIMON_DEPENDENCY_REVISION,
  phaseOneCapabilityDisposition,
} from "./paimonDecode";
import { mockPaimonOrcFileReference } from "./formatBrowserFixtures";
import { mockPaimonParquetIdentity } from "../mockData";

/**
 * The window the mock reads a whole collection in when it has to find an
 * ordinal. It is the page rule's own maximum, and the mock's collections are
 * single-digit, so one window always holds all of one of them.
 */
const PAIMON_MOCK_WHOLE_COLLECTION_LIMIT = 500;

/**
 * The one wire field each collection's items are addressed by, which is the
 * native `PaimonAccountItem::reference` accessor's own choice.
 */
const PAIMON_MOCK_ITEM_REFERENCE_FIELDS: Record<PaimonAccountPageKind, string> = {
  manifestOccurrences: "manifestOccurrenceReference",
  manifestArtifacts: "manifestArtifactReference",
  manifestEntries: "manifestEntryReference",
  dataFileIdentities: "dataFileIdentityReference",
  partitions: "partitionReference",
  bucketCoordinates: "bucketCoordinateReference",
  changelogEntries: "manifestEntryReference",
  indexEntries: "indexEntryReference",
  deletionVectors: "deletionVectorDeclarationReference",
};

function arenaFor(sessionId: string) {
  return sessionId.replace(/[^A-Za-z0-9._-]/g, "-") || "browser";
}

function ref(namespace: string, arena: string, ordinal: number) {
  return `paimon-${namespace}-${arena}-${ordinal.toString(16)}`;
}

/** Browser-only counterpart of the Session arena's walk-minted authority. */
export function browserPaimonOwnsParquetFileReference(
  overview: PaimonTableOverview,
  fileReference: string,
): boolean {
  return fileReference === ref("file", arenaFor(overview.sessionId), 0);
}

/** Browser-only counterpart of every format-native child authority. */
export function browserPaimonOwnsFileReference(
  overview: PaimonTableOverview,
  fileReference: string,
): boolean {
  return browserPaimonOwnsParquetFileReference(overview, fileReference)
    || fileReference === mockPaimonOrcFileReference;
}

function provenance(
  className: "sourceArtifact" | "decoderNative" | "accountDerived" | "providerDerived",
  supportingReferences: string[] = [],
) {
  void supportingReferences;
  return {
    kind: className,
    producer: className === "accountDerived" ? "prisena-paimon" : "paimon",
    version: className === "accountDerived"
      ? "current-revision-v1"
      : "0.4.0+403a2b2",
    immutableRevision: className === "decoderNative"
      ? "403a2b2e9bfc4ea66cd7e633619f1460efd18bc8"
      : undefined,
  };
}

function complete(total: number, limit = 20_000) {
  return { status: "complete", examined: total, retained: total, omitted: 0, limit };
}

function retainedTextSummary(
  overview: PaimonTableOverview,
  kind: "snapshotJson" | "schemaJson",
) {
  const value = kind === "snapshotJson" ? overview.snapshotJson : overview.schemaJson;
  if (value === undefined) return null;
  const previewUtf8 = value.slice(0, 160);
  return {
    retainedValueReference:
      `paimon-retained-value-${arenaFor(overview.sessionId)}-${kind === "snapshotJson" ? "0" : "1"}`,
    kind,
    totalBytes: new TextEncoder().encode(value).byteLength,
    previewUtf8,
    previewTruncated: previewUtf8.length < value.length,
  };
}

export function browserPaimonRetainedText(
  overview: PaimonTableOverview,
  retainedValueReference: string,
): { kind: string; value: string } | null {
  for (const kind of ["snapshotJson", "schemaJson"] as const) {
    const summary = retainedTextSummary(overview, kind);
    if (summary?.retainedValueReference === retainedValueReference) {
      const value = kind === "snapshotJson" ? overview.snapshotJson : overview.schemaJson;
      return value === undefined ? null : { kind, value };
    }
  }
  const arena = arenaFor(overview.sessionId);
  const retained = new Map<string, { kind: string; value: string }>([
    [ref("retained-value", arena, 2), {
      kind: "manifestEntryJson",
      value: "{\"kind\":\"ADD\",\"mock\":true}",
    }],
    [ref("retained-value", arena, 3), {
      kind: "paimonPartitionBinaryRow",
      value: "0165617374",
    }],
    [ref("retained-value", arena, 4), {
      kind: "paimonPartitionBinaryRow",
      value: "0177657374",
    }],
    [ref("retained-value", arena, 5), {
      kind: "paimonIndexManifestEntryJson",
      value: "{\"indexType\":\"DELETION_VECTOR\",\"mock\":true}",
    }],
    [ref("retained-value", arena, 6), {
      kind: "paimonManifestFileMetaJson",
      value: "{\"role\":\"base\",\"mock\":true}",
    }],
    [ref("retained-value", arena, 7), {
      kind: "paimonManifestFileMetaJson",
      value: "{\"role\":\"delta\",\"mock\":true}",
    }],
    [ref("retained-value", arena, 8), {
      kind: "manifestEntryJson",
      value: "{\"kind\":\"DELETE\",\"mock\":true}",
    }],
    [ref("retained-value", arena, 9), {
      kind: "manifestEntryJson",
      value: "{\"kind\":\"ADD\",\"format\":\"orc\",\"mock\":true}",
    }],
  ]);
  const value = retained.get(retainedValueReference);
  if (value) return value;
  return null;
}

function browserCapabilities() {
  return PAIMON_ARTIFACT_FAMILIES.flatMap((family) => (
    PAIMON_ARTIFACT_SURFACES.map((surface) => {
      const disposition = browserCapabilityDisposition(family, surface);
      return {
        family,
        surface,
        ...disposition,
        dependencyRevision: PAIMON_DEPENDENCY_REVISION,
      };
    })
  ));
}

function browserCapabilityDisposition(
  family: (typeof PAIMON_ARTIFACT_FAMILIES)[number],
  surface: (typeof PAIMON_ARTIFACT_SURFACES)[number],
) {
  return phaseOneCapabilityDisposition(family, surface);
}

export function browserPaimonCurrentRevisionWire(
  overview: PaimonTableOverview,
): unknown {
  const section = (
    total: number,
    className: "sourceArtifact" | "decoderNative" | "accountDerived" | "providerDerived",
  ) => ({
    status: "available",
    total,
    coverage: complete(total),
    provenance: provenance(className),
  });
  return {
    accountSchemaVersion: 2,
    policyVersion: "paimon-open-v2",
    targetRevision: {
      branch: overview.branch,
      snapshotId: overview.snapshotId === undefined ? null : String(overview.snapshotId),
      schemaId: String(overview.schemaId),
      label: overview.sourceRevision,
      snapshotValue: retainedTextSummary(overview, "snapshotJson") ?? undefined,
      schemaValue: retainedTextSummary(overview, "schemaJson"),
    },
    sections: {
      revisionRoots: section(2, "sourceArtifact"),
      manifestLedger: section(2, "decoderNative"),
      activeFiles: section(2, "accountDerived"),
      layout: section(2, "accountDerived"),
      changelog: section(1, "decoderNative"),
      indexes: section(1, "decoderNative"),
      deletionVectors: section(1, "decoderNative"),
      providerInventory: section(1, "providerDerived"),
    },
    layoutPopulations: {
      partitionIdentities: 2,
      bucketCoordinates: 2,
    },
    providerInventory: {
      status: "agrees",
      manifestIdentities: 2,
      providerIdentities: 2,
      coverage: complete(2),
    },
    capabilities: browserCapabilities(),
    causalLimits: [
      "currentMeansBoundRevision",
      "physicalRecordsAreNotLogicalRows",
      "indexPresenceIsNotIndexUse",
      "noExactCompactionLineage",
      "providerInventoryIsNotQueryExecution",
    ],
  };
}

export function browserPaimonCurrentRevisionRoot(
  overview: PaimonTableOverview,
): PaimonCurrentRevisionRoot {
  return normalizePaimonCurrentRevisionRoot(
    browserPaimonCurrentRevisionWire(overview),
    "browserMock",
  );
}

export function browserPaimonAccountPageWire(
  overview: PaimonTableOverview,
  request: PaimonAccountPageRequest,
): unknown {
  const arena = arenaFor(overview.sessionId);
  const occurrence0 = ref("manifest-occurrence", arena, 0);
  const occurrence1 = ref("manifest-occurrence", arena, 1);
  const artifact0 = ref("manifest-artifact", arena, 0);
  const artifact1 = ref("manifest-artifact", arena, 1);
  const entry0 = ref("manifest-entry", arena, 0);
  const entry1 = ref("manifest-entry", arena, 1);
  const entry2 = ref("manifest-entry", arena, 2);
  const identity0 = ref("data-file-identity", arena, 0);
  const identity1 = ref("data-file-identity", arena, 1);
  const identity2 = ref("data-file-identity", arena, 2);
  const partition0 = ref("partition", arena, 0);
  const partition1 = ref("partition", arena, 1);
  const bucket0 = ref("bucket-coordinate", arena, 0);
  const bucket1 = ref("bucket-coordinate", arena, 1);
  const index0 = ref("index-entry", arena, 0);
  const deletion0 = ref("deletion-vector", arena, 0);
  const file0 = ref("file", arena, 0);
  const decoder = (references: string[] = []) => provenance("decoderNative", references);
  const derived = (references: string[] = []) => provenance("accountDerived", references);

  const items: Record<PaimonAccountPageKind, Array<Record<string, unknown>>> = {
    manifestOccurrences: [{
      itemKind: "manifestOccurrence",
      manifestOccurrenceReference: occurrence0,
      manifestArtifactReference: artifact0,
      role: "base",
      declaringManifestList: "manifest-list-browser-base-0",
      sourceListOrdinal: 0,
      fileName: "manifest-browser-base-0",
      declaredFileSize: "2128",
      observedFileSize: 2128,
      entryCount: 1,
      addedFiles: 1,
      deletedFiles: 0,
      retainedValueReference: ref("retained-value", arena, 6),
      provenance: decoder([occurrence0]),
    }, {
      itemKind: "manifestOccurrence",
      manifestOccurrenceReference: occurrence1,
      manifestArtifactReference: artifact1,
      role: "delta",
      declaringManifestList: "manifest-list-browser-delta-0",
      sourceListOrdinal: 0,
      fileName: "manifest-browser-delta-0",
      declaredFileSize: "1064",
      observedFileSize: 1064,
      entryCount: 1,
      addedFiles: 0,
      deletedFiles: 1,
      retainedValueReference: ref("retained-value", arena, 7),
      provenance: decoder([occurrence1]),
    }],
    manifestArtifacts: [{
      itemKind: "manifestArtifact",
      manifestArtifactReference: artifact0,
      fileName: "manifest-browser-base-0",
      occurrenceCount: 1,
      entryCount: 1,
      observedFileSize: 2128,
      provenance: decoder([artifact0]),
    }, {
      itemKind: "manifestArtifact",
      manifestArtifactReference: artifact1,
      fileName: "manifest-browser-delta-0",
      occurrenceCount: 1,
      entryCount: 1,
      observedFileSize: 1064,
      provenance: decoder([artifact1]),
    }],
    manifestEntries: [{
      itemKind: "manifestEntry",
      manifestEntryReference: entry0,
      manifestArtifactReference: artifact0,
      sourceOrdinal: 0,
      role: "base",
      kind: "add",
      dataFileIdentityReference: identity0,
      membership: "active",
      fileName: mockPaimonParquetIdentity.fileName,
      fileFormat: "parquet",
      retainedValueReference: ref("retained-value", arena, 2),
      retainedValuePreview: "{\"kind\":\"ADD\"}",
      retainedValueBytes: 384,
      retainedValueTruncated: false,
      provenance: decoder([entry0, identity0]),
    }, {
      itemKind: "manifestEntry",
      manifestEntryReference: entry1,
      manifestArtifactReference: artifact1,
      sourceOrdinal: 0,
      role: "delta",
      kind: "delete",
      dataFileIdentityReference: identity1,
      membership: "inactive",
      fileName: "region=west/bucket-1/data-browser-west-old-0.parquet",
      fileFormat: "parquet",
      retainedValueReference: ref("retained-value", arena, 8),
      provenance: decoder([entry1, identity1]),
    }, {
      itemKind: "manifestEntry",
      manifestEntryReference: entry2,
      manifestArtifactReference: artifact0,
      sourceOrdinal: 1,
      role: "base",
      kind: "add",
      dataFileIdentityReference: identity2,
      membership: "active",
      fileName: "bucket-0/data-browser-orc-0.orc",
      fileFormat: "orc",
      retainedValueReference: ref("retained-value", arena, 9),
      provenance: decoder([entry2, identity2]),
    }],
    dataFileIdentities: [{
      itemKind: "dataFileIdentity",
      dataFileIdentityReference: identity0,
      manifestEntryReferences: [entry0],
      manifestEntryKinds: ["add"],
      membership: "active",
      metadataStatus: "available",
      fileName: mockPaimonParquetIdentity.fileName,
      fileFormat: "parquet",
      fileReference: file0,
      partitionReference: partition0,
      bucketCoordinateReference: bucket0,
      level: 0,
      fileSize: String(mockPaimonParquetIdentity.fileSize),
      physicalRecords: String(mockPaimonParquetIdentity.physicalRecords),
      deleteRecords: "0",
      minSequenceNumber: "1",
      maxSequenceNumber: "1",
      writeSchemaId: "1",
      statistics: {
        status: "available",
        writeSchemaId: "1",
        rawRetainedValueReference: ref("retained-value", arena, 2),
        typedFieldCount: 1,
        typedFields: [{
          fieldId: 1,
          fieldName: "id",
          fieldType: "BIGINT",
          minValue: "1",
          maxValue: "1420",
          nullCount: "0",
        }],
        provenance: decoder(),
      },
      providerReadability: "readable",
      structureAvailability: { status: "available", fileReference: file0 },
      provenance: derived([entry0, identity0]),
      membershipProvenance: derived([entry0, identity0]),
      fileMetadataProvenance: decoder([entry0]),
      providerReadabilityProvenance: provenance("providerDerived"),
      structureProvenance: derived([identity0]),
    }, {
      itemKind: "dataFileIdentity",
      dataFileIdentityReference: identity1,
      manifestEntryReferences: [entry1],
      manifestEntryKinds: ["delete"],
      membership: "inactive",
      metadataStatus: "available",
      fileName: "region=west/bucket-1/data-browser-west-old-0.parquet",
      fileFormat: "parquet",
      fileReference: null,
      partitionReference: partition1,
      bucketCoordinateReference: bucket1,
      level: 0,
      fileSize: "40960",
      physicalRecords: "720",
      deleteRecords: "720",
      minSequenceNumber: "0",
      maxSequenceNumber: "0",
      writeSchemaId: "1",
      statistics: {
        status: "absent",
        writeSchemaId: "1",
        rawRetainedValueReference: ref("retained-value", arena, 8),
        provenance: decoder(),
      },
      providerReadability: "notApplicable",
      structureAvailability: {
        status: "notApplicable",
        reason: "Inactive identities do not receive child read authority.",
      },
      provenance: derived([entry1, identity1]),
      membershipProvenance: derived([entry1, identity1]),
      fileMetadataProvenance: decoder([entry1]),
      providerReadabilityProvenance: provenance("providerDerived"),
      structureProvenance: derived([identity1]),
    }, {
      itemKind: "dataFileIdentity",
      dataFileIdentityReference: identity2,
      manifestEntryReferences: [entry2],
      manifestEntryKinds: ["add"],
      membership: "active",
      metadataStatus: "available",
      fileName: "bucket-0/data-browser-orc-0.orc",
      fileFormat: "orc",
      fileReference: mockPaimonOrcFileReference,
      partitionReference: partition0,
      bucketCoordinateReference: bucket0,
      // Level 1 rather than 0, so the one bucket the browser fixture writes has
      // two levels with one file each: an LSM tree whose every file sits at
      // level 0 is a shape Paimon does not produce, and it left the Layout
      // picture with a single column and no cell that is one file.
      level: 1,
      fileSize: "345",
      physicalRecords: "2",
      deleteRecords: "0",
      minSequenceNumber: "2",
      maxSequenceNumber: "2",
      writeSchemaId: "1",
      statistics: {
        status: "available",
        writeSchemaId: "1",
        rawRetainedValueReference: ref("retained-value", arena, 9),
        typedFieldCount: 1,
        typedFields: [{
          fieldId: 1,
          fieldName: "id",
          fieldType: "BIGINT",
          minValue: "1",
          maxValue: "2",
          nullCount: "0",
        }],
        provenance: decoder(),
      },
      providerReadability: "readable",
      structureAvailability: {
        status: "available",
        fileReference: mockPaimonOrcFileReference,
      },
      provenance: derived([entry2, identity2]),
      membershipProvenance: derived([entry2, identity2]),
      fileMetadataProvenance: decoder([entry2]),
      providerReadabilityProvenance: provenance("providerDerived"),
      structureProvenance: derived([identity2]),
    }],
    partitions: [{
      itemKind: "partition",
      partitionReference: partition0,
      rawBinaryRow: {
        bytes: 5,
        previewHex: "0165617374",
        previewTruncated: false,
        retainedValueReference: ref("retained-value", arena, 3),
      },
      typedValues: {
        status: "available",
        values: [{
          fieldId: 0,
          fieldName: "region",
          fieldType: "STRING",
          value: "east",
          isNull: false,
        }, {
          fieldId: 1,
          fieldName: "optional_region",
          fieldType: "STRING",
          value: "",
          isNull: true,
        }],
      },
      activeFiles: 2,
      physicalBytes: String(mockPaimonParquetIdentity.fileSize + 345),
      physicalRecords: String(mockPaimonParquetIdentity.physicalRecords + 2),
      provenance: derived([partition0, identity0]),
      rawProvenance: decoder([partition0]),
      typedProvenance: derived([partition0]),
      aggregateProvenance: derived([partition0, identity0]),
    }, {
      itemKind: "partition",
      partitionReference: partition1,
      rawBinaryRow: {
        bytes: 5,
        previewHex: "0177657374",
        previewTruncated: false,
        retainedValueReference: ref("retained-value", arena, 4),
      },
      typedValues: {
        status: "available",
        values: [{
          fieldId: 0,
          fieldName: "region",
          fieldType: "STRING",
          value: "west",
          isNull: false,
        }],
      },
      activeFiles: 0,
      physicalBytes: "0",
      physicalRecords: "0",
      provenance: derived([partition1, identity1]),
      rawProvenance: decoder([partition1]),
      typedProvenance: derived([partition1]),
      aggregateProvenance: derived([partition1, identity1]),
    }],
    bucketCoordinates: [{
      itemKind: "bucketCoordinate",
      bucketCoordinateReference: bucket0,
      partitionReference: partition0,
      mode: "fixed",
      bucketId: 0,
      fileWrittenTotalBuckets: 2,
      activeFiles: 2,
      physicalBytes: String(mockPaimonParquetIdentity.fileSize + 345),
      physicalRecords: String(mockPaimonParquetIdentity.physicalRecords + 2),
      deleteRecords: "0",
      provenance: derived([partition0, bucket0, identity0]),
    }, {
      itemKind: "bucketCoordinate",
      bucketCoordinateReference: bucket1,
      partitionReference: partition1,
      mode: "fixed",
      bucketId: 1,
      fileWrittenTotalBuckets: 2,
      activeFiles: 0,
      physicalBytes: "0",
      physicalRecords: "0",
      deleteRecords: "720",
      provenance: derived([partition1, bucket1, identity1]),
    }],
    changelogEntries: [{
      itemKind: "changelogEntry",
      manifestEntryReference: ref("manifest-entry", arena, 2),
      manifestArtifactReference: ref("manifest-artifact", arena, 2),
      artifactReference: null,
      sourceOrdinal: 0,
      kind: "add",
      fileName: "bucket-0/changelog-browser-0.avro",
      fileFormat: "avro",
      physicalRecords: "2",
      provenance: decoder(),
    }],
    indexEntries: [{
      itemKind: "indexEntry",
      indexEntryReference: index0,
      indexManifestArtifactReference: ref("index-manifest-artifact", arena, 0),
      artifactReference: ref("artifact", arena, 1),
      indexManifestFileName: "index-manifest-browser-0",
      indexManifestObservedBytes: 512,
      sourceOrdinal: 0,
      kind: "add",
      indexType: "DELETION_VECTOR",
      providerVisible: true,
      partitionReference: partition0,
      bucket: 0,
      version: 1,
      fileName: "index-browser-0",
      fileSize: "16",
      rowCount: "1",
      declarationCount: 1,
      globalIndexMetadata: null,
      retainedValueReference: ref("retained-value", arena, 5),
      provenance: decoder([index0]),
    }],
    deletionVectors: [{
      itemKind: "deletionVector",
      deletionVectorDeclarationReference: deletion0,
      indexEntryReference: index0,
      artifactReference: ref("artifact", arena, 1),
      rangeOrdinal: 0,
      dataFileIdentityReference: identity0,
      association: "exact",
      declaredDataFileName: mockPaimonParquetIdentity.fileName,
      offset: "0",
      length: "16",
      cardinality: "1",
      provenance: decoder([deletion0, index0, identity0]),
    }],
  };

  const filtered = windowItems(request.kind, request.parent, items[request.kind]);
  const start = Math.min(request.offset, filtered.length);
  const pageItems = filtered.slice(start, start + request.limit);
  return {
    kind: request.kind,
    parent: request.parent,
    offset: request.offset,
    limit: request.limit,
    total: filtered.length,
    status: "available",
    reason: null,
    coverage: complete(filtered.length),
    items: pageItems,
  };
}

export function browserPaimonAccountPage(
  overview: PaimonTableOverview,
  request: PaimonAccountPageRequest,
): PaimonAccountPage {
  return normalizePaimonAccountPage(
    browserPaimonAccountPageWire(overview, request),
    request,
    "browserMock",
  );
}

/**
 * The mock's counterpart of `locate_paimon_account_item`.
 *
 * It finds the ordinal in the same ordered window the page wire cuts its pages
 * from, then asks that wire for the aligned page, so the mock cannot answer
 * with a window the mock's own page command disagrees with — the property the
 * native command is built on. A reference the collection does not hold is
 * refused in the native command's words rather than answered with an empty
 * window.
 */
export function browserPaimonLocatedAccountItemPage(
  overview: PaimonTableOverview,
  request: PaimonAccountItemLocationRequest,
): PaimonAccountPage {
  const ordered = browserPaimonAccountPageWire(overview, {
    kind: request.kind,
    parent: request.parent,
    offset: 0,
    limit: PAIMON_MOCK_WHOLE_COLLECTION_LIMIT,
  }) as { items: Array<Record<string, unknown>> };
  const field = PAIMON_MOCK_ITEM_REFERENCE_FIELDS[request.kind];
  const ordinal = ordered.items.findIndex((item) => item[field] === request.reference);
  if (ordinal < 0) {
    throw new Error(
      "That reference is not part of this Paimon Session's retained collection",
    );
  }
  const offset = ordinal - ordinal % request.limit;
  return normalizePaimonLocatedAccountPage(
    browserPaimonAccountPageWire(overview, {
      kind: request.kind,
      parent: request.parent,
      offset,
      limit: request.limit,
    }),
    request,
    "browserMock",
  );
}

/**
 * The items of one window, in the order the page publishes them.
 *
 * A bucket's own file window walks its LSM — ordered by `level` ascending with
 * ties left in the retained order (ADR-0128) — so a reader paging through one
 * bucket meets level 0 before level 1 instead of meeting each level scattered
 * across every window. The rule mirrors the native page projection exactly, and
 * like it applies to that parent only: the unparented file inventory and every
 * other collection keep the order the fixture writes them in.
 */
function windowItems(
  kind: PaimonAccountPageKind,
  parent: PaimonAccountPageParent,
  items: Array<Record<string, unknown>>,
) {
  const filtered = filterForParent(kind, parent, items);
  if (kind !== "dataFileIdentities" || parent?.kind !== "bucketCoordinate") return filtered;
  const level = (item: Record<string, unknown>) =>
    typeof item.level === "number" ? item.level : Number.MAX_SAFE_INTEGER;
  return [...filtered].sort((left, right) => level(left) - level(right));
}

function filterForParent(
  kind: PaimonAccountPageKind,
  parent: PaimonAccountPageParent,
  items: Array<Record<string, unknown>>,
) {
  if (kind === "manifestEntries" && parent?.kind === "manifestArtifact") {
    return items.filter(
      (item) => item.manifestArtifactReference === parent.manifestArtifactReference,
    );
  }
  if (kind === "bucketCoordinates" && parent?.kind === "partition") {
    return items.filter((item) => item.partitionReference === parent.partitionReference);
  }
  if (kind === "dataFileIdentities" && parent?.kind === "bucketCoordinate") {
    return items.filter(
      (item) => item.bucketCoordinateReference === parent.bucketCoordinateReference,
    );
  }
  if (kind === "deletionVectors" && parent?.kind === "indexEntry") {
    return items.filter((item) => item.indexEntryReference === parent.indexEntryReference);
  }
  return items;
}
