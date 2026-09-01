import type {
  InspectionRoute,
  ParquetFileRoute,
  ParquetPreviewScope,
} from "../types";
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
  const scope = parquetPreviewScopeForRoute(route);
  if (!scope) return null;
  const fileReference = addressedFileReference(route);
  return parquetPreviewScopeKey(scope, fileReference);
}

/** Maps one Parquet-native structural Route to its bounded Preview scope. */
export function parquetPreviewScopeForFileRoute(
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
 * Resolves the Preview scope for either a standalone Parquet Route or an
 * authorized Paimon data-file Route without weakening the File Reference seam.
 */
export function parquetPreviewScopeForRoute(
  route: InspectionRoute,
): ParquetPreviewScope | null {
  if (route.root !== "file") return null;
  if (
    route.file.kind === "orcFile"
    || route.file.kind === "avroFile"
    || route.file.kind === "csvFile"
  ) return { kind: "file" };
  if (
    route.file.kind === "paimonTable"
    && route.file.page.page === "data-file"
    && route.file.page.physical
  ) return { kind: "file" };
  if (
    route.file.kind === "icebergTable"
    && route.file.page.page === "file-identity"
    && route.file.page.physical
  ) return { kind: "file" };
  const filePage = addressedParquetPage(route);
  if (filePage) return parquetPreviewScopeForFileRoute(filePage);
  return addressedFileReference(route) ? { kind: "file" } : null;
}
