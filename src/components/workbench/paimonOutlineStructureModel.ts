import type {
  AvroFileRoute,
  AvroInspectorData,
  InspectionRoute,
  OrcFileRoute,
  OrcInspectorData,
  OrcStripe,
  PaimonInspectorData,
  PaimonOutlineDataFileProjection,
  PaimonOutlineDataFileRoute,
  PaimonOutlineStructureRequest,
  PaimonSessionProjection,
} from "../../types";
import {
  avroRoute,
  inspectionRouteKey,
  orcRoute,
  paimonRoute,
} from "../../workbench/inspectionRoute";
import type { InspectionNavigationLabels } from "./inspectionNavigationModel";
import type {
  InspectionOutlineLoad,
  InspectionOutlineRow,
} from "./inspectionOutlineModel";
import { structureWindowRows } from "../../workbench/inspectionPaging";
import {
  boundedRangeSpan,
  windowOffsetFor,
  OUTLINE_DIRECT_CHILD_LIMIT as DIRECT_CHILD_LIMIT,
} from "../../shared/paging";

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

/**
 * How one level of an ORC tree is fetched, asked of whoever holds the file.
 *
 * The tree itself is ORC's — Stripes, then Columns, then Streams, then the
 * bytes behind one — and it does not change with the frame. What changes is how
 * a window arrives: a Paimon-owned child pages through the Session's Outline
 * structure requests, a standalone Target through its own arena actions. Two
 * copies of the shape is how the same file came to have two different trees
 * depending on which tab it was opened from.
 */
export interface OrcOutlineLoader {
  pending(level: OrcOutlineLevel): boolean;
  load(level: OrcOutlineLevel): InspectionOutlineLoad | undefined;
}

export type OrcOutlineLevel =
  | { kind: "schema" }
  | { kind: "stripes"; offset: number }
  | { kind: "columns"; stripe: number; offset: number }
  | { kind: "streams"; stripe: number; column: number };

interface OrcOutlineOptions {
  structure: OrcStructure | null;
  /** Namespaces every node id, because one Tab may hold several of these. */
  ids: {
    schema: string;
    stripes: string;
    stripeRange: string;
    stripe(ordinal: number): string;
    columnRange(stripe: number): string;
    column(stripe: number, column: number): string;
    stream(stripe: number, stream: number): string;
    schemaNode(columnId: number): string;
  };
  level(page: OrcFileRoute): InspectionRoute;
  loader: OrcOutlineLoader;
  depth: number;
  expandedIds: ReadonlySet<string>;
  labels: InspectionNavigationLabels;
  currentKey: string;
  rows: InspectionOutlineRow[];
}

/** The Paimon-owned frame: Outline structure requests, identity-scoped ids. */
function paimonOrcOutlineOptions(
  options: FormatOutlineOptions & { structure: OrcStructure | null },
): OrcOutlineOptions {
  const { dataFile, projection, structure } = options;
  const identity = dataFile.dataFileIdentityReference;
  const request = (level: OrcOutlineLevel): PaimonOutlineStructureRequest => {
    if (level.kind === "schema") return { kind: "orcSchema", dataFile, offset: 0 };
    if (level.kind === "stripes") {
      return { kind: "orcStripes", dataFile, offset: level.offset };
    }
    if (level.kind === "columns") {
      return { kind: "orcColumns", dataFile, stripe: level.stripe, offset: level.offset };
    }
    return {
      kind: "orcStreams",
      dataFile,
      stripe: level.stripe,
      column: level.column,
      offset: 0,
    };
  };
  return {
    structure,
    ids: {
      schema: `paimon-orc-schema:${identity}`,
      stripes: `paimon-orc-stripes:${identity}`,
      stripeRange: `paimon-orc-stripe-range:${identity}`,
      stripe: (ordinal) => `paimon-orc-stripe:${identity}:${ordinal}`,
      columnRange: (stripe) => `paimon-orc-column-range:${identity}:${stripe}`,
      column: (stripe, column) => `paimon-orc-column:${identity}:${stripe}:${column}`,
      stream: (stripe, stream) => `paimon-orc-stream:${identity}:${stripe}:${stream}`,
      schemaNode: (columnId) => `paimon-orc-schema-node:${identity}:${columnId}`,
    },
    level: (page) => ({
      root: "file",
      file: paimonRoute({ ...dataFile, within: null, physical: { kind: "orcFile", page } }),
    }),
    loader: {
      pending: (level) => structureRequestIsPending(projection, request(level)),
      load: (level) => ({ kind: "paimonStructure", request: request(level) }),
    },
    depth: options.depth,
    expandedIds: options.expandedIds,
    labels: options.labels,
    currentKey: options.currentKey,
    rows: options.rows,
  };
}

/**
 * The standalone frame: the same tree for a file opened as its own Target.
 *
 * The Schema and Stripe windows are already in hand — the Session fills them
 * when the file opens — so those levels never declare a load. Columns and
 * Streams are per-Stripe and arrive on expand, which is the same bargain the
 * Paimon-owned tree makes.
 */
export function appendStandaloneOrcOutline(options: {
  data: OrcInspectorData;
  depth: number;
  expandedIds: ReadonlySet<string>;
  labels: InspectionNavigationLabels;
  currentKey: string;
  rows: InspectionOutlineRow[];
}) {
  const { data } = options;
  const structure: OrcStructure = {
    kind: "orcFile",
    schemaPages: data.schema ? [data.schema] : [],
    stripePages: data.stripes ? [data.stripes] : [],
    columnPages: Object.entries(data.columns).map(([stripe, page]) => ({
      stripe: Number(stripe),
      page,
    })),
    streamPages: Object.values(data.streams).flatMap((page) => {
      const byColumn = new Map<number, typeof page.items>();
      for (const stream of page.items) {
        byColumn.set(stream.columnId, [...(byColumn.get(stream.columnId) ?? []), stream]);
      }
      return [...byColumn].map(([column, items]) => ({
        stripe: items[0]?.stripeOrdinal ?? 0,
        column,
        page: { ...page, total: items.length, items },
      }));
    }),
  };
  appendOrcOutline({
    structure,
    ids: {
      schema: "orc-schema",
      stripes: "orc-stripes",
      stripeRange: "orc-stripe-range",
      stripe: (ordinal) => `orc-stripe:${ordinal}`,
      columnRange: (stripe) => `orc-column-range:${stripe}`,
      column: (stripe, column) => `orc-column:${stripe}:${column}`,
      stream: (stripe, stream) => `orc-stream:${stripe}:${stream}`,
      schemaNode: (columnId) => `orc-schema-node:${columnId}`,
    },
    level: (page) => ({ root: "file", file: orcRoute(page) }),
    loader: {
      pending: () => false,
      // Every level maps to a real load. Schema and Stripes are normally in
      // hand from open, so these two fire only for a session restored on a
      // deep route or a stripe outside the held window — and the standalone
      // metadata holds ONE window per listing, so paging to another window
      // replaces the last: the stripes that fall out of it revert to
      // load-on-expand nodes rather than staying listed. That trade matches
      // the ordinal-range collection's own paging.
      load: (level) => {
        if (level.kind === "schema") return { kind: "orcSchema" };
        if (level.kind === "stripes") return { kind: "orcStripes", offset: level.offset };
        if (level.kind === "columns") {
          return { kind: "orcColumns", stripe: level.stripe, offset: level.offset };
        }
        return { kind: "orcStreams", stripe: level.stripe, column: level.column };
      },
    },
    depth: options.depth,
    expandedIds: options.expandedIds,
    labels: options.labels,
    currentKey: options.currentKey,
    rows: options.rows,
  });
}

export function appendPaimonOrcOutline(options: FormatOutlineOptions & {
  retained: OrcStructure | null;
  current: PaimonInspectorData["nestedOrc"];
}) {
  appendOrcOutline(paimonOrcOutlineOptions({
    ...options,
    structure: mergeOrcStructure(options.retained, options.current),
  }));
}

/**
 * One ORC file's address tree: Schema, then Stripes, Columns, Streams, bytes.
 *
 * The tree belongs to the format, not to whoever opened the file. A standalone
 * Target used to get a trace of wherever the reader was standing — its Stripes
 * node had no children at all until a table drill had already put the route
 * inside one — while the same file inside a Paimon table got the full tree.
 */
function appendOrcOutline(options: OrcOutlineOptions) {
  const {
    structure,
    ids,
    level,
    loader,
    depth,
    expandedIds,
    labels,
    currentKey,
    rows,
  } = options;
  const schemaPending = loader.pending({ kind: "schema" });
  const schemaPages = structure?.schemaPages ?? [];
  const schemaRoute = level({ page: "schema" });
  rows.push({
    id: ids.schema,
    label: labels.formatSchema,
    depth,
    route: schemaRoute,
    current: inspectionRouteKey(schemaRoute) === currentKey,
    expandable: true,
    expanded: expandedIds.has(ids.schema),
    loadOnExpand: schemaPages.length === 0 && !schemaPending
      ? loader.load({ kind: "schema" })
      : undefined,
  });
  if (expandedIds.has(ids.schema)) {
    if (schemaPages.length === 0 && schemaPending) {
      appendPlaceholder(`${ids.schema}:loading`, labels.loading, depth + 1, rows);
    } else {
      for (const item of mergeBoundedItems(schemaPages, (node) => node.columnId)) {
        rows.push({
          id: ids.schemaNode(item.columnId),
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

  const stripesPending = loader.pending({ kind: "stripes", offset: 0 });
  const stripePages = structure?.stripePages ?? [];
  const stripesRoute = level({ page: "stripes" });
  rows.push({
    id: ids.stripes,
    label: labels.orcStripes,
    depth,
    route: stripesRoute,
    current: inspectionRouteKey(stripesRoute) === currentKey,
    expandable: true,
    expanded: expandedIds.has(ids.stripes),
    loadOnExpand: stripePages.length === 0 && !stripesPending
      ? loader.load({ kind: "stripes", offset: 0 })
      : undefined,
  });
  if (!expandedIds.has(ids.stripes)) return;
  if (stripePages.length === 0) {
    if (stripesPending) {
      appendPlaceholder(`${ids.stripes}:loading`, labels.loading, depth + 1, rows);
    }
    return;
  }
  const stripes = mergeBoundedItems(stripePages, (stripe) => stripe.ordinal);
  appendOrdinalCollection({
    total: stripePages[0]?.total ?? stripes.length,
    depth: depth + 1,
    rangePrefix: ids.stripeRange,
    expandedIds,
    rows,
    rangeLabel: labels.rowGroupRange,
    appendItem: (ordinal, itemDepth) => appendOrcStripe({
      ...options,
      stripe: ordinal,
      evidence: stripes.find((candidate) => candidate.ordinal === ordinal) ?? null,
      depth: itemDepth,
    }),
  });
}

function appendOrcStripe(options: OrcOutlineOptions & {
  stripe: number;
  evidence: OrcStripe | null;
}) {
  const {
    structure,
    ids,
    level,
    loader,
    stripe,
    evidence,
    depth,
    expandedIds,
    labels,
    currentKey,
    rows,
  } = options;
  const id = ids.stripe(stripe);
  // A Stripe the reader jumped to out of window needs its own window first;
  // one already in hand only needs its Columns.
  const request: OrcOutlineLevel = evidence
    ? { kind: "columns", stripe, offset: 0 }
    : { kind: "stripes", offset: windowOffsetFor(stripe, structureWindowRows()) };
  const pending = loader.pending(request);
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
      ? loader.load(request)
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
    rangePrefix: ids.columnRange(stripe),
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

function appendOrcColumn(options: OrcOutlineOptions & {
  stripe: number;
  column: number;
}) {
  const {
    structure,
    ids,
    level,
    loader,
    stripe,
    column,
    depth,
    expandedIds,
    labels,
    currentKey,
    rows,
  } = options;
  const id = ids.column(stripe, column);
  const streamPages = structure?.streamPages.filter((page) => (
    page.stripe === stripe && page.column === column
  )) ?? [];
  const request: OrcOutlineLevel = { kind: "streams", stripe, column };
  const pending = loader.pending(request);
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
      ? loader.load(request)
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
    const streamId = ids.stream(stripe, stream.streamOrdinal);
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
  const { dataFile, projection } = options;
  const identity = dataFile.dataFileIdentityReference;
  const request = (level: AvroOutlineLevel): PaimonOutlineStructureRequest => (
    level.kind === "schema"
      ? { kind: "avroSchema", dataFile, offset: 0 }
      : { kind: "avroBlocks", dataFile, offset: 0 }
  );
  appendAvroOutline({
    ...options,
    structure: mergeAvroStructure(options.retained, options.current),
    ids: {
      header: `paimon-avro-header:${identity}`,
      schema: `paimon-avro-schema:${identity}`,
      schemaNode: (pointer) => `paimon-avro-schema-node:${identity}:${pointer}`,
      blocks: `paimon-avro-blocks:${identity}`,
      blockRange: `paimon-avro-block-range:${identity}`,
      block: (ordinal) => `paimon-avro-block:${identity}:${ordinal}`,
    },
    level: (page) => ({
      root: "file",
      file: paimonRoute({ ...dataFile, within: null, physical: { kind: "avroFile", page } }),
    }),
    loader: {
      pending: (level) => structureRequestIsPending(projection, request(level)),
      load: (level) => ({ kind: "paimonStructure", request: request(level) }),
    },
  });
}

export type AvroOutlineLevel = { kind: "schema" } | { kind: "blocks" };

/** A standalone Avro Target, on the same terms as `appendStandaloneOrcOutline`. */
export function appendStandaloneAvroOutline(options: {
  data: AvroInspectorData;
  depth: number;
  expandedIds: ReadonlySet<string>;
  labels: InspectionNavigationLabels;
  currentKey: string;
  rows: InspectionOutlineRow[];
}) {
  const { data } = options;
  appendAvroOutline({
    ...options,
    structure: {
      kind: "avroFile",
      schemaPages: data.schema ? [data.schema] : [],
      blockPages: data.blocks ? [data.blocks] : [],
    },
    ids: {
      header: "avro-header",
      schema: "avro-schema",
      schemaNode: (pointer) => `avro-schema-node:${pointer}`,
      blocks: "avro-blocks",
      blockRange: "avro-block-range",
      block: (ordinal) => `avro-block:${ordinal}`,
    },
    level: (page) => ({ root: "file", file: avroRoute(page) }),
    // Both windows are in hand when the file opens, so nothing is asked for.
    loader: { pending: () => false, load: () => undefined },
  });
}

/**
 * One Avro file's address tree: Header, Schema, then the Block directory.
 *
 * Flat where ORC is deep, and shared for the same reason — see
 * `appendOrcOutline`.
 */
function appendAvroOutline(options: {
  structure: AvroStructure | null;
  /** Namespaced by the caller, the same idiom `appendOrcOutline` uses. */
  ids: {
    header: string;
    schema: string;
    schemaNode(pointer: string): string;
    blocks: string;
    blockRange: string;
    block(ordinal: number): string;
  };
  level(page: AvroFileRoute): InspectionRoute;
  loader: {
    pending(level: AvroOutlineLevel): boolean;
    load(level: AvroOutlineLevel): InspectionOutlineLoad | undefined;
  };
  depth: number;
  expandedIds: ReadonlySet<string>;
  labels: InspectionNavigationLabels;
  currentKey: string;
  rows: InspectionOutlineRow[];
}) {
  const {
    structure,
    ids,
    level,
    loader,
    depth,
    expandedIds,
    labels,
    currentKey,
    rows,
  } = options;
  const headerRoute = level({ page: "header" });
  rows.push({
    id: ids.header,
    label: labels.avroHeader,
    depth,
    route: headerRoute,
    current: inspectionRouteKey(headerRoute) === currentKey,
    expandable: false,
    expanded: false,
  });

  const schemaId = ids.schema;
  const schemaPending = loader.pending({ kind: "schema" });
  const schemaPages = structure?.schemaPages ?? [];
  const schemaRoute = level({ page: "schema" });
  rows.push({
    id: schemaId,
    label: options.labels.formatSchema,
    depth,
    route: schemaRoute,
    current: inspectionRouteKey(schemaRoute) === currentKey,
    expandable: true,
    expanded: expandedIds.has(schemaId),
    loadOnExpand: schemaPages.length === 0 && !schemaPending
      ? loader.load({ kind: "schema" })
      : undefined,
  });
  if (expandedIds.has(schemaId)) {
    if (schemaPages.length === 0 && schemaPending) {
      appendPlaceholder(`${schemaId}:loading`, labels.loading, depth + 1, rows);
    } else {
      for (const item of mergeBoundedItems(schemaPages, (node) => node.pointer)) {
        rows.push({
          id: ids.schemaNode(item.pointer),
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

  const blocksId = ids.blocks;
  const blocksPending = loader.pending({ kind: "blocks" });
  const blockPages = structure?.blockPages ?? [];
  const blocksRoute = level({ page: "blocks" });
  rows.push({
    id: blocksId,
    label: labels.avroBlocks,
    depth,
    route: blocksRoute,
    current: inspectionRouteKey(blocksRoute) === currentKey,
    expandable: true,
    expanded: expandedIds.has(blocksId),
    loadOnExpand: blockPages.length === 0 && !blocksPending
      ? loader.load({ kind: "blocks" })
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
    rangePrefix: ids.blockRange,
    expandedIds,
    rows,
    rangeLabel: labels.pageRange,
    appendItem: (ordinal, itemDepth) => {
      const id = ids.block(ordinal);
      const route = level({ page: "block", block: ordinal });
      rows.push({
        id,
        label: labels.avroBlock(ordinal),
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
