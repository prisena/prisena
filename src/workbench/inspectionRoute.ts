import { BUILD_FORMAT_PAIMON } from "../buildSelection";
import type {
  TargetKind,
  DeltaArenaRoot,
  AvroFileRoute,
  CsvFileRoute,
  FileOverview,
  FileRoute,
  FileTabRoute,
  InspectionRoute,
  IcebergFileIdentityItem,
  IcebergManifestEntryItem,
  IcebergManifestOccurrence,
  IcebergManifestArtifactItem,
  IcebergPage,
  IcebergPageRequest,
  IcebergRetainedValueSummaryItem,
  IcebergTableRoute,
  DeltaTableRoute,
  HudiTableRoute,
  HudiPageRequest,
  DeltaPageRequest,
  OrcFileRoute,
  PaimonAccountPage,
  PaimonAccountPageRequest,
  PaimonBucketCoordinateItem,
  PaimonBucketCoordinateReference,
  PaimonChangelogEntryItem,
  PaimonCurrentRevisionSectionKey,
  PaimonDataFileRevealPath,
  PaimonDataFileIdentityItem,
  PaimonDeletionVectorItem,
  PaimonIndexEntryItem,
  PaimonManifestEntryItem,
  PaimonManifestOccurrenceItem,
  PaimonPartitionItem,
  PaimonPartitionReference,
  PaimonTableRoute,
  ParquetFileRoute,
  RetainedRun,
  SchemaField,
} from "../types";
import { evidenceWindowRows } from "../evidenceWindow";
import {
  formatPaimonPartitionValues,
  paimonAccountPageLimit,
} from "./paimonCurrentRevisionState";
import {
  paimonDataFileRevealPathKey,
  paimonDataFileRevealRootPage,
} from "../components/paimon/paimonInformationArchitecture";

/** Wraps a Parquet page as a Parquet-kind File Route. */
export function parquetRoute(page: ParquetFileRoute): FileRoute {
  return { kind: "parquetFile", page };
}

/** The Parquet page inside a File Route, or null when the Route is Paimon-kind. */
export function parquetRoutePage(route: FileRoute): ParquetFileRoute | null {
  return route.kind === "parquetFile" && route.page.page !== "plugin"
    ? route.page : null;
}

/** Wraps a Paimon page as a Paimon-kind File Route. */
export function paimonRoute(page: PaimonTableRoute): FileRoute {
  return { kind: "paimonTable", page };
}

export function icebergRoute(page: IcebergTableRoute): FileRoute {
  return { kind: "icebergTable", page };
}

export function icebergRoutePage(route: FileRoute): IcebergTableRoute | null {
  return route.kind === "icebergTable" ? route.page : null;
}
export function deltaRoute(page: DeltaTableRoute): FileRoute { return { kind: "deltaTable", page }; }
export function deltaRoutePage(route: FileRoute): DeltaTableRoute | null { return route.kind === "deltaTable" ? route.page : null; }
export function hudiRoute(page:HudiTableRoute):FileRoute{return{kind:"hudiTable",page}}export function hudiRoutePage(route:FileRoute):HudiTableRoute|null{return route.kind==="hudiTable"?route.page:null}

export function orcRoute(page: OrcFileRoute): FileRoute {
  return { kind: "orcFile", page };
}

export function avroRoute(page: AvroFileRoute): FileRoute {
  return { kind: "avroFile", page };
}

export function avroRoutePage(route: FileRoute): AvroFileRoute | null {
  return route.kind === "avroFile" ? route.page : null;
}

/** Standalone or Paimon-owned Avro-native page, without format normalization. */
export function addressedAvroPage(
  route: InspectionRoute,
): AvroFileRoute | null {
  if (route.root !== "file") return null;
  if (route.file.kind === "avroFile") return route.file.page;
  if (route.file.kind === "paimonTable") {
    const page = route.file.page;
    return page.page === "data-file" && page.physical?.kind === "avroFile"
      ? page.physical.page
      : null;
  }
  if (route.file.kind === "icebergTable") {
    const page = route.file.page;
    return page.page === "file-identity" && page.physical?.kind === "avroFile"
      ? page.physical.page
      : null;
  }
  return null;
}

/** Data Block identity shared by its ordinary and Stored payload Routes. */
export function addressedAvroBlock(route: InspectionRoute): number | null {
  const page = addressedAvroPage(route);
  return page?.page === "block" || page?.page === "block-stored-payload"
    ? page.block
    : null;
}

export function addressedAvroSubjectKey(route: InspectionRoute): string | null {
  if (!addressedAvroPage(route) || route.root !== "file") return null;
  if (route.file.kind === "avroFile") return "session";
  const fileReference = addressedFileReference(route);
  return fileReference === undefined ? null : `file:${fileReference}`;
}

/** The landing Route of any Session target; every format has an overview page. */
export function overviewFileRoute(kind: TargetKind): FileRoute {
  switch (kind) {
    case "parquetFile": return parquetRoute({ page: "overview" });
    case "orcFile": return orcRoute({ page: "overview" });
    case "avroFile": return avroRoute({ page: "overview" });
    case "csvFile": return csvRoute({ page: "overview" });
    case "paimonTable": return paimonRoute({ page: "overview" });
    case "icebergTable": return icebergRoute({ page: "overview" });
    case "deltaTable": return deltaRoute({ page: "overview" });
    case "hudiTable": return hudiRoute({ page: "overview" });
  }
}

export function csvRoute(page: CsvFileRoute): FileRoute {
  return { kind: "csvFile", page };
}

export function csvRoutePage(route: FileRoute): CsvFileRoute | null {
  return route.kind === "csvFile" ? route.page : null;
}

export function orcRoutePage(route: FileRoute): OrcFileRoute | null {
  return route.kind === "orcFile" ? route.page : null;
}

/**
 * The ORC-native page addressed by a standalone ORC Target or a Paimon-owned
 * ORC physical child. No other format is normalized into this hierarchy.
 */
export function addressedOrcPage(
  route: InspectionRoute,
): OrcFileRoute | null {
  if (route.root !== "file") return null;
  if (route.file.kind === "orcFile") return route.file.page;
  if (route.file.kind === "paimonTable") {
    const page = route.file.page;
    return page.page === "data-file" && page.physical?.kind === "orcFile"
      ? page.physical.page
      : null;
  }
  if (route.file.kind === "icebergTable") {
    const page = route.file.page;
    return page.page === "file-identity" && page.physical?.kind === "orcFile"
      ? page.physical.page
      : null;
  }
  return null;
}

/** Stream identity shared by its ordinary Route and Stored payload child. */
export function addressedOrcStream(
  route: InspectionRoute,
): { stripe: number; stream: number } | null {
  const page = addressedOrcPage(route);
  if (page?.page !== "stream" && page?.page !== "stream-stored-payload") {
    return null;
  }
  return { stripe: page.stripe, stream: page.stream };
}

/** Identifies the exact standalone or walk-minted subject owning ORC Detail. */
export function addressedOrcSubjectKey(
  route: InspectionRoute,
): string | null {
  if (!addressedOrcPage(route)) return null;
  if (route.root !== "file") return null;
  if (route.file.kind === "orcFile") return "session";
  const fileReference = addressedFileReference(route);
  return fileReference === undefined ? null : `file:${fileReference}`;
}

/**
 * The one format-aware entry route for a retained Paimon Data File Identity.
 *
 * Identity projections, Outline, Breadcrumb re-entry, and imperative reveal
 * all cross this seam so none of them can silently fall back to Parquet or
 * expose a physical child whose Open-time structure is terminal.
 */
export function routeForPaimonDataFileIdentity(
  item: PaimonDataFileIdentityItem,
  accountRequest?: PaimonAccountPageRequest,
  revealPath: PaimonDataFileRevealPath = { kind: "dataFileMembership" },
): FileTabRoute {
  return {
    root: "file",
    file: paimonRoute({
      page: "data-file",
      dataFileIdentityReference: item.dataFileIdentityReference,
      dataFileName: item.fileName,
      fileReference: item.fileReference,
      within: null,
      // Opening a data file lands on that data file. This used to jump an ORC
      // child straight to its Stripe listing and an Avro child to its Header,
      // so the file's own page — what the Revision declares about it, and what
      // its decoder read out of it — was a level nothing routed to. The
      // listings are one step further in, from the Outline or this page.
      physical: null,
      accountRequest,
      revealPath,
    }),
  };
}

/**
 * The account page that owns one Current Revision section's evidence, or null
 * when this build has no page for it.
 *
 * Deletion-vector declarations resolve to the Index account on purpose: an
 * Index entry is what declares them, so there is no page of their own to send a
 * reader to. Revision roots and the provider cross-check are read in place.
 */
export function routeForPaimonCurrentRevisionSection(
  key: PaimonCurrentRevisionSectionKey,
): InspectionRoute | null {
  switch (key) {
    case "manifestLedger":
      return { root: "file", file: paimonRoute({ page: "manifests" }) };
    case "activeFiles":
      return { root: "file", file: paimonRoute({ page: "data-files" }) };
    case "layout":
      return { root: "file", file: paimonRoute({ page: "layout" }) };
    case "changelog":
      return { root: "file", file: paimonRoute({ page: "changelog" }) };
    case "indexes":
    case "deletionVectors":
      return { root: "file", file: paimonRoute({ page: "index" }) };
    case "revisionRoots":
    case "providerInventory":
      return null;
  }
}

/**
 * Where one retained Current Revision reading leads.
 *
 * Each builder takes the account item a reader activated and nothing else, so
 * the Route shape — and the bounded restoration hint it carries — is decided
 * once here rather than at every drill affordance. An `accountRequest` naming a
 * *child* collection means the destination page opens onto that collection; one
 * naming the caller's own page means the destination has to be able to restore
 * the page the reference was read from.
 */
export function routeForPaimonManifestOccurrence(
  item: PaimonManifestOccurrenceItem,
): FileTabRoute {
  return {
    root: "file",
    file: paimonRoute({
      page: "manifest",
      manifest: item.manifestFileName,
      manifestOccurrenceReference: item.manifestOccurrenceReference,
      manifestRole: item.role,
      declaringManifestList: item.declaringManifestList,
      sourceOrdinal: item.sourceOrdinal,
      manifestArtifactReference: item.manifestArtifactReference,
      accountRequest: {
        kind: "manifestEntries",
        parent: {
          kind: "manifestArtifact",
          manifestArtifactReference: item.manifestArtifactReference,
        },
        offset: 0,
        limit: paimonAccountPageLimit(),
      },
    }),
  };
}

export function routeForPaimonManifestEntry(
  item: PaimonManifestEntryItem,
  accountRequest?: PaimonAccountPageRequest,
  dataFileRevealPath?: Extract<PaimonDataFileRevealPath, { kind: "manifestEntry" }>,
): FileTabRoute {
  return {
    root: "file",
    file: paimonRoute({
      page: "manifest-entry",
      manifestEntryReference: item.manifestEntryReference,
      dataFileRevealPath,
      accountRequest,
    }),
  };
}

/**
 * The typed partition label travels on the Route because the Bucket page shows
 * it while holding a bucket collection that never carries the partition's own
 * typed values.
 */
export function routeForPaimonPartition(
  item: PaimonPartitionItem,
  partitionLabel?: string,
): FileTabRoute {
  return routeForPaimonPartitionReference(
    item.partitionReference,
    partitionLabel ?? (
      item.typedValues.status === "available"
        ? formatPaimonPartitionValues(item.typedValues.values)
        : item.rawBinaryRowHex
    ),
  );
}

/**
 * The same Layout Route, from the partition's own reference and a label the
 * caller already holds rather than from an account item.
 *
 * A Quick Look identity carries exactly these two fields — the projection
 * printed the partition's values as the row head's verbatim label and never
 * shipped the item — so the picture reaches the Route through here. It is the
 * builder rather than a second shape on purpose: a partition opened from the
 * picture and the same partition opened from the Outline must be one address,
 * or a Tab would hold two Routes that look identical and key differently.
 */
export function routeForPaimonPartitionReference(
  partitionReference: PaimonPartitionReference,
  partitionLabel: string,
): FileTabRoute {
  return {
    root: "file",
    file: paimonRoute({
      page: "layout",
      partitionReference,
      partitionLabel,
      accountRequest: {
        kind: "bucketCoordinates",
        parent: { kind: "partition", partitionReference },
        offset: 0,
        limit: paimonAccountPageLimit(),
      },
    }),
  };
}

/**
 * The typed partition label a Layout Route already carries, when it names this
 * same partition. A bucket collection holds no typed partition values, so this
 * is the only way a Bucket Route keeps the label the reader arrived with rather
 * than falling back to the raw binary row.
 */
export function paimonPartitionLabelForRoute(
  route: InspectionRoute,
  partitionReference: PaimonPartitionReference,
): string | undefined {
  if (route.root !== "file" || route.file.kind !== "paimonTable") return undefined;
  const page = route.file.page;
  return page.page === "layout" && page.partitionReference === partitionReference
    ? page.partitionLabel
    : undefined;
}

export function routeForPaimonBucketCoordinate(
  item: PaimonBucketCoordinateItem,
  partitionLabel?: string,
): FileTabRoute {
  return routeForPaimonBucketReference(item, partitionLabel);
}

/** The same Bucket Route, from the coordinates a Quick Look identity carries. */
export function routeForPaimonBucketReference(
  coordinate: {
    partitionReference: PaimonPartitionReference;
    bucketCoordinateReference: PaimonBucketCoordinateReference;
    mode: PaimonBucketCoordinateItem["mode"];
    bucketId: number;
  },
  partitionLabel?: string,
): FileTabRoute {
  return {
    root: "file",
    file: paimonRoute({
      page: "layout",
      partitionReference: coordinate.partitionReference,
      partitionLabel,
      bucketReference: coordinate.bucketCoordinateReference,
      bucketMode: coordinate.mode,
      bucketId: coordinate.bucketId,
      accountRequest: {
        kind: "dataFileIdentities",
        parent: {
          kind: "bucketCoordinate",
          bucketCoordinateReference: coordinate.bucketCoordinateReference,
        },
        offset: 0,
        limit: paimonAccountPageLimit(),
      },
    }),
  };
}

export function routeForPaimonChangelogEntry(
  item: PaimonChangelogEntryItem,
  accountRequest?: PaimonAccountPageRequest,
): FileTabRoute {
  return {
    root: "file",
    file: paimonRoute({
      page: "changelog",
      manifestEntryReference: item.manifestEntryReference,
      accountRequest,
    }),
  };
}

export function routeForPaimonIndexEntry(
  item: PaimonIndexEntryItem,
): FileTabRoute {
  return {
    root: "file",
    file: paimonRoute({
      page: "index",
      indexEntryReference: item.indexEntryReference,
      indexLabel: item.indexType,
      accountRequest: {
        kind: "deletionVectors",
        parent: { kind: "indexEntry", indexEntryReference: item.indexEntryReference },
        offset: 0,
        limit: paimonAccountPageLimit(),
      },
    }),
  };
}

export function routeForPaimonDeletionVector(
  item: PaimonDeletionVectorItem,
  accountRequest?: PaimonAccountPageRequest,
  indexLabel?: string,
): FileTabRoute {
  return {
    root: "file",
    file: paimonRoute({
      page: "deletion-vector",
      declarationReference: item.declarationReference,
      indexEntryReference: item.indexEntryReference,
      indexLabel,
      declaredFileName: item.declaredFileName,
      accountRequest,
    }),
  };
}

/** Presentation label retained by an Index scope without changing its identity. */
export function paimonIndexLabelForRoute(
  route: InspectionRoute,
  indexEntryReference: PaimonIndexEntryItem["indexEntryReference"],
): string | undefined {
  if (route.root !== "file" || route.file.kind !== "paimonTable") return undefined;
  const page = route.file.page;
  if (
    (page.page === "index" || page.page === "deletion-vector")
    && page.indexEntryReference === indexEntryReference
  ) return page.indexLabel;
  return undefined;
}

/**
 * The bounded page a Route's own drill affordances were read from, so a
 * destination can restore the collection its reference came out of.
 */
export function paimonAccountRequestForPage(
  page: PaimonAccountPage,
): PaimonAccountPageRequest {
  return {
    kind: page.kind,
    parent: page.parent,
    offset: page.offset,
    limit: page.limit,
  } as PaimonAccountPageRequest;
}

/** The Paimon page inside a File Route, or null when the Route is Parquet-kind. */
export function paimonRoutePage(route: FileRoute): PaimonTableRoute | null {
  return route.kind === "paimonTable" ? route.page : null;
}

export function routeForIcebergManifestOccurrence(
  item: IcebergManifestOccurrence,
  accountRequest?: IcebergPageRequest,
): FileTabRoute {
  return {
    root: "file",
    file: icebergRoute({
      page: "manifest-occurrence",
      occurrenceRef: item.occurrenceRef,
      manifestRef: item.manifestRef,
      accountRequest,
    }),
  };
}

export function routeForIcebergManifestArtifact(
  item: IcebergManifestArtifactItem,
  _accountRequest?: IcebergPageRequest,
): FileTabRoute {
  return {
    root: "file",
    // The source request owns the artifact listing. The destination owns the
    // artifact's entry listing and must derive that request from manifestRef.
    file: icebergRoute({ page: "manifest", manifestRef: item.manifestRef }),
  };
}

export function routeForIcebergManifestEntry(
  item: IcebergManifestEntryItem,
  accountRequest?: IcebergPageRequest,
): FileTabRoute {
  return {
    root: "file",
    file: icebergRoute({
      page: "manifest-entry",
      entryRef: item.entryRef,
      manifestRef: item.manifestRef,
      accountRequest,
    }),
  };
}

export function routeForIcebergFileIdentity(
  item: IcebergFileIdentityItem,
  accountRequest?: IcebergPageRequest,
): FileTabRoute {
  return {
    root: "file",
    file: icebergRoute({
      page: "file-identity",
      identityRef: item.fileIdentityRef,
      fileRef: item.fileRef,
      fileName: item.location.split("/").pop() ?? item.location,
      fileFormat: item.fileFormat,
      content: item.content,
      within: null,
      physical: null,
      accountRequest,
    }),
  };
}

export function routeForIcebergRetainedValue(
  item: IcebergRetainedValueSummaryItem,
  accountRequest?: IcebergPageRequest,
): FileTabRoute {
  return {
    root: "file",
    file: icebergRoute({ page: "retained-value", valueRef: item.valueRef, accountRequest }),
  };
}

/**
 * The Parquet levels a Route addresses, whether it is a Parquet File Route or a
 * Paimon data-file Route that has drilled into one. This is the one place that
 * knows the Paimon route nests the Parquet route.
 */
export function addressedParquetPage(
  route: InspectionRoute,
): ParquetFileRoute | null {
  if (route.root !== "file") return null;
  if (route.file.kind === "parquetFile") return parquetRoutePage(route.file);
  if (route.file.kind === "paimonTable") {
    return route.file.page.page === "data-file" ? route.file.page.within : null;
  }
  if (route.file.kind === "icebergTable") {
    return route.file.page.page === "file-identity" ? route.file.page.within : null;
  }
  if (route.file.kind === "deltaTable") {
    return route.file.page.page === "active-file" || route.file.page.page === "cdf-file"
      ? route.file.page.within
      : null;
  }
  if(route.file.kind==="hudiTable")return route.file.page.page==="active-base-file"?route.file.page.within:null;
  return null;
}

/** Physical Page identity shared by its Overview and Stored payload child. */
export function addressedPhysicalPage(
  route: InspectionRoute,
): Pick<
  Extract<ParquetFileRoute, {
    page: "page" | "page-stored-payload";
  }>,
  "rowGroup" | "column" | "parquetPage"
> | null {
  const page = addressedParquetPage(route);
  if (
    page?.page !== "page"
    && page?.page !== "page-stored-payload"
  ) return null;
  return {
    rowGroup: page.rowGroup,
    column: page.column,
    parquetPage: page.parquetPage,
  };
}

/**
 * The File Reference a Route's Parquet levels should be read through, or
 * undefined when the Session's own file is the subject. Only the validated walk
 * can have put a reference on the Route in the first place.
 */
export function addressedFileReference(
  route: InspectionRoute,
): string | undefined {
  if (route.root !== "file") return undefined;
  if (route.file.kind === "paimonTable") {
    const page = route.file.page;
    return page.page === "data-file" && page.fileReference !== null
      ? page.fileReference
      : undefined;
  }
  if (route.file.kind === "icebergTable") {
    const page = route.file.page;
    return page.page === "file-identity" && page.fileRef !== null
      ? page.fileRef
      : undefined;
  }
  if (route.file.kind === "deltaTable") {
    const page = route.file.page;
    return page.page === "active-file" || page.page === "cdf-file" ? page.fileReference : undefined;
  }
  if(route.file.kind==="hudiTable")return route.file.page.page==="active-base-file"?route.file.page.fileRef:undefined;
  return undefined;
}

/** Identifies which Session-local Parquet subject owns retained windows. */
export function addressedParquetSubjectKey(
  route: InspectionRoute,
): string | null {
  if (route.root !== "file") return null;
  if (route.file.kind === "parquetFile") return "session";
  const fileReference = addressedFileReference(route);
  return fileReference === undefined ? null : `file:${fileReference}`;
}

function paimonRouteKey(page: PaimonTableRoute): string {
  if (!BUILD_FORMAT_PAIMON) throw new Error("Paimon is not in this application build");
  switch (page.page) {
    case "manifest":
      return page.manifestOccurrenceReference
        ? `file/current-revision/manifests/${page.manifestOccurrenceReference}`
        : `file/manifests/${page.manifest}`;
    case "manifest-entry":
      return `file/current-revision/manifest-entries/${page.manifestEntryReference}`;
    case "data-file": {
      const revealPath = page.revealPath ?? { kind: "dataFileMembership" as const };
      const base = page.dataFileIdentityReference
        ? revealPath.kind === "dataFileMembership"
          ? `file/current-revision/data-files/${page.dataFileIdentityReference}`
          : `file/current-revision/${paimonDataFileRevealPathKey(
              revealPath,
            )}/data-files/${page.dataFileIdentityReference}`
        : page.manifest !== undefined && page.entry !== undefined
          ? `file/manifests/${page.manifest}/entries/${page.entry}`
          : "file/current-revision/data-files/unresolved";
      if (page.physical?.kind === "orcFile") {
        return `${base}/orc/${orcPageKey(page.physical.page)}`;
      }
      if (page.physical?.kind === "avroFile") {
        return `${base}/avro/${avroPageKey(page.physical.page)}`;
      }
      if (!page.within) return base;
      return `${base}/${parquetPageKey(page.within)}`;
    }
    case "data-files":
      return "file/current-revision/data-files";
    case "capabilities":
      return "file/capabilities";
    case "layout":
      return [
        "file/current-revision/layout",
        page.partitionReference,
        page.bucketReference,
      ].filter(Boolean).join("/");
    case "changelog":
      return page.manifestEntryReference
        ? `file/current-revision/changelog/${page.manifestEntryReference}`
        : "file/current-revision/changelog";
    case "index":
      return page.indexEntryReference
        ? `file/current-revision/indexes/${page.indexEntryReference}`
        : "file/current-revision/indexes";
    case "deletion-vector":
      return `file/current-revision/deletion-vectors/${page.declarationReference}`;
    default:
      return `file/${page.page}`;
  }
}

function icebergRouteKey(page: IcebergTableRoute): string {
  switch (page.page) {
    case "manifest-occurrence":
      return `file/bound-snapshot/manifest-occurrences/${page.occurrenceRef}`;
    case "manifest":
      return `file/bound-snapshot/manifests/${page.manifestRef}`;
    case "manifest-entry":
      return `file/bound-snapshot/manifests/${page.manifestRef}/entries/${page.entryRef}`;
    case "file-identity": {
      const base = `file/bound-snapshot/file-identities/${page.identityRef}`;
      if (page.physical?.kind === "orcFile") {
        return `${base}/orc/${orcPageKey(page.physical.page)}`;
      }
      if (page.physical?.kind === "avroFile") {
        return `${base}/avro/${avroPageKey(page.physical.page)}`;
      }
      return page.within ? `${base}/${parquetPageKey(page.within)}` : base;
    }
    case "retained-value":
      return `file/bound-snapshot/retained-values/${page.valueRef}`;
    default:
      return `file/${page.page}`;
  }
}

function deltaRouteKey(page: DeltaTableRoute): string {
  switch (page.page) {
    case "log-artifact": return `file/bound-version/log/${page.artifactRef}`;
    case "retained-raw": return `file/bound-version/log/${page.artifactRef}/retained-raw`;
    case "action-occurrence": return `file/bound-version/actions/${page.actionRef}`;
    case "cdf-file": return `file/bound-version/cdf/${page.actionRef}/${page.fileReference}${page.within ? `/${parquetPageKey(page.within)}` : ""}`;
    case "active-file": return `file/bound-version/active/${page.fileReference}${page.within ? `/${parquetPageKey(page.within)}` : ""}`;
    case "partition-values": return `file/bound-version/active/${page.fileReference}/partitions`;
    case "statistics": return `file/bound-version/active/${page.fileReference}/statistics`;
    case "deletion-vector": return `file/bound-version/active/${page.fileReference}/deletion-vector`;
    case "tombstone": return `file/bound-version/tombstones/${page.tombstoneRef}`;
    default: return `file/${page.page}`;
  }
}
function hudiRouteKey(page:HudiTableRoute):string{if(page.page==="active-base-file")return`file/hudi/active/${page.fileRef}${page.within?`/${parquetPageKey(page.within)}`:""}`;if(page.page==="artifact")return`file/hudi/artifacts/${page.artifactRef}`;if(page.page==="raw-value")return`file/hudi/raw/${page.valueRef}`;return`file/hudi/${page.page}`}
/**
 * The bounded page one Hudi Route needs.
 *
 * A Route carries its window when the reader arrived through a listing, and
 * carries none when it was deep-linked or rebuilt against a newer Instant. The
 * fallback is what makes those Routes load at all: without it the page stayed
 * empty and the Outline node it came from looked like an empty account.
 */
export function hudiPageRequestForRoute(route: InspectionRoute): HudiPageRequest | null {
  if (route.root !== "file" || route.file.kind !== "hudiTable") return null;
  const page = route.file.page;
  if ("request" in page && page.request) return page.request;
  const kind = hudiListingKind(page);
  return kind
    ? { kind, parentRef: null, offset: 0, limit: evidenceWindowRows() }
    : null;
}

/** Which retained section a Hudi Route lists, or null when it states facts. */
function hudiListingKind(page: HudiTableRoute): HudiPageRequest["kind"] | null {
  switch (page.page) {
    case "timeline": return "timelineOccurrences";
    case "instant-metadata": return "instantMetadata";
    case "partitions": return "partitions";
    case "file-groups": return "fileGroups";
    case "file-slices": return "fileSlices";
    case "artifacts":
    case "artifact": return "artifacts";
    case "log-blocks": return "logBlocks";
    case "active-base-files":
    case "active-base-file": return "activeBaseFiles";
    case "raw-values":
    case "raw-value": return "rawValues";
    default: return null;
  }
}

/**
 * The bounded page one Delta Route needs.
 *
 * `sections` is the arena's own reference set, which only the Session holds —
 * a section reference is opaque and this module cannot mint one. Given it, a
 * Route that carries no window of its own still resolves to the canonical
 * first window of the section it lists, which is what a deep link and a
 * re-bind against a newer Version both need.
 */
export function deltaPageRequestForRoute(
  route: InspectionRoute,
  sections?: DeltaArenaRoot["sections"],
): DeltaPageRequest | null {
  if (route.root !== "file" || route.file.kind !== "deltaTable") return null;
  const page = route.file.page;
  if ("request" in page && page.request) return page.request;
  if (!sections) return null;
  const parentRef = deltaListingParent(page, sections);
  return parentRef
    ? { parentRef, cursor: null, offset: 0, limit: evidenceWindowRows() }
    : null;
}

/** Which retained section a Delta Route lists, or null when it states facts. */
function deltaListingParent(
  page: DeltaTableRoute,
  sections: DeltaArenaRoot["sections"],
): string | null {
  switch (page.page) {
    case "log-artifacts":
    case "log-artifact":
    case "retained-raw": return sections.logArtifacts;
    case "action-occurrences":
    case "action-occurrence":
    case "cdf":
    case "cdf-file": return sections.actionOccurrences;
    case "active-files":
    case "active-file":
    case "partition-values":
    case "statistics":
    case "deletion-vector": return sections.activeFiles;
    case "tombstones":
    case "tombstone": return sections.tombstones;
    case "provider-inventory": return sections.providerInventory;
    default: return null;
  }
}

export function icebergPageRequestForRoute(
  route: InspectionRoute,
): IcebergPageRequest | null {
  if (route.root !== "file" || route.file.kind !== "icebergTable") return null;
  const page = route.file.page;
  if ("accountRequest" in page && page.accountRequest) return page.accountRequest;
  const base = { parentRef: null, offset: 0, limit: evidenceWindowRows() } as const;
  switch (page.page) {
    case "bound-snapshot": return { ...base, kind: "snapshotSummary" };
    case "schema": return { ...base, kind: "schemaFields" };
    case "partition-specs": return { ...base, kind: "partitionSpecs" };
    case "sort-orders": return { ...base, kind: "sortOrders" };
    case "manifest-occurrences": return { ...base, kind: "manifestOccurrences" };
    case "manifest-artifacts": return { ...base, kind: "manifestArtifacts" };
    case "manifest-occurrence": return { ...base, kind: "manifestOccurrences" };
    case "manifest":
      return {
        kind: "manifestEntries",
        parentRef: page.manifestRef,
        offset: 0,
        limit: evidenceWindowRows(),
      };
    case "manifest-entry":
      return {
        kind: "manifestEntries",
        parentRef: page.manifestRef,
        offset: 0,
        limit: evidenceWindowRows(),
      };
    case "file-identities":
    case "file-identity": return { ...base, kind: "fileIdentities" };
    case "retained-value": return { ...base, kind: "retainedValues" };
    case "overview": return null;
  }
}

export function icebergRouteMatchesPage(
  route: InspectionRoute,
  page: IcebergPage,
): boolean {
  const request = icebergPageRequestForRoute(route);
  if (!request || request.kind !== page.kind || request.parentRef !== page.parentRef) return false;
  const expectedOffset = BigInt(request.offset) > BigInt(page.total)
    ? BigInt(page.total)
    : BigInt(request.offset);
  return BigInt(page.offset) === expectedOffset;
}

/**
 * The bounded retained page needed to restore one Paimon Route. A hint is not
 * identity and grants no source authority; the returned page must still contain
 * the Route's opaque reference before presentation admits it.
 */
export function paimonAccountRequestForRoute(
  route: InspectionRoute,
): PaimonAccountPageRequest | null {
  if (route.root !== "file" || route.file.kind !== "paimonTable") return null;
  const page = route.file.page;
  if (
    "accountRequest" in page
    && page.accountRequest
    && accountRequestMatchesPaimonRoute(page, page.accountRequest)
  ) return page.accountRequest;
  switch (page.page) {
    case "data-files":
      return { kind: "dataFileIdentities", parent: null, offset: 0, limit: evidenceWindowRows() };
    case "data-file":
      return page.dataFileIdentityReference
        ? { kind: "dataFileIdentities", parent: null, offset: 0, limit: evidenceWindowRows() }
        : null;
    case "manifests":
      return { kind: "manifestOccurrences", parent: null, offset: 0, limit: evidenceWindowRows() };
    case "manifest":
      return { kind: "manifestArtifacts", parent: null, offset: 0, limit: evidenceWindowRows() };
    case "layout":
      return page.bucketReference
        ? {
            kind: "dataFileIdentities",
            parent: {
              kind: "bucketCoordinate",
              bucketCoordinateReference: page.bucketReference,
            },
            offset: 0,
            limit: paimonAccountPageLimit(),
          }
        : page.partitionReference
        ? {
            kind: "bucketCoordinates",
            parent: { kind: "partition", partitionReference: page.partitionReference },
            offset: 0,
            limit: paimonAccountPageLimit(),
          }
        : {
            kind: "partitions",
            parent: null,
            offset: 0,
            limit: paimonAccountPageLimit(),
          };
    case "changelog":
      return { kind: "changelogEntries", parent: null, offset: 0, limit: evidenceWindowRows() };
    case "index":
      return page.indexEntryReference
        ? {
            kind: "deletionVectors",
            parent: { kind: "indexEntry", indexEntryReference: page.indexEntryReference },
            offset: 0,
            limit: evidenceWindowRows(),
          }
        : { kind: "indexEntries", parent: null, offset: 0, limit: evidenceWindowRows() };
    case "manifest-entry":
    case "deletion-vector":
    case "overview":
    case "snapshot":
    case "schema":
    case "current-revision":
    case "capabilities":
      return null;
  }
}

function accountRequestMatchesPaimonRoute(
  page: PaimonTableRoute,
  request: PaimonAccountPageRequest,
): boolean {
  switch (page.page) {
    case "data-files":
      return request.kind === "dataFileIdentities";
    case "data-file":
      return Boolean(page.dataFileIdentityReference)
        && request.kind === "dataFileIdentities";
    case "manifest":
      return request.kind === "manifestOccurrences"
        || request.kind === "manifestArtifacts"
        || request.kind === "manifestEntries";
    case "manifest-entry":
      return request.kind === "manifestEntries";
    case "layout":
      if (page.bucketReference) {
        return request.kind === "dataFileIdentities"
          && request.parent?.kind === "bucketCoordinate"
          && request.parent.bucketCoordinateReference === page.bucketReference;
      }
      if (page.partitionReference) {
        return request.kind === "bucketCoordinates"
          && request.parent?.kind === "partition"
          && request.parent.partitionReference === page.partitionReference;
      }
      return request.kind === "partitions" && request.parent === null;
    case "changelog":
      return request.kind === "changelogEntries";
    case "index":
      if (page.indexEntryReference) {
        return request.kind === "deletionVectors"
          && request.parent?.kind === "indexEntry"
          && request.parent.indexEntryReference === page.indexEntryReference;
      }
      return request.kind === "indexEntries" && request.parent === null;
    case "deletion-vector":
      return request.kind === "deletionVectors";
    case "overview":
    case "snapshot":
    case "schema":
    case "current-revision":
    case "capabilities":
    case "manifests":
      return false;
  }
}

/** Validate that a retained page actually contains the opaque deep address. */
export function paimonRouteMatchesAccountPage(
  route: InspectionRoute,
  accountPage: PaimonAccountPage,
): boolean {
  if (route.root !== "file" || route.file.kind !== "paimonTable") return false;
  const page = route.file.page;
  switch (page.page) {
    case "data-files":
      return accountPage.kind === "dataFileIdentities";
    case "data-file":
      return Boolean(page.dataFileIdentityReference)
        && accountPage.kind === "dataFileIdentities"
        && accountPage.items.some((item) => (
          item.dataFileIdentityReference === page.dataFileIdentityReference
        ));
    case "manifests":
      return accountPage.kind === "manifestOccurrences";
    case "manifest":
      return accountPage.kind === "manifestOccurrences"
        ? accountPage.items.some((item) => (
            item.manifestOccurrenceReference === page.manifestOccurrenceReference
          ))
        : accountPage.kind === "manifestArtifacts" || accountPage.kind === "manifestEntries";
    case "manifest-entry":
      return accountPage.kind === "manifestEntries"
        && accountPage.items.some((item) => (
          item.manifestEntryReference === page.manifestEntryReference
        ));
    case "layout":
      if (page.bucketReference) {
        return accountPage.kind === "dataFileIdentities"
          && accountPage.parent?.kind === "bucketCoordinate"
          && accountPage.parent.bucketCoordinateReference === page.bucketReference;
      }
      if (page.partitionReference) {
        return accountPage.kind === "bucketCoordinates"
          && accountPage.parent?.kind === "partition"
          && accountPage.parent.partitionReference === page.partitionReference;
      }
      return accountPage.kind === "partitions";
    case "changelog":
      return accountPage.kind === "changelogEntries"
        && (!page.manifestEntryReference || accountPage.items.some((item) => (
          item.manifestEntryReference === page.manifestEntryReference
        )));
    case "index":
      if (!page.indexEntryReference) return accountPage.kind === "indexEntries";
      return accountPage.kind === "deletionVectors"
        && accountPage.parent?.kind === "indexEntry"
        && accountPage.parent.indexEntryReference === page.indexEntryReference;
    case "deletion-vector":
      return accountPage.kind === "deletionVectors"
        && accountPage.items.some((item) => item.declarationReference === page.declarationReference);
    case "overview":
    case "snapshot":
    case "schema":
    case "current-revision":
    case "capabilities":
      return false;
  }
}

function parquetPageKey(page: ParquetFileRoute): string {
  switch (page.page) {
    case "schema-field":
      return `schema/${page.fieldId}`;
    case "row-group":
      return `row-groups/${page.rowGroup}`;
    case "column-chunk":
      return `row-groups/${page.rowGroup}/columns/${page.column}`;
    case "page":
      return `row-groups/${page.rowGroup}/columns/${page.column}/pages/${page.parquetPage}`;
    case "page-stored-payload":
      return `row-groups/${page.rowGroup}/columns/${page.column}/pages/${page.parquetPage}/stored-payload`;
    default:
      return page.page;
  }
}

function orcPageKey(page: OrcFileRoute): string {
  switch (page.page) {
    case "stripe":
      return `stripes/${page.stripe}`;
    case "column":
      return `stripes/${page.stripe}/columns/${page.column}`;
    case "stripe-streams":
      return `stripes/${page.stripe}/streams`;
    case "stream":
      return `stripes/${page.stripe}/streams/${page.stream}`;
    case "stream-entries":
      return `stripes/${page.stripe}/streams/${page.stream}/${page.family}`;
    case "stream-stored-payload":
      return `stripes/${page.stripe}/streams/${page.stream}/stored-payload`;
    default:
      return page.page;
  }
}

function avroPageKey(page: AvroFileRoute): string {
  if (page.page === "block") return `blocks/${page.block}`;
  if (page.page === "block-stored-payload") {
    return `blocks/${page.block}/stored-payload`;
  }
  return page.page;
}

/**
 * Address a Parquet level inside whatever target the current Route describes.
 *
 * A Paimon Session keeps its data-file context and nests the level; a Parquet
 * Session addresses its own file. Navigating one level deeper must never
 * silently change which target the Route is about.
 */
export function routeToParquetLevel(
  current: InspectionRoute,
  page: ParquetFileRoute,
): InspectionRoute {
  if (
    current.root === "file"
    && current.file.kind === "paimonTable"
    && current.file.page.page === "data-file"
  ) {
    return {
      root: "file",
      file: paimonRoute({ ...current.file.page, within: page }),
    };
  }
  if (current.root === "file" && current.file.kind === "deltaTable" && (current.file.page.page === "active-file" || current.file.page.page === "cdf-file")) {
    return { root: "file", file: deltaRoute({ ...current.file.page, within: page }) };
  }
  if(current.root==="file"&&current.file.kind==="hudiTable"&&current.file.page.page==="active-base-file")return{root:"file",file:hudiRoute({...current.file.page,within:page})};
  if (
    current.root === "file"
    && current.file.kind === "icebergTable"
    && current.file.page.page === "file-identity"
  ) {
    return {
      root: "file",
      file: icebergRoute({ ...current.file.page, within: page, physical: null }),
    };
  }
  return { root: "file", file: parquetRoute(page) };
}

export function inspectionRouteKey(route: InspectionRoute): string {
  if (route.root === "query") return "query";
  // One page per Session, addressed by nothing: the Revision is the Session's
  // whole subject here, so the key carries no coordinate to scope scroll or
  // busy state by (ADR-0109).
  if (route.root === "revision") return "revision";
  if (route.root === "run") return route.page === "plugin"
    ? `run/plugin/${route.providerId}/${route.key}`
    : `run/${route.page}`;
  const paimonPage = paimonRoutePage(route.file);
  if (paimonPage) return paimonRouteKey(paimonPage);
  const icebergPage = icebergRoutePage(route.file);
  if (icebergPage) return icebergRouteKey(icebergPage);
  const deltaPage = deltaRoutePage(route.file);
  if (deltaPage) return deltaRouteKey(deltaPage);
  const hudiPage=hudiRoutePage(route.file);if(hudiPage)return hudiRouteKey(hudiPage);
  const orcPage = orcRoutePage(route.file);
  if (orcPage) {
    switch (orcPage.page) {
      case "stripe": return `file/stripes/${orcPage.stripe}`;
      case "column": return `file/stripes/${orcPage.stripe}/columns/${orcPage.column}`;
      case "stripe-streams": return `file/stripes/${orcPage.stripe}/streams`;
      case "stream": return `file/stripes/${orcPage.stripe}/streams/${orcPage.stream}`;
      case "stream-entries": return `file/stripes/${orcPage.stripe}/streams/${orcPage.stream}/${orcPage.family}`;
      case "stream-stored-payload": return `file/stripes/${orcPage.stripe}/streams/${orcPage.stream}/stored-payload`;
      default: return `file/${orcPage.page}`;
    }
  }
  const avroPage = avroRoutePage(route.file);
  if (avroPage) {
    return `file/${avroPageKey(avroPage)}`;
  }
  const csvPage = csvRoutePage(route.file);
  if (csvPage) return `file/${csvPage.page}`;
  if (route.file.kind === "parquetFile" && route.file.page.page === "plugin") {
    return `file/plugin/${encodeURIComponent(route.file.page.providerId)}/${encodeURIComponent(route.file.page.key)}`;
  }
  const filePage = parquetRoutePage(route.file);
  if (!filePage) return `file/${route.file.kind}`;
  return `file/${parquetPageKey(filePage)}`;
}

export function normalizeInspectionRoute(
  route: InspectionRoute,
  overview: FileOverview,
  latestRun: RetainedRun | null,
): InspectionRoute {
  if (route.root === "query") return route;
  // Nothing to validate: the Revision page addresses no ordinal and no
  // artifact, so no reading of the overview can invalidate it (ADR-0109).
  if (route.root === "revision") return route;
  if (route.root === "run") return latestRun ? route : { root: "query" };
  if (route.root === "file" && route.file.kind === "parquetFile"
    && route.file.page.page === "plugin") {
    const { providerId, key } = route.file.page;
    return overview.targetKind === "parquetFile"
      && overview.worker?.workerGroupId === providerId
      && /^[A-Za-z0-9][A-Za-z0-9._:-]{0,95}$/.test(providerId)
      && /^[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}$/.test(key)
        ? route : { root: "file", file: overviewFileRoute(overview.targetKind) };
  }
  // A Paimon Route is normalized against the table's own facts. Its nested
  // Parquet levels are validated when the data file is opened, not here, because
  // the counts that would validate them belong to the data file rather than to
  // the table.
  if (overview.targetKind === "orcFile") {
    if (route.root !== "file" || route.file.kind !== "orcFile") {
      return { root: "file", file: orcRoute({ page: "overview" }) };
    }
    const page = route.file.page;
    if ((page.page === "stripe" || page.page === "column" || page.page === "stream" || page.page === "stream-stored-payload")
      && !validOrdinal(page.stripe, overview.stripeCount)) {
      return { root: "file", file: orcRoute({ page: "stripes" }) };
    }
    return route;
  }
  if (overview.targetKind === "avroFile") {
    if (route.root !== "file" || route.file.kind !== "avroFile") {
      return { root: "file", file: avroRoute({ page: "overview" }) };
    }
    const page = route.file.page;
    if ((page.page === "block" || page.page === "block-stored-payload")
      && !validOrdinal(page.block, overview.blockCount)) {
      return { root: "file", file: avroRoute({ page: "blocks" }) };
    }
    return route;
  }
  if (overview.targetKind === "csvFile") {
    return route.root === "file" && route.file.kind === "csvFile"
      ? route
      : { root: "file", file: csvRoute({ page: "overview" }) };
  }
  if (overview.targetKind === "paimonTable") {
    return normalizePaimonRoute(route, overview);
  }
  if (overview.targetKind === "icebergTable") {
    return route.root === "file" && route.file.kind === "icebergTable"
      ? route
      : { root: "file", file: icebergRoute({ page: "overview" }) };
  }
  if (overview.targetKind === "deltaTable") {
    return route.root === "file" && route.file.kind === "deltaTable"
      ? route
      : { root: "file", file: deltaRoute({ page: "overview" }) };
  }
  if(overview.targetKind==="hudiTable")return route.root==="file"&&route.file.kind==="hudiTable"?route:{root:"file",file:hudiRoute({page:"overview"})};
  const filePage = parquetRoutePage(route.file);
  if (!filePage) return route;
  if (overview.openEvidence === "minimum") {
    return filePage.page === "overview"
      ? route : { root: "file", file: parquetRoute({ page: "overview" }) };
  }

  switch (filePage.page) {
    case "schema-field":
      return schemaContainsField(overview.schema, filePage.fieldId)
        ? route
        : { root: "file", file: parquetRoute({ page: "schema" }) };
    case "row-group":
      return validOrdinal(filePage.rowGroup, overview.rowGroupCount)
        ? route
        : { root: "file", file: parquetRoute({ page: "row-groups" }) };
    case "column-chunk":
      if (!validOrdinal(filePage.rowGroup, overview.rowGroupCount)) {
        return { root: "file", file: parquetRoute({ page: "row-groups" }) };
      }
      return validOrdinal(filePage.column, overview.leafColumnCount)
        ? route
        : {
            root: "file",
            file: parquetRoute({
              page: "row-group",
              rowGroup: filePage.rowGroup,
            }),
          };
    case "page":
    case "page-stored-payload":
      if (!validOrdinal(filePage.rowGroup, overview.rowGroupCount)) {
        return { root: "file", file: parquetRoute({ page: "row-groups" }) };
      }
      if (!validOrdinal(filePage.column, overview.leafColumnCount)) {
        return {
          root: "file",
          file: parquetRoute({
            page: "row-group",
            rowGroup: filePage.rowGroup,
          }),
        };
      }
      return Number.isSafeInteger(filePage.parquetPage)
        && filePage.parquetPage >= 0
        ? route
        : {
            root: "file",
            file: parquetRoute({
              page: "column-chunk",
              rowGroup: filePage.rowGroup,
              column: filePage.column,
            }),
          };
    default:
      return route;
  }
}

export function normalizeFileTabRoute(
  route: InspectionRoute,
  overview: FileOverview,
): FileTabRoute {
  const normalized = normalizeInspectionRoute(route, overview, null);
  return normalized.root === "run" ? { root: "query" } : normalized;
}

/**
 * A physical Page ordinal is Revision-scoped. A fresh read may preserve the
 * Column Chunk coordinate, but it must not claim the old Revision's Page.
 */
export function routeForLatestRevision(
  sourceRoute: InspectionRoute,
  overview: FileOverview,
): InspectionRoute {
  if (sourceRoute.root === "file" && sourceRoute.file.kind === "parquetFile"
    && sourceRoute.file.page.page === "plugin") {
    return { root: "file", file: overviewFileRoute(overview.targetKind) };
  }
  // A manifest reference names a position in one snapshot's manifest set. The
  // next snapshot's manifests are different objects, so carrying the reference
  // across would show different evidence under the same Route. Landing on
  // Overview is the honest outcome.
  if (
    BUILD_FORMAT_PAIMON && sourceRoute.root === "file"
    && sourceRoute.file.kind === "paimonTable"
    && (sourceRoute.file.page.page === "manifest"
      || sourceRoute.file.page.page === "manifest-entry"
      || sourceRoute.file.page.page === "data-file")
  ) {
    const page = sourceRoute.file.page;
    const fallback = page.page === "manifest" && page.manifestOccurrenceReference
      ? { page: "manifests" as const }
      : page.page === "data-file" && page.dataFileIdentityReference
        ? {
            page: paimonDataFileRevealRootPage(
              page.revealPath ?? { kind: "dataFileMembership" },
            ),
          }
        : page.page === "manifest-entry"
        ? { page: "current-revision" as const }
        : { page: "overview" as const };
    return normalizeInspectionRoute(
      { root: "file", file: paimonRoute(fallback) },
      overview,
      null,
    );
  }
  if (sourceRoute.root === "file" && sourceRoute.file.kind === "paimonTable") {
    const page = sourceRoute.file.page;
    if (page.page === "layout" && (page.partitionReference || page.bucketReference)) {
      return normalizeInspectionRoute(
        { root: "file", file: paimonRoute({ page: "layout" }) },
        overview,
        null,
      );
    }
    if (page.page === "changelog" && page.manifestEntryReference) {
      return normalizeInspectionRoute(
        { root: "file", file: paimonRoute({ page: "changelog" }) },
        overview,
        null,
      );
    }
    if (page.page === "index" && page.indexEntryReference) {
      return normalizeInspectionRoute(
        { root: "file", file: paimonRoute({ page: "index" }) },
        overview,
        null,
      );
    }
    if (page.page === "deletion-vector") {
      return normalizeInspectionRoute(
        { root: "file", file: paimonRoute({ page: "index" }) },
        overview,
        null,
      );
    }
  }
  if (sourceRoute.root === "file" && sourceRoute.file.kind === "icebergTable") {
    const page = sourceRoute.file.page;
    const fallback: IcebergTableRoute = page.page === "manifest-occurrence"
      ? { page: "manifest-occurrences" }
      : page.page === "manifest" || page.page === "manifest-entry"
        ? { page: "manifest-artifacts" }
        : page.page === "file-identity"
          ? { page: "file-identities" }
          : page.page === "retained-value"
            ? { page: "overview" }
            : page;
    return normalizeInspectionRoute(
      { root: "file", file: icebergRoute(fallback) },
      overview,
      null,
    );
  }
  if (sourceRoute.root === "file" && sourceRoute.file.kind === "deltaTable") {
    const page = sourceRoute.file.page;
    const fallback: DeltaTableRoute = page.page === "log-artifact" || page.page === "retained-raw" ? { page: "log-artifacts" } : page.page === "action-occurrence" ? { page: "action-occurrences" } : page.page === "cdf-file" ? { page: "cdf" } : page.page === "active-file" || page.page === "partition-values" || page.page === "statistics" || page.page === "deletion-vector" ? { page: "active-files" } : page.page === "tombstone" ? { page: "tombstones" } : page.page === "log-artifacts" || page.page === "action-occurrences" || page.page === "active-files" || page.page === "tombstones" || page.page === "provider-inventory" || page.page === "cdf" ? { page: page.page } as DeltaTableRoute : page;
    return normalizeInspectionRoute({ root: "file", file: deltaRoute(fallback) }, overview, null);
  }
  if(sourceRoute.root==="file"&&sourceRoute.file.kind==="hudiTable"){const p=sourceRoute.file.page,fallback:HudiTableRoute=p.page==="active-base-file"?{page:"active-base-files"}:p.page==="artifact"?{page:"artifacts"}:p.page==="raw-value"?{page:"raw-values"}:"request"in p?{page:p.page}as HudiTableRoute:p;return normalizeInspectionRoute({root:"file",file:hudiRoute(fallback)},overview,null)}
  const sourceFilePage = sourceRoute.root === "file"
    ? parquetRoutePage(sourceRoute.file)
    : null;
  if (
    sourceFilePage
    && (sourceFilePage.page === "page"
      || sourceFilePage.page === "page-stored-payload")
  ) {
    return normalizeInspectionRoute({
      root: "file",
      file: parquetRoute({
        page: "column-chunk",
        rowGroup: sourceFilePage.rowGroup,
        column: sourceFilePage.column,
      }),
    }, overview, null);
  }
  return normalizeInspectionRoute(sourceRoute, overview, null);
}

/**
 * Withhold a Route the bound snapshot cannot support, rather than showing an
 * empty level as though it were evidence.
 */
function normalizePaimonRoute(
  route: InspectionRoute,
  overview: Extract<FileOverview, { targetKind: "paimonTable" }>,
): InspectionRoute {
  if (route.root !== "file") return route;
  const page = paimonRoutePage(route.file);
  if (!page) return { root: "file", file: paimonRoute({ page: "overview" }) };
  const hasSnapshot = overview.snapshotId !== undefined;
  switch (page.page) {
    case "capabilities":
      return route;
    case "snapshot":
    case "current-revision":
    case "data-files":
    case "manifests":
      return hasSnapshot
        ? route
        : { root: "file", file: paimonRoute({ page: "overview" }) };
    case "manifest":
    case "manifest-entry":
    case "data-file":
      return hasSnapshot
        ? route
        : { root: "file", file: paimonRoute({ page: "overview" }) };
    case "layout":
    case "changelog":
    case "index":
    case "deletion-vector":
      return hasSnapshot
        ? route
        : { root: "file", file: paimonRoute({ page: "overview" }) };
    default:
      return route;
  }
}

function schemaContainsField(
  fields: SchemaField[],
  fieldId: string,
): boolean {
  return fields.some(
    (field) => field.id === fieldId
      || schemaContainsField(field.children ?? [], fieldId),
  );
}

function validOrdinal(value: number, count: number): boolean {
  return Number.isSafeInteger(value) && value >= 0 && value < count;
}
