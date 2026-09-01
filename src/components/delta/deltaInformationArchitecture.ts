import type { DeltaPageKind, DeltaTableRoute } from "../../types";

/**
 * The Delta table's stable presentation vocabulary.
 *
 * Delta reconciles one Log Version out of checkpoint and action inputs, and
 * these are its nouns: a Log artifact, an Action occurrence, an Active file, a
 * Tombstone. None of them is an Iceberg Manifest or a Paimon Snapshot, and this
 * module exists so they cannot become one by sharing a spelling (ADR-0082).
 *
 * Written once for the same reason the Iceberg module was: the projection that
 * creates an Outline node and the derivation that reveals it live in different
 * files, and a template string in both is a contract nothing checks.
 */

/** A route root the reader can reach without any retained evidence. */
export type DeltaStableDestinationId =
  | "delta-bound-version"
  | "delta-protocol"
  | "delta-metadata"
  | "delta-log"
  | "delta-actions"
  | "delta-cdf"
  | "delta-active"
  | "delta-tombstones"
  | "delta-capabilities"
  | "delta-inventory";

const STABLE_IDS: ReadonlySet<string> = new Set<string>([
  "file",
  "delta-bound-version",
  "delta-protocol",
  "delta-metadata",
  "delta-log",
  "delta-actions",
  "delta-cdf",
  "delta-active",
  "delta-tombstones",
  "delta-capabilities",
  "delta-inventory",
  "query",
]);

export function isStableDeltaNavigationId(id: string): boolean {
  return STABLE_IDS.has(id);
}

/** The stable destination a page belongs under, or null for the Overview. */
export function deltaDestinationForPage(
  page: DeltaTableRoute,
): DeltaStableDestinationId | null {
  switch (page.page) {
    case "overview": return null;
    case "bound-version": return "delta-bound-version";
    case "protocol": return "delta-protocol";
    case "metadata": return "delta-metadata";
    case "capabilities": return "delta-capabilities";
    case "log-artifacts":
    case "log-artifact":
    case "retained-raw": return "delta-log";
    case "action-occurrences":
    case "action-occurrence": return "delta-actions";
    case "cdf":
    case "cdf-file": return "delta-cdf";
    case "active-files":
    case "active-file":
    case "partition-values":
    case "statistics":
    case "deletion-vector": return "delta-active";
    case "tombstones":
    case "tombstone": return "delta-tombstones";
    case "provider-inventory": return "delta-inventory";
  }
}

/**
 * Which retained section a route lists.
 *
 * Change Data Feed is deliberately the Action occurrence section: CDF is a
 * reading of the actions the writer recorded, not a section of its own, and
 * saying so here is what stops the page from inventing a denominator the arena
 * never gave it.
 */
export function deltaPageKindForRoute(page: DeltaTableRoute): DeltaPageKind | null {
  const destination = deltaDestinationForPage(page);
  switch (destination) {
    case "delta-log": return "logArtifacts";
    case "delta-actions":
    case "delta-cdf": return "actionOccurrences";
    case "delta-active": return "activeFiles";
    case "delta-tombstones": return "tombstones";
    case "delta-inventory": return "providerInventory";
    default: return null;
  }
}

/** The Outline node id for one retained row. */
export const deltaOutlineId = {
  activeFile: (fileReference: string) => `delta-file:${fileReference}`,
  cdfFile: (fileReference: string) => `delta-cdf-file:${fileReference}`,
  memberSchema: (fileReference: string) => `delta-file-schema:${fileReference}`,
  memberRowGroups: (fileReference: string) => `delta-row-groups:${fileReference}`,
  memberRowGroup: (fileReference: string, rowGroup: number) => (
    `delta-row-group:${fileReference}:${rowGroup}`
  ),
  memberColumn: (fileReference: string, rowGroup: number, column: number) => (
    `delta-column:${fileReference}:${rowGroup}:${column}`
  ),
  memberPage: (
    fileReference: string,
    rowGroup: number,
    column: number,
    parquetPage: number,
  ) => `delta-page:${fileReference}:${rowGroup}:${column}:${parquetPage}`,
  memberStored: (
    fileReference: string,
    rowGroup: number,
    column: number,
    parquetPage: number,
  ) => `delta-stored:${fileReference}:${rowGroup}:${column}:${parquetPage}`,
  loading: (id: string) => `${id}:loading`,
} as const;

/**
 * Every Outline ancestor a Route stands under, deepest last. Derived from the
 * Route alone, so a reveal never has to wait for evidence to know where a node
 * sits.
 */
export function deltaStableAncestorIds(page: DeltaTableRoute): string[] {
  if (page.page === "overview") return [];
  if (page.page === "active-file" || page.page === "cdf-file") {
    const fileNode = page.page === "cdf-file"
      ? deltaOutlineId.cdfFile(page.fileReference)
      : deltaOutlineId.activeFile(page.fileReference);
    const base = ["file", page.page === "cdf-file" ? "delta-cdf" : "delta-active", fileNode];
    const nested = page.within;
    if (
      !nested
      || nested.page === "overview"
      || nested.page === "schema"
      || nested.page === "schema-field"
      || nested.page === "row-groups"
    ) return base;
    const rowGroups = deltaOutlineId.memberRowGroups(page.fileReference);
    if (nested.page === "row-group") return [...base, rowGroups];
    const rowGroup = deltaOutlineId.memberRowGroup(page.fileReference, nested.rowGroup);
    if (nested.page === "column-chunk") return [...base, rowGroups, rowGroup];
    const column = deltaOutlineId.memberColumn(
      page.fileReference,
      nested.rowGroup,
      nested.column,
    );
    if (nested.page === "page") return [...base, rowGroups, rowGroup, column];
    return [
      ...base,
      rowGroups,
      rowGroup,
      column,
      deltaOutlineId.memberPage(
        page.fileReference,
        nested.rowGroup,
        nested.column,
        nested.parquetPage,
      ),
    ];
  }
  return deltaDestinationForPage(page) ? ["file"] : [];
}
