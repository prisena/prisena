import { parquetPageKindLabel } from "../../components/parquet/ParquetDetailInspector";
import type {
  BreadcrumbItem,
  Translate,
} from "../../components/workbench/PaneNavigation";
import type {
  FileRoute,
  InspectionSessionBinding,
  ParquetFileRoute,
  ParquetLevels,
  SchemaField
} from "../../types";
import { parquetRoute } from "../../workbench/inspectionRoute";
import { parquetColumnPath } from "../../workbench/parquetColumnPaths";
import { parquetPageCollectionKey } from "../../workbench/previewScope";
import { findSchemaTrace } from "../../workbench/schemaTrace";

/** Standalone Parquet Breadcrumb projection owned by its frontend module. */
export function projectParquetBreadcrumbs(
  session: InspectionSessionBinding,
  items: readonly BreadcrumbItem[],
  t: Translate,
): BreadcrumbItem[] {
  if (session.data.targetKind !== "parquetFile") {
    throw new Error("Parquet Breadcrumbs cannot project another target kind");
  }
  if (session.route.root !== "file") return [...items];
  const file = session.route.file.kind === "parquetFile"
    ? session.route.file.page
    : null;
  if (!file || file.page === "overview" || file.page === "plugin") return [...items];
  if (file.page === "schema" || file.page === "schema-field") {
    return [...items, ...schemaBreadcrumbItems(
      file,
      session.data.overview?.schema ?? [],
      parquetRoute,
      t,
    )];
  }
  return [...items, ...parquetLevelBreadcrumbItems(
    file,
    session.data,
    parquetRoute,
    t,
  )];
}

export function schemaBreadcrumbItems(
  file: Extract<ParquetFileRoute, { page: "schema" | "schema-field" }>,
  schema: readonly SchemaField[],
  buildRoute: (page: ParquetFileRoute) => FileRoute,
  t: Translate,
): BreadcrumbItem[] {
  const items: BreadcrumbItem[] = [{
    key: "schema",
    label: t("nav.schema"),
    tone: "schema",
    route: { root: "file", file: buildRoute({ page: "schema" }) },
  }];
  if (file.page !== "schema-field") return items;
  const trace = findSchemaTrace(schema, file.fieldId) ?? [];
  items.push(...trace.map((field) => ({
    key: `field:${field.id}`,
    label: field.name,
    tone: "schema" as const,
    route: {
      root: "file" as const,
      file: buildRoute({ page: "schema-field", fieldId: field.id }),
    },
  })));
  return items;
}

/** Shared by standalone Parquet and table-owned physical Parquet children. */
export function parquetLevelBreadcrumbItems(
  file: ParquetFileRoute,
  levels: ParquetLevels,
  buildRoute: (page: ParquetFileRoute) => FileRoute,
  t: Translate,
): BreadcrumbItem[] {
  if (
    file.page !== "row-groups"
    && file.page !== "row-group"
    && file.page !== "column-chunk"
    && file.page !== "page"
    && file.page !== "page-stored-payload"
  ) return [];
  const items: BreadcrumbItem[] = [{
    key: "row-groups",
    label: t("nav.rowGroups"),
    tone: "row-group",
    route: { root: "file", file: buildRoute({ page: "row-groups" }) },
  }];
  if (file.page === "row-groups") return items;
  items.push({
    key: `rg:${file.rowGroup}`,
    label: t("inspector.rowGroup", { rowGroup: file.rowGroup }),
    tone: "row-group",
    route: {
      root: "file",
      file: buildRoute({ page: "row-group", rowGroup: file.rowGroup }),
    },
  });
  if (file.page === "row-group") return items;
  const columnPath = parquetColumnPath(levels, file.rowGroup, file.column);
  items.push({
    key: `column:${file.column}`,
    label: columnPath ?? t("pages.columnOrdinal", { column: file.column }),
    tone: "column-chunk",
    route: {
      root: "file",
      file: buildRoute({
        page: "column-chunk",
        rowGroup: file.rowGroup,
        column: file.column,
      }),
    },
  });
  if (file.page === "column-chunk") return items;
  const parquetPage = levels.pages[
    parquetPageCollectionKey(file.rowGroup, file.column)
  ]?.items.find((item) => item.ordinal === file.parquetPage);
  items.push({
    key: `page:${file.parquetPage}`,
    tone: "page",
    label: parquetPage
      ? t("pages.pageBreadcrumb", {
          ordinal: file.parquetPage,
          kind: parquetPageKindLabel(parquetPage.kind, t),
        })
      : t("workspace.outlinePage", { ordinal: file.parquetPage }),
    route: file.page === "page-stored-payload"
      ? {
          root: "file",
          file: buildRoute({
            page: "page",
            rowGroup: file.rowGroup,
            column: file.column,
            parquetPage: file.parquetPage,
          }),
        }
      : undefined,
  });
  if (file.page === "page-stored-payload") {
    items.push({
      key: "stored-payload",
      label: t("pages.byteViewerStoredLayer"),
      tone: "page",
    });
  }
  return items;
}

/** Labels for a Parquet level, including a table-owned private member. */
export function parquetLevelRouteLabel(page: ParquetFileRoute, t: Translate): string {
    switch (page.page) {
      case "overview": return t("nav.overview");
      case "schema":
      case "schema-field": return t("nav.schema");
      case "row-groups": return t("nav.rowGroups");
      case "row-group": return t("workspace.outlineRowGroup", {
        rowGroup: page.rowGroup,
      });
      case "column-chunk": return t("workspace.outlineColumnChunk", {
        column: page.column,
      });
      case "page": return t("workspace.outlinePage", {
        ordinal: page.parquetPage,
      });
      case "page-stored-payload": return t("pages.byteViewerStoredLayer");
    }
}
