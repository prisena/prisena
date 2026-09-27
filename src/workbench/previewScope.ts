import type {
  InspectionRoute,
  InspectionPreviewScope,
  ParquetFileRoute,
  ParquetPreviewScope,
  InspectionPreviewState,
} from "../types";
import { addressedParquetPage } from "./inspectionRoute";

export function parquetPageCollectionKey(rowGroup: number, column: number) {
  return `${rowGroup}:${column}`;
}

export function inspectionPreviewScopeKey(scope: InspectionPreviewScope): string {
  switch (scope.kind) {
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
}

export function inspectionPreviewScopeKeyForRoute(
  route: InspectionRoute,
): string | null {
  const scope = inspectionPreviewScopeForRoute(route);
  return scope ? inspectionPreviewScopeKey(scope) : null;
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
 * Resolves a Parquet structural Route to its Preview scope. A plugin's private
 * page and every non-File root own no row population.
 */
export function inspectionPreviewScopeForRoute(
  route: InspectionRoute,
): InspectionPreviewScope | null {
  const filePage = addressedParquetPage(route);
  return filePage ? parquetFilePreviewScope(filePage) : null;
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

/** A null next offset stops navigation after this Preview's last known row. */
export function inspectionPreviewNextOffset(preview: InspectionPreviewState): number | null {
  if (preview.data?.kind !== "rows") return null;
  const next = preview.data.offset + preview.data.table.numRows;
  return next >= preview.data.total ? null : next;
}
