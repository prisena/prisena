import type { InspectionRoute, ParquetPreviewScope } from "../types";
import { parquetRoutePage } from "./inspectionRoute";

export function parquetPageCollectionKey(rowGroup: number, column: number) {
  return `${rowGroup}:${column}`;
}

export function parquetPreviewScopeKey(scope: ParquetPreviewScope): string {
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

export function parquetPreviewScopeKeyForRoute(
  route: InspectionRoute,
): string | null {
  if (route.root !== "file") return null;
  const filePage = parquetRoutePage(route.file);
  if (!filePage) return null;
  switch (filePage.page) {
    case "overview":
    case "schema":
    case "row-groups":
      return parquetPreviewScopeKey({ kind: "file" });
    case "schema-field":
      return parquetPreviewScopeKey({
        kind: "schemaField",
        fieldPath: filePage.fieldId,
      });
    case "row-group":
      return parquetPreviewScopeKey({
        kind: "rowGroup",
        rowGroup: filePage.rowGroup,
      });
    case "column-chunk":
      return parquetPreviewScopeKey({
        kind: "columnChunk",
        rowGroup: filePage.rowGroup,
        column: filePage.column,
      });
    case "page":
      return parquetPreviewScopeKey({
        kind: "page",
        rowGroup: filePage.rowGroup,
        column: filePage.column,
        page: filePage.parquetPage,
      });
  }
}
