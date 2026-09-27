import { BUILD_QUERY } from "../../buildSelection";
import type {
  InspectionRoute,
  InspectionSessionBinding,
} from "../../types";
import {
  inspectionRouteKey,
  parquetRoutePage,
} from "../../workbench/inspectionRoute";
import { parquetRoute } from "./parquetFileRoute";
import { parquetPageCollectionKey } from "../../workbench/previewScope";
import type { InspectionOutlineRow } from "../../components/workbench/inspectionOutlineModel";
import type { InspectionOutlineLoad } from "../../components/workbench/inspectionOutlineModel";
import type { InspectionNavigationLabels } from "../../components/workbench/inspectionNavigationModel";
import {
  appendParquetAddressCollection,
  appendParquetSchemaCollection,
  parquetAddressNodeId,
  parquetAddressRangeAncestorIds,
  parquetSchemaFieldAncestorIds,
  standaloneParquetProjection,
} from "./parquetOutlineSupport";
import {
  formatFunctionIsRequestable,
  type FormatCapabilities,
} from "./types";

/** Standalone Parquet's complete bounded/lazy Outline projection. */
export function projectParquetOutline(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  expandedIds: ReadonlySet<string>,
): readonly InspectionOutlineRow[] {
  if (session.data.targetKind !== "parquetFile") {
    throw new Error("Parquet Outline cannot project another target kind");
  }
  const rows: InspectionOutlineRow[] = [];
  const currentKey = inspectionRouteKey(session.route);
  const append = (
    id: string,
    label: string,
    route: InspectionRoute,
    depth: number,
    expandable: boolean,
  ) => rows.push({
    id,
    label,
    route,
    depth,
    current: inspectionRouteKey(route) === currentKey,
    expandable,
    expanded: expandable && expandedIds.has(id),
  });
  const projection = standaloneParquetProjection(
    session.data,
    session.ui.busy === "pages",
    session.outline,
  );
  append(
    "file",
    labels.fileOverview,
    { root: "file", file: parquetRoute({ page: "overview" }) },
    0,
    true,
  );
  if (expandedIds.has("file")) {
    const schema = session.data.overview?.schema ?? [];
    append(
      "schema",
      labels.schema,
      { root: "file", file: parquetRoute({ page: "schema" }) },
      1,
      schema.length > 0,
    );
    if (expandedIds.has("schema")) {
      appendParquetSchemaCollection(
        schema,
        2,
        expandedIds,
        currentKey,
        rows,
        labels,
      );
    }
    const rowGroupCount = session.data.overview?.rowGroupCount
      ?? session.data.rowGroupTotal;
    append(
      "row-groups",
      labels.rowGroups,
      { root: "file", file: parquetRoute({ page: "row-groups" }) },
      1,
      rowGroupCount > 0,
    );
    if (expandedIds.has("row-groups")) {
      appendParquetAddressCollection({
        kind: "row-group",
        total: rowGroupCount,
        depth: 2,
        expandedIds,
        rows,
        labels,
        projection,
        currentKey,
      });
    }
  }
  append("revision", labels.revision, { root: "revision" }, 0, false);
  if (BUILD_QUERY) append("query", labels.query, { root: "query" }, 0, false);
  return rows;
}

export function parquetOutlineAncestorIds(
  session: InspectionSessionBinding,
): readonly string[] {
  if (session.data.targetKind !== "parquetFile" || session.route.root !== "file") {
    return [];
  }
  const page = parquetRoutePage(session.route.file);
  if (!page || page.page === "overview") return [];
  if (page.page === "schema") return ["file"];
  if (page.page === "schema-field") {
    return [
      "file",
      "schema",
      ...(parquetSchemaFieldAncestorIds(
        session.data.overview?.schema ?? [],
        page.fieldId,
      ) ?? []),
    ];
  }
  const projection = standaloneParquetProjection(session.data);
  const ancestors = ["file", "row-groups"];
  if (page.page === "row-groups") return ["file"];
  ancestors.push(...parquetAddressRangeAncestorIds(
    projection,
    "row-group",
    page.rowGroup,
    session.data.overview?.rowGroupCount ?? 0,
  ));
  if (page.page === "row-group") return ancestors;
  ancestors.push(parquetAddressNodeId(projection, "row-group", page.rowGroup));
  const columnTotal = session.data.columnChunks[page.rowGroup]?.total
    ?? session.data.overview?.leafColumnCount
    ?? 0;
  ancestors.push(...parquetAddressRangeAncestorIds(
    projection,
    "column",
    page.column,
    columnTotal,
    [page.rowGroup],
  ));
  if (page.page === "column-chunk") return ancestors;
  ancestors.push(parquetAddressNodeId(
    projection,
    "column",
    page.rowGroup,
    page.column,
  ));
  const pageTotal = session.data.pages[
    parquetPageCollectionKey(page.rowGroup, page.column)
  ]?.total ?? 0;
  ancestors.push(...parquetAddressRangeAncestorIds(
    projection,
    "page",
    page.parquetPage,
    pageTotal,
    [page.rowGroup, page.column],
  ));
  if (page.page === "page-stored-payload") {
    ancestors.push(parquetAddressNodeId(
      projection,
      "page",
      page.rowGroup,
      page.column,
      page.parquetPage,
    ));
  }
  return ancestors;
}

export function parquetOutlineLoadIsAvailable(
  load: InspectionOutlineLoad,
  capabilities: FormatCapabilities,
): boolean {
  if (load.kind === "parquetColumnChunks") {
    return formatFunctionIsRequestable(capabilities, "parquet.column-chunks");
  }
  if (load.kind === "parquetPages") {
    return formatFunctionIsRequestable(capabilities, "parquet.pages");
  }
  return true;
}

export function parquetOutlineRouteAllowsExpansion(
  route: InspectionRoute | null,
  capabilities: FormatCapabilities,
): boolean {
  if (route?.root !== "file" || route.file.kind !== "parquetFile") return true;
  switch (route.file.page.page) {
    case "plugin":
    case "document":
      return false;
    case "overview":
      return formatFunctionIsRequestable(capabilities, "parquet.schema")
        || formatFunctionIsRequestable(capabilities, "parquet.row-groups");
    case "schema":
    case "schema-field":
      return formatFunctionIsRequestable(capabilities, "parquet.schema");
    case "row-groups":
      return formatFunctionIsRequestable(capabilities, "parquet.row-groups");
    case "row-group":
      return formatFunctionIsRequestable(capabilities, "parquet.column-chunks");
    case "column-chunk":
      return formatFunctionIsRequestable(capabilities, "parquet.pages");
    case "page":
      return formatFunctionIsRequestable(capabilities, "parquet.page-introspect");
    case "page-stored-payload":
      return false;
  }
}
