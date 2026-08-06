import type {
  FileOverview,
  FileRoute,
  FileTabRoute,
  InspectionRoute,
  ParquetFileRoute,
  QueryResult,
  SchemaField,
} from "../types";

/** Wraps a Parquet page as a Parquet-kind File Route. */
export function parquetRoute(page: ParquetFileRoute): FileRoute {
  return { kind: "parquetFile", page };
}

/** The Parquet page inside a File Route, or null when the Route is Paimon-kind. */
export function parquetRoutePage(route: FileRoute): ParquetFileRoute | null {
  return route.kind === "parquetFile" ? route.page : null;
}

export function inspectionRouteKey(route: InspectionRoute): string {
  if (route.root === "query") return "query";
  if (route.root === "run") return `run/${route.page}`;
  const filePage = parquetRoutePage(route.file);
  if (!filePage) return `file/${route.file.kind}`;
  switch (filePage.page) {
    case "schema-field":
      return `file/schema/${filePage.fieldId}`;
    case "row-group":
      return `file/row-groups/${filePage.rowGroup}`;
    case "column-chunk":
      return `file/row-groups/${filePage.rowGroup}/columns/${filePage.column}`;
    case "page":
      return `file/row-groups/${filePage.rowGroup}/columns/${filePage.column}/pages/${filePage.parquetPage}`;
    default:
      return `file/${filePage.page}`;
  }
}

export function normalizeInspectionRoute(
  route: InspectionRoute,
  overview: FileOverview,
  latestRun: QueryResult | null,
): InspectionRoute {
  if (route.root === "query") return route;
  if (route.root === "run") return latestRun ? route : { root: "query" };
  // Route normalization against Parquet-shaped metadata (Schema, Row Group and
  // leaf Column counts) only applies to a Parquet File Route. A Paimon Table
  // Route has no equivalent normalization here yet, so it passes through.
  if (overview.targetKind !== "parquetFile") return route;
  const filePage = parquetRoutePage(route.file);
  if (!filePage) return route;

  switch (filePage.page) {
    case "schema-field":
      return schemaContainsField(overview.schema, filePage.fieldId)
        ? route
        : { root: "file", file: parquetRoute({ page: "schema" }) };
    case "row-group":
      return validOrdinal(filePage.rowGroup, overview.rowGroupCount)
        ? route
        : { root: "file", file: parquetRoute({ page: "row-groups" }) };
    case "column-chunk":
      if (!validOrdinal(filePage.rowGroup, overview.rowGroupCount)) {
        return { root: "file", file: parquetRoute({ page: "row-groups" }) };
      }
      return validOrdinal(filePage.column, overview.leafColumnCount)
        ? route
        : {
            root: "file",
            file: parquetRoute({
              page: "row-group",
              rowGroup: filePage.rowGroup,
            }),
          };
    case "page":
      if (!validOrdinal(filePage.rowGroup, overview.rowGroupCount)) {
        return { root: "file", file: parquetRoute({ page: "row-groups" }) };
      }
      if (!validOrdinal(filePage.column, overview.leafColumnCount)) {
        return {
          root: "file",
          file: parquetRoute({
            page: "row-group",
            rowGroup: filePage.rowGroup,
          }),
        };
      }
      return Number.isSafeInteger(filePage.parquetPage)
        && filePage.parquetPage >= 0
        ? route
        : {
            root: "file",
            file: parquetRoute({
              page: "column-chunk",
              rowGroup: filePage.rowGroup,
              column: filePage.column,
            }),
          };
    default:
      return route;
  }
}

export function normalizeFileTabRoute(
  route: InspectionRoute,
  overview: FileOverview,
): FileTabRoute {
  const normalized = normalizeInspectionRoute(route, overview, null);
  return normalized.root === "run" ? { root: "query" } : normalized;
}

/**
 * A physical Page ordinal is Revision-scoped. A fresh read may preserve the
 * Column Chunk coordinate, but it must not claim the old Revision's Page.
 */
export function routeForLatestRevision(
  sourceRoute: InspectionRoute,
  overview: FileOverview,
): InspectionRoute {
  const sourceFilePage = sourceRoute.root === "file"
    ? parquetRoutePage(sourceRoute.file)
    : null;
  if (sourceFilePage && sourceFilePage.page === "page") {
    return normalizeInspectionRoute({
      root: "file",
      file: parquetRoute({
        page: "column-chunk",
        rowGroup: sourceFilePage.rowGroup,
        column: sourceFilePage.column,
      }),
    }, overview, null);
  }
  return normalizeInspectionRoute(sourceRoute, overview, null);
}

function schemaContainsField(
  fields: SchemaField[],
  fieldId: string,
): boolean {
  return fields.some(
    (field) => field.id === fieldId
      || schemaContainsField(field.children ?? [], fieldId),
  );
}

function validOrdinal(value: number, count: number): boolean {
  return Number.isSafeInteger(value) && value >= 0 && value < count;
}
