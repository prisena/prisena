import type {
  InspectionRoute,
  InspectionPreviewScope,
  ParquetFileRoute,
  ParquetPreviewScope,
  PaimonTableRoute,
  InspectionPreviewState,
  PaimonPreviewScopeDisplay,
} from "../types";
import { MAX_PAIMON_PREVIEW_OFFSET } from "../shared/previewPolicy";
import {
  addressedFileReference,
  addressedParquetPage,
} from "./inspectionRoute";

export function parquetPageCollectionKey(rowGroup: number, column: number) {
  return `${rowGroup}:${column}`;
}

export function inspectionPreviewScopeKey(
  scope: InspectionPreviewScope,
  fileReference?: string,
): string {
  const localKey = (() => {
    switch (scope.kind) {
      case "paimon":
        return JSON.stringify(["paimon", scope.scope.kind,
          scope.scope.kind === "table" ? null
            : scope.scope.kind === "partition" ? scope.scope.partitionReference : scope.scope.bucketReference,
        ]);
      case "file":
        return "file";
      case "schemaField":
        return `schema:${scope.fieldPath}`;
      case "rowGroup":
        return `row-group:${scope.rowGroup}`;
      case "columnChunk":
        return `column:${scope.rowGroup}:${scope.column}`;
      case "page":
        return `page:${scope.rowGroup}:${scope.column}:${scope.page}`;
    }
  })();
  return fileReference === undefined
    ? localKey
    : JSON.stringify(["file", fileReference, localKey]);
}

export function inspectionPreviewScopeKeyForRoute(
  route: InspectionRoute,
): string | null {
  const scope = inspectionPreviewScopeForRoute(route);
  if (!scope) return null;
  const fileReference = addressedFileReference(route);
  return inspectionPreviewScopeKey(scope, fileReference);
}

/** Maps one Parquet-native structural Route to its bounded Preview scope. */
export function parquetFilePreviewScope(
  filePage: ParquetFileRoute,
): ParquetPreviewScope {
  switch (filePage.page) {
    case "overview":
    case "schema":
    case "row-groups":
      return { kind: "file" };
    case "schema-field":
      return {
        kind: "schemaField",
        fieldPath: filePage.fieldId,
      };
    case "row-group":
      return {
        kind: "rowGroup",
        rowGroup: filePage.rowGroup,
      };
    case "column-chunk":
      return {
        kind: "columnChunk",
        rowGroup: filePage.rowGroup,
        column: filePage.column,
      };
    case "page":
    case "page-stored-payload":
      return {
        kind: "page",
        rowGroup: filePage.rowGroup,
        column: filePage.column,
        page: filePage.parquetPage,
      };
  }
}

/**
 * Resolves a format-native route to its Preview scope without weakening
 * member-file authority or assigning logical rows to metadata-only subjects.
 */
export function inspectionPreviewScopeForRoute(
  route: InspectionRoute,
): InspectionPreviewScope | null {
  if (route.root !== "file") return null;
  if (route.file.kind === "paimonTable") {
    return paimonPreviewScopeForPage(route.file.page);
  }
  if (
    route.file.kind === "orcFile"
    || route.file.kind === "avroFile"
    || route.file.kind === "csvFile"
  ) return { kind: "file" };
  if (
    route.file.kind === "icebergTable"
    && route.file.page.page === "file-identity"
    && route.file.page.physical
  ) return { kind: "file" };
  const filePage = addressedParquetPage(route);
  if (filePage) return parquetFilePreviewScope(filePage);
  return addressedFileReference(route) ? { kind: "file" } : null;
}

/** Each new Paimon route must explicitly decide whether it owns a row population. */
function paimonPreviewScopeForPage(page: PaimonTableRoute): InspectionPreviewScope | null {
  switch (page.page) {
    case "overview":
    case "snapshot":
    case "schema":
    case "current-revision":
    case "data-files":
      return { kind: "paimon", scope: { kind: "table" } };
    case "layout":
      return { kind: "paimon", scope: page.bucketReference
        ? { kind: "bucket", bucketReference: page.bucketReference }
        : page.partitionReference
          ? { kind: "partition", partitionReference: page.partitionReference }
          : { kind: "table" } };
    case "data-file":
      if (!page.fileReference) return null;
      return page.physical ? { kind: "file" } : parquetFilePreviewScope(page.within ?? { page: "overview" });
    case "capabilities": // Reader Support describes the build, not a revision's row population.
    case "manifests":
    case "manifest":
    case "manifest-entry":
    case "changelog":
    case "index":
    case "deletion-vector":
      return null;
  }
}

/** Read once at request start, then retained alongside the scope and its rows. */
export function inspectionPreviewScopeDisplayForRoute(route: InspectionRoute): PaimonPreviewScopeDisplay | undefined {
  if (route.root !== "file" || route.file.kind !== "paimonTable" || route.file.page.page !== "layout") return undefined;
  const layout = route.file.page;
  return { partitionLabel: layout.partitionLabel, bucketId: layout.bucketId };
}

/** Bounded navigation addresses only: no previous rows, schemas or responses. */
const MAX_PREVIEW_NAVIGATION_OFFSETS = 256;

export function recordInspectionPreviewOffset(offsets: readonly number[], offset: number): readonly number[] {
  if (offset === 0) return [0];
  const previousVisit = offsets.lastIndexOf(offset);
  return previousVisit >= 0
    ? offsets.slice(0, previousVisit + 1)
    : [...offsets, offset].slice(-MAX_PREVIEW_NAVIGATION_OFFSETS);
}

/** The previous successful window may be shorter than the requested row limit. */
export function inspectionPreviewPreviousOffset(preview: InspectionPreviewState): number | null {
  return preview.navigationOffsets?.at(-2) ?? null;
}

/** A null next offset explicitly stops navigation at this Preview's read budget. */
export function inspectionPreviewNextOffset(preview: InspectionPreviewState): number | null {
  if (preview.data?.kind !== "rows") return null;
  const next = preview.data.offset + preview.data.rows.length;
  if (next >= preview.data.total) return null;
  return preview.scope.kind === "paimon" && next > MAX_PAIMON_PREVIEW_OFFSET ? null : next;
}
