import type {
  AvroFileRoute,
  InspectionRoute,
  OrcFileRoute,
  OrcStripe,
  PaimonInspectorData,
  PaimonOutlineDataFileProjection,
  PaimonOutlineDataFileRoute,
  PaimonOutlineStructureRequest,
  PaimonSessionProjection,
} from "../../types";
import { inspectionRouteKey, paimonRoute } from "../../workbench/inspectionRoute";
import type { InspectionNavigationLabels } from "./inspectionNavigationModel";
import type { InspectionOutlineRow } from "./inspectionOutlineModel";

const DIRECT_CHILD_LIMIT = 500;
const RANGE_SIZE = 100;
const STRUCTURE_PAGE_SIZE = 100;

type OrcStructure = Extract<
  PaimonOutlineDataFileProjection["structure"],
  { kind: "orcFile" }
>;
type AvroStructure = Extract<
  PaimonOutlineDataFileProjection["structure"],
  { kind: "avroFile" }
>;

interface FormatOutlineOptions {
  dataFile: PaimonOutlineDataFileRoute;
  depth: number;
  expandedIds: ReadonlySet<string>;
  projection: PaimonSessionProjection;
  labels: InspectionNavigationLabels;
  currentKey: string;
  rows: InspectionOutlineRow[];
}

export function appendPaimonOrcOutline(options: FormatOutlineOptions & {
  retained: OrcStructure | null;
  current: PaimonInspectorData["nestedOrc"];
}) {
  const structure = mergeOrcStructure(options.retained, options.current);
  const {
    dataFile,
    depth,
    expandedIds,
    projection,
    labels,
    currentKey,
    rows,
  } = options;
  const identity = dataFile.dataFileIdentityReference;
  const level = (page: OrcFileRoute): InspectionRoute => ({
    root: "file",
    file: paimonRoute({
      ...dataFile,
      within: null,
      physical: { kind: "orcFile", page },
    }),
  });
  const schemaId = `paimon-orc-schema:${identity}`;
  const schemaRequest: PaimonOutlineStructureRequest = {
    kind: "orcSchema",
    dataFile,
    offset: 0,
  };
  const schemaPending = structureRequestIsPending(projection, schemaRequest);
  const schemaPages = structure?.schemaPages ?? [];
  const schemaRoute = level({ page: "schema" });
  rows.push({
    id: schemaId,
    label: labels.schema,
    depth,
    route: schemaRoute,
    current: inspectionRouteKey(schemaRoute) === currentKey,
    expandable: true,
    expanded: expandedIds.has(schemaId),
    loadOnExpand: schemaPages.length === 0 && !schemaPending
      ? { kind: "paimonStructure", request: schemaRequest }
      : undefined,
  });
  if (expandedIds.has(schemaId)) {
    if (schemaPages.length === 0 && schemaPending) {
      appendPlaceholder(`${schemaId}:loading`, labels.loading, depth + 1, rows);
    } else {
      for (const item of mergeBoundedItems(schemaPages, (node) => node.columnId)) {
        rows.push({
          id: `paimon-orc-schema-node:${identity}:${item.columnId}`,
          label: item.fieldName
            ? `${item.columnId} · ${item.fieldName}`
            : `${item.columnId} · ${item.kind}`,
          depth: depth + 1,
          route: null,
          current: false,
          expandable: false,
          expanded: false,
          level: "schema",
        });
      }
    }
  }

  const stripesId = `paimon-orc-stripes:${identity}`;
  const stripesRequest: PaimonOutlineStructureRequest = {
    kind: "orcStripes",
    dataFile,
    offset: 0,
  };
  const stripesPending = structureRequestIsPending(projection, stripesRequest);
  const stripePages = structure?.stripePages ?? [];
  const stripesRoute = level({ page: "stripes" });
  rows.push({
    id: stripesId,
    label: labels.orcStripes,
    depth,
    route: stripesRoute,
    current: inspectionRouteKey(stripesRoute) === currentKey,
    expandable: true,
    expanded: expandedIds.has(stripesId),
    loadOnExpand: stripePages.length === 0 && !stripesPending
      ? { kind: "paimonStructure", request: stripesRequest }
      : undefined,
  });
  if (!expandedIds.has(stripesId)) return;
  if (stripePages.length === 0) {
    if (stripesPending) {
      appendPlaceholder(`${stripesId}:loading`, labels.loading, depth + 1, rows);
    }
    return;
  }
  const stripes = mergeBoundedItems(stripePages, (stripe) => stripe.ordinal);
  appendOrdinalCollection({
    total: stripePages[0]?.total ?? stripes.length,
    depth: depth + 1,
    rangePrefix: `paimon-orc-stripe-range:${identity}`,
    expandedIds,
    rows,
    rangeLabel: labels.rowGroupRange,
    appendItem: (ordinal, itemDepth) => appendOrcStripe({
      ...options,
      structure,
      stripe: ordinal,
      evidence: stripes.find((candidate) => candidate.ordinal === ordinal) ?? null,
      depth: itemDepth,
      level,
    }),
  });
}

function appendOrcStripe(options: FormatOutlineOptions & {
  structure: OrcStructure | null;
  stripe: number;
  evidence: OrcStripe | null;
  level(page: OrcFileRoute): InspectionRoute;
}) {
  const {
    dataFile,
    structure,
    stripe,
    evidence,
    depth,
    expandedIds,
    projection,
    labels,
    currentKey,
    rows,
    level,
  } = options;
  const identity = dataFile.dataFileIdentityReference;
  const id = `paimon-orc-stripe:${identity}:${stripe}`;
  const request: PaimonOutlineStructureRequest = evidence
    ? { kind: "orcColumns", dataFile, stripe, offset: 0 }
    : {
        kind: "orcStripes",
        dataFile,
        offset: Math.floor(stripe / STRUCTURE_PAGE_SIZE) * STRUCTURE_PAGE_SIZE,
      };
  const pending = structureRequestIsPending(projection, request);
  const columnPages = structure?.columnPages.filter(
    (page) => page.stripe === stripe,
  ) ?? [];
  const route = level({ page: "stripe", stripe });
  rows.push({
    id,
    label: labels.orcStripe(stripe),
    depth,
    route,
    current: inspectionRouteKey(route) === currentKey,
    expandable: true,
    expanded: expandedIds.has(id),
    loadOnExpand: columnPages.length === 0 && !pending
      ? { kind: "paimonStructure", request }
      : undefined,
  });
  if (!expandedIds.has(id)) return;
  if (columnPages.length === 0) {
    if (pending) appendPlaceholder(`${id}:loading`, labels.loading, depth + 1, rows);
    return;
  }
  const columns = mergeBoundedItems(
    columnPages.map((entry) => entry.page),
    (column) => column.columnId,
  );
  appendOrdinalCollection({
    total: columnPages[0]?.page.total ?? evidence?.columnCount ?? columns.length,
    depth: depth + 1,
    rangePrefix: `paimon-orc-column-range:${identity}:${stripe}`,
    expandedIds,
    rows,
    rangeLabel: labels.columnRange,
    appendItem: (column, itemDepth) => appendOrcColumn({
      ...options,
      column,
      depth: itemDepth,
    }),
  });
}

function appendOrcColumn(options: FormatOutlineOptions & {
  structure: OrcStructure | null;
  stripe: number;
  column: number;
  level(page: OrcFileRoute): InspectionRoute;
}) {
  const {
    dataFile,
    structure,
    stripe,
    column,
    depth,
    expandedIds,
    projection,
    labels,
    currentKey,
    rows,
    level,
  } = options;
  const identity = dataFile.dataFileIdentityReference;
  const id = `paimon-orc-column:${identity}:${stripe}:${column}`;
  const streamPages = structure?.streamPages.filter((page) => (
    page.stripe === stripe && page.column === column
  )) ?? [];
  const request: PaimonOutlineStructureRequest = {
    kind: "orcStreams",
    dataFile,
    stripe,
    column,
    offset: 0,
  };
  const pending = structureRequestIsPending(projection, request);
  const route = level({ page: "column", stripe, column });
  rows.push({
    id,
    label: labels.orcColumn(column),
    depth,
    route,
    current: inspectionRouteKey(route) === currentKey,
    expandable: true,
    expanded: expandedIds.has(id),
    loadOnExpand: streamPages.length === 0 && !pending
      ? { kind: "paimonStructure", request }
      : undefined,
  });
  if (!expandedIds.has(id)) return;
  if (streamPages.length === 0) {
    if (pending) appendPlaceholder(`${id}:loading`, labels.loading, depth + 1, rows);
    return;
  }
  const streams = mergeBoundedItems(
    streamPages.map((entry) => entry.page),
    (stream) => stream.streamOrdinal,
  );
  for (const stream of streams) {
    const streamId = `paimon-orc-stream:${identity}:${stripe}:${stream.streamOrdinal}`;
    const streamRoute = level({
      page: "stream",
      stripe,
      stream: stream.streamOrdinal,
    });
    rows.push({
      id: streamId,
      label: labels.orcStream(stream.streamOrdinal),
      depth: depth + 1,
      route: streamRoute,
      current: inspectionRouteKey(streamRoute) === currentKey,
      expandable: true,
      expanded: expandedIds.has(streamId),
    });
    if (!expandedIds.has(streamId)) continue;
    const storedRoute = level({
      page: "stream-stored-payload",
      stripe,
      stream: stream.streamOrdinal,
    });
    rows.push({
      id: `${streamId}:stored-payload`,
      label: labels.storedPayload,
      depth: depth + 2,
      route: storedRoute,
      current: inspectionRouteKey(storedRoute) === currentKey,
      expandable: false,
      expanded: false,
    });
  }
}

export function appendPaimonAvroOutline(options: FormatOutlineOptions & {
  retained: AvroStructure | null;
  current: PaimonInspectorData["nestedAvro"];
}) {
  const structure = mergeAvroStructure(options.retained, options.current);
  const {
    dataFile,
    depth,
    expandedIds,
    projection,
    labels,
    currentKey,
    rows,
  } = options;
  const identity = dataFile.dataFileIdentityReference;
  const level = (page: AvroFileRoute): InspectionRoute => ({
    root: "file",
    file: paimonRoute({
      ...dataFile,
      within: null,
      physical: { kind: "avroFile", page },
    }),
  });
  const headerRoute = level({ page: "header" });
  rows.push({
    id: `paimon-avro-header:${identity}`,
    label: "Header",
    depth,
    route: headerRoute,
    current: inspectionRouteKey(headerRoute) === currentKey,
    expandable: false,
    expanded: false,
  });

  const schemaId = `paimon-avro-schema:${identity}`;
  const schemaRequest: PaimonOutlineStructureRequest = {
    kind: "avroSchema",
    dataFile,
    offset: 0,
  };
  const schemaPending = structureRequestIsPending(projection, schemaRequest);
  const schemaPages = structure?.schemaPages ?? [];
  const schemaRoute = level({ page: "schema" });
  rows.push({
    id: schemaId,
    label: options.labels.schema,
    depth,
    route: schemaRoute,
    current: inspectionRouteKey(schemaRoute) === currentKey,
    expandable: true,
    expanded: expandedIds.has(schemaId),
    loadOnExpand: schemaPages.length === 0 && !schemaPending
      ? { kind: "paimonStructure", request: schemaRequest }
      : undefined,
  });
  if (expandedIds.has(schemaId)) {
    if (schemaPages.length === 0 && schemaPending) {
      appendPlaceholder(`${schemaId}:loading`, labels.loading, depth + 1, rows);
    } else {
      for (const item of mergeBoundedItems(schemaPages, (node) => node.pointer)) {
        rows.push({
          id: `paimon-avro-schema-node:${identity}:${item.pointer}`,
          label: item.name ?? item.pointer,
          depth: depth + 1,
          route: null,
          current: false,
          expandable: false,
          expanded: false,
          level: "schema",
        });
      }
    }
  }

  const blocksId = `paimon-avro-blocks:${identity}`;
  const blocksRequest: PaimonOutlineStructureRequest = {
    kind: "avroBlocks",
    dataFile,
    offset: 0,
  };
  const blocksPending = structureRequestIsPending(projection, blocksRequest);
  const blockPages = structure?.blockPages ?? [];
  const blocksRoute = level({ page: "blocks" });
  rows.push({
    id: blocksId,
    label: "Data Blocks",
    depth,
    route: blocksRoute,
    current: inspectionRouteKey(blocksRoute) === currentKey,
    expandable: true,
    expanded: expandedIds.has(blocksId),
    loadOnExpand: blockPages.length === 0 && !blocksPending
      ? { kind: "paimonStructure", request: blocksRequest }
      : undefined,
  });
  if (!expandedIds.has(blocksId)) return;
  if (blockPages.length === 0) {
    if (blocksPending) appendPlaceholder(`${blocksId}:loading`, labels.loading, depth + 1, rows);
    return;
  }
  const blocks = mergeBoundedItems(blockPages, (block) => block.ordinal);
  appendOrdinalCollection({
    total: blockPages[0]?.total ?? blocks.length,
    depth: depth + 1,
    rangePrefix: `paimon-avro-block-range:${identity}`,
    expandedIds,
    rows,
    rangeLabel: labels.pageRange,
    appendItem: (ordinal, itemDepth) => {
      const id = `paimon-avro-block:${identity}:${ordinal}`;
      const route = level({ page: "block", block: ordinal });
      rows.push({
        id,
        label: `Block ${ordinal}`,
        depth: itemDepth,
        route,
        current: inspectionRouteKey(route) === currentKey,
        expandable: true,
        expanded: expandedIds.has(id),
      });
      if (!expandedIds.has(id)) return;
      const storedRoute = level({ page: "block-stored-payload", block: ordinal });
      rows.push({
        id: `${id}:stored-payload`,
        label: labels.storedPayload,
        depth: itemDepth + 1,
        route: storedRoute,
        current: inspectionRouteKey(storedRoute) === currentKey,
        expandable: false,
        expanded: false,
      });
    },
  });
}

function mergeOrcStructure(
  retained: OrcStructure | null,
  current: PaimonInspectorData["nestedOrc"],
): OrcStructure | null {
  if (!current) return retained;
  const streamPages = Object.values(current.streams).flatMap((page) => {
    const byColumn = new Map<number, typeof page.items>();
    for (const stream of page.items) {
      byColumn.set(stream.columnId, [
        ...(byColumn.get(stream.columnId) ?? []),
        stream,
      ]);
    }
    return [...byColumn].map(([column, items]) => ({
      stripe: items[0]?.stripeOrdinal ?? 0,
      column,
      page: { ...page, total: items.length, items },
    }));
  });
  const routeStructure: OrcStructure = {
    kind: "orcFile",
    schemaPages: current.schema ? [current.schema] : [],
    stripePages: current.stripes ? [current.stripes] : [],
    columnPages: Object.entries(current.columns).map(([stripe, page]) => ({
      stripe: Number(stripe),
      page,
    })),
    streamPages,
  };
  return retained
    ? {
        kind: "orcFile",
        schemaPages: [...retained.schemaPages, ...routeStructure.schemaPages],
        stripePages: [...retained.stripePages, ...routeStructure.stripePages],
        columnPages: [...retained.columnPages, ...routeStructure.columnPages],
        streamPages: [...retained.streamPages, ...routeStructure.streamPages],
      }
    : routeStructure;
}

function mergeAvroStructure(
  retained: AvroStructure | null,
  current: PaimonInspectorData["nestedAvro"],
): AvroStructure | null {
  if (!current) return retained;
  const routeStructure: AvroStructure = {
    kind: "avroFile",
    schemaPages: current.schema ? [current.schema] : [],
    blockPages: current.blocks ? [current.blocks] : [],
  };
  return retained
    ? {
        kind: "avroFile",
        schemaPages: [...retained.schemaPages, ...routeStructure.schemaPages],
        blockPages: [...retained.blockPages, ...routeStructure.blockPages],
      }
    : routeStructure;
}

function structureRequestIsPending(
  projection: PaimonSessionProjection,
  request: PaimonOutlineStructureRequest,
): boolean {
  return projection.outlineStructure.pending.some((candidate) => (
    sameStructureRequest(candidate, request)
  ));
}

function sameStructureRequest(
  left: PaimonOutlineStructureRequest,
  right: PaimonOutlineStructureRequest,
): boolean {
  if (
    left.kind !== right.kind
    || left.dataFile.dataFileIdentityReference
      !== right.dataFile.dataFileIdentityReference
    || left.dataFile.fileReference !== right.dataFile.fileReference
    || left.offset !== right.offset
  ) return false;
  if (left.kind === "orcColumns" && right.kind === left.kind) {
    return left.stripe === right.stripe;
  }
  if (left.kind === "orcStreams" && right.kind === left.kind) {
    return left.stripe === right.stripe && left.column === right.column;
  }
  return true;
}

function mergeBoundedItems<T, K extends string | number>(
  pages: readonly { readonly items: readonly T[] }[],
  key: (item: T) => K,
): T[] {
  const items = new Map<K, T>();
  for (const page of pages) {
    for (const item of page.items) items.set(key(item), item);
  }
  return [...items.values()];
}

function appendPlaceholder(
  id: string,
  label: string,
  depth: number,
  rows: InspectionOutlineRow[],
) {
  rows.push({
    id,
    label,
    depth,
    route: null,
    current: false,
    expandable: false,
    expanded: false,
    placeholder: true,
  });
}

function appendOrdinalCollection(options: {
  total: number;
  depth: number;
  rangePrefix: string;
  expandedIds: ReadonlySet<string>;
  rows: InspectionOutlineRow[];
  rangeLabel(start: number, end: number): string;
  appendItem(ordinal: number, depth: number): void;
}, start = 0, end = options.total) {
  const count = Math.max(0, end - start);
  if (count > DIRECT_CHILD_LIMIT) {
    const span = boundedRangeSpan(count);
    for (let rangeStart = start; rangeStart < end; rangeStart += span) {
      const rangeEnd = Math.min(end, rangeStart + span);
      const id = `${options.rangePrefix}:${rangeStart}:${rangeEnd - 1}`;
      options.rows.push({
        id,
        label: options.rangeLabel(rangeStart, rangeEnd - 1),
        depth: options.depth,
        route: null,
        current: false,
        expandable: true,
        expanded: options.expandedIds.has(id),
        level: "data-file",
      });
      if (options.expandedIds.has(id)) {
        appendOrdinalCollection(
          { ...options, depth: options.depth + 1 },
          rangeStart,
          rangeEnd,
        );
      }
    }
    return;
  }
  for (let ordinal = start; ordinal < end; ordinal += 1) {
    options.appendItem(ordinal, options.depth);
  }
}

function boundedRangeSpan(count: number): number {
  let span = RANGE_SIZE;
  while (
    Math.ceil(count / span) > DIRECT_CHILD_LIMIT
    && span <= Number.MAX_SAFE_INTEGER / RANGE_SIZE
  ) span *= RANGE_SIZE;
  return span;
}
