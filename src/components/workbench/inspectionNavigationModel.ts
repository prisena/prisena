import type {
  InspectionRoute,
  InspectionSessionBinding,
  PaimonAccountPage,
  PaimonAccountPageRequest,
  PaimonPartitionReference,
  PaimonTableRoute,
  ParquetFileRoute,
  ParquetPage,
  SchemaField,
} from "../../types";
import {
  avroRoute,
  csvRoute,
  orcRoute,
  paimonRoute,
  parquetRoute,
  parquetRoutePage,
  routeForPaimonDataFileIdentity,
} from "../../workbench/inspectionRoute";
import { parquetPageCollectionKey } from "../../workbench/previewScope";
import { parquetColumnPath } from "../../workbench/parquetColumnPaths";
import { findSchemaTrace } from "../../workbench/schemaTrace";
import {
  formatPaimonPartitionValues,
  PAIMON_ACCOUNT_PAGE_LIMIT,
  samePaimonAccountPageRequest,
} from "../../workbench/paimonCurrentRevisionState";

export interface InspectionNavigationLabels {
  ariaLabel: string;
  fileOverview: string;
  schema: string;
  rowGroups: string;
  query: string;
  run: string;
  runSummary: string;
  plans: string;
  queryScanAccount: string;
  arrow: string;
  rowGroup(ordinal: number): string;
  rowGroupRange(start: number, end: number): string;
  columnChunk(ordinal: number): string;
  columnRange(start: number, end: number): string;
  page(ordinal: number, kind?: ParquetPage["kind"]): string;
  pageRange(start: number, end: number): string;
  storedPayload: string;
  orcStripes: string;
  orcStripe(ordinal: number): string;
  orcColumn(column: number): string;
  orcStream(stream: number): string;
  loading: string;
  snapshot: string;
  currentRevision: string;
  manifests: string;
  dataFiles: string;
  dataFile: string;
  layout: string;
  partitionIdentity: string;
  bucketCoordinate(mode: string, bucket: number): string;
  changelog: string;
  indexes: string;
  deletionVectors: string;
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
        leaf("run:query-scan-account", labels.queryScanAccount, {
          root: "run",
          page: "query-scan-account",
        }),
        leaf("run:arrow", labels.arrow, { root: "run", page: "arrow" }),
      ],
    }];
  }

  const file = session.data.targetKind === "paimonTable"
    ? projectPaimonFile(session, labels)
    : session.data.targetKind === "orcFile"
      ? projectOrcFile(session, labels)
      : session.data.targetKind === "avroFile"
        ? projectAvroFile(session, labels)
        : session.data.targetKind === "csvFile"
          ? projectCsvFile(labels)
      : projectParquetFile(session, labels);
  return [
    file,
    leaf("query", labels.query, { root: "query" }),
  ];
}

function projectCsvFile(labels: InspectionNavigationLabels): InspectionNavigationNode {
  return {
    id: "file",
    label: labels.fileOverview,
    route: { root: "file", file: csvRoute({ page: "overview" }) },
    children: [leaf(
      "csv-contract",
      "Read Contract",
      { root: "file", file: csvRoute({ page: "contract" }) },
    )],
  };
}

function projectAvroFile(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
): InspectionNavigationNode {
  if (session.data.targetKind !== "avroFile") return projectParquetFile(session, labels);
  const page = session.route.root === "file" && session.route.file.kind === "avroFile"
    ? session.route.file.page
    : null;
  const block = page?.page === "block" || page?.page === "block-stored-payload"
    ? page.block
    : null;
  const blockChildren = block === null ? [] : [{
    id: `avro-block:${block}`,
    label: `Block ${block}`,
    route: { root: "file" as const, file: avroRoute({ page: "block", block }) },
    children: page?.page === "block-stored-payload"
      ? [leaf(
          `avro-block-stored:${block}`,
          labels.storedPayload,
          { root: "file", file: avroRoute(page) },
        )]
      : [],
  }];
  return {
    id: "file",
    label: labels.fileOverview,
    route: { root: "file", file: avroRoute({ page: "overview" }) },
    children: [
      leaf("avro-header", "Header", { root: "file", file: avroRoute({ page: "header" }) }),
      leaf("schema", labels.schema, { root: "file", file: avroRoute({ page: "schema" }) }),
      {
        id: "avro-blocks",
        label: "Data Blocks",
        route: { root: "file", file: avroRoute({ page: "blocks" }) },
        children: blockChildren,
      },
    ],
  };
}

function projectOrcFile(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
): InspectionNavigationNode {
  if (session.data.targetKind !== "orcFile") return projectParquetFile(session, labels);
  const page = session.route.root === "file" && session.route.file.kind === "orcFile"
    ? session.route.file.page
    : null;
  const stripeChildren: InspectionNavigationNode[] = [];
  if (page && (page.page === "stripe" || page.page === "column" || page.page === "stream" || page.page === "stream-stored-payload")) {
    const stream = page.page === "stream" || page.page === "stream-stored-payload"
      ? Object.values(session.data.streams)
        .flatMap((window) => window.items)
        .find((item) => (
          item.stripeOrdinal === page.stripe
          && item.streamOrdinal === page.stream
        ))
      : undefined;
    const column = page.page === "column" ? page.column : stream?.columnId;
    const streamChildren = page.page === "stream" || page.page === "stream-stored-payload"
      ? [{
          id: `orc-stream:${page.stripe}:${page.stream}`,
          label: labels.orcStream(page.stream),
          route: {
            root: "file" as const,
            file: orcRoute({ page: "stream", stripe: page.stripe, stream: page.stream }),
          },
          children: page.page === "stream-stored-payload"
            ? [leaf(
                `orc-stream-stored:${page.stripe}:${page.stream}`,
                labels.storedPayload,
                { root: "file", file: orcRoute(page) },
              )]
            : [],
        }]
      : [];
    const columnChildren = column === undefined ? streamChildren : [{
      id: `orc-column:${page.stripe}:${column}`,
      label: labels.orcColumn(column),
      route: {
        root: "file" as const,
        file: orcRoute({ page: "column", stripe: page.stripe, column }),
      },
      children: streamChildren,
    }];
    stripeChildren.push({
      id: `orc-stripe:${page.stripe}`,
      label: labels.orcStripe(page.stripe),
      route: { root: "file", file: orcRoute({ page: "stripe", stripe: page.stripe }) },
      children: columnChildren,
    });
  }
  return {
    id: "file",
    label: labels.fileOverview,
    route: { root: "file", file: orcRoute({ page: "overview" }) },
    children: [
      leaf("schema", labels.schema, { root: "file", file: orcRoute({ page: "schema" }) }),
      {
        id: "orc-stripes",
        label: labels.orcStripes,
        route: { root: "file", file: orcRoute({ page: "stripes" }) },
        children: stripeChildren,
      },
    ],
  };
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
  const projection = session.data.sessionProjection;
  const accountPages = [
    projection?.currentRevisionPage,
    ...Object.values(projection?.outlineAccountPages ?? {}),
  ].filter((candidate): candidate is PaimonAccountPage => candidate != null);
  const exactAccountPage = (request: PaimonAccountPageRequest) => (
    accountPages.find((candidate) => samePaimonAccountPageRequest(
      accountRequest(candidate),
      request,
    )) ?? null
  );
  const rootAccountPage = (kind: PaimonAccountPage["kind"]) => (
    exactAccountPage({
      kind,
      parent: null,
      offset: 0,
      limit: PAIMON_ACCOUNT_PAGE_LIMIT,
    })
    ?? accountPages.find((candidate) => (
      candidate.kind === kind && candidate.parent === null
    ))
    ?? null
  );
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
    const identities = rootAccountPage("dataFileIdentities");
    const identityChildren = identities?.kind === "dataFileIdentities"
      ? identities.items.map((item) => leaf(
          `account-data-file:${item.dataFileIdentityReference}`,
          item.fileName,
          routeForPaimonDataFileIdentity(item, accountRequest(identities)),
        ))
      : [];
    children.push({
      id: "current-revision",
      label: labels.currentRevision,
      route: { root: "file", file: paimonRoute({ page: "current-revision" }) },
      children: [],
    });
    children.push({
      id: "data-files",
      label: labels.dataFiles,
      route: { root: "file", file: paimonRoute({ page: "data-files" }) },
      children: identityChildren,
    });
    const manifests = rootAccountPage("manifestOccurrences");
    const manifestChildren = manifests?.kind === "manifestOccurrences"
      ? manifests.items.map((item) => {
          const entriesRequest: PaimonAccountPageRequest = {
            kind: "manifestEntries",
            parent: {
              kind: "manifestArtifact",
              manifestArtifactReference: item.manifestArtifactReference,
            },
            offset: 0,
            limit: PAIMON_ACCOUNT_PAGE_LIMIT,
          };
          const entries = exactAccountPage(entriesRequest);
          const entryChildren = entries?.kind === "manifestEntries"
            ? entries.items.map((entry) => leaf(
                `account-manifest-entry:${entry.manifestEntryReference}`,
                `${entry.changeKind} · ${entry.fileName}`,
                {
                  root: "file",
                  file: paimonRoute({
                    page: "manifest-entry",
                    manifestEntryReference: entry.manifestEntryReference,
                    accountRequest: accountRequest(entries),
                  }),
                },
              ))
            : [];
          return {
            id: `account-manifest:${item.manifestOccurrenceReference}`,
            label: item.manifestFileName,
            route: {
              root: "file" as const,
              file: paimonRoute({
                page: "manifest",
                manifest: item.manifestFileName,
                manifestOccurrenceReference: item.manifestOccurrenceReference,
                accountRequest: entriesRequest,
              }),
            },
            children: entryChildren,
          };
        })
      : [];
    children.push({
      id: "manifests",
      label: labels.manifests,
      route: { root: "file", file: paimonRoute({ page: "manifests" }) },
      children: manifestChildren,
    });
    const bucketChildren = (
      partitionReference: PaimonPartitionReference,
      partitionLabel: string,
      request: PaimonAccountPageRequest,
    ): InspectionNavigationNode[] => {
      const buckets = exactAccountPage(request);
      if (buckets?.kind !== "bucketCoordinates") return [];
      return buckets.items
        .filter((bucket) => bucket.partitionReference === partitionReference)
        .map((bucket) => leaf(
          `account-bucket:${bucket.bucketCoordinateReference}`,
          labels.bucketCoordinate(bucket.mode, bucket.bucketId),
          {
            root: "file",
            file: paimonRoute({
              page: "layout",
              partitionReference: bucket.partitionReference,
              partitionLabel,
              bucketReference: bucket.bucketCoordinateReference,
              accountRequest: accountRequest(buckets),
            }),
          },
        ));
    };
    const partitionNode = (
      partitionReference: PaimonPartitionReference,
      label: string,
      bucketsRequest: PaimonAccountPageRequest,
    ): InspectionNavigationNode => ({
      id: `account-partition:${partitionReference}`,
      label,
      route: {
        root: "file",
        file: paimonRoute({
          page: "layout",
          partitionReference,
          partitionLabel: label,
          accountRequest: bucketsRequest,
        }),
      },
      children: bucketChildren(partitionReference, label, bucketsRequest),
    });
    const partitions = rootAccountPage("partitions");
    const layoutChildren = partitions?.kind === "partitions"
      ? partitions.items.map((item) => {
          const bucketsRequest: PaimonAccountPageRequest = {
            kind: "bucketCoordinates",
            parent: { kind: "partition", partitionReference: item.partitionReference },
            offset: 0,
            limit: PAIMON_ACCOUNT_PAGE_LIMIT,
          };
          return partitionNode(
            item.partitionReference,
            item.typedValues.status === "available"
              ? formatPaimonPartitionValues(item.typedValues.values)
              : item.rawBinaryRowHex,
            bucketsRequest,
          );
        })
      : [];
    if (
      page?.page === "layout"
      && page.partitionReference
      && !layoutChildren.some((node) => (
        node.id === `account-partition:${page.partitionReference}`
      ))
    ) {
      const bucketsRequest: PaimonAccountPageRequest = page.accountRequest?.kind
          === "bucketCoordinates"
        && page.accountRequest.parent?.kind === "partition"
        && page.accountRequest.parent.partitionReference === page.partitionReference
        ? page.accountRequest
        : {
            kind: "bucketCoordinates",
            parent: { kind: "partition", partitionReference: page.partitionReference },
            offset: 0,
            limit: PAIMON_ACCOUNT_PAGE_LIMIT,
          };
      layoutChildren.push(partitionNode(
        page.partitionReference,
        page.partitionLabel ?? labels.partitionIdentity,
        bucketsRequest,
      ));
    }
    children.push({
      id: "layout",
      label: labels.layout,
      route: { root: "file", file: paimonRoute({ page: "layout" }) },
      children: layoutChildren,
    });
    const changelog = rootAccountPage("changelogEntries");
    const changelogChildren = changelog?.kind === "changelogEntries"
      ? changelog.items.map((item) => leaf(
          `account-changelog:${item.manifestEntryReference}`,
          item.fileName,
          {
            root: "file",
            file: paimonRoute({
              page: "changelog",
              manifestEntryReference: item.manifestEntryReference,
              accountRequest: accountRequest(changelog),
            }),
          },
        ))
      : [];
    children.push({
      id: "changelog",
      label: labels.changelog,
      route: { root: "file", file: paimonRoute({ page: "changelog" }) },
      children: changelogChildren,
    });
    const indexes = rootAccountPage("indexEntries");
    const indexChildren = indexes?.kind === "indexEntries"
      ? indexes.items.map((item) => {
          const declarationsRequest: PaimonAccountPageRequest = {
            kind: "deletionVectors",
            parent: { kind: "indexEntry", indexEntryReference: item.indexEntryReference },
            offset: 0,
            limit: PAIMON_ACCOUNT_PAGE_LIMIT,
          };
          const declarations = exactAccountPage(declarationsRequest);
          const declarationChildren = declarations?.kind === "deletionVectors"
            ? declarations.items.map((declaration) => leaf(
                `account-deletion-vector:${declaration.declarationReference}`,
                declaration.declaredFileName,
                {
                  root: "file",
                  file: paimonRoute({
                    page: "deletion-vector",
                    declarationReference: declaration.declarationReference,
                    accountRequest: accountRequest(declarations),
                  }),
                },
              ))
            : [];
          return {
            id: `account-index:${item.indexEntryReference}`,
            label: item.indexType,
            route: {
              root: "file" as const,
              file: paimonRoute({
                page: "index",
                indexEntryReference: item.indexEntryReference,
                accountRequest: declarationsRequest,
              }),
            },
            children: declarationChildren,
          };
        })
      : [];
    children.push({
      id: "indexes",
      label: labels.indexes,
      route: { root: "file", file: paimonRoute({ page: "index" }) },
      children: indexChildren,
    });
    if (page?.page === "data-file") {
      const currentIdentity = identities?.kind === "dataFileIdentities"
        ? identities.items.find((item) => (
            item.dataFileIdentityReference === page.dataFileIdentityReference
          ))
        : undefined;
      children.push({
        id: `data-file:${page.dataFileIdentityReference}`,
        label: labels.dataFile,
        route: currentIdentity
          ? routeForPaimonDataFileIdentity(currentIdentity, page.accountRequest)
          : {
              root: "file",
              file: paimonRoute({ ...page, within: null, physical: page.physical ?? null }),
            },
        children: page.physical
          ? projectNestedFormat(session, labels, page)
          : projectNestedParquet(session, labels, page),
      });
    }
    if (page?.page === "deletion-vector") {
      children.push(leaf(
        `deletion-vector:${page.declarationReference}`,
        labels.deletionVectors,
        { root: "file", file: paimonRoute(page) },
      ));
    }
  }
  return {
    id: "file",
    label: labels.fileOverview,
    route: { root: "file", file: paimonRoute({ page: "overview" }) },
    children,
  };
}

function projectNestedFormat(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  dataFile: Extract<PaimonTableRoute, { page: "data-file" }>,
): InspectionNavigationNode[] {
  const physical = dataFile.physical;
  if (!physical || dataFile.fileReference === null) return [];
  const level = (
    next: NonNullable<Extract<PaimonTableRoute, { page: "data-file" }>["physical"]>,
  ): InspectionRoute => ({
    root: "file",
    file: paimonRoute({ ...dataFile, within: null, physical: next }),
  });
  if (physical.kind === "avroFile") {
    const block = physical.page.page === "block"
      || physical.page.page === "block-stored-payload"
      ? physical.page.block
      : null;
    return [
      leaf("nested-avro-header", "Header", level({
        kind: "avroFile",
        page: { page: "header" },
      })),
      leaf("nested-avro-schema", labels.schema, level({
        kind: "avroFile",
        page: { page: "schema" },
      })),
      {
        id: "nested-avro-blocks",
        label: "Data Blocks",
        route: level({ kind: "avroFile", page: { page: "blocks" } }),
        children: block === null ? [] : [{
          id: `nested-avro-block:${block}`,
          label: `Block ${block}`,
          route: level({ kind: "avroFile", page: { page: "block", block } }),
          children: physical.page.page === "block-stored-payload"
            ? [leaf(
                `nested-avro-block-stored:${block}`,
                labels.storedPayload,
                level({ kind: "avroFile", page: physical.page }),
              )]
            : [],
        }],
      },
    ];
  }
  const page = physical.page;
  const stripe = page.page === "stripe"
    || page.page === "column"
    || page.page === "stream"
    || page.page === "stream-stored-payload"
    ? page.stripe
    : null;
  const nestedStream = (page.page === "stream" || page.page === "stream-stored-payload")
    && session.data.targetKind === "paimonTable"
    ? Object.values(session.data.nestedOrc?.streams ?? {})
      .flatMap((window) => window.items)
      .find((item) => (
        item.stripeOrdinal === page.stripe
        && item.streamOrdinal === page.stream
      ))
    : undefined;
  const column = page.page === "column" ? page.column : nestedStream?.columnId;
  const streamChildren = page.page === "stream" || page.page === "stream-stored-payload"
    ? [{
        id: `nested-orc-stream:${stripe}:${page.stream}`,
        label: labels.orcStream(page.stream),
        route: level({
          kind: "orcFile",
          page: { page: "stream", stripe: page.stripe, stream: page.stream },
        }),
        children: page.page === "stream-stored-payload"
          ? [leaf(
              `nested-orc-stream-stored:${stripe}:${page.stream}`,
              labels.storedPayload,
              level({ kind: "orcFile", page }),
            )]
          : [],
      }]
    : [];
  const columnChildren = stripe === null || column === undefined ? streamChildren : [{
    id: `nested-orc-column:${stripe}:${column}`,
    label: labels.orcColumn(column),
    route: level({ kind: "orcFile", page: { page: "column", stripe, column } }),
    children: streamChildren,
  }];
  const stripeChildren = stripe === null ? [] : [{
    id: `nested-orc-stripe:${stripe}`,
    label: labels.orcStripe(stripe),
    route: level({ kind: "orcFile", page: { page: "stripe", stripe } }),
    children: columnChildren,
  }];
  return [
    leaf("nested-orc-schema", labels.schema, level({
      kind: "orcFile",
      page: { page: "schema" },
    })),
    {
      id: "nested-orc-stripes",
      label: labels.orcStripes,
      route: level({ kind: "orcFile", page: { page: "stripes" } }),
      children: stripeChildren,
    },
  ];
}

function accountRequest(page: PaimonAccountPage): PaimonAccountPageRequest {
  return {
    kind: page.kind,
    parent: page.parent,
    offset: page.offset,
    limit: page.limit,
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
