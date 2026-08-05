import type {
  FileOverview,
  FileTabRoute,
  InspectionRoute,
  QueryResult,
} from "../types";

export function inspectionRouteKey(route: InspectionRoute): string {
  if (route.root === "query") return "query";
  if (route.root === "run") return `run/${route.page}`;
  switch (route.file.page) {
    case "schema-field":
      return `file/schema/${route.file.fieldId}`;
    case "row-group":
      return `file/row-groups/${route.file.rowGroup}`;
    case "column-chunk":
      return `file/row-groups/${route.file.rowGroup}/columns/${route.file.column}`;
    case "page":
      return `file/row-groups/${route.file.rowGroup}/columns/${route.file.column}/pages/${route.file.parquetPage}`;
    default:
      return `file/${route.file.page}`;
  }
}

export function normalizeInspectionRoute(
  route: InspectionRoute,
  overview: FileOverview,
  latestRun: QueryResult | null,
): InspectionRoute {
  if (route.root === "query") return route;
  if (route.root === "run") return latestRun ? route : { root: "query" };

  switch (route.file.page) {
    case "schema-field":
      return schemaContainsField(overview.schema, route.file.fieldId)
        ? route
        : { root: "file", file: { page: "schema" } };
    case "row-group":
      return validOrdinal(route.file.rowGroup, overview.rowGroupCount)
        ? route
        : { root: "file", file: { page: "row-groups" } };
    case "column-chunk":
      if (!validOrdinal(route.file.rowGroup, overview.rowGroupCount)) {
        return { root: "file", file: { page: "row-groups" } };
      }
      return validOrdinal(route.file.column, overview.leafColumnCount)
        ? route
        : {
            root: "file",
            file: { page: "row-group", rowGroup: route.file.rowGroup },
          };
    case "page":
      if (!validOrdinal(route.file.rowGroup, overview.rowGroupCount)) {
        return { root: "file", file: { page: "row-groups" } };
      }
      if (!validOrdinal(route.file.column, overview.leafColumnCount)) {
        return {
          root: "file",
          file: { page: "row-group", rowGroup: route.file.rowGroup },
        };
      }
      return Number.isSafeInteger(route.file.parquetPage)
        && route.file.parquetPage >= 0
        ? route
        : {
            root: "file",
            file: {
              page: "column-chunk",
              rowGroup: route.file.rowGroup,
              column: route.file.column,
            },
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
  if (sourceRoute.root === "file" && sourceRoute.file.page === "page") {
    return normalizeInspectionRoute({
      root: "file",
      file: {
        page: "column-chunk",
        rowGroup: sourceRoute.file.rowGroup,
        column: sourceRoute.file.column,
      },
    }, overview, null);
  }
  return normalizeInspectionRoute(sourceRoute, overview, null);
}

function schemaContainsField(
  fields: FileOverview["schema"],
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
