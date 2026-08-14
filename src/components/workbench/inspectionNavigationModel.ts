import type {
  InspectionRoute,
  InspectionSessionBinding,
  PaimonTableRoute,
  ParquetFileRoute,
  ParquetPage,
  SchemaField,
} from "../../types";
import {
  paimonRoute,
  parquetRoute,
  parquetRoutePage,
} from "../../workbench/inspectionRoute";
import { parquetPageCollectionKey } from "../../workbench/previewScope";
import { parquetColumnPath } from "../../workbench/parquetColumnPaths";
import { findSchemaTrace } from "../../workbench/schemaTrace";

export interface InspectionNavigationLabels {
  ariaLabel: string;
  fileOverview: string;
  schema: string;
  rowGroups: string;
  query: string;
  run: string;
  runSummary: string;
  plans: string;
  arrow: string;
  rowGroup(ordinal: number): string;
  rowGroupRange(start: number, end: number): string;
  columnChunk(ordinal: number): string;
  columnRange(start: number, end: number): string;
  page(ordinal: number, kind?: ParquetPage["kind"]): string;
  pageRange(start: number, end: number): string;
  storedPayload: string;
  loading: string;
  snapshot: string;
  manifests: string;
  dataFile: string;
  manifestRange(start: number, end: number): string;
  entryRange(start: number, end: number): string;
}

export interface InspectionNavigationNode {
  id: string;
  label: string;
  route: InspectionRoute | null;
  children: InspectionNavigationNode[];
}

export interface InspectionNavigationItem {
  id: string;
  label: string;
  route: InspectionRoute;
}

export function flattenInspectionNavigation(
  nodes: readonly InspectionNavigationNode[],
): InspectionNavigationItem[] {
  const result: InspectionNavigationItem[] = [];
  const visit = (node: InspectionNavigationNode) => {
    if (node.route) result.push({ id: node.id, label: node.label, route: node.route });
    for (const child of node.children) visit(child);
  };
  for (const node of nodes) visit(node);
  return result;
}

export function projectInspectionNavigation(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
): InspectionNavigationNode[] {
  if (session.tab.kind === "run") {
    return [{
      id: "run",
      label: labels.run,
      route: null,
      children: [
        leaf("run:summary", labels.runSummary, { root: "run", page: "summary" }),
        leaf("run:plans", labels.plans, { root: "run", page: "plans" }),
        leaf("run:arrow", labels.arrow, { root: "run", page: "arrow" }),
      ],
    }];
  }

  const file = session.data.targetKind === "paimonTable"
    ? projectPaimonFile(session, labels)
    : projectParquetFile(session, labels);
  return [
    file,
    leaf("query", labels.query, { root: "query" }),
  ];
}

function projectParquetFile(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
): InspectionNavigationNode {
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
      const columnPath = session.data.targetKind === "parquetFile"
        ? parquetColumnPath(session.data, rowGroup, filePage.column)
        : undefined;
      const pageChildren: InspectionNavigationNode[] = filePage.page !== "column-chunk"
        ? [{
            id: `page:${rowGroup}:${filePage.column}:${filePage.parquetPage}`,
            label: labels.page(
              filePage.parquetPage,
              currentParquetPage(session)?.kind,
            ),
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

function projectPaimonFile(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
): InspectionNavigationNode {
  if (session.data.targetKind !== "paimonTable") {
    return projectParquetFile(session, labels);
  }
  const route = session.route;
  const page: PaimonTableRoute | null = route.root === "file"
    && route.file.kind === "paimonTable"
    ? route.file.page
    : null;
  const hasSnapshot = session.data.overview?.snapshotId !== undefined;
  const children: InspectionNavigationNode[] = [];
  if (hasSnapshot) {
    children.push(leaf(
      "snapshot",
      labels.snapshot,
      { root: "file", file: paimonRoute({ page: "snapshot" }) },
    ));
  }
  children.push(leaf(
    "schema",
    labels.schema,
    { root: "file", file: paimonRoute({ page: "schema" }) },
  ));
  if (hasSnapshot) {
    const manifest = page && (page.page === "manifest" || page.page === "data-file")
      ? page.manifest
      : null;
    const manifestChildren: InspectionNavigationNode[] = [];
    if (manifest) {
      const manifestLabel = session.data.manifests?.items.find(
        (item) => item.reference === manifest,
      )?.fileName ?? manifest;
      const dataFileChildren: InspectionNavigationNode[] = [];
      if (page?.page === "data-file") {
        const entryLabel = session.data.manifestEntries[page.manifest]?.items.find(
          (item) => item.ordinal === page.entry,
        )?.fileName ?? labels.dataFile;
        dataFileChildren.push({
          id: `data-file:${page.manifest}:${page.entry}`,
          label: entryLabel,
          route: {
            root: "file",
            file: paimonRoute({ ...page, within: null }),
          },
          children: projectNestedParquet(session, labels, page),
        });
      }
      manifestChildren.push({
        id: `manifest:${manifest}`,
        label: manifestLabel,
        route: {
          root: "file",
          file: paimonRoute({ page: "manifest", manifest }),
        },
        children: dataFileChildren,
      });
    }
    children.push({
      id: "manifests",
      label: labels.manifests,
      route: { root: "file", file: paimonRoute({ page: "manifests" }) },
      children: manifestChildren,
    });
  }
  return {
    id: "file",
    label: labels.fileOverview,
    route: { root: "file", file: paimonRoute({ page: "overview" }) },
    children,
  };
}

function projectNestedParquet(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  dataFile: Extract<PaimonTableRoute, { page: "data-file" }>,
): InspectionNavigationNode[] {
  if (
    session.data.targetKind !== "paimonTable"
    || !session.data.nested
    || dataFile.fileReference === null
  ) return [];
  const within = dataFile.within;
  const level = (page: ParquetFileRoute): InspectionRoute => ({
    root: "file",
    file: paimonRoute({ ...dataFile, within: page }),
  });
  const rowGroup = within && (
    within.page === "row-group"
    || within.page === "column-chunk"
    || within.page === "page"
    || within.page === "page-stored-payload"
  ) ? within.rowGroup : null;
  const rowGroupChildren: InspectionNavigationNode[] = [];
  if (rowGroup !== null) {
    const columnOrdinal = within
      && (
        within.page === "column-chunk"
        || within.page === "page"
        || within.page === "page-stored-payload"
      )
      ? within.column
      : null;
    const columnChildren: InspectionNavigationNode[] = [];
    if (columnOrdinal !== null) {
      const columnPath = parquetColumnPath(
        session.data.nested,
        rowGroup,
        columnOrdinal,
      );
      const addressedPage = within && (
        within.page === "page"
        || within.page === "page-stored-payload"
      ) ? within : null;
      const pageChildren: InspectionNavigationNode[] = addressedPage
        ? [{
            id: `nested-page:${addressedPage.parquetPage}`,
            label: labels.page(
              addressedPage.parquetPage,
              session.data.nested.pages[
                parquetPageCollectionKey(rowGroup, columnOrdinal)
              ]?.items.find((item) => item.ordinal === addressedPage.parquetPage)?.kind,
            ),
            route: level({
              page: "page",
              rowGroup,
              column: columnOrdinal,
              parquetPage: addressedPage.parquetPage,
            }),
            children: [leaf(
              `nested-page-stored-payload:${addressedPage.parquetPage}`,
              labels.storedPayload,
              level({
                page: "page-stored-payload",
                rowGroup,
                column: columnOrdinal,
                parquetPage: addressedPage.parquetPage,
              }),
            )],
          }]
        : [];
      columnChildren.push({
        id: `nested-column:${columnOrdinal}`,
        label: columnPath ?? labels.columnChunk(columnOrdinal),
        route: level({ page: "column-chunk", rowGroup, column: columnOrdinal }),
        children: pageChildren,
      });
    }
    rowGroupChildren.push({
      id: `nested-row-group:${rowGroup}`,
      label: labels.rowGroup(rowGroup),
      route: level({ page: "row-group", rowGroup }),
      children: columnChildren,
    });
  }
  return [{
    id: "nested-row-groups",
    label: labels.rowGroups,
    route: level({ page: "row-groups" }),
    children: rowGroupChildren,
  }];
}

function currentSchemaTrace(session: InspectionSessionBinding): SchemaField[] {
  const route = session.route;
  if (route.root !== "file" || session.data.targetKind !== "parquetFile") return [];
  const filePage = parquetRoutePage(route.file);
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
  const route = session.route;
  if (route.root !== "file" || session.data.targetKind !== "parquetFile") return null;
  const filePage = parquetRoutePage(route.file);
  if (
    !filePage
    || (filePage.page !== "page"
      && filePage.page !== "page-stored-payload")
  ) return null;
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
