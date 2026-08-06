import type { InspectionRoute, ParquetPreviewScope } from "../types";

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
  switch (route.file.page) {
    case "overview":
    case "schema":
    case "row-groups":
      return parquetPreviewScopeKey({ kind: "file" });
    case "schema-field":
      return parquetPreviewScopeKey({
        kind: "schemaField",
        fieldPath: route.file.fieldId,
      });
    case "row-group":
      return parquetPreviewScopeKey({
        kind: "rowGroup",
        rowGroup: route.file.rowGroup,
      });
    case "column-chunk":
      return parquetPreviewScopeKey({
        kind: "columnChunk",
        rowGroup: route.file.rowGroup,
        column: route.file.column,
      });
    case "page":
      return parquetPreviewScopeKey({
        kind: "page",
        rowGroup: route.file.rowGroup,
        column: route.file.column,
        page: route.file.parquetPage,
      });
  }
}
