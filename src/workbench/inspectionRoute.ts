import type {
  FileOverview,
  FileRoute,
  FileTabRoute,
  InspectionRoute,
  PaimonTableRoute,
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

/** Wraps a Paimon page as a Paimon-kind File Route. */
export function paimonRoute(page: PaimonTableRoute): FileRoute {
  return { kind: "paimonTable", page };
}

/** The Paimon page inside a File Route, or null when the Route is Parquet-kind. */
export function paimonRoutePage(route: FileRoute): PaimonTableRoute | null {
  return route.kind === "paimonTable" ? route.page : null;
}

/**
 * The Parquet levels a Route addresses, whether it is a Parquet File Route or a
 * Paimon data-file Route that has drilled into one. This is the one place that
 * knows the Paimon route nests the Parquet route.
 */
export function addressedParquetPage(
  route: InspectionRoute,
): ParquetFileRoute | null {
  if (route.root !== "file") return null;
  if (route.file.kind === "parquetFile") return route.file.page;
  return route.file.page.page === "data-file" ? route.file.page.within : null;
}

/** Physical Page identity shared by its Overview and Stored payload child. */
export function addressedPhysicalPage(
  route: InspectionRoute,
): Pick<
  Extract<ParquetFileRoute, {
    page: "page" | "page-stored-payload";
  }>,
  "rowGroup" | "column" | "parquetPage"
> | null {
  const page = addressedParquetPage(route);
  if (
    page?.page !== "page"
    && page?.page !== "page-stored-payload"
  ) return null;
  return {
    rowGroup: page.rowGroup,
    column: page.column,
    parquetPage: page.parquetPage,
  };
}

/**
 * The File Reference a Route's Parquet levels should be read through, or
 * undefined when the Session's own file is the subject. Only the validated walk
 * can have put a reference on the Route in the first place.
 */
export function addressedFileReference(
  route: InspectionRoute,
): string | undefined {
  if (route.root !== "file" || route.file.kind !== "paimonTable") return undefined;
  const page = route.file.page;
  return page.page === "data-file" && page.fileReference !== null
    ? page.fileReference
    : undefined;
}

/** Identifies which Session-local Parquet subject owns retained windows. */
export function addressedParquetSubjectKey(
  route: InspectionRoute,
): string | null {
  if (route.root !== "file") return null;
  if (route.file.kind === "parquetFile") return "session";
  const fileReference = addressedFileReference(route);
  return fileReference === undefined ? null : `file:${fileReference}`;
}

function paimonRouteKey(page: PaimonTableRoute): string {
  switch (page.page) {
    case "manifest":
      return `file/manifests/${page.manifest}`;
    case "data-file": {
      const base = `file/manifests/${page.manifest}/entries/${page.entry}`;
      if (!page.within) return base;
      return `${base}/${parquetPageKey(page.within)}`;
    }
    default:
      return `file/${page.page}`;
  }
}

function parquetPageKey(page: ParquetFileRoute): string {
  switch (page.page) {
    case "schema-field":
      return `schema/${page.fieldId}`;
    case "row-group":
      return `row-groups/${page.rowGroup}`;
    case "column-chunk":
      return `row-groups/${page.rowGroup}/columns/${page.column}`;
    case "page":
      return `row-groups/${page.rowGroup}/columns/${page.column}/pages/${page.parquetPage}`;
    case "page-stored-payload":
      return `row-groups/${page.rowGroup}/columns/${page.column}/pages/${page.parquetPage}/stored-payload`;
    default:
      return page.page;
  }
}

/**
 * Address a Parquet level inside whatever target the current Route describes.
 *
 * A Paimon Session keeps its data-file context and nests the level; a Parquet
 * Session addresses its own file. Navigating one level deeper must never
 * silently change which target the Route is about.
 */
export function routeToParquetLevel(
  current: InspectionRoute,
  page: ParquetFileRoute,
): InspectionRoute {
  if (
    current.root === "file"
    && current.file.kind === "paimonTable"
    && current.file.page.page === "data-file"
  ) {
    return {
      root: "file",
      file: paimonRoute({ ...current.file.page, within: page }),
    };
  }
  return { root: "file", file: parquetRoute(page) };
}

export function inspectionRouteKey(route: InspectionRoute): string {
  if (route.root === "query") return "query";
  if (route.root === "run") return `run/${route.page}`;
  const paimonPage = paimonRoutePage(route.file);
  if (paimonPage) return paimonRouteKey(paimonPage);
  const filePage = parquetRoutePage(route.file);
  if (!filePage) return `file/${route.file.kind}`;
  return `file/${parquetPageKey(filePage)}`;
}

export function normalizeInspectionRoute(
  route: InspectionRoute,
  overview: FileOverview,
  latestRun: QueryResult | null,
): InspectionRoute {
  if (route.root === "query") return route;
  if (route.root === "run") return latestRun ? route : { root: "query" };
  // A Paimon Route is normalized against the table's own facts. Its nested
  // Parquet levels are validated when the data file is opened, not here, because
  // the counts that would validate them belong to the data file rather than to
  // the table.
  if (overview.targetKind !== "parquetFile") {
    return normalizePaimonRoute(route, overview);
  }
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
    case "page-stored-payload":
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
  // A manifest reference names a position in one snapshot's manifest set. The
  // next snapshot's manifests are different objects, so carrying the reference
  // across would show different evidence under the same Route. Landing on
  // Overview is the honest outcome.
  if (
    sourceRoute.root === "file"
    && sourceRoute.file.kind === "paimonTable"
    && (sourceRoute.file.page.page === "manifest"
      || sourceRoute.file.page.page === "data-file")
  ) {
    return normalizeInspectionRoute(
      { root: "file", file: paimonRoute({ page: "overview" }) },
      overview,
      null,
    );
  }
  const sourceFilePage = sourceRoute.root === "file"
    ? parquetRoutePage(sourceRoute.file)
    : null;
  if (
    sourceFilePage
    && (sourceFilePage.page === "page"
      || sourceFilePage.page === "page-stored-payload")
  ) {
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

/**
 * Withhold a Route the bound snapshot cannot support, rather than showing an
 * empty level as though it were evidence.
 */
function normalizePaimonRoute(
  route: InspectionRoute,
  overview: Extract<FileOverview, { targetKind: "paimonTable" }>,
): InspectionRoute {
  if (route.root !== "file") return route;
  const page = paimonRoutePage(route.file);
  if (!page) return { root: "file", file: paimonRoute({ page: "overview" }) };
  const hasSnapshot = overview.snapshotId !== undefined;
  switch (page.page) {
    case "snapshot":
    case "manifests":
      return hasSnapshot
        ? route
        : { root: "file", file: paimonRoute({ page: "overview" }) };
    case "manifest":
    case "data-file":
      return hasSnapshot && page.manifest.length > 0
        ? route
        : { root: "file", file: paimonRoute({ page: "overview" }) };
    default:
      return route;
  }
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
