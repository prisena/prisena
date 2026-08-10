import type { InspectionRoute, ParquetPreviewScope } from "../types";
import {
  addressedFileReference,
  addressedParquetPage,
} from "./inspectionRoute";

export function parquetPageCollectionKey(rowGroup: number, column: number) {
  return `${rowGroup}:${column}`;
}

export function parquetPreviewScopeKey(
  scope: ParquetPreviewScope,
  fileReference?: string,
): string {
  const localKey = (() => {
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
  })();
  return fileReference === undefined
    ? localKey
    : JSON.stringify(["file", fileReference, localKey]);
}

export function parquetPreviewScopeKeyForRoute(
  route: InspectionRoute,
): string | null {
  if (route.root !== "file") return null;
  // A Paimon Route previews the data file it addresses, so the levels inside
  // that file decide the scope exactly as a standalone file's do. Reading only
  // the Parquet-shaped Route here made every Paimon preview request fail this
  // guard and be dropped without a trace.
  const filePage = addressedParquetPage(route)
    ?? (addressedFileReference(route) ? { page: "overview" as const } : null);
  if (!filePage) return null;
  const fileReference = addressedFileReference(route);
  switch (filePage.page) {
    case "overview":
    case "schema":
    case "row-groups":
      return parquetPreviewScopeKey({ kind: "file" }, fileReference);
    case "schema-field":
      return parquetPreviewScopeKey({
        kind: "schemaField",
        fieldPath: filePage.fieldId,
      }, fileReference);
    case "row-group":
      return parquetPreviewScopeKey({
        kind: "rowGroup",
        rowGroup: filePage.rowGroup,
      }, fileReference);
    case "column-chunk":
      return parquetPreviewScopeKey({
        kind: "columnChunk",
        rowGroup: filePage.rowGroup,
        column: filePage.column,
      }, fileReference);
    case "page":
      return parquetPreviewScopeKey({
        kind: "page",
        rowGroup: filePage.rowGroup,
        column: filePage.column,
        page: filePage.parquetPage,
      }, fileReference);
  }
}
