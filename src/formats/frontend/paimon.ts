import type { LegacyFormatFrontendModule, LegacyFormatSessionDataProjectionInput, LegacyFormatSessionIORuntime } from "./legacySessionIO";
import { createElement } from "react";
import type {
  AvroFileRoute,
  FileOverview,
  FileRoute,
  InspectionRoute,
  InspectionSessionBinding,
  OrcFileRoute,
  PaimonAccountPageKind,
  PaimonDataFileFormat,
  PaimonOutlineStructureRequest,
  PaimonInspectorData,
  PaimonTableRoute,
  ParquetFileRoute,
  ParquetLevels,
} from "../../types";
import type { InspectionOutlineLoad } from "../../components/workbench/inspectionOutlineModel";
import type { BreadcrumbItem } from "../../components/workbench/PaneNavigation";
import { dispatchFormatOperation } from "../../api/formatOperation";
import { defaultQueryForColumns } from "../../queryDraftBase";
import { paimonQuickLookSubject } from "../../components/paimon/quickLookPaimon";
import { PaimonFileRouteView } from "../../components/paimon/PaimonFileRouteView";
import { projectPaimonNavigation } from "./paimonNavigation";
import { projectPaimonBreadcrumbs } from "./paimonBreadcrumbs";
import {
  createPaimonSessionIO,
  type PaimonSessionIORuntime,
} from "./paimonSessionIO";
import {
  paimonOutlineAncestorIds,
  paimonOutlineLoadIsAvailable,
  paimonOutlineRouteAllowsExpansion,
  projectPaimonOutline,
} from "./paimonOutline";
import {
  FormatFrontendError,
  freezeRouteProjection,
  notApplicableFormatNativeAction,
  projectFormatNativeAction,
  projectedFunction,
  unresolvedChildFormatAction,
  type FormatCapabilities,
  type FormatFilePresentationInput,
  type FormatFrontendModule,
  type FormatNativeActionProjection,
  type FormatSessionActionBindingInput,
  type PaimonFunctionId,
  type Translate,
} from "./types";

const EMPTY_PARQUET_LEVELS: ParquetLevels = {
  rowGroups: [],
  rowGroupOffset: 0,
  rowGroupLimit: 100,
  rowGroupTotal: 0,
  columnPaths: {},
  columnChunks: {},
  pages: {},
};

export const PAIMON_FUNCTION_IDS = Object.freeze([
  "paimon.recognize",
  "paimon.open",
  "paimon.snapshot",
  "paimon.schema",
  "paimon.manifests",
  "paimon.membership",
  "paimon.layout",
  "paimon.changelog",
  "paimon.indexes",
  "paimon.quick-look",
  "paimon.logical-preview",
  "paimon.query",
  "paimon.generate",
  "paimon.child.parquet.structure",
  "paimon.child.parquet.preview",
  "paimon.child.parquet.page-introspect",
  "paimon.child.orc.structure",
  "paimon.child.orc.preview",
  "paimon.child.orc.stream-introspect",
  "paimon.child.avro.structure",
  "paimon.child.avro.preview",
  "paimon.child.avro.block-detail",
] satisfies readonly PaimonFunctionId[]);

type PaimonDataFileRoute = Extract<PaimonTableRoute, { page: "data-file" }>;
type KnownPaimonChildFormat = Exclude<PaimonDataFileFormat, "unknown">;

export type PaimonTableAccountFunctionId = Extract<
  PaimonFunctionId,
  | "paimon.manifests"
  | "paimon.membership"
  | "paimon.layout"
  | "paimon.changelog"
  | "paimon.indexes"
>;

export type PaimonChildStructureFunctionId = Extract<
  PaimonFunctionId,
  | "paimon.child.parquet.structure"
  | "paimon.child.orc.structure"
  | "paimon.child.avro.structure"
>;

/** One format-owned mapping shared by Outline projection and runtime I/O. */
export function paimonAccountFunctionId(
  kind: PaimonAccountPageKind,
): PaimonTableAccountFunctionId {
  switch (kind) {
    case "manifestOccurrences":
    case "manifestArtifacts":
    case "manifestEntries":
      return "paimon.manifests";
    case "dataFileIdentities":
      return "paimon.membership";
    case "partitions":
    case "bucketCoordinates":
      return "paimon.layout";
    case "changelogEntries":
      return "paimon.changelog";
    case "indexEntries":
    case "deletionVectors":
      return "paimon.indexes";
  }
}

/** Keep child request ownership beside Paimon's Route/action projections. */
export function paimonChildStructureAdmission(
  kind: PaimonOutlineStructureRequest["kind"],
): {
  readonly functionId: PaimonChildStructureFunctionId;
  readonly format: KnownPaimonChildFormat;
} {
  switch (kind) {
    case "parquetRowGroups":
    case "parquetColumnChunks":
    case "parquetPages":
      return {
        functionId: "paimon.child.parquet.structure",
        format: "parquet",
      };
    case "orcSchema":
    case "orcStripes":
    case "orcColumns":
    case "orcStreams":
      return { functionId: "paimon.child.orc.structure", format: "orc" };
    case "avroSchema":
    case "avroBlocks":
      return { functionId: "paimon.child.avro.structure", format: "avro" };
  }
}

function routeChildFormat(
  route: PaimonDataFileRoute,
): KnownPaimonChildFormat | null {
  if (route.within !== null && route.physical != null) {
    throw new FormatFrontendError(
      "conflictingChildRoute",
      "A Paimon data-file Route cannot address Parquet and ORC/Avro children together",
    );
  }
  if (route.within !== null) return "parquet";
  if (route.physical?.kind === "orcFile") return "orc";
  if (route.physical?.kind === "avroFile") return "avro";
  return null;
}

function matchesPaimonDataFile(
  route: PaimonDataFileRoute,
  identity: {
    readonly dataFileIdentityReference: string;
    readonly fileReference: string | null;
  },
): boolean {
  if (
    route.dataFileIdentityReference !== undefined
    && identity.dataFileIdentityReference !== route.dataFileIdentityReference
  ) return false;
  if (
    route.fileReference !== null
    && identity.fileReference !== route.fileReference
  ) return false;
  return route.dataFileIdentityReference !== undefined
    || route.fileReference !== null;
}

/**
 * Resolve only evidence the Session actually retained for this member.
 * Empty Outline slots are route-shaped placeholders, so they do not authorize
 * I/O until at least one bounded structure page has completed.
 */
export function resolveRetainedPaimonChildFormat(
  session: Pick<InspectionSessionBinding, "data">,
  route: PaimonDataFileRoute,
): PaimonDataFileFormat | null {
  routeChildFormat(route);
  if (session.data.targetKind !== "paimonTable") return null;

  const pages = [
    session.data.sessionProjection.currentRevisionPage,
    ...Object.values(session.data.sessionProjection.outlineAccountPages),
  ];
  for (const page of pages) {
    if (page?.kind !== "dataFileIdentities") continue;
    const identity = page.items.find((candidate) => (
      matchesPaimonDataFile(route, candidate)
    ));
    if (identity !== undefined) {
      resolveChildFormat(route, identity.fileFormat);
      return identity.fileFormat;
    }
  }

  const retained = session.data.sessionProjection.outlineStructure.files.find(
    (candidate) => matchesPaimonDataFile(route, candidate.dataFile),
  );
  const structure = retained?.structure;
  if (
    structure?.kind === "parquetFile"
    && (
      structure.rowGroupPages.length > 0
      || structure.columnChunkPages.length > 0
      || structure.pagePages.length > 0
    )
  ) {
    resolveChildFormat(route, "parquet");
    return "parquet";
  }
  if (
    structure?.kind === "orcFile"
    && (
      structure.schemaPages.length > 0
      || structure.stripePages.length > 0
      || structure.columnPages.length > 0
      || structure.streamPages.length > 0
    )
  ) {
    resolveChildFormat(route, "orc");
    return "orc";
  }
  if (
    structure?.kind === "avroFile"
    && (structure.schemaPages.length > 0 || structure.blockPages.length > 0)
  ) {
    resolveChildFormat(route, "avro");
    return "avro";
  }
  return null;
}

/**
 * Presentation may use the typed Route when no retained format is visible.
 * Runtime I/O must use `resolveRetainedPaimonChildFormat` instead.
 */
export function resolvePaimonChildFormat(
  session: Pick<InspectionSessionBinding, "data">,
  route: PaimonDataFileRoute,
): PaimonDataFileFormat | null {
  return resolveRetainedPaimonChildFormat(session, route)
    ?? routeChildFormat(route);
}

function parquetChildRequired(route: ParquetFileRoute): PaimonFunctionId {
  return route.page === "page-stored-payload"
    ? "paimon.child.parquet.page-introspect"
    : "paimon.child.parquet.structure";
}

function orcChildRequired(route: OrcFileRoute): PaimonFunctionId {
  return route.page === "stream-entries" || route.page === "stream-stored-payload"
    ? "paimon.child.orc.stream-introspect"
    : "paimon.child.orc.structure";
}

function avroChildRequired(route: AvroFileRoute): PaimonFunctionId {
  return route.page === "block-stored-payload"
    ? "paimon.child.avro.block-detail"
    : "paimon.child.avro.structure";
}

function childFormatFromRoute(route: PaimonDataFileRoute): KnownPaimonChildFormat | null {
  return routeChildFormat(route);
}

function resolveChildFormat(
  route: PaimonDataFileRoute,
  resolvedChildFormat: PaimonDataFileFormat | null,
): KnownPaimonChildFormat | null {
  const routed = childFormatFromRoute(route);
  // `unknown` is a retained answer, unlike `null` (no retained answer yet).
  // Do not let Route shape turn it into a guessed child format.
  if (resolvedChildFormat === "unknown") return null;
  const resolved = resolvedChildFormat;
  if (routed !== null && resolved !== null && routed !== resolved) {
    throw new FormatFrontendError(
      "resolvedChildFormatMismatch",
      `Paimon child Route addresses ${routed}, but retained identity resolves ${resolved}`,
    );
  }
  return routed ?? resolved;
}

function childRequired(route: PaimonDataFileRoute): PaimonFunctionId | null {
  childFormatFromRoute(route);
  if (route.within !== null) return parquetChildRequired(route.within);
  if (route.physical?.kind === "orcFile") return orcChildRequired(route.physical.page);
  if (route.physical?.kind === "avroFile") return avroChildRequired(route.physical.page);
  return null;
}

function requiredFunction(route: PaimonTableRoute): PaimonFunctionId {
  switch (route.page) {
    case "overview":
    case "capabilities": return "paimon.open";
    case "snapshot":
    case "current-revision": return "paimon.snapshot";
    case "schema": return "paimon.schema";
    case "manifests":
    case "manifest":
    case "manifest-entry": return "paimon.manifests";
    case "data-files": return "paimon.membership";
    case "data-file": return childRequired(route) ?? "paimon.membership";
    case "layout": return "paimon.layout";
    case "changelog": return "paimon.changelog";
    case "index":
    case "deletion-vector": return "paimon.indexes";
  }
}

function isLogicalPreviewRoute(route: PaimonTableRoute): boolean {
  return route.page === "overview"
    || route.page === "snapshot"
    || route.page === "schema"
    || route.page === "current-revision"
    || route.page === "data-files"
    || route.page === "layout";
}

function childPreviewFunction(
  route: PaimonDataFileRoute,
  resolvedChildFormat: PaimonDataFileFormat | null,
): PaimonFunctionId | null {
  const childFormat = resolveChildFormat(route, resolvedChildFormat);
  switch (childFormat) {
    case "parquet": return "paimon.child.parquet.preview";
    case "orc": return "paimon.child.orc.preview";
    case "avro": return "paimon.child.avro.preview";
    case null: return null;
  }
}

/**
 * Preview is a Paimon-native action: table scopes use the logical projection,
 * while a member landing page needs its already-resolved retained file format.
 */
export function projectPaimonPreview(
  capabilities: FormatCapabilities,
  route: PaimonTableRoute,
  resolvedChildFormat: PaimonDataFileFormat | null = null,
): FormatNativeActionProjection<"preview"> {
  if (isLogicalPreviewRoute(route)) {
    return projectFormatNativeAction(
      capabilities,
      "paimonTable",
      "preview",
      "paimon.logical-preview",
    );
  }
  if (route.page !== "data-file") {
    return notApplicableFormatNativeAction("paimonTable", "preview");
  }
  const functionId = childPreviewFunction(route, resolvedChildFormat);
  if (functionId === null) {
    return unresolvedChildFormatAction("paimonTable", "preview");
  }
  return projectFormatNativeAction(
    capabilities,
    "paimonTable",
    "preview",
    functionId,
  );
}

/**
 * Paimon's own Quick Look covers table scopes and nested Parquet subjects. ORC
 * and Avro children have no Paimon Quick Look counterpart in this contract.
 */
export function projectPaimonQuickLook(
  capabilities: FormatCapabilities,
  route: PaimonTableRoute,
): FormatNativeActionProjection<"quickLook"> {
  if (route.page === "data-file") {
    const childFormat = childFormatFromRoute(route);
    if (childFormat === "orc" || childFormat === "avro") {
      return projectFormatNativeAction(
        capabilities,
        "paimonTable",
        "quickLook",
        null,
      );
    }
  }
  if (paimonQuickLookSubject(route) === null) {
    return notApplicableFormatNativeAction("paimonTable", "quickLook");
  }
  return projectFormatNativeAction(
    capabilities,
    "paimonTable",
    "quickLook",
    "paimon.quick-look",
  );
}

/** Explicit Parquet Page Introspect owned by a Paimon member-file route. */
export function projectPaimonParquetPageIntrospect(
  capabilities: FormatCapabilities,
  route: PaimonTableRoute,
): FormatNativeActionProjection<"pageIntrospect"> {
  let functionId: PaimonFunctionId | null = null;
  if (route.page === "data-file") {
    childFormatFromRoute(route);
    if (route.within?.page === "page") {
      functionId = "paimon.child.parquet.page-introspect";
    }
  }
  if (functionId === null) {
    return notApplicableFormatNativeAction("paimonTable", "pageIntrospect");
  }
  return projectFormatNativeAction(
    capabilities,
    "paimonTable",
    "pageIntrospect",
    functionId,
  );
}

/** Explicit ORC Stream Introspect owned by a Paimon member-file route. */
export function projectPaimonOrcStreamIntrospect(
  capabilities: FormatCapabilities,
  route: PaimonTableRoute,
): FormatNativeActionProjection<"streamIntrospect"> {
  if (route.page === "data-file") childFormatFromRoute(route);
  if (
    route.page !== "data-file"
    || route.physical?.kind !== "orcFile"
    || route.physical.page.page !== "stream"
  ) {
    return notApplicableFormatNativeAction("paimonTable", "streamIntrospect");
  }
  return projectFormatNativeAction(
    capabilities,
    "paimonTable",
    "streamIntrospect",
    "paimon.child.orc.stream-introspect",
  );
}

/** Explicit Avro Block Detail owned by a Paimon member-file route. */
export function projectPaimonAvroBlockDetail(
  capabilities: FormatCapabilities,
  route: PaimonTableRoute,
): FormatNativeActionProjection<"blockDetail"> {
  if (route.page === "data-file") childFormatFromRoute(route);
  if (
    route.page !== "data-file"
    || route.physical?.kind !== "avroFile"
    || route.physical.page.page !== "block"
  ) {
    return notApplicableFormatNativeAction("paimonTable", "blockDetail");
  }
  return projectFormatNativeAction(
    capabilities,
    "paimonTable",
    "blockDetail",
    "paimon.child.avro.block-detail",
  );
}

function projectPaimonData(
  input: LegacyFormatSessionDataProjectionInput,
): PaimonInspectorData {
  if (
    input.overview.targetKind !== "paimonTable"
    || input.session.overview.targetKind !== "paimonTable"
  ) {
    throw new FormatFrontendError(
      "projectionTargetMismatch",
      "Paimon data projection cannot own another target kind",
    );
  }
  const { session, route, metadata } = input;
  const dataFileRoute = route.root === "file"
    && route.file.kind === "paimonTable"
    && route.file.page.page === "data-file"
    ? route.file.page
    : null;
  const fileReference = dataFileRoute?.fileReference ?? undefined;
  const retainedFormatSubject = fileReference !== undefined
    && metadata.formatSubjectKey === `file:${fileReference}`;
  const activeRawValueReference = session.paimonCurrentRevision.activeRawValueReference;
  return {
    targetKind: "paimonTable",
    overview: input.overview,
    quickLook: input.quickLook,
    sessionProjection: {
      currentRevision: session.paimonCurrentRevision.root,
      currentRevisionRootPending: session.paimonCurrentRevision.rootPending !== null,
      currentRevisionRootError: session.paimonCurrentRevision.rootError,
      currentRevisionPage: session.paimonCurrentRevision.routePage.committed,
      currentRevisionPagePending: session.paimonCurrentRevision.routePage.pending === null
        ? null
        : {
            requestId: session.paimonCurrentRevision.routePage.pending.requestId,
            request: session.paimonCurrentRevision.routePage.pending.request,
          },
      currentRevisionPageError: session.paimonCurrentRevision.routePage.error,
      outlineAccountPages: session.paimonCurrentRevision.outlinePages,
      outlineStructure: {
        files: Object.values(session.paimonOutlineStructure.files),
        pending: Object.values(session.paimonOutlineStructure.pending).map(
          (entry) => entry.request,
        ),
        errors: session.paimonOutlineStructure.errors,
      },
      retainedText: {
        snapshotJson: {
          committed: session.paimonCurrentRevision.retainedText.snapshotJson.committed,
          pending: session.paimonCurrentRevision.retainedText.snapshotJson.pending !== null,
          error: session.paimonCurrentRevision.retainedText.snapshotJson.error,
        },
        schemaJson: {
          committed: session.paimonCurrentRevision.retainedText.schemaJson.committed,
          pending: session.paimonCurrentRevision.retainedText.schemaJson.pending !== null,
          error: session.paimonCurrentRevision.retainedText.schemaJson.error,
        },
      },
      currentRevisionRawValue: activeRawValueReference === null
        ? null
        : {
            reference: activeRawValueReference,
            data: session.paimonCurrentRevision.rawValueWindows[
              activeRawValueReference
            ] ?? null,
            pending: session.paimonCurrentRevision.rawValuePending
              ?.retainedValueReference === activeRawValueReference,
            error: session.paimonCurrentRevision.rawValueError,
          },
      history: null,
      nonParquetPhysicalStructure: null,
    },
    manifests: metadata.manifests,
    manifestEntries: metadata.manifestEntries,
    // These windows belong to the addressed member, including its landing
    // page. Keeping the empty Parquet arena there preserves the ability to
    // navigate into the first retained level without inventing table rows.
    nested: fileReference === undefined
      ? null
      : metadata.parquetSubjectKey === `file:${fileReference}`
        ? {
            rowGroups: metadata.rowGroups,
            rowGroupOffset: metadata.rowGroupOffset,
            rowGroupLimit: metadata.rowGroupLimit,
            rowGroupTotal: metadata.rowGroupTotal,
            columnPaths: metadata.columnPaths,
            columnChunks: metadata.columnChunks,
            pages: metadata.pages,
          }
        : EMPTY_PARQUET_LEVELS,
    nestedOrc: dataFileRoute
      && (dataFileRoute.physical?.kind === "orcFile" || !dataFileRoute.physical)
      && retainedFormatSubject
      ? {
          fileEvidence: metadata.orcFileEvidence,
          schema: metadata.orcSchema,
          stripes: metadata.orcStripes,
          columns: metadata.orcColumns,
          streams: metadata.orcStreams,
          streamDetails: metadata.orcStreamDetails,
          streamDetail: metadata.orcStreamDetail,
          preview: input.preview,
          pageDetail: null,
        }
      : null,
    nestedAvro: dataFileRoute
      && (dataFileRoute.physical?.kind === "avroFile" || !dataFileRoute.physical)
      && retainedFormatSubject
      ? {
          fileEvidence: metadata.avroFileEvidence,
          header: metadata.avroHeader,
          schema: metadata.avroSchema,
          blocks: metadata.avroBlocks,
          blockDetails: metadata.avroBlockDetails,
          blockDetail: metadata.avroBlockDetail,
          preview: input.preview,
          pageDetail: null,
        }
      : null,
    preview: input.preview,
    pageDetail: input.pageDetail,
    query: input.query,
  };
}

const paimonOutlineCapabilities = Object.freeze({
  accountFunctionId: paimonAccountFunctionId,
  childStructureFunctionId: (
    kind: PaimonOutlineStructureRequest["kind"],
  ) => paimonChildStructureAdmission(kind).functionId,
  resolveChildFormat: resolvePaimonChildFormat,
});

function parquetChildRouteLabel(route: ParquetFileRoute, t: Translate): string {
  switch (route.page) {
    case "overview": return t("nav.overview");
    case "schema":
    case "schema-field": return t("nav.schema");
    case "row-groups": return t("nav.rowGroups");
    case "row-group": return t("workspace.outlineRowGroup", {
      rowGroup: route.rowGroup,
    });
    case "column-chunk": return t("workspace.outlineColumnChunk", {
      column: route.column,
    });
    case "page": return t("workspace.outlinePage", { ordinal: route.parquetPage });
    case "page-stored-payload": return t("pages.byteViewerStoredLayer");
  }
}

export const paimonFrontendModule: LegacyFormatFrontendModule = Object.freeze({
  descriptor: Object.freeze({
    targetKind: "paimonTable",
    formatId: "paimon",
    functionIds: PAIMON_FUNCTION_IDS,
    queryFunctionId: "paimon.query",
  }),
  dispatchOperation: dispatchFormatOperation,
  projectRoute(
    route: Parameters<FormatFrontendModule["projectRoute"]>[0],
    capabilities: FormatCapabilities,
  ) {
    if (route.kind !== "paimonTable") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Paimon frontend cannot project another Session target",
      );
    }
    return freezeRouteProjection(
      "paimonTable",
      projectedFunction(capabilities, requiredFunction(route.page)),
    );
  },
  projectLegacyData: projectPaimonData,
  projectQuickLook(route: FileRoute, capabilities: FormatCapabilities) {
    if (route.kind !== "paimonTable") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Paimon Quick Look cannot project another format's File Route",
      );
    }
    const asked = paimonQuickLookSubject(route.page);
    return Object.freeze({
      action: projectPaimonQuickLook(capabilities, route.page),
      request: asked === null
        ? null
        : Object.freeze({ subject: asked.subject, detail: "folded" as const }),
      ...(asked?.fileReference === undefined
        ? {}
        : {
            fileReference: asked.fileReference,
            privateFileFormat: "parquet" as const,
          }),
    });
  },
  routeLabel(route: FileRoute, t: Translate) {
    if (route.kind !== "paimonTable") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Paimon route label cannot name another format's File Route",
      );
    }
    const page = route.page;
    switch (page.page) {
      case "overview": return t("nav.overview");
      case "snapshot": return t("paimon.snapshot");
      case "schema": return t("nav.schema");
      case "current-revision": return t("paimon.boundRevisionTitle");
      case "capabilities": return t("paimon.readerSupportTitle");
      case "data-files": return t("paimon.dataFileMembershipTitle");
      case "manifests": return t("paimon.manifestOccurrencesTitle");
      case "manifest": return t("paimon.manifestFile");
      case "manifest-entry": return t("paimon.entriesTitle");
      case "data-file": return page.within
        ? parquetChildRouteLabel(page.within, t)
        : t("paimon.dataFileTitle");
      case "layout": return t("paimon.physicalLayoutTitle");
      case "changelog": return t("paimon.changelogArtifactsTitle");
      case "index": return t("paimon.tableIndexesTitle");
      case "deletion-vector": return t("paimon.deletionVectorsTitle");
    }
  },
  defaultQuery(overview: FileOverview) {
    if (overview.targetKind !== "paimonTable") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Paimon Query draft cannot use another target's overview",
      );
    }
    return defaultQueryForColumns(overview.fields.map((field) => field.name));
  },
  bindActions(input: FormatSessionActionBindingInput) {
    if (input.targetKind !== "paimonTable") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Paimon actions cannot bind another target kind",
      );
    }
    return Object.freeze({
      ...input.sharedActions,
      ...input.parquetLevelActions,
      ...input.paimonLevelActions,
      targetKind: "paimonTable" as const,
    });
  },
  createSessionIO: (runtime: LegacyFormatSessionIORuntime) => createPaimonSessionIO(
    runtime as PaimonSessionIORuntime,
  ),
  projectNavigation: projectPaimonNavigation,
  projectOutline: projectPaimonOutline,
  outlineAncestorIds: paimonOutlineAncestorIds,
  outlineLoadIsAvailable: (
    load: InspectionOutlineLoad,
    capabilities: FormatCapabilities,
  ) => paimonOutlineLoadIsAvailable(
    load,
    capabilities,
    paimonOutlineCapabilities,
  ),
  outlineRouteAllowsExpansion: (
    route: InspectionRoute | null,
    capabilities: FormatCapabilities,
    session: InspectionSessionBinding,
  ) => (
    paimonOutlineRouteAllowsExpansion(
      route,
      capabilities,
      session,
      paimonOutlineCapabilities,
    )
  ),
  projectBreadcrumbs(
    session: InspectionSessionBinding,
    items: readonly BreadcrumbItem[],
    t: Translate,
  ) {
    if (session.route.root !== "file") return [...items];
    return projectPaimonBreadcrumbs(session, session.route, [...items], t);
  },
  renderFile(input: FormatFilePresentationInput) {
    if (
      input.route.kind !== "paimonTable"
      || input.session.data.targetKind !== "paimonTable"
      || input.session.actions.targetKind !== "paimonTable"
    ) {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Paimon presentation cannot render another format's File Route",
      );
    }
    return createElement(PaimonFileRouteView, {
      session: input.session,
      formatCapabilities: input.capabilities,
      data: input.session.data,
      actions: input.session.actions,
      tableScroll: input.tableScroll,
      rememberTableScroll: input.rememberTableScroll,
      onNavigate: input.onNavigate,
      frontend: {
        projectPreview: projectPaimonPreview,
        projectQuickLook: projectPaimonQuickLook,
        projectParquetPageIntrospect: projectPaimonParquetPageIntrospect,
        projectOrcStreamIntrospect: projectPaimonOrcStreamIntrospect,
        projectAvroBlockDetail: projectPaimonAvroBlockDetail,
        resolveChildFormat: resolvePaimonChildFormat,
      },
    });
  },
});
