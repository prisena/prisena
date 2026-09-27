import type {
  TargetKind,
  FileOverview,
  FileRoute,
  FileTabRoute,
  InspectionRoute,
  ParquetFileRoute,
  QueryRun,
  SchemaField,
} from "../types";

/**
 * One page of a target's File Route in the Parquet page structure its bespoke
 * plugins present; an Inspection Document addresses its pages by id instead
 * (`documentFileRoute`). The target kind is always the caller's own.
 */
export function fileRoute(kind: TargetKind, page: ParquetFileRoute): FileRoute {
  return { kind, page };
}

/**
 * The Parquet page inside a File Route, or null when it is a plugin's private
 * page or a page of an Inspection Document.
 */
export function parquetRoutePage(route: FileRoute): ParquetFileRoute | null {
  return route.page.page !== "plugin" && route.page.page !== "document" ? route.page : null;
}

/**
 * One page of a Session's Inspection Document. The landing page is the
 * target's `overview`, so every document page has exactly one address.
 */
export function documentFileRoute(kind: TargetKind, pageId: string, landingPageId: string): FileRoute {
  return pageId === landingPageId
    ? overviewFileRoute(kind)
    : { kind, page: { page: "document", pageId } };
}

/** The landing Route of any Session target; every target has an overview page. */
export function overviewFileRoute(kind: TargetKind): FileRoute {
  return fileRoute(kind, { page: "overview" });
}

/**
 * The Parquet levels a Route addresses: its File Route's Parquet page, or null
 * for a plugin's private page and for every non-File root.
 */
export function addressedParquetPage(
  route: InspectionRoute,
): ParquetFileRoute | null {
  return route.root === "file" ? parquetRoutePage(route.file) : null;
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
 * Identifies which Session-local Parquet subject owns retained windows. A File
 * Route always addresses the Session's own file; other roots address none.
 */
export function addressedParquetSubjectKey(
  route: InspectionRoute,
): string | null {
  return route.root === "file" ? "session" : null;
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

/** Address one Parquet level of the Session's own target. */
export function routeToParquetLevel(kind: TargetKind, page: ParquetFileRoute): FileTabRoute {
  return { root: "file", file: fileRoute(kind, page) };
}

export function inspectionRouteKey(route: InspectionRoute): string {
  if (route.root === "query") return "query";
  // One page per Session, addressed by nothing: the Revision is the Session's
  // whole subject here, so the key carries no coordinate to scope scroll or
  // busy state by (ADR-0109).
  if (route.root === "revision") return "revision";
  if (route.root === "run") return `run/${route.page}`;
  const page = route.file.page;
  if (page.page === "plugin") {
    return `file/plugin/${encodeURIComponent(page.providerId)}/${encodeURIComponent(page.key)}`;
  }
  if (page.page === "document") return `file/document/${encodeURIComponent(page.pageId)}`;
  return `file/${parquetPageKey(page)}`;
}

export function normalizeInspectionRoute(
  route: InspectionRoute,
  overview: FileOverview,
  latestRun: QueryRun | null,
): InspectionRoute {
  if (route.root === "query") return route;
  // Nothing to validate: the Revision page addresses no ordinal and no
  // artifact, so no reading of the overview can invalidate it (ADR-0109).
  if (route.root === "revision") return route;
  if (route.root === "run") return latestRun ? route : { root: "query" };
  const kind = overview.targetKind;
  // A File Route addresses only its own Session's target.
  if (route.file.kind !== kind) return { root: "file", file: overviewFileRoute(kind) };
  const filePage = route.file.page;
  if (filePage.page === "plugin") {
    const { providerId, key } = filePage;
    return overview.worker?.workerGroupId === providerId
      && /^[A-Za-z0-9][A-Za-z0-9._:-]{0,95}$/.test(providerId)
      && /^[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}$/.test(key)
        ? route : { root: "file", file: overviewFileRoute(overview.targetKind) };
  }
  if (overview.openEvidence === "document") {
    // A document addresses its landing page as the overview and every other
    // page by an id it declares; anything else lands on the overview.
    if (filePage.page === "overview") return route;
    const landing = overview.document.pages[0]?.id;
    return filePage.page === "document" && filePage.pageId !== landing
      && overview.document.pages.some((page) => page.id === filePage.pageId)
      ? route : { root: "file", file: overviewFileRoute(kind) };
  }
  if (filePage.page === "document" || overview.openEvidence === "minimum") {
    return filePage.page === "overview"
      ? route : { root: "file", file: overviewFileRoute(kind) };
  }

  switch (filePage.page) {
    case "schema-field":
      return schemaContainsField(overview.schema, filePage.fieldId)
        ? route
        : { root: "file", file: fileRoute(kind, { page: "schema" }) };
    case "row-group":
      return validOrdinal(filePage.rowGroup, overview.rowGroupCount)
        ? route
        : { root: "file", file: fileRoute(kind, { page: "row-groups" }) };
    case "column-chunk":
      if (!validOrdinal(filePage.rowGroup, overview.rowGroupCount)) {
        return { root: "file", file: fileRoute(kind, { page: "row-groups" }) };
      }
      return validOrdinal(filePage.column, overview.leafColumnCount)
        ? route
        : {
            root: "file",
            file: fileRoute(kind, {
              page: "row-group",
              rowGroup: filePage.rowGroup,
            }),
          };
    case "page":
    case "page-stored-payload":
      if (!validOrdinal(filePage.rowGroup, overview.rowGroupCount)) {
        return { root: "file", file: fileRoute(kind, { page: "row-groups" }) };
      }
      if (!validOrdinal(filePage.column, overview.leafColumnCount)) {
        return {
          root: "file",
          file: fileRoute(kind, {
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
            file: fileRoute(kind, {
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
  if (sourceRoute.root === "file" && sourceRoute.file.page.page === "plugin") {
    return { root: "file", file: overviewFileRoute(overview.targetKind) };
  }
  const sourceFilePage = addressedParquetPage(sourceRoute);
  if (
    sourceFilePage
    && (sourceFilePage.page === "page"
      || sourceFilePage.page === "page-stored-payload")
  ) {
    return normalizeInspectionRoute({
      root: "file",
      file: fileRoute(overview.targetKind, {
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
