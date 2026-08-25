import type {
  InspectionRoute,
  PaimonDataFileIdentityReference,
  PaimonDataFileRevealPath,
  PaimonDataFileRevealSource,
  PaimonTableRoute,
} from "../../types";

export type PaimonStructureViewId = "metadata-lineage" | "current-state";

export type PaimonStableDestinationId =
  | "snapshot"
  | "schema"
  | "manifests"
  | "data-files"
  | "layout"
  | "changelog"
  | "indexes";

export const PAIMON_VIEW_DESTINATIONS: Readonly<
  Record<PaimonStructureViewId, readonly PaimonStableDestinationId[]>
> = {
  "metadata-lineage": ["snapshot", "schema", "manifests"],
  "current-state": ["data-files", "layout", "changelog", "indexes"],
};

const STABLE_IDS = new Set<string>([
  "file",
  "current-revision",
  "snapshot",
  "schema",
  "manifests",
  "data-files",
  "layout",
  "changelog",
  "indexes",
  "query",
]);

/** Stable route roots only; retained occurrence/identity rows belong to Outline. */
export function isStablePaimonNavigationId(id: string): boolean {
  return STABLE_IDS.has(id);
}

export function paimonViewForDestination(
  destination: PaimonStableDestinationId,
): PaimonStructureViewId {
  return PAIMON_VIEW_DESTINATIONS["metadata-lineage"].includes(destination)
    ? "metadata-lineage"
    : "current-state";
}

export function paimonViewForPage(
  page: PaimonTableRoute,
): PaimonStructureViewId | null {
  switch (page.page) {
    case "snapshot":
    case "schema":
    case "manifests":
    case "manifest":
    case "manifest-entry":
      return "metadata-lineage";
    case "data-files":
      return "current-state";
    case "data-file":
      return page.revealPath?.kind === "manifestEntry"
        ? "metadata-lineage"
        : "current-state";
    case "layout":
    case "changelog":
    case "index":
    case "deletion-vector":
      return "current-state";
    default:
      return null;
  }
}

/**
 * Stable presentation ancestors. Evidence-backed occurrence/identity ancestors
 * are appended by the Outline projection, while Breadcrumb omits View headings.
 */
export function paimonStableAncestorIds(
  page: PaimonTableRoute,
  hasSnapshot: boolean,
): string[] {
  if (page.page === "overview") return [];
  if (page.page === "current-revision") return ["file"];
  const view = paimonViewForPage(page);
  if (!view || !hasSnapshot) return ["file"];
  const base = ["file", "current-revision", view];
  switch (page.page) {
    case "manifest":
    case "manifest-entry": return [...base, "manifests"];
    case "data-file": {
      switch (page.revealPath?.kind) {
        case "bucketCoordinate": return [...base, "layout"];
        case "manifestEntry": return [...base, "manifests"];
        case "deletionVector": return [...base, "indexes"];
        case "dataFileMembership":
        default: return [...base, "data-files"];
      }
    }
    case "layout": return page.partitionReference || page.bucketReference
      ? [...base, "layout"]
      : base;
    case "changelog": return page.manifestEntryReference
      ? [...base, "changelog"]
      : base;
    case "index": return page.indexEntryReference
      ? [...base, "indexes"]
      : base;
    case "deletion-vector": return [...base, "indexes"];
    default: return base;
  }
}

/**
 * Presentation identity for one of the several valid paths to a Data File
 * Identity. Display labels never participate in the key.
 */
export function paimonDataFileRevealPathKey(path: PaimonDataFileRevealPath): string {
  switch (path.kind) {
    case "dataFileMembership":
      return "data-files";
    case "bucketCoordinate":
      return [
        "layout",
        path.partitionReference,
        path.bucketCoordinateReference,
      ].join("/");
    case "manifestEntry":
      return [
        "manifests",
        path.manifestOccurrenceReference,
        path.manifestArtifactReference,
        path.manifestEntryReference,
      ].join("/");
    case "deletionVector":
      return [
        "indexes",
        path.indexEntryReference,
        path.declarationReference,
      ].join("/");
  }
}

export function paimonDataFileRevealAncestorIds(
  path: PaimonDataFileRevealPath,
): string[] {
  switch (path.kind) {
    case "dataFileMembership":
      return ["data-files"];
    case "bucketCoordinate":
      return [
        "layout",
        `account-partition:${path.partitionReference}`,
        `account-bucket:${path.bucketCoordinateReference}`,
      ];
    case "manifestEntry":
      return [
        "manifests",
        `manifest-list:${path.manifestRole}:${path.declaringManifestList}`,
        `account-manifest:${path.manifestOccurrenceReference}`,
        `manifest-artifact-view:${path.manifestOccurrenceReference}:${path.manifestArtifactReference}`,
        `account-manifest-entry:${path.manifestEntryReference}`,
      ];
    case "deletionVector":
      return [
        "indexes",
        `account-index:${path.indexEntryReference}`,
        `account-deletion-vector:${path.declarationReference}`,
      ];
  }
}

export function paimonDataFileRevealItemId(
  path: PaimonDataFileRevealPath,
  identityReference: PaimonDataFileIdentityReference,
): string {
  switch (path.kind) {
    case "dataFileMembership":
      return `account-data-file:${identityReference}`;
    case "bucketCoordinate":
      return `account-bucket-file:${path.bucketCoordinateReference}:${identityReference}`;
    case "manifestEntry":
      return `account-manifest-file:${path.manifestEntryReference}:${identityReference}`;
    case "deletionVector":
      return `account-deletion-vector-file:${path.declarationReference}:${identityReference}`;
  }
}

export function paimonDataFileRevealRootPage(
  path: PaimonDataFileRevealPath,
): "data-files" | "layout" | "manifests" | "index" {
  switch (path.kind) {
    case "dataFileMembership": return "data-files";
    case "bucketCoordinate": return "layout";
    case "manifestEntry": return "manifests";
    case "deletionVector": return "index";
  }
}

/**
 * Freeze the active structural path before an asynchronous identity lookup.
 * The request that eventually finds the identity is deliberately unrelated to
 * this path and cannot rewrite it.
 */
export function paimonDataFileRevealPathForRoute(
  route: InspectionRoute,
  source?: PaimonDataFileRevealSource,
): PaimonDataFileRevealPath {
  if (route.root !== "file" || route.file.kind !== "paimonTable") {
    return { kind: "dataFileMembership" };
  }
  const page = route.file.page;
  if (page.page === "data-file" && page.revealPath) return page.revealPath;
  if (
    page.page === "layout"
    && page.partitionReference
    && page.bucketReference
    && page.bucketMode !== undefined
    && page.bucketId !== undefined
  ) {
    return {
      kind: "bucketCoordinate",
      partitionReference: page.partitionReference,
      partitionLabel: page.partitionLabel ?? "",
      bucketCoordinateReference: page.bucketReference,
      bucketMode: page.bucketMode,
      bucketId: page.bucketId,
    };
  }
  if (page.page === "manifest-entry" && page.dataFileRevealPath) {
    return source?.kind === "manifestEntry"
      ? {
          ...page.dataFileRevealPath,
          manifestArtifactReference: source.item.manifestArtifactReference,
          manifestEntryReference: source.item.manifestEntryReference,
          changeKind: source.item.changeKind,
          entryFileName: source.item.fileName,
        }
      : page.dataFileRevealPath;
  }
  if (
    source?.kind === "manifestEntry"
    && page.page === "manifest"
    && page.manifestOccurrenceReference
    && page.manifestRole
    && page.declaringManifestList
    && page.sourceOrdinal !== undefined
    && page.manifestArtifactReference
  ) {
    return {
      kind: "manifestEntry",
      manifestRole: page.manifestRole,
      declaringManifestList: page.declaringManifestList,
      manifestOccurrenceReference: page.manifestOccurrenceReference,
      manifestFileName: page.manifest,
      sourceOrdinal: page.sourceOrdinal,
      manifestArtifactReference: page.manifestArtifactReference,
      manifestEntryReference: source.item.manifestEntryReference,
      changeKind: source.item.changeKind,
      entryFileName: source.item.fileName,
    };
  }
  if (source?.kind === "deletionVector" && page.page === "deletion-vector") {
    return {
      kind: "deletionVector",
      indexEntryReference: page.indexEntryReference,
      indexLabel: page.indexLabel ?? "",
      declarationReference: source.item.declarationReference,
      declaredFileName: source.item.declaredFileName,
    };
  }
  return { kind: "dataFileMembership" };
}
