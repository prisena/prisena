import type {
  InspectionRoute,
  InspectionSessionBinding,
  PaimonAccountPage,
  PaimonAccountPageRequest,
  PaimonInspectorData,
  PaimonManifest,
  PaimonManifestEntry,
  PaimonSessionProjection,
  PaimonTableRoute,
  ParquetInspectorData,
  ParquetFileRoute,
  ParquetLevels,
  SchemaField,
} from "../../types";
import {
  inspectionRouteKey,
  paimonRoute,
  paimonRoutePage,
  parquetRoute,
  parquetRoutePage,
} from "../../workbench/inspectionRoute";
import { parquetPageCollectionKey } from "../../workbench/previewScope";
import { COLUMN_CHUNK_PAGE_SIZE } from "../../workbench/inspectionPaging";
import {
  hasParquetColumnPathRange,
  parquetColumnPath,
} from "../../workbench/parquetColumnPaths";
import {
  PAIMON_ACCOUNT_PAGE_LIMIT,
  samePaimonAccountPageRequest,
} from "../../workbench/paimonCurrentRevisionState";
import {
  paimonDataFileRevealAncestorIds,
  paimonStableAncestorIds,
} from "../paimon/paimonInformationArchitecture";
import {
  projectInspectionNavigation,
  type InspectionNavigationLabels,
  type InspectionNavigationNode,
} from "./inspectionNavigationModel";

const DIRECT_CHILD_LIMIT = 500;
const ROW_GROUP_DIRECT_CHILD_LIMIT = 100;
const RANGE_SIZE = 100;

type LegacyPaimonDataFileRoute = Extract<PaimonTableRoute, { page: "data-file" }> & {
  manifest: string;
  entry: number;
};

function isLegacyPaimonDataFileRoute(
  page: PaimonTableRoute | null | undefined,
): page is LegacyPaimonDataFileRoute {
  return page?.page === "data-file"
    && typeof page.manifest === "string"
    && typeof page.entry === "number";
}

export type InspectionOutlineLoad =
  | {
      readonly kind: "parquetColumnChunks";
      readonly rowGroup: number;
      readonly offset: number;
    }
  | {
      readonly kind: "parquetPages";
      readonly rowGroup: number;
      readonly column: number;
      readonly offset: number;
    }
  | { readonly kind: "manifests"; readonly offset: number }
  | {
      readonly kind: "manifestEntries";
      readonly manifest: string;
      readonly offset: number;
    }
  | {
      readonly kind: "paimonAccount";
      readonly request: PaimonAccountPageRequest;
    };

export type InspectionOutlineActivation =
  | { readonly kind: "manifest"; readonly manifest: string }
  | {
      readonly kind: "dataFile";
      readonly manifest: string;
      readonly entry: number;
    };

/**
 * The structural level a row stands for when no Route can answer for it.
 *
 * Group and range rows address a span of the tree rather than a page, so they
 * carry no Route to read a level off. The level used to be recovered by
 * matching substrings of the row id — which mislabels any id that merely
 * contains "page", and silently repaints the tree when an id is renamed. The
 * projector knows the level at the moment it builds the row; it states it here.
 *
 * Named after the Outline's own tone vocabulary rather than the ledger's, so
 * the two chrome surfaces that already share these names keep sharing them.
 */
export type InspectionOutlineLevel =
  | "schema"
  | "manifest"
  | "data-file"
  | "row-group"
  | "column-chunk"
  | "page";

export interface InspectionOutlineRow {
  readonly id: string;
  readonly label: string;
  readonly depth: number;
  readonly route: InspectionRoute | null;
  readonly current: boolean;
  readonly expandable: boolean;
  readonly expanded: boolean;
  readonly loadOnExpand?: InspectionOutlineLoad;
  readonly activation?: InspectionOutlineActivation;
  readonly placeholder?: boolean;
  /** Declared only where the Route cannot name the level. */
  readonly level?: InspectionOutlineLevel;
}

/**
 * Projects only the currently visible rows of the shared Outline. The full
 * Parquet address space is available through bounded range nodes, while the
 * existing Quick Access projector stays intentionally limited to the current
 * evidence-backed trace.
 */
export function projectInspectionOutline(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  expandedIds: ReadonlySet<string>,
): readonly InspectionOutlineRow[] {
  const rows: InspectionOutlineRow[] = [];
  const currentKey = inspectionRouteKey(session.route);
  const append = (
    id: string,
    label: string,
    route: InspectionRoute | null,
    depth: number,
    expandable: boolean,
    loadOnExpand?: InspectionOutlineLoad,
    placeholder = false,
  ) => {
    rows.push({
      id,
      label,
      route,
      depth,
      current: route !== null && inspectionRouteKey(route) === currentKey,
      expandable,
      expanded: expandable && expandedIds.has(id),
      loadOnExpand,
      placeholder,
    });
  };

  if (session.tab.kind === "run") {
    for (const node of projectInspectionNavigation(session, labels)) {
      appendNavigationNode(node, 0, expandedIds, append);
    }
    return rows;
  }

  if (session.data.targetKind === "orcFile") {
    for (const node of projectInspectionNavigation(session, labels)) {
      appendNavigationNode(node, 0, expandedIds, append);
    }
    return rows;
  }
  if (session.data.targetKind === "avroFile") {
    for (const node of projectInspectionNavigation(session, labels)) {
      appendNavigationNode(node, 0, expandedIds, append);
    }
    return rows;
  }
  if (session.data.targetKind === "csvFile") {
    for (const node of projectInspectionNavigation(session, labels)) {
      appendNavigationNode(node, 0, expandedIds, append);
    }
    return rows;
  }

  if (session.data.targetKind === "paimonTable") {
    if (!(session.data as PaimonInspectorData & {
      sessionProjection?: PaimonInspectorData["sessionProjection"];
    }).sessionProjection) {
      appendPaimonOutline(
        { ...session, data: session.data },
        labels,
        expandedIds,
        currentKey,
        rows,
        append,
      );
      return rows;
    }
    const projection = session.data.sessionProjection;
    for (const node of projectInspectionNavigation(session, labels)) {
      appendCurrentPaimonNavigationNode(
        node,
        0,
        expandedIds,
        append,
        projection,
      );
    }
    return rows;
  }

  if (session.data.targetKind !== "parquetFile") return rows;

  const overview = session.data.overview;
  const projection = standaloneParquetProjection(
    session.data,
    session.ui.busy === "pages",
    session.outline,
  );
  const fileRoute: InspectionRoute = {
    root: "file",
    file: parquetRoute({ page: "overview" }),
  };
  append("file", labels.fileOverview, fileRoute, 0, true);
  if (expandedIds.has("file")) {
    const schemaRoute: InspectionRoute = {
      root: "file",
      file: parquetRoute({ page: "schema" }),
    };
    const schema = overview?.schema ?? [];
    append("schema", labels.schema, schemaRoute, 1, schema.length > 0);
    if (expandedIds.has("schema")) {
      appendSchemaCollection(schema, 2, expandedIds, currentKey, rows, labels);
    }

    const rowGroupCount = overview?.rowGroupCount
      ?? session.data.rowGroupTotal;
    const rowGroupsRoute: InspectionRoute = {
      root: "file",
      file: parquetRoute({ page: "row-groups" }),
    };
    append("row-groups", labels.rowGroups, rowGroupsRoute, 1, rowGroupCount > 0);
    if (expandedIds.has("row-groups")) {
      appendAddressCollection({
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
  append("query", labels.query, { root: "query" }, 0, false);
  return rows;
}

export function inspectionOutlineAncestorIds(
  session: InspectionSessionBinding,
): readonly string[] {
  if (session.tab.kind === "run") {
    return session.route.root === "run" ? ["run"] : [];
  }
  if (session.data.targetKind === "orcFile") {
    if (session.route.root !== "file" || session.route.file.kind !== "orcFile") return [];
    const page = session.route.file.page;
    if (page.page === "overview") return [];
    if (page.page === "schema" || page.page === "stripes") return ["file"];
    return ["file", "orc-stripes"];
  }
  if (session.data.targetKind === "avroFile") {
    if (session.route.root !== "file" || session.route.file.kind !== "avroFile") return [];
    const page = session.route.file.page;
    if (page.page === "overview") return [];
    if (page.page === "block") return ["file", "avro-blocks"];
    if (page.page === "block-stored-payload") {
      return ["file", "avro-blocks", `avro-block:${page.block}`];
    }
    return ["file"];
  }
  if (session.data.targetKind === "csvFile") {
    if (session.route.root !== "file" || session.route.file.kind !== "csvFile") return [];
    return session.route.file.page.page === "overview" ? [] : ["file"];
  }
  if (session.data.targetKind === "paimonTable") {
    if (!(session.data as PaimonInspectorData & {
      sessionProjection?: PaimonInspectorData["sessionProjection"];
    }).sessionProjection) {
      return paimonOutlineAncestorIds({ ...session, data: session.data });
    }
    if (session.route.root !== "file" || session.route.file.kind !== "paimonTable") {
      return [];
    }
    const page = session.route.file.page;
    const stable = paimonStableAncestorIds(
      page,
      session.data.overview?.snapshotId !== undefined,
    );
    const accountPages = [
      session.data.sessionProjection?.currentRevisionPage,
      ...Object.values(session.data.sessionProjection?.outlineAccountPages ?? {}),
    ].filter((candidate): candidate is PaimonAccountPage => candidate != null);
    const occurrences = accountPages.find((candidate) => (
      candidate.kind === "manifestOccurrences" && candidate.parent === null
    ));
    if (page.page === "data-file") {
      const revealPath = page.revealPath ?? { kind: "dataFileMembership" as const };
      const revealAncestors = paimonDataFileRevealAncestorIds(revealPath);
      return [
        ...stable,
        ...revealAncestors.slice(1),
      ];
    }
    if (page.page === "manifest" && occurrences?.kind === "manifestOccurrences") {
      const occurrence = occurrences.items.find((item) => (
        item.manifestOccurrenceReference === page.manifestOccurrenceReference
      ));
      return occurrence
        ? [...stable, `manifest-list:${occurrence.role}:${occurrence.declaringManifestList}`]
        : stable;
    }
    if (page.page === "manifest-entry") {
      const entryPage = accountPages.find((candidate) => (
        candidate.kind === "manifestEntries"
        && candidate.items.some((item) => (
          item.manifestEntryReference === page.manifestEntryReference
        ))
      ));
      const entry = entryPage?.kind === "manifestEntries"
        ? entryPage.items.find((item) => (
            item.manifestEntryReference === page.manifestEntryReference
          ))
        : null;
      const occurrence = entry && occurrences?.kind === "manifestOccurrences"
        ? occurrences.items.find((item) => (
            item.manifestArtifactReference === entry.manifestArtifactReference
          ))
        : null;
      return occurrence
        ? [
            ...stable,
            `manifest-list:${occurrence.role}:${occurrence.declaringManifestList}`,
            `account-manifest:${occurrence.manifestOccurrenceReference}`,
            `manifest-artifact-view:${occurrence.manifestOccurrenceReference}:${occurrence.manifestArtifactReference}`,
          ]
        : stable;
    }
    if (page.page === "layout" && (page.partitionReference || page.bucketReference)) {
      return [
        ...stable,
        ...(page.partitionReference && page.bucketReference
          ? [`account-partition:${page.partitionReference}`]
          : []),
      ];
    }
    if (page.page === "deletion-vector") {
      return [...stable, `account-index:${page.indexEntryReference}`];
    }
    return stable;
  }
  if (session.data.targetKind !== "parquetFile") return [];
  if (session.route.root !== "file") return [];
  const page = parquetRoutePage(session.route.file);
  if (!page || page.page === "overview") return [];
  if (page.page === "schema") return ["file"];
  if (page.page === "schema-field") {
    return [
      "file",
      "schema",
      ...(schemaFieldAncestorIds(
        session.data.overview?.schema ?? [],
        page.fieldId,
      ) ?? []),
    ];
  }
  const ancestors = ["file", "row-groups"];
  if (page.page === "row-groups") return ["file"];
  ancestors.push(...addressRangeAncestorIds(
    standaloneParquetProjection(session.data),
    "row-group",
    page.rowGroup,
    session.data.overview?.rowGroupCount ?? 0,
  ));
  if (page.page === "row-group") return ancestors;
  ancestors.push(`row-group:${page.rowGroup}`);
  const columnTotal = session.data.columnChunks[page.rowGroup]?.total
    ?? session.data.overview?.leafColumnCount
    ?? 0;
  ancestors.push(...addressRangeAncestorIds(
    standaloneParquetProjection(session.data),
    "column",
    page.column,
    columnTotal,
    [page.rowGroup],
  ));
  if (page.page === "column-chunk") return ancestors;
  ancestors.push(`column:${page.rowGroup}:${page.column}`);
  const pageTotal = session.data.pages[
    parquetPageCollectionKey(page.rowGroup, page.column)
  ]?.total ?? 0;
  ancestors.push(...addressRangeAncestorIds(
    standaloneParquetProjection(session.data),
    "page",
    page.parquetPage,
    pageTotal,
    [page.rowGroup, page.column],
  ));
  if (page.page === "page-stored-payload") {
    ancestors.push(addressNodeId(
      standaloneParquetProjection(session.data),
      "page",
      page.rowGroup,
      page.column,
      page.parquetPage,
    ));
  }
  return ancestors;
}

function appendNavigationNode(
  node: InspectionNavigationNode,
  depth: number,
  expandedIds: ReadonlySet<string>,
  append: (
    id: string,
    label: string,
    route: InspectionRoute | null,
    depth: number,
    expandable: boolean,
  ) => void,
) {
  const expandable = node.children.length > 0;
  append(node.id, node.label, node.route, depth, expandable);
  if (!expandable || !expandedIds.has(node.id)) return;
  for (const child of node.children) {
    appendNavigationNode(child, depth + 1, expandedIds, append);
  }
}

function appendCurrentPaimonNavigationNode(
  node: InspectionNavigationNode,
  depth: number,
  expandedIds: ReadonlySet<string>,
  append: (
    id: string,
    label: string,
    route: InspectionRoute | null,
    depth: number,
    expandable: boolean,
    loadOnExpand?: InspectionOutlineLoad,
  ) => void,
  projection: PaimonSessionProjection,
) {
  const request = currentPaimonOutlineRequest(node);
  const retained = request !== null && currentPaimonPageIsRetained(projection, request);
  const expandable = node.children.length > 0 || request !== null;
  append(
    node.id,
    node.label,
    node.route,
    depth,
    expandable,
    request !== null && !retained
      ? { kind: "paimonAccount", request }
      : undefined,
  );
  if (!expandable || !expandedIds.has(node.id)) return;
  for (const child of node.children) {
    appendCurrentPaimonNavigationNode(
      child,
      depth + 1,
      expandedIds,
      append,
      projection,
    );
  }
}

/**
 * Closed retained-page requests for structural Paimon collections. Disclosure
 * may dispatch these through the Outline lane, but it never derives a source
 * path, mutates the Editor Route, or acquires a live-read reference.
 */
function currentPaimonOutlineRequest(
  node: InspectionNavigationNode,
): PaimonAccountPageRequest | null {
  if (node.loadRequest) return node.loadRequest;
  switch (node.id) {
    case "data-files":
      return {
        kind: "dataFileIdentities",
        parent: null,
        offset: 0,
        limit: PAIMON_ACCOUNT_PAGE_LIMIT,
      };
    case "manifests":
      return {
        kind: "manifestOccurrences",
        parent: null,
        offset: 0,
        limit: PAIMON_ACCOUNT_PAGE_LIMIT,
      };
    case "layout":
      return {
        kind: "partitions",
        parent: null,
        offset: 0,
        limit: PAIMON_ACCOUNT_PAGE_LIMIT,
      };
    case "changelog":
      return {
        kind: "changelogEntries",
        parent: null,
        offset: 0,
        limit: PAIMON_ACCOUNT_PAGE_LIMIT,
      };
    case "indexes":
      return {
        kind: "indexEntries",
        parent: null,
        offset: 0,
        limit: PAIMON_ACCOUNT_PAGE_LIMIT,
      };
  }
  if (
    !node.id.startsWith("account-manifest:")
    && !node.id.startsWith("account-partition:")
    && !node.id.startsWith("account-index:")
  ) return null;
  if (node.route?.root !== "file" || node.route.file.kind !== "paimonTable") {
    return null;
  }
  const page = node.route.file.page;
  return "accountRequest" in page ? page.accountRequest ?? null : null;
}

function currentPaimonPageIsRetained(
  projection: PaimonSessionProjection,
  request: PaimonAccountPageRequest,
): boolean {
  return [
    projection.currentRevisionPage,
    ...Object.values(projection.outlineAccountPages),
  ].some((page) => page !== null && samePaimonAccountPageRequest(
    {
      kind: page.kind,
      parent: page.parent,
      offset: page.offset,
      limit: page.limit,
    },
    request,
  ));
}

function appendPaimonOutline(
  session: InspectionSessionBinding & { data: PaimonInspectorData },
  labels: InspectionNavigationLabels,
  expandedIds: ReadonlySet<string>,
  currentKey: string,
  rows: InspectionOutlineRow[],
  append: (
    id: string,
    label: string,
    route: InspectionRoute | null,
    depth: number,
    expandable: boolean,
    loadOnExpand?: InspectionOutlineLoad,
    placeholder?: boolean,
  ) => void,
) {
  const overview = session.data.overview;
  const currentPage = currentPaimonPage(session);
  const fileRoute: InspectionRoute = {
    root: "file",
    file: paimonRoute({ page: "overview" }),
  };
  append("file", labels.fileOverview, fileRoute, 0, true);
  if (expandedIds.has("file")) {
    if (overview?.snapshotId !== undefined) {
      append(
        "snapshot",
        labels.snapshot,
        { root: "file", file: paimonRoute({ page: "snapshot" }) },
        1,
        false,
      );
    }

    const fields = overview?.fields ?? [];
    append(
      "schema",
      labels.schema,
      { root: "file", file: paimonRoute({ page: "schema" }) },
      1,
      fields.length > 0,
    );
    if (expandedIds.has("schema")) {
      appendPaimonSchema(fields, 2, expandedIds, labels, rows);
    }

    if (overview?.snapshotId !== undefined) {
      const manifestCount = session.data.manifests?.total
        ?? overview.manifestCount;
      append(
        "manifests",
        labels.manifests,
        { root: "file", file: paimonRoute({ page: "manifests" }) },
        1,
        manifestCount > 0,
      );
      if (expandedIds.has("manifests")) {
        appendPaimonManifests(
          session,
          labels,
          expandedIds,
          currentKey,
          currentPage,
          rows,
        );
      }
    }
  }
  append("query", labels.query, { root: "query" }, 0, false);
}

function appendPaimonSchema(
  fields: ReadonlyArray<NonNullable<PaimonInspectorData["overview"]>["fields"][number]>,
  depth: number,
  expandedIds: ReadonlySet<string>,
  labels: InspectionNavigationLabels,
  rows: InspectionOutlineRow[],
) {
  // The captured Paimon schema is flat and has no field-level Route in the
  // current typed interface. Its fields are therefore presentation addresses,
  // never fabricated `schema-field` Routes borrowed from Parquet.
  appendBoundedKnownItems(fields, {
    idPrefix: "paimon-schema-range",
    context: [],
    depth,
    expandedIds,
    rows,
    level: "schema",
    rangeLabel: labels.columnRange,
    appendItem: (field, _index, itemDepth) => {
      rows.push({
        id: `paimon-schema-field:${field.id}`,
        label: field.name,
        depth: itemDepth,
        route: null,
        current: false,
        expandable: false,
        expanded: false,
        level: "schema",
      });
    },
  });
}

function appendPaimonManifests(
  session: InspectionSessionBinding & { data: PaimonInspectorData },
  labels: InspectionNavigationLabels,
  expandedIds: ReadonlySet<string>,
  currentKey: string,
  currentPage: PaimonTableRoute | null,
  rows: InspectionOutlineRow[],
) {
  const page = session.data.manifests;
  const loaded = page?.items ?? [];
  const currentManifest = currentPage?.page === "manifest"
    ? currentPage.manifest
    : isLegacyPaimonDataFileRoute(currentPage)
      ? currentPage.manifest
      : null;
  const currentLoadedIndex = currentManifest
    ? loaded.findIndex((manifest) => manifest.reference === currentManifest)
    : -1;
  const total = page?.total ?? session.data.overview?.manifestCount ?? 0;
  const appendManifest = (manifest: PaimonManifest | string, depth: number) => {
    appendPaimonManifest(
      session,
      labels,
      manifest,
      currentPage,
      depth,
      expandedIds,
      currentKey,
      rows,
    );
  };
  if (hasCompleteSingleManifestPage(page)) {
    for (const manifest of loaded) appendManifest(manifest, 2);
  } else {
    appendPagedOutlineCollection({
      total,
      pageSize: page?.limit ?? RANGE_SIZE,
      loadedOffset: page?.offset,
      loadedItems: loaded,
      idPrefix: "manifest",
      context: [],
      depth: 2,
      expandedIds,
      rows,
      level: "manifest",
      loading: session.ui.busy === "manifests",
      loadingLabel: labels.loading,
      rangeLabel: labels.manifestRange,
      load: (offset) => ({ kind: "manifests", offset }),
      appendItem: appendManifest,
    });
  }
  // A Manifest Route carries its reference but no global ordinal. If its page
  // is not retained, keep that exact current address pinned beside the virtual
  // page ranges rather than guessing which range owns it.
  if (currentManifest && currentLoadedIndex < 0) {
    appendManifest(currentManifest, 2);
  }
}

function appendPaimonManifest(
  session: InspectionSessionBinding & { data: PaimonInspectorData },
  labels: InspectionNavigationLabels,
  manifest: PaimonManifest | string,
  currentPage: PaimonTableRoute | null,
  depth: number,
  expandedIds: ReadonlySet<string>,
  currentKey: string,
  rows: InspectionOutlineRow[],
) {
  const reference = typeof manifest === "string" ? manifest : manifest.reference;
  const entryPage = session.data.manifestEntries[reference];
  const currentDataFile = isLegacyPaimonDataFileRoute(currentPage)
    && currentPage.manifest === reference
    && typeof currentPage.entry === "number"
    ? currentPage as LegacyPaimonDataFileRoute
    : null;
  const entryTotal = entryPage?.total
    ?? (typeof manifest === "string" ? 0 : manifest.entryCount);
  const singleEntryPage = entryTotal > 0
    && entryTotal <= (entryPage?.limit ?? RANGE_SIZE);
  const hasDirectCurrent = currentDataFile !== null
    && (entryTotal === 0 || currentDataFile.entry >= entryTotal);
  const expandable = entryTotal > 0 || hasDirectCurrent;
  const id = `manifest:${reference}`;
  const route: InspectionRoute = {
    root: "file",
    file: paimonRoute({ page: "manifest", manifest: reference } as PaimonTableRoute),
  };
  rows.push({
    id,
    label: typeof manifest === "string" ? manifest : manifest.fileName,
    depth,
    route,
    current: inspectionRouteKey(route) === currentKey,
    expandable,
    expanded: expandable && expandedIds.has(id),
    loadOnExpand: singleEntryPage && entryPage === undefined
      ? { kind: "manifestEntries", manifest: reference, offset: 0 }
      : undefined,
    activation: { kind: "manifest", manifest: reference },
  });
  if (expandable && expandedIds.has(id)) {
    appendPaimonEntries(
      session,
      labels,
      reference,
      entryTotal,
      currentDataFile,
      depth + 1,
      expandedIds,
      currentKey,
      rows,
    );
  }
}

function appendPaimonEntries(
  session: InspectionSessionBinding & { data: PaimonInspectorData },
  labels: InspectionNavigationLabels,
  manifest: string,
  total: number,
  currentDataFile: LegacyPaimonDataFileRoute | null,
  depth: number,
  expandedIds: ReadonlySet<string>,
  currentKey: string,
  rows: InspectionOutlineRow[],
) {
  const page = session.data.manifestEntries[manifest];
  const appendEntry = (
    entry: PaimonManifestEntry | LegacyPaimonDataFileRoute,
    itemDepth: number,
  ) => appendPaimonDataFile(
    session,
    labels,
    manifest,
    entry,
    currentDataFile,
    itemDepth,
    expandedIds,
    currentKey,
    rows,
  );
  if (
    page === undefined
    && total > 0
    && total <= RANGE_SIZE
    && session.ui.busy === "manifests"
  ) {
    appendPlaceholder(
      `entry-loading:${manifest}`,
      labels.loading,
      depth,
      rows,
    );
  } else if (hasCompleteSingleEntryPage(page)) {
    for (const entry of page.items) appendEntry(entry, depth);
  } else {
    appendPagedOutlineCollection<
      PaimonManifestEntry,
      LegacyPaimonDataFileRoute
    >({
      total,
      pageSize: page?.limit ?? RANGE_SIZE,
      loadedOffset: page?.offset,
      loadedItems: page?.items ?? [],
      current: currentDataFile
        && currentDataFile.entry < total
        && !(page === undefined && total <= RANGE_SIZE)
        ? { ordinal: currentDataFile.entry, item: currentDataFile }
        : undefined,
      currentMatches: (entry, current) => entry.ordinal === current.entry,
      idPrefix: "entry",
      context: [manifest],
      depth,
      expandedIds,
      rows,
      level: "data-file",
      loading: session.ui.busy === "manifests",
      loadingLabel: labels.loading,
      rangeLabel: labels.entryRange,
      load: (offset) => ({ kind: "manifestEntries", manifest, offset }),
      appendItem: appendEntry,
    });
  }
  if (
    currentDataFile
    && (
      total === 0
      || currentDataFile.entry >= total
      || (page === undefined && total <= RANGE_SIZE)
    )
  ) {
    appendPaimonDataFile(
      session,
      labels,
      manifest,
      currentDataFile,
      currentDataFile,
      depth,
      expandedIds,
      currentKey,
      rows,
    );
  }
}

function appendPaimonDataFile(
  session: InspectionSessionBinding & { data: PaimonInspectorData },
  labels: InspectionNavigationLabels,
  manifest: string,
  entry: PaimonManifestEntry | LegacyPaimonDataFileRoute,
  currentDataFile: LegacyPaimonDataFileRoute | null,
  depth: number,
  expandedIds: ReadonlySet<string>,
  currentKey: string,
  rows: InspectionOutlineRow[],
) {
  const isRoute = "page" in entry;
  const ordinal = isRoute ? entry.entry : entry.ordinal;
  const fileReference = isRoute
    ? entry.fileReference
    : entry.drillIn.status === "available"
      ? entry.drillIn.fileReference
      : null;
  const dataFileIdentityReference = isRoute
    ? entry.dataFileIdentityReference
    : currentDataFile?.entry === ordinal
      ? currentDataFile.dataFileIdentityReference
      : null;
  const dataFile: LegacyPaimonDataFileRoute | null = dataFileIdentityReference
    ? {
        page: "data-file",
        dataFileIdentityReference,
        manifest,
        entry: ordinal,
        fileReference,
        within: null,
      }
    : null;
  const id = dataFileNodeId(manifest, ordinal);
  const isCurrentDataFile = currentDataFile?.entry === ordinal;
  const nested = isCurrentDataFile ? session.data.nested : null;
  // A non-current file has no children in this projection. Selecting its label
  // first binds its nested evidence; only the reprojected current row exposes
  // disclosure/aria-expanded.
  const expandable = nested !== null && dataFile !== null;
  const route: InspectionRoute | null = dataFile
    ? { root: "file", file: paimonRoute(dataFile) }
    : null;
  rows.push({
    id,
    label: isRoute ? labels.dataFile : entry.fileName,
    depth,
    route,
    current: route !== null && inspectionRouteKey(route) === currentKey,
    expandable,
    expanded: expandable && expandedIds.has(id),
    activation: { kind: "dataFile", manifest, entry: ordinal },
  });
  if (expandable && expandedIds.has(id) && nested && dataFile) {
    appendNestedParquet(
      nested,
      dataFile,
      session.ui.busy === "pages",
      session.outline,
      labels,
      depth + 1,
      expandedIds,
      currentKey,
      rows,
    );
  }
}

function appendNestedParquet(
  levels: ParquetLevels,
  dataFile: LegacyPaimonDataFileRoute,
  pagesLoading: boolean,
  outline: InspectionSessionBinding["outline"],
  labels: InspectionNavigationLabels,
  depth: number,
  expandedIds: ReadonlySet<string>,
  currentKey: string,
  rows: InspectionOutlineRow[],
) {
  const projection = nestedParquetProjection(
    levels,
    dataFile,
    pagesLoading,
    outline,
  );
  const id = nestedRowGroupsId(dataFile.manifest, dataFile.entry);
  const route = projection.buildRoute({ page: "row-groups" });
  rows.push({
    id,
    label: labels.rowGroups,
    depth,
    route,
    current: inspectionRouteKey(route) === currentKey,
    expandable: levels.rowGroupTotal > 0,
    expanded: levels.rowGroupTotal > 0 && expandedIds.has(id),
  });
  if (levels.rowGroupTotal > 0 && expandedIds.has(id)) {
    appendAddressCollection({
      kind: "row-group",
      total: levels.rowGroupTotal,
      depth: depth + 1,
      expandedIds,
      rows,
      labels,
      projection,
      currentKey,
    });
  }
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

function appendPagedOutlineCollection<T, C = T>(options: {
  readonly total: number;
  readonly pageSize: number;
  readonly loadedOffset?: number;
  readonly loadedItems: readonly T[];
  readonly current?: { readonly ordinal: number; readonly item: C };
  readonly currentMatches?: (item: T, current: C) => boolean;
  readonly idPrefix: string;
  readonly context: readonly (string | number)[];
  readonly depth: number;
  readonly expandedIds: ReadonlySet<string>;
  readonly rows: InspectionOutlineRow[];
  readonly level: InspectionOutlineLevel;
  readonly loading: boolean;
  readonly loadingLabel: string;
  readonly rangeLabel: (start: number, end: number) => string;
  readonly load: (offset: number) => InspectionOutlineLoad;
  readonly appendItem: (item: T | C, depth: number) => void;
}) {
  const total = Math.max(0, Math.floor(options.total));
  const pageSize = Number.isSafeInteger(options.pageSize) && options.pageSize > 0
    ? options.pageSize
    : RANGE_SIZE;
  const pageCount = Math.ceil(total / pageSize);
  const appendPageRange = (startPage: number, endPage: number, depth: number) => {
    const count = endPage - startPage;
    if (count > DIRECT_CHILD_LIMIT) {
      const span = boundedRangeSpan(count);
      for (let pageStart = startPage; pageStart < endPage; pageStart += span) {
        const pageEnd = Math.min(endPage, pageStart + span);
        const ordinalStart = pageStart * pageSize;
        const ordinalEnd = Math.min(total, pageEnd * pageSize) - 1;
        const id = pagedRangeId(
          options.idPrefix,
          options.context,
          ordinalStart,
          ordinalEnd,
        );
        options.rows.push({
          id,
          label: options.rangeLabel(ordinalStart, ordinalEnd),
          depth,
          route: null,
          current: false,
          expandable: true,
          expanded: options.expandedIds.has(id),
          level: options.level,
        });
        if (options.expandedIds.has(id)) {
          appendPageRange(pageStart, pageEnd, depth + 1);
        }
      }
      return;
    }

    for (let pageIndex = startPage; pageIndex < endPage; pageIndex += 1) {
      const offset = pageIndex * pageSize;
      const ordinalEnd = Math.min(total, offset + pageSize) - 1;
      const id = pagedLeafId(
        options.idPrefix,
        options.context,
        offset,
        ordinalEnd,
      );
      const loaded = options.loadedOffset === offset;
      options.rows.push({
        id,
        label: options.rangeLabel(offset, ordinalEnd),
        depth,
        route: null,
        current: false,
        expandable: true,
        expanded: options.expandedIds.has(id),
        loadOnExpand: loaded ? undefined : options.load(offset),
        level: options.level,
      });
      if (!options.expandedIds.has(id)) continue;
      let childCount = 0;
      const retained = loaded
        ? options.loadedItems.slice(0, pageSize)
        : [];
      for (const item of retained) {
        options.appendItem(item, depth + 1);
        childCount += 1;
      }
      const current = options.current;
      const currentInPage = current
        && current.ordinal >= offset
        && current.ordinal <= ordinalEnd;
      const retainedCurrent = currentInPage && options.currentMatches
        ? retained.some((item) => options.currentMatches!(item, current.item))
        : false;
      if (currentInPage && !retainedCurrent) {
        options.appendItem(current.item, depth + 1);
        childCount += 1;
      }
      if (childCount === 0 && options.loading) {
        appendPlaceholder(
          `${id}:loading`,
          options.loadingLabel,
          depth + 1,
          options.rows,
        );
      }
    }
  };
  appendPageRange(0, pageCount, options.depth);
}

function appendBoundedKnownItems<T>(
  items: readonly T[],
  options: {
    readonly idPrefix: string;
    readonly context: readonly (string | number)[];
    readonly depth: number;
    readonly expandedIds: ReadonlySet<string>;
    readonly rows: InspectionOutlineRow[];
    readonly level: InspectionOutlineLevel;
    readonly rangeLabel: (start: number, end: number) => string;
    readonly appendItem: (item: T, index: number, depth: number) => void;
  },
  start = 0,
  end = items.length,
) {
  const count = end - start;
  if (count <= DIRECT_CHILD_LIMIT) {
    for (let index = start; index < end; index += 1) {
      options.appendItem(items[index], index, options.depth);
    }
    return;
  }
  const span = boundedRangeSpan(count);
  for (let rangeStart = start; rangeStart < end; rangeStart += span) {
    const rangeEnd = Math.min(end, rangeStart + span);
    const id = knownRangeId(
      options.idPrefix,
      options.context,
      rangeStart,
      rangeEnd - 1,
    );
    options.rows.push({
      id,
      label: options.rangeLabel(rangeStart, rangeEnd - 1),
      depth: options.depth,
      route: null,
      current: false,
      expandable: true,
      expanded: options.expandedIds.has(id),
      level: options.level,
    });
    if (options.expandedIds.has(id)) {
      appendBoundedKnownItems(items, {
        ...options,
        depth: options.depth + 1,
      }, rangeStart, rangeEnd);
    }
  }
}

function appendSchemaCollection(
  fields: readonly SchemaField[],
  depth: number,
  expandedIds: ReadonlySet<string>,
  currentKey: string,
  rows: InspectionOutlineRow[],
  labels: InspectionNavigationLabels,
  context: readonly string[] = [],
) {
  appendBoundedKnownItems(fields, {
    idPrefix: "schema-range",
    context,
    depth,
    expandedIds,
    rows,
    level: "schema",
    rangeLabel: labels.columnRange,
    appendItem: (field, _index, itemDepth) => {
      const id = `schema-field:${field.id}`;
      const route: InspectionRoute = {
        root: "file",
        file: parquetRoute({ page: "schema-field", fieldId: field.id }),
      };
      const expandable = Boolean(field.children?.length);
      rows.push({
        id,
        label: field.name,
        depth: itemDepth,
        route,
        current: inspectionRouteKey(route) === currentKey,
        expandable,
        expanded: expandable && expandedIds.has(id),
      });
      if (expandable && expandedIds.has(id)) {
        appendSchemaCollection(
          field.children ?? [],
          itemDepth + 1,
          expandedIds,
          currentKey,
          rows,
          labels,
          [...context, field.id],
        );
      }
    },
  });
}

interface ParquetAddressProjection {
  readonly levels: ParquetLevels;
  readonly outline: InspectionSessionBinding["outline"];
  readonly idPrefix: "" | "nested-";
  readonly idContext: readonly (string | number)[];
  readonly fallbackColumnTotal: number;
  readonly pagesLoading: boolean;
  buildRoute(page: ParquetFileRoute): InspectionRoute;
}

function standaloneParquetProjection(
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
  };
}

function nestedParquetProjection(
  levels: ParquetLevels,
  dataFile: LegacyPaimonDataFileRoute,
  pagesLoading = false,
  outline?: InspectionSessionBinding["outline"],
): ParquetAddressProjection {
  const base = { ...dataFile, within: null };
  return {
    levels,
    outline,
    idPrefix: "nested-",
    idContext: [dataFile.manifest, dataFile.entry],
    fallbackColumnTotal: 0,
    pagesLoading,
    buildRoute: (within) => ({
      root: "file",
      file: paimonRoute({ ...base, within }),
    }),
  };
}

function columnPathLoad(
  projection: ParquetAddressProjection,
  rowGroup: number,
  start: number,
  end: number,
): InspectionOutlineLoad | undefined {
  if (
    end <= start
    || end - start > COLUMN_CHUNK_PAGE_SIZE
    || hasParquetColumnPathRange(projection.levels, rowGroup, start, end)
  ) return undefined;
  const pending = projection.outline?.pendingColumn;
  if (pending?.offset === start) {
    return undefined;
  }
  return { kind: "parquetColumnChunks", rowGroup, offset: start };
}

function appendAddressCollection({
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
}) {
  const count = Math.max(0, end - start);
  const directChildLimit = kind === "row-group"
    ? ROW_GROUP_DIRECT_CHILD_LIMIT
    : kind === "column"
      ? COLUMN_CHUNK_PAGE_SIZE
      : DIRECT_CHILD_LIMIT;
  if (count > directChildLimit) {
    const span = boundedRangeSpan(count, directChildLimit);
    for (let rangeStart = start; rangeStart < end; rangeStart += span) {
      const rangeEnd = Math.min(end, rangeStart + span);
      const id = addressRangeIdForProjection(
        projection,
        kind,
        rangeStart,
        rangeEnd - 1,
        rowGroup === undefined ? [] : [rowGroup],
      );
      const label = rangeLabel(labels, kind, rangeStart, rangeEnd - 1);
      rows.push({
        id,
        label,
        depth,
        route: null,
        current: false,
        expandable: true,
        expanded: expandedIds.has(id),
        level: addressLevel(kind),
        loadOnExpand: kind === "column" && rowGroup !== undefined
          ? columnPathLoad(
              projection,
              rowGroup,
              rangeStart,
              rangeEnd,
            )
          : undefined,
      });
      if (expandedIds.has(id)) {
        appendAddressCollection({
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
    } else if (kind === "column") {
      if (rowGroup !== undefined) {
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
}

function appendRowGroup(
  ordinal: number,
  depth: number,
  expandedIds: ReadonlySet<string>,
  rows: InspectionOutlineRow[],
  labels: InspectionNavigationLabels,
  projection: ParquetAddressProjection,
  currentKey: string,
) {
  const id = addressNodeId(projection, "row-group", ordinal);
  const route = projection.buildRoute({ page: "row-group", rowGroup: ordinal });
  const total = projection.levels.columnChunks[ordinal]?.total
    ?? projection.levels.rowGroups.find((group) => group.ordinal === ordinal)?.columns
    ?? projection.fallbackColumnTotal
    ?? 0;
  const expandable = total > 0;
  const expanded = expandable && expandedIds.has(id);
  rows.push({
    id,
    label: labels.rowGroup(ordinal),
    depth,
    route,
    current: inspectionRouteKey(route) === currentKey,
    expandable,
    expanded,
    loadOnExpand: expandable && total <= COLUMN_CHUNK_PAGE_SIZE
      ? columnPathLoad(projection, ordinal, 0, total)
      : undefined,
  });
  if (!expanded) return;
  appendAddressCollection({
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
) {
  const id = addressNodeId(projection, "column", rowGroup, ordinal);
  const path = parquetColumnPath(projection.levels, rowGroup, ordinal);
  const route = projection.buildRoute({
    page: "column-chunk",
    rowGroup,
    column: ordinal,
  });
  const columnKey = inspectionRouteKey(route);
  const isAddressedColumn = currentKey === columnKey
    || currentKey.startsWith(`${columnKey}/pages/`);
  const pageKey = parquetPageCollectionKey(rowGroup, ordinal);
  const routePage = isAddressedColumn
    ? projection.levels.pages[pageKey]
    : undefined;
  const page = routePage ?? projection.outline?.pages[pageKey];
  const routeLoading = isAddressedColumn && projection.pagesLoading;
  const outlinePending = projection.outline?.pendingPage;
  const outlineLoading = Boolean(
    outlinePending?.rowGroup === rowGroup
      && outlinePending.column === ordinal,
  );
  // Every physical Column address can disclose Pages. A retained bounded page
  // or the exact in-flight request keeps it visibly open; if the cache evicts
  // the page, the row falls back to collapsed and can be loaded again.
  const expandable = page?.total !== 0;
  const expanded = expandable
    && expandedIds.has(id)
    && (page !== undefined || routeLoading || outlineLoading);
  const loadOnExpand = expandable
    && page === undefined
    && !routeLoading
    && !outlineLoading
    ? {
        kind: "parquetPages" as const,
        rowGroup,
        column: ordinal,
        offset: 0,
      }
    : undefined;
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
    loadOnExpand,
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
  appendPageCollection(page.total, rowGroup, ordinal, depth + 1, expandedIds, rows, labels, projection, currentKey);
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
) {
  if (total > DIRECT_CHILD_LIMIT) {
    const span = boundedRangeSpan(total);
    for (let start = 0; start < total; start += span) {
      const end = Math.min(total, start + span);
      const id = addressRangeIdForProjection(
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
        if (end - start > DIRECT_CHILD_LIMIT) {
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
        } else {
          appendPages(start, end, rowGroup, column, depth + 1, expandedIds, rows, labels, projection, currentKey);
        }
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
) {
  const count = end - start;
  if (count <= DIRECT_CHILD_LIMIT) {
    appendPages(start, end, rowGroup, column, depth, expandedIds, rows, labels, projection, currentKey);
    return;
  }
  const span = boundedRangeSpan(count);
  for (let rangeStart = start; rangeStart < end; rangeStart += span) {
    const rangeEnd = Math.min(end, rangeStart + span);
    const id = addressRangeIdForProjection(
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
) {
  const pageKey = parquetPageCollectionKey(rowGroup, column);
  const page = projection.levels.pages[pageKey]
    ?? projection.outline?.pages[pageKey];
  for (let ordinal = start; ordinal < end; ordinal += 1) {
    const evidence = page?.items.find((item) => item.ordinal === ordinal);
    const route = projection.buildRoute({
      page: "page",
      rowGroup,
      column,
      parquetPage: ordinal,
    });
    const id = addressNodeId(projection, "page", rowGroup, column, ordinal);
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

function addressLevel(
  kind: "row-group" | "column" | "page",
): InspectionOutlineLevel {
  if (kind === "row-group") return "row-group";
  // The address space calls the level "column"; the chrome that draws it calls
  // the same level "column-chunk". Translating here keeps the two names from
  // meeting anywhere else.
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

function boundedRangeSpan(
  count: number,
  directChildLimit = DIRECT_CHILD_LIMIT,
): number {
  let span = RANGE_SIZE;
  while (
    Math.ceil(count / span) > directChildLimit
    && span <= Number.MAX_SAFE_INTEGER / RANGE_SIZE
  ) {
    span *= RANGE_SIZE;
  }
  return span;
}

function knownRangeId(
  prefix: string,
  context: readonly (string | number)[],
  start: number,
  end: number,
): string {
  return [prefix, ...context, start, end].join(":");
}

function pagedRangeId(
  prefix: string,
  context: readonly (string | number)[],
  start: number,
  end: number,
): string {
  return [`${prefix}-page-range`, ...context, start, end].join(":");
}

function pagedLeafId(
  prefix: string,
  context: readonly (string | number)[],
  start: number,
  end: number,
): string {
  return [`${prefix}-page`, ...context, start, end].join(":");
}

function pagedAncestorIds(
  prefix: string,
  context: readonly (string | number)[],
  ordinal: number,
  total: number,
  pageSize: number,
): string[] {
  if (ordinal < 0 || ordinal >= total || pageSize <= 0) return [];
  const pageCount = Math.ceil(total / pageSize);
  const pageIndex = Math.floor(ordinal / pageSize);
  const ids: string[] = [];
  let scopeStart = 0;
  let scopeEnd = pageCount;
  while (scopeEnd - scopeStart > DIRECT_CHILD_LIMIT) {
    const span = boundedRangeSpan(scopeEnd - scopeStart);
    const startPage = scopeStart
      + Math.floor((pageIndex - scopeStart) / span) * span;
    const endPage = Math.min(scopeEnd, startPage + span);
    ids.push(pagedRangeId(
      prefix,
      context,
      startPage * pageSize,
      Math.min(total, endPage * pageSize) - 1,
    ));
    scopeStart = startPage;
    scopeEnd = endPage;
  }
  const offset = pageIndex * pageSize;
  ids.push(pagedLeafId(
    prefix,
    context,
    offset,
    Math.min(total, offset + pageSize) - 1,
  ));
  return ids;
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
    const start = scopeStart
      + Math.floor((ordinal - scopeStart) / span) * span;
    const end = Math.min(scopeEnd, start + span);
    ids.push(knownRangeId(prefix, context, start, end - 1));
    scopeStart = start;
    scopeEnd = end;
  }
  return ids;
}

function schemaFieldAncestorIds(
  fields: readonly SchemaField[],
  targetId: string,
  context: readonly string[] = [],
): string[] | null {
  for (let index = 0; index < fields.length; index += 1) {
    const field = fields[index];
    const ranges = knownRangeAncestorIds(
      "schema-range",
      context,
      index,
      fields.length,
    );
    // An exact match can legitimately have no range ancestors. Keep `null` as
    // the not-found sentinel so a direct child is not mistaken for a miss.
    if (field.id === targetId) return ranges;
    const child = schemaFieldAncestorIds(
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

function addressNodeId(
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

function addressRangeIdForProjection(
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

function addressRangeAncestorIds(
  projection: ParquetAddressProjection,
  kind: "row-group" | "column" | "page",
  ordinal: number,
  total: number,
  context: readonly number[] = [],
): string[] {
  if (
    !Number.isSafeInteger(ordinal)
    || ordinal < 0
    || ordinal >= total
  ) return [];
  const ids: string[] = [];
  let scopeStart = 0;
  let scopeEnd = total;
  const directChildLimit = kind === "row-group"
    ? ROW_GROUP_DIRECT_CHILD_LIMIT
    : kind === "column"
      ? COLUMN_CHUNK_PAGE_SIZE
      : DIRECT_CHILD_LIMIT;
  while (scopeEnd - scopeStart > directChildLimit) {
    const span = boundedRangeSpan(scopeEnd - scopeStart, directChildLimit);
    const start = scopeStart
      + Math.floor((ordinal - scopeStart) / span) * span;
    const end = Math.min(scopeEnd, start + span);
    ids.push(addressRangeIdForProjection(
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
function currentPaimonPage(
  session: InspectionSessionBinding & { data: PaimonInspectorData },
): PaimonTableRoute | null {
  return session.route.root === "file"
    ? paimonRoutePage(session.route.file)
    : null;
}

function hasCompleteSingleManifestPage(
  page: PaimonInspectorData["manifests"],
): boolean {
  return page !== null
    && page.offset === 0
    && page.total <= page.limit
    && page.items.length === page.total;
}

function hasCompleteSingleEntryPage(
  page: PaimonInspectorData["manifestEntries"][string] | undefined,
): boolean {
  return page !== undefined
    && page.offset === 0
    && page.total <= page.limit
    && page.items.length === page.total;
}

function dataFileNodeId(manifest: string, entry: number): string {
  return `data-file:${manifest}:${entry}`;
}

function nestedRowGroupsId(manifest: string, entry: number): string {
  return `nested-row-groups:${manifest}:${entry}`;
}

function paimonOutlineAncestorIds(
  session: InspectionSessionBinding & { data: PaimonInspectorData },
): string[] {
  const page = currentPaimonPage(session);
  if (!page || page.page === "overview") return [];
  if (
    page.page === "snapshot"
    || page.page === "schema"
    || page.page === "manifests"
  ) return ["file"];
  if (page.page !== "manifest" && !isLegacyPaimonDataFileRoute(page)) return ["file"];

  const ancestors = ["file", "manifests"];
  const manifestPage = session.data.manifests;
  const manifestIndex = manifestPage?.items.findIndex(
    (manifest) => manifest.reference === page.manifest,
  ) ?? -1;
  if (
    manifestPage
    && manifestIndex >= 0
    && !hasCompleteSingleManifestPage(manifestPage)
  ) {
    ancestors.push(...pagedAncestorIds(
      "manifest",
      [],
      manifestPage.offset + manifestIndex,
      manifestPage.total,
      manifestPage.limit,
    ));
  }
  if (page.page === "manifest") return ancestors;
  if (typeof page.manifest !== "string" || typeof page.entry !== "number") {
    return ["file", "data-files"];
  }
  ancestors.push(`manifest:${page.manifest}`);
  const entryPage = session.data.manifestEntries[page.manifest];
  const loadedManifest = manifestPage && manifestIndex >= 0
    ? manifestPage.items[manifestIndex]
    : undefined;
  const entryTotal = entryPage?.total ?? loadedManifest?.entryCount ?? 0;
  const entryPageSize = entryPage?.limit ?? RANGE_SIZE;
  const usesPagedEntries = entryPage === undefined
    ? entryTotal > RANGE_SIZE
    : !hasCompleteSingleEntryPage(entryPage);
  if (
    page.entry < entryTotal
    && usesPagedEntries
  ) {
    ancestors.push(...pagedAncestorIds(
      "entry",
      [page.manifest],
      page.entry,
      entryTotal,
      entryPageSize,
    ));
  }
  if (!page.within) return ancestors;
  ancestors.push(dataFileNodeId(page.manifest, page.entry));
  const nested = session.data.nested;
  if (!nested) return ancestors;
  const projection = nestedParquetProjection(nested, {
    ...page,
    manifest: page.manifest,
    entry: page.entry,
    within: null,
  });
  const within = page.within;
  if (within.page === "row-groups") return ancestors;
  if (
    within.page === "overview"
    || within.page === "schema"
    || within.page === "schema-field"
  ) return ancestors;
  ancestors.push(nestedRowGroupsId(page.manifest, page.entry));
  ancestors.push(...addressRangeAncestorIds(
    projection,
    "row-group",
    within.rowGroup,
    nested.rowGroupTotal,
  ));
  if (within.page === "row-group") return ancestors;
  ancestors.push(addressNodeId(projection, "row-group", within.rowGroup));
  const columnTotal = nested.columnChunks[within.rowGroup]?.total
    ?? nested.rowGroups.find((group) => group.ordinal === within.rowGroup)?.columns
    ?? 0;
  ancestors.push(...addressRangeAncestorIds(
    projection,
    "column",
    within.column,
    columnTotal,
    [within.rowGroup],
  ));
  if (within.page === "column-chunk") return ancestors;
  ancestors.push(addressNodeId(
    projection,
    "column",
    within.rowGroup,
    within.column,
  ));
  const pageTotal = nested.pages[
    parquetPageCollectionKey(within.rowGroup, within.column)
  ]?.total ?? 0;
  ancestors.push(...addressRangeAncestorIds(
    projection,
    "page",
    within.parquetPage,
    pageTotal,
    [within.rowGroup, within.column],
  ));
  if (within.page === "page-stored-payload") {
    ancestors.push(addressNodeId(
      projection,
      "page",
      within.rowGroup,
      within.column,
      within.parquetPage,
    ));
  }
  return ancestors;
}
