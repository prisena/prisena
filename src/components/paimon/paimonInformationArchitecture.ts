import type { PaimonTableRoute } from "../../types";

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
    case "data-file":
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
    case "data-file": return [...base, "data-files"];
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
