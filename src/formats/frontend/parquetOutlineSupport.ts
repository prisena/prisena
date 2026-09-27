import type {
  InspectionRoute,
  InspectionSessionBinding,
  ParquetFileRoute,
  ParquetInspectorData,
  ParquetLevels,
  SchemaField,
} from "../../types";
import { inspectionRouteKey } from "../../workbench/inspectionRoute";
import { parquetRoute } from "./parquetFileRoute";
import { structureWindowRows } from "../../workbench/inspectionPaging";
import {
  hasParquetColumnPathRange,
  parquetColumnPath,
} from "../../workbench/parquetColumnPaths";
import { parquetPageCollectionKey } from "../../workbench/previewScope";
import {
  boundedRangeSpan,
  OUTLINE_DIRECT_CHILD_LIMIT as DIRECT_CHILD_LIMIT,
  windowOffsetFor,
} from "../../shared/paging";
import type {
  InspectionOutlineLevel,
  InspectionOutlineLoad,
  InspectionOutlineRow,
} from "../../components/workbench/inspectionOutlineModel";
import type { InspectionNavigationLabels } from "../../components/workbench/inspectionNavigationModel";

const ROW_GROUP_DIRECT_CHILD_LIMIT = 100;

export interface ParquetAddressProjection {
  readonly levels: ParquetLevels;
  readonly outline: InspectionSessionBinding["outline"];
  readonly idPrefix: string;
  readonly idContext: readonly (string | number)[];
  readonly fallbackColumnTotal: number;
  readonly pagesLoading: boolean;
  buildRoute(page: ParquetFileRoute): InspectionRoute;
  loadRowGroups?(offset: number): InspectionOutlineLoad;
  loadColumnChunks(rowGroup: number, offset: number): InspectionOutlineLoad;
  loadPages(rowGroup: number, column: number, offset: number): InspectionOutlineLoad;
}

export function standaloneParquetProjection(
  data: ParquetInspectorData,
  pagesLoading = false,
  outline?: InspectionSessionBinding["outline"],
): ParquetAddressProjection {
  return {
    levels: data,
    outline,
    idPrefix: "",
    idContext: [],
    fallbackColumnTotal: data.overview?.leafColumnCount ?? 0,
    pagesLoading,
    buildRoute: (page) => ({ root: "file", file: parquetRoute(page) }),
    loadColumnChunks: (rowGroup, offset) => ({
      kind: "parquetColumnChunks",
      rowGroup,
      offset,
    }),
    loadPages: (rowGroup, column, offset) => ({
      kind: "parquetPages",
      rowGroup,
      column,
      offset,
    }),
  };
}

export function appendParquetSchemaCollection(
  fields: readonly SchemaField[],
  depth: number,
  expandedIds: ReadonlySet<string>,
  currentKey: string,
  rows: InspectionOutlineRow[],
  labels: InspectionNavigationLabels,
  context: readonly string[] = [],
): void {
  appendSchemaSlice(
    fields,
    0,
    fields.length,
    depth,
    expandedIds,
    currentKey,
    rows,
    labels,
    context,
  );
}

function appendSchemaSlice(
  fields: readonly SchemaField[],
  start: number,
  end: number,
  depth: number,
  expandedIds: ReadonlySet<string>,
  currentKey: string,
  rows: InspectionOutlineRow[],
  labels: InspectionNavigationLabels,
  context: readonly string[],
): void {
  const count = end - start;
  if (count > DIRECT_CHILD_LIMIT) {
    const span = boundedRangeSpan(count);
    for (let rangeStart = start; rangeStart < end; rangeStart += span) {
      const rangeEnd = Math.min(end, rangeStart + span);
      const id = knownRangeId(
        "schema-range",
        context,
        rangeStart,
        rangeEnd - 1,
      );
      rows.push({
        id,
        label: labels.columnRange(rangeStart, rangeEnd - 1),
        depth,
        route: null,
        current: false,
        expandable: true,
        expanded: expandedIds.has(id),
        level: "schema",
      });
      if (expandedIds.has(id)) {
        appendSchemaSlice(
          fields,
          rangeStart,
          rangeEnd,
          depth + 1,
          expandedIds,
          currentKey,
          rows,
          labels,
          context,
        );
      }
    }
    return;
  }
  for (let index = start; index < end; index += 1) {
    const field = fields[index];
    if (!field) continue;
    const id = `schema-field:${field.id}`;
    const route: InspectionRoute = {
      root: "file",
      file: parquetRoute({ page: "schema-field", fieldId: field.id }),
    };
    const expandable = Boolean(field.children?.length);
    rows.push({
      id,
      label: field.name,
      depth,
      route,
      current: inspectionRouteKey(route) === currentKey,
      expandable,
      expanded: expandable && expandedIds.has(id),
    });
    if (expandable && expandedIds.has(id)) {
      appendParquetSchemaCollection(
        field.children ?? [],
        depth + 1,
        expandedIds,
        currentKey,
        rows,
        labels,
        [...context, field.id],
      );
    }
  }
}

function columnPathLoad(
  projection: ParquetAddressProjection,
  rowGroup: number,
  start: number,
  end: number,
): InspectionOutlineLoad | undefined {
  if (
    end <= start
    || end - start > structureWindowRows()
    || hasParquetColumnPathRange(projection.levels, rowGroup, start, end)
  ) return undefined;
  const pending = projection.outline?.pendingColumn;
  if (pending?.offset === start) return undefined;
  return projection.loadColumnChunks(rowGroup, start);
}

export function appendParquetAddressCollection({
  kind,
  total,
  start = 0,
  end = total,
  depth,
  expandedIds,
  rows,
  labels,
  projection,
  currentKey,
  rowGroup,
}: {
  kind: "row-group" | "column" | "page";
  total: number;
  start?: number;
  end?: number;
  depth: number;
  expandedIds: ReadonlySet<string>;
  rows: InspectionOutlineRow[];
  labels: InspectionNavigationLabels;
  projection: ParquetAddressProjection;
  currentKey: string;
  rowGroup?: number;
}): void {
  const count = Math.max(0, end - start);
  const directChildLimit = kind === "row-group"
    ? ROW_GROUP_DIRECT_CHILD_LIMIT
    : kind === "column"
      ? structureWindowRows()
      : DIRECT_CHILD_LIMIT;
  if (count > directChildLimit) {
    const span = boundedRangeSpan(count, directChildLimit);
    for (let rangeStart = start; rangeStart < end; rangeStart += span) {
      const rangeEnd = Math.min(end, rangeStart + span);
      const id = parquetAddressRangeId(
        projection,
        kind,
        rangeStart,
        rangeEnd - 1,
        rowGroup === undefined ? [] : [rowGroup],
      );
      rows.push({
        id,
        label: rangeLabel(labels, kind, rangeStart, rangeEnd - 1),
        depth,
        route: null,
        current: false,
        expandable: true,
        expanded: expandedIds.has(id),
        level: addressLevel(kind),
        loadOnExpand: kind === "column" && rowGroup !== undefined
          ? columnPathLoad(projection, rowGroup, rangeStart, rangeEnd)
          : undefined,
      });
      if (expandedIds.has(id)) {
        appendParquetAddressCollection({
          kind,
          total,
          start: rangeStart,
          end: rangeEnd,
          depth: depth + 1,
          expandedIds,
          rows,
          labels,
          projection,
          currentKey,
          rowGroup,
        });
      }
    }
    return;
  }
  for (let ordinal = start; ordinal < end; ordinal += 1) {
    if (kind === "row-group") {
      appendRowGroup(ordinal, depth, expandedIds, rows, labels, projection, currentKey);
    } else if (kind === "column" && rowGroup !== undefined) {
      appendColumn(
        rowGroup,
        ordinal,
        depth,
        expandedIds,
        rows,
        labels,
        projection,
        currentKey,
      );
    }
  }
}

function appendRowGroup(
  ordinal: number,
  depth: number,
  expandedIds: ReadonlySet<string>,
  rows: InspectionOutlineRow[],
  labels: InspectionNavigationLabels,
  projection: ParquetAddressProjection,
  currentKey: string,
): void {
  const id = parquetAddressNodeId(projection, "row-group", ordinal);
  const route = projection.buildRoute({ page: "row-group", rowGroup: ordinal });
  const retained = projection.levels.rowGroups.find((group) => group.ordinal === ordinal);
  const total = projection.levels.columnChunks[ordinal]?.total
    ?? retained?.columns
    ?? projection.fallbackColumnTotal;
  const rowGroupLoad = !retained && projection.loadRowGroups
    ? projection.loadRowGroups(windowOffsetFor(ordinal, structureWindowRows()))
    : undefined;
  const expandable = total > 0 || rowGroupLoad !== undefined;
  const expanded = expandable && expandedIds.has(id);
  rows.push({
    id,
    label: labels.rowGroup(ordinal),
    depth,
    route,
    current: inspectionRouteKey(route) === currentKey,
    expandable,
    expanded,
    loadOnExpand: rowGroupLoad
      ?? (expandable && total <= structureWindowRows()
        ? columnPathLoad(projection, ordinal, 0, total)
        : undefined),
  });
  if (!expanded || rowGroupLoad) return;
  appendParquetAddressCollection({
    kind: "column",
    total,
    depth: depth + 1,
    expandedIds,
    rows,
    labels,
    projection,
    currentKey,
    rowGroup: ordinal,
  });
}

function appendColumn(
  rowGroup: number,
  ordinal: number,
  depth: number,
  expandedIds: ReadonlySet<string>,
  rows: InspectionOutlineRow[],
  labels: InspectionNavigationLabels,
  projection: ParquetAddressProjection,
  currentKey: string,
): void {
  const id = parquetAddressNodeId(projection, "column", rowGroup, ordinal);
  const path = parquetColumnPath(projection.levels, rowGroup, ordinal);
  const route = projection.buildRoute({
    page: "column-chunk",
    rowGroup,
    column: ordinal,
  });
  const columnKey = inspectionRouteKey(route);
  const addressed = currentKey === columnKey || currentKey.startsWith(`${columnKey}/pages/`);
  const pageKey = parquetPageCollectionKey(rowGroup, ordinal);
  const routePage = addressed ? projection.levels.pages[pageKey] : undefined;
  const page = routePage ?? projection.outline?.pages[pageKey];
  const routeLoading = addressed && projection.pagesLoading;
  const pending = projection.outline?.pendingPage;
  const outlineLoading = Boolean(
    pending?.rowGroup === rowGroup && pending.column === ordinal,
  );
  const expandable = page?.total !== 0;
  const expanded = expandable
    && expandedIds.has(id)
    && (page !== undefined || routeLoading || outlineLoading);
  rows.push({
    id,
    label: path
      ? `${labels.columnChunk(ordinal)} · ${path}`
      : labels.columnChunk(ordinal),
    depth,
    route,
    current: inspectionRouteKey(route) === currentKey,
    expandable,
    expanded,
    loadOnExpand: expandable && !page && !routeLoading && !outlineLoading
      ? projection.loadPages(rowGroup, ordinal, 0)
      : undefined,
  });
  if (!expanded) return;
  if (!page) {
    rows.push({
      id: `page-loading:${rowGroup}:${ordinal}`,
      label: labels.loading,
      depth: depth + 1,
      route: null,
      current: false,
      expandable: false,
      expanded: false,
      placeholder: true,
    });
    return;
  }
  appendPageCollection(
    page.total,
    rowGroup,
    ordinal,
    depth + 1,
    expandedIds,
    rows,
    labels,
    projection,
    currentKey,
  );
}

function appendPageCollection(
  total: number,
  rowGroup: number,
  column: number,
  depth: number,
  expandedIds: ReadonlySet<string>,
  rows: InspectionOutlineRow[],
  labels: InspectionNavigationLabels,
  projection: ParquetAddressProjection,
  currentKey: string,
): void {
  if (total > DIRECT_CHILD_LIMIT) {
    const span = boundedRangeSpan(total);
    for (let start = 0; start < total; start += span) {
      const end = Math.min(total, start + span);
      const id = parquetAddressRangeId(
        projection,
        "page",
        start,
        end - 1,
        [rowGroup, column],
      );
      rows.push({
        id,
        label: labels.pageRange(start, end - 1),
        depth,
        route: null,
        current: false,
        expandable: true,
        expanded: expandedIds.has(id),
        level: "page",
      });
      if (expandedIds.has(id)) {
        appendPageRange(
          start,
          end,
          rowGroup,
          column,
          depth + 1,
          expandedIds,
          rows,
          labels,
          projection,
          currentKey,
        );
      }
    }
    return;
  }
  appendPages(0, total, rowGroup, column, depth, expandedIds, rows, labels, projection, currentKey);
}

function appendPageRange(
  start: number,
  end: number,
  rowGroup: number,
  column: number,
  depth: number,
  expandedIds: ReadonlySet<string>,
  rows: InspectionOutlineRow[],
  labels: InspectionNavigationLabels,
  projection: ParquetAddressProjection,
  currentKey: string,
): void {
  const count = end - start;
  if (count <= DIRECT_CHILD_LIMIT) {
    appendPages(start, end, rowGroup, column, depth, expandedIds, rows, labels, projection, currentKey);
    return;
  }
  const span = boundedRangeSpan(count);
  for (let rangeStart = start; rangeStart < end; rangeStart += span) {
    const rangeEnd = Math.min(end, rangeStart + span);
    const id = parquetAddressRangeId(
      projection,
      "page",
      rangeStart,
      rangeEnd - 1,
      [rowGroup, column],
    );
    rows.push({
      id,
      label: labels.pageRange(rangeStart, rangeEnd - 1),
      depth,
      route: null,
      current: false,
      expandable: true,
      expanded: expandedIds.has(id),
      level: "page",
    });
    if (expandedIds.has(id)) {
      appendPageRange(
        rangeStart,
        rangeEnd,
        rowGroup,
        column,
        depth + 1,
        expandedIds,
        rows,
        labels,
        projection,
        currentKey,
      );
    }
  }
}

function appendPages(
  start: number,
  end: number,
  rowGroup: number,
  column: number,
  depth: number,
  expandedIds: ReadonlySet<string>,
  rows: InspectionOutlineRow[],
  labels: InspectionNavigationLabels,
  projection: ParquetAddressProjection,
  currentKey: string,
): void {
  const pageKey = parquetPageCollectionKey(rowGroup, column);
  const page = projection.levels.pages[pageKey] ?? projection.outline?.pages[pageKey];
  for (let ordinal = start; ordinal < end; ordinal += 1) {
    const evidence = page?.items.find((item) => item.ordinal === ordinal);
    const route = projection.buildRoute({
      page: "page",
      rowGroup,
      column,
      parquetPage: ordinal,
    });
    const id = parquetAddressNodeId(projection, "page", rowGroup, column, ordinal);
    const expanded = expandedIds.has(id);
    rows.push({
      id,
      label: labels.page(ordinal, evidence?.kind),
      depth,
      route,
      current: inspectionRouteKey(route) === currentKey,
      expandable: true,
      expanded,
    });
    if (expanded) {
      const storedPayloadRoute = projection.buildRoute({
        page: "page-stored-payload",
        rowGroup,
        column,
        parquetPage: ordinal,
      });
      rows.push({
        id: `${id}:stored-payload`,
        label: labels.storedPayload,
        depth: depth + 1,
        route: storedPayloadRoute,
        current: inspectionRouteKey(storedPayloadRoute) === currentKey,
        expandable: false,
        expanded: false,
      });
    }
  }
}

function addressLevel(kind: "row-group" | "column" | "page"): InspectionOutlineLevel {
  if (kind === "row-group") return "row-group";
  if (kind === "column") return "column-chunk";
  return "page";
}

function rangeLabel(
  labels: InspectionNavigationLabels,
  kind: "row-group" | "column" | "page",
  start: number,
  end: number,
): string {
  if (kind === "row-group") return labels.rowGroupRange(start, end);
  if (kind === "column") return labels.columnRange(start, end);
  return labels.pageRange(start, end);
}

function knownRangeId(
  prefix: string,
  context: readonly (string | number)[],
  start: number,
  end: number,
): string {
  return [prefix, ...context, start, end].join(":");
}

export function parquetSchemaFieldAncestorIds(
  fields: readonly SchemaField[],
  targetId: string,
  context: readonly string[] = [],
): string[] | null {
  for (let index = 0; index < fields.length; index += 1) {
    const field = fields[index];
    if (!field) continue;
    const ranges = knownRangeAncestorIds("schema-range", context, index, fields.length);
    if (field.id === targetId) return ranges;
    const child = parquetSchemaFieldAncestorIds(
      field.children ?? [],
      targetId,
      [...context, field.id],
    );
    if (child !== null) {
      return [...ranges, `schema-field:${field.id}`, ...child];
    }
  }
  return null;
}

function knownRangeAncestorIds(
  prefix: string,
  context: readonly (string | number)[],
  ordinal: number,
  total: number,
): string[] {
  const ids: string[] = [];
  let scopeStart = 0;
  let scopeEnd = total;
  while (scopeEnd - scopeStart > DIRECT_CHILD_LIMIT) {
    const span = boundedRangeSpan(scopeEnd - scopeStart);
    const start = windowOffsetFor(ordinal, span, scopeStart);
    const end = Math.min(scopeEnd, start + span);
    ids.push(knownRangeId(prefix, context, start, end - 1));
    scopeStart = start;
    scopeEnd = end;
  }
  return ids;
}

export function parquetAddressNodeId(
  projection: ParquetAddressProjection,
  kind: "row-group" | "column" | "page",
  ...coordinates: readonly number[]
): string {
  return [
    `${projection.idPrefix}${kind}`,
    ...projection.idContext,
    ...coordinates,
  ].join(":");
}

function parquetAddressRangeId(
  projection: ParquetAddressProjection,
  kind: "row-group" | "column" | "page",
  start: number,
  end: number,
  context: readonly number[],
): string {
  return [
    `${projection.idPrefix}${kind}-range`,
    ...projection.idContext,
    ...context,
    start,
    end,
  ].join(":");
}

export function parquetAddressRangeAncestorIds(
  projection: ParquetAddressProjection,
  kind: "row-group" | "column" | "page",
  ordinal: number,
  total: number,
  context: readonly number[] = [],
): string[] {
  if (!Number.isSafeInteger(ordinal) || ordinal < 0 || ordinal >= total) return [];
  const ids: string[] = [];
  let scopeStart = 0;
  let scopeEnd = total;
  const directChildLimit = kind === "row-group"
    ? ROW_GROUP_DIRECT_CHILD_LIMIT
    : kind === "column"
      ? structureWindowRows()
      : DIRECT_CHILD_LIMIT;
  while (scopeEnd - scopeStart > directChildLimit) {
    const span = boundedRangeSpan(scopeEnd - scopeStart, directChildLimit);
    const start = windowOffsetFor(ordinal, span, scopeStart);
    const end = Math.min(scopeEnd, start + span);
    ids.push(parquetAddressRangeId(
      projection,
      kind,
      start,
      end - 1,
      context,
    ));
    scopeStart = start;
    scopeEnd = end;
  }
  return ids;
}
