import type { HudiPageKind, HudiTableRoute } from "../../types";

/**
 * The Hudi table's stable presentation vocabulary.
 *
 * Hudi selects one completed Timeline Instant and the File Slices live at it,
 * and these are its nouns: a Timeline occurrence, a File group, a File slice, a
 * Log block. A File Slice is not a Paimon bucket and not an Iceberg Manifest
 * entry, and this module keeps the spelling from suggesting otherwise
 * (ADR-0082).
 */

/** A route root the reader can reach without any retained evidence. */
export type HudiStableDestinationId =
  | "hudi-bound"
  | "hudi-contract"
  | "hudi-timeline"
  | "hudi-instant"
  | "hudi-partitions"
  | "hudi-groups"
  | "hudi-slices"
  | "hudi-artifacts"
  | "hudi-blocks"
  | "hudi-active"
  | "hudi-operations"
  | "hudi-capabilities"
  | "hudi-inventory"
  | "hudi-resource"
  | "hudi-raw";

const STABLE_IDS: ReadonlySet<string> = new Set<string>([
  "file",
  "hudi-bound",
  "hudi-contract",
  "hudi-timeline",
  "hudi-instant",
  "hudi-partitions",
  "hudi-groups",
  "hudi-slices",
  "hudi-artifacts",
  "hudi-blocks",
  "hudi-active",
  "hudi-operations",
  "hudi-capabilities",
  "hudi-inventory",
  "hudi-resource",
  "hudi-raw",
  "query",
]);

export function isStableHudiNavigationId(id: string): boolean {
  return STABLE_IDS.has(id);
}

/** The stable destination a page belongs under, or null for the Overview. */
export function hudiDestinationForPage(
  page: HudiTableRoute,
): HudiStableDestinationId | null {
  switch (page.page) {
    case "overview": return null;
    case "bound-instant": return "hudi-bound";
    case "table-contract": return "hudi-contract";
    case "timeline": return "hudi-timeline";
    case "instant-metadata": return "hudi-instant";
    case "partitions": return "hudi-partitions";
    case "file-groups": return "hudi-groups";
    case "file-slices": return "hudi-slices";
    case "artifacts":
    case "artifact": return "hudi-artifacts";
    case "log-blocks": return "hudi-blocks";
    case "active-base-files":
    case "active-base-file": return "hudi-active";
    case "operations": return "hudi-operations";
    case "capabilities": return "hudi-capabilities";
    case "provider-inventory": return "hudi-inventory";
    case "resource-account": return "hudi-resource";
    case "raw-values":
    case "raw-value": return "hudi-raw";
  }
}

/** Which retained section a route lists, or null when it states conclusions. */
export function hudiPageKindForRoute(page: HudiTableRoute): HudiPageKind | null {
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

/** The Outline node id for one retained row. */
export const hudiOutlineId = {
  baseFile: (fileRef: string) => `hudi-base:${fileRef}`,
  memberSchema: (fileRef: string) => `hudi-base-schema:${fileRef}`,
  memberRowGroups: (fileRef: string) => `hudi-base-row-groups:${fileRef}`,
  memberRowGroup: (fileRef: string, rowGroup: number) => (
    `hudi-base-row-group:${fileRef}:${rowGroup}`
  ),
  memberColumn: (fileRef: string, rowGroup: number, column: number) => (
    `hudi-base-column:${fileRef}:${rowGroup}:${column}`
  ),
  memberPage: (fileRef: string, rowGroup: number, column: number, parquetPage: number) => (
    `hudi-base-page:${fileRef}:${rowGroup}:${column}:${parquetPage}`
  ),
  memberStored: (fileRef: string, rowGroup: number, column: number, parquetPage: number) => (
    `hudi-base-stored:${fileRef}:${rowGroup}:${column}:${parquetPage}`
  ),
  loading: (id: string) => `${id}:loading`,
} as const;

/**
 * Every Outline ancestor a Route stands under, deepest last. Derived from the
 * Route alone, so a reveal never has to wait for evidence to know where a node
 * sits.
 */
export function hudiStableAncestorIds(page: HudiTableRoute): string[] {
  if (page.page === "overview") return [];
  if (page.page !== "active-base-file") {
    return hudiDestinationForPage(page) ? ["file"] : [];
  }
  const base = ["file", "hudi-active", hudiOutlineId.baseFile(page.fileRef)];
  const within = page.within;
  if (
    !within
    || within.page === "overview"
    || within.page === "schema"
    || within.page === "schema-field"
    || within.page === "row-groups"
  ) return base;
  const rowGroups = hudiOutlineId.memberRowGroups(page.fileRef);
  if (within.page === "row-group") return [...base, rowGroups];
  const rowGroup = hudiOutlineId.memberRowGroup(page.fileRef, within.rowGroup);
  if (within.page === "column-chunk") return [...base, rowGroups, rowGroup];
  const column = hudiOutlineId.memberColumn(page.fileRef, within.rowGroup, within.column);
  if (within.page === "page") return [...base, rowGroups, rowGroup, column];
  return [
    ...base,
    rowGroups,
    rowGroup,
    column,
    hudiOutlineId.memberPage(page.fileRef, within.rowGroup, within.column, within.parquetPage),
  ];
}
