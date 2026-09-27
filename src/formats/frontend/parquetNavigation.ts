import type {
  InspectionRoute,
  InspectionSessionBinding,
  ParquetPage,
  SchemaField,
} from "../../types";
import { parquetRoutePage } from "../../workbench/inspectionRoute";
import { parquetRoute } from "./parquetFileRoute";
import { parquetPageCollectionKey } from "../../workbench/previewScope";
import { parquetColumnPath } from "../../workbench/parquetColumnPaths";
import { findSchemaTrace } from "../../workbench/schemaTrace";
import type {
  InspectionNavigationLabels,
  InspectionNavigationNode,
} from "../../components/workbench/inspectionNavigationModel";

/** Standalone Parquet's complete format-native Outline/Quick Navigation tree. */
export function projectParquetNavigation(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
): InspectionNavigationNode {
  if (session.data.targetKind !== "parquetFile") {
    throw new Error("Parquet navigation cannot project another target kind");
  }
  const route = session.route;
  const filePage = route.root === "file" ? parquetRoutePage(route.file) : null;
  const schemaChildren = currentSchemaTrace(session).map((field) => leaf(
    `schema-field:${field.id}`,
    field.name,
    { root: "file", file: parquetRoute({ page: "schema-field", fieldId: field.id }) },
  ));
  const rowGroup = currentRowGroup(route);
  const rowGroupChildren: InspectionNavigationNode[] = [];
  if (rowGroup !== null) {
    const columnChildren: InspectionNavigationNode[] = [];
    if (
      filePage?.page === "column-chunk"
      || filePage?.page === "page"
      || filePage?.page === "page-stored-payload"
    ) {
      const columnPath = parquetColumnPath(session.data, rowGroup, filePage.column);
      const pageChildren: InspectionNavigationNode[] = filePage.page !== "column-chunk"
        ? [{
            id: `page:${rowGroup}:${filePage.column}:${filePage.parquetPage}`,
            label: labels.page(filePage.parquetPage, currentParquetPage(session)?.kind),
            route: {
              root: "file",
              file: parquetRoute({
                page: "page",
                rowGroup,
                column: filePage.column,
                parquetPage: filePage.parquetPage,
              }),
            },
            children: [leaf(
              `page-stored-payload:${rowGroup}:${filePage.column}:${filePage.parquetPage}`,
              labels.storedPayload,
              {
                root: "file",
                file: parquetRoute({
                  page: "page-stored-payload",
                  rowGroup,
                  column: filePage.column,
                  parquetPage: filePage.parquetPage,
                }),
              },
            )],
          }]
        : [];
      columnChildren.push({
        id: `column:${rowGroup}:${filePage.column}`,
        label: columnPath ?? labels.columnChunk(filePage.column),
        route: {
          root: "file",
          file: parquetRoute({
            page: "column-chunk",
            rowGroup,
            column: filePage.column,
          }),
        },
        children: pageChildren,
      });
    }
    rowGroupChildren.push({
      id: `row-group:${rowGroup}`,
      label: labels.rowGroup(rowGroup),
      route: { root: "file", file: parquetRoute({ page: "row-group", rowGroup }) },
      children: columnChildren,
    });
  }

  return {
    id: "file",
    label: labels.fileOverview,
    route: { root: "file", file: parquetRoute({ page: "overview" }) },
    children: [{
      id: "schema",
      label: labels.schema,
      route: { root: "file", file: parquetRoute({ page: "schema" }) },
      children: chain(schemaChildren),
    }, {
      id: "row-groups",
      label: labels.rowGroups,
      route: { root: "file", file: parquetRoute({ page: "row-groups" }) },
      children: rowGroupChildren,
    }],
  };
}

function currentSchemaTrace(session: InspectionSessionBinding): SchemaField[] {
  if (session.route.root !== "file" || session.data.targetKind !== "parquetFile") return [];
  const filePage = parquetRoutePage(session.route.file);
  if (!filePage || filePage.page !== "schema-field") return [];
  return findSchemaTrace(session.data.overview?.schema ?? [], filePage.fieldId) ?? [];
}

function currentRowGroup(route: InspectionRoute): number | null {
  if (route.root !== "file") return null;
  const filePage = parquetRoutePage(route.file);
  return filePage && (
    filePage.page === "row-group"
    || filePage.page === "column-chunk"
    || filePage.page === "page"
    || filePage.page === "page-stored-payload"
  ) ? filePage.rowGroup : null;
}

function currentParquetPage(session: InspectionSessionBinding): ParquetPage | null {
  if (session.route.root !== "file" || session.data.targetKind !== "parquetFile") return null;
  const filePage = parquetRoutePage(session.route.file);
  if (!filePage || (filePage.page !== "page" && filePage.page !== "page-stored-payload")) {
    return null;
  }
  return session.data.pages[parquetPageCollectionKey(
    filePage.rowGroup,
    filePage.column,
  )]?.items.find((item) => item.ordinal === filePage.parquetPage) ?? null;
}

function chain(nodes: InspectionNavigationNode[]): InspectionNavigationNode[] {
  if (nodes.length < 2) return nodes;
  const [first, ...rest] = nodes;
  return [{ ...first, children: chain(rest) }];
}

function leaf(
  id: string,
  label: string,
  route: InspectionRoute,
): InspectionNavigationNode {
  return { id, label, route, children: [] };
}
