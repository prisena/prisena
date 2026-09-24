import type { LegacyFormatFrontendModule, LegacyFormatSessionDataProjectionInput, LegacyFormatSessionIORuntime } from "./legacySessionIO";
import { createElement } from "react";
import type {
  AvroFileRoute,
  IcebergInspectorActions,
  IcebergInspectorData,
  IcebergTableRoute,
  FileOverview,
  FileRoute,
  InspectionRoute,
  InspectionSessionBinding,
  InspectorData,
  OrcFileRoute,
  ParquetFileRoute,
  ParquetLevels,
  SectionKey,
} from "../../types";
import { inspectorApi } from "../../api";
import { dispatchFormatOperation } from "../../api/formatOperation";
import { IcebergFileRouteView } from "../../components/iceberg/IcebergFileRouteView";
import {
  icebergRouteTitle,
} from "../../components/iceberg/IcebergStructureViews";
import {
  ICEBERG_QUICK_LOOK_OUTLINE_IDS,
  icebergQuickLookSubject,
} from "../../components/iceberg/quickLookIceberg";
import {
  addressedFileReference,
  addressedParquetSubjectKey,
} from "../../workbench/inspectionRoute";
import type { InspectionSessionState } from "../../workbench/workspaceState";
import { projectIcebergNavigation } from "./icebergNavigation";
import { projectIcebergBreadcrumbs } from "./icebergBreadcrumbs";
import {
  createIcebergSessionIO,
  type IcebergSessionIORuntime,
} from "./icebergSessionIO";
import {
  icebergOutlineAncestorIds,
  icebergOutlineLoadIsAvailable,
  icebergOutlineRouteAllowsExpansion,
  projectIcebergOutline,
} from "./icebergOutline";
import {
  FormatFrontendError,
  freezeRouteProjection,
  notApplicableFormatNativeAction,
  projectFormatNativeAction,
  projectedFunction,
  type FormatCapabilities,
  type FormatFilePresentationInput,
  type FormatFrontendModule,
  type FormatNativeActionProjection,
  type FormatPreviewReadInput,
  type FormatSessionActionBindingInput,
  type Translate,
  type IcebergFunctionId,
} from "./types";

const EMPTY_PARQUET_LEVELS: ParquetLevels = {
  rowGroups: [],
  rowGroupOffset: 0,
  rowGroupLimit: 0,
  rowGroupTotal: 0,
  columnPaths: {},
  columnChunks: {},
  pages: {},
};

export const ICEBERG_FUNCTION_IDS = Object.freeze([
  "iceberg.recognize",
  "iceberg.open",
  "iceberg.snapshot",
  "iceberg.schema",
  "iceberg.partition-specs",
  "iceberg.sort-orders",
  "iceberg.manifests",
  "iceberg.files",
  "iceberg.retained-values",
  "iceberg.quick-look",
  "iceberg.query",
  "iceberg.generate",
  "iceberg.child.parquet.structure",
  "iceberg.child.parquet.preview",
  "iceberg.child.parquet.page-introspect",
  "iceberg.child.orc.structure",
  "iceberg.child.orc.preview",
  "iceberg.child.orc.stream-introspect",
  "iceberg.child.avro.structure",
  "iceberg.child.avro.preview",
  "iceberg.child.avro.block-detail",
] satisfies readonly IcebergFunctionId[]);

type IcebergFileIdentityRoute = Extract<IcebergTableRoute, { page: "file-identity" }>;

function parquetChild(route: ParquetFileRoute): IcebergFunctionId {
  return route.page === "page-stored-payload"
    ? "iceberg.child.parquet.page-introspect"
    : "iceberg.child.parquet.structure";
}

function orcChild(route: OrcFileRoute): IcebergFunctionId {
  return route.page === "stream-entries" || route.page === "stream-stored-payload"
    ? "iceberg.child.orc.stream-introspect"
    : "iceberg.child.orc.structure";
}

function avroChild(route: AvroFileRoute): IcebergFunctionId {
  return route.page === "block-stored-payload"
    ? "iceberg.child.avro.block-detail"
    : "iceberg.child.avro.structure";
}

/** A member file addresses one physical child at a time. */
function fileIdentityFunction(route: IcebergFileIdentityRoute): IcebergFunctionId {
  if (route.within !== null && route.physical !== null) {
    throw new FormatFrontendError(
      "conflictingChildRoute",
      "An Iceberg file-identity Route cannot address Parquet and ORC/Avro children together",
    );
  }
  if (route.within !== null) return parquetChild(route.within);
  if (route.physical?.kind === "orcFile") return orcChild(route.physical.page);
  if (route.physical?.kind === "avroFile") return avroChild(route.physical.page);
  return "iceberg.files";
}

/** The one Function that owns each Iceberg Route. */
export function icebergRouteFunction(route: IcebergTableRoute): IcebergFunctionId {
  switch (route.page) {
    case "overview": return "iceberg.open";
    case "bound-snapshot": return "iceberg.snapshot";
    case "schema": return "iceberg.schema";
    case "partition-specs": return "iceberg.partition-specs";
    case "sort-orders": return "iceberg.sort-orders";
    case "manifest-occurrences":
    case "manifest-artifacts":
    case "manifest-occurrence":
    case "manifest":
    case "manifest-entry": return "iceberg.manifests";
    case "file-identities": return "iceberg.files";
    case "file-identity": return fileIdentityFunction(route);
    case "retained-value": return "iceberg.retained-values";
  }
}

export function projectIcebergQuickLook(
  capabilities: FormatCapabilities,
  route: IcebergTableRoute,
): FormatNativeActionProjection<"quickLook"> {
  if (route.page === "file-identity" && route.physical !== null) {
    return notApplicableFormatNativeAction("icebergTable", "quickLook");
  }
  return projectFormatNativeAction(capabilities, "icebergTable", "quickLook", "iceberg.quick-look");
}

export function projectIcebergPreview(
  capabilities: FormatCapabilities,
  route: IcebergTableRoute,
): FormatNativeActionProjection<"preview"> {
  if (route.page !== "file-identity") {
    return notApplicableFormatNativeAction("icebergTable", "preview");
  }
  const format = route.within !== null
    ? "parquet"
    : route.physical?.kind === "orcFile"
      ? "orc"
      : route.physical?.kind === "avroFile"
        ? "avro"
        : route.fileFormat;
  const functionId = format === "parquet"
    ? "iceberg.child.parquet.preview"
    : format === "orc"
      ? "iceberg.child.orc.preview"
      : format === "avro"
        ? "iceberg.child.avro.preview"
        : null;
  return projectFormatNativeAction(
    capabilities,
    "icebergTable",
    "preview",
    functionId,
  );
}

/** Explicit Parquet Page Introspect owned by an Iceberg member-file route. */
export function projectIcebergParquetPageIntrospect(
  capabilities: FormatCapabilities,
  route: IcebergTableRoute,
): FormatNativeActionProjection<"pageIntrospect"> {
  if (route.page !== "file-identity" || route.within?.page !== "page") {
    return notApplicableFormatNativeAction("icebergTable", "pageIntrospect");
  }
  return projectFormatNativeAction(
    capabilities,
    "icebergTable",
    "pageIntrospect",
    "iceberg.child.parquet.page-introspect",
  );
}

export function projectIcebergOrcStreamIntrospect(
  capabilities: FormatCapabilities,
  route: IcebergTableRoute,
): FormatNativeActionProjection<"streamIntrospect"> {
  if (
    route.page !== "file-identity"
    || route.physical?.kind !== "orcFile"
    || route.physical.page.page !== "stream"
  ) {
    return notApplicableFormatNativeAction("icebergTable", "streamIntrospect");
  }
  return projectFormatNativeAction(
    capabilities,
    "icebergTable",
    "streamIntrospect",
    "iceberg.child.orc.stream-introspect",
  );
}

export function projectIcebergAvroBlockDetail(
  capabilities: FormatCapabilities,
  route: IcebergTableRoute,
): FormatNativeActionProjection<"blockDetail"> {
  if (
    route.page !== "file-identity"
    || route.physical?.kind !== "avroFile"
    || route.physical.page.page !== "block"
  ) {
    return notApplicableFormatNativeAction("icebergTable", "blockDetail");
  }
  return projectFormatNativeAction(
    capabilities,
    "icebergTable",
    "blockDetail",
    "iceberg.child.avro.block-detail",
  );
}

export const icebergFrontendModule: LegacyFormatFrontendModule = Object.freeze({
  descriptor: Object.freeze({
    targetKind: "icebergTable",
    formatId: "iceberg",
    functionIds: ICEBERG_FUNCTION_IDS,
    queryFunctionId: "iceberg.query",
  }),
  dispatchOperation: dispatchFormatOperation,
  projectRoute(
    route: Parameters<FormatFrontendModule["projectRoute"]>[0],
    capabilities: FormatCapabilities,
  ) {
    if (route.kind !== "icebergTable") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Iceberg frontend cannot project another Session target",
      );
    }
    return freezeRouteProjection(
      "icebergTable",
      projectedFunction(capabilities, icebergRouteFunction(route.page)),
    );
  },
  renderFile(input: FormatFilePresentationInput) {
    if (
      input.route.kind !== "icebergTable"
      || input.session.data.targetKind !== "icebergTable"
      || input.session.actions.targetKind !== "icebergTable"
    ) {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Iceberg presentation cannot render another format's File Route",
      );
    }
    return createElement(IcebergFileRouteView, {
      session: input.session as InspectionSessionBinding & {
        data: IcebergInspectorData;
        actions: IcebergInspectorActions;
      },
      route: input.route.page,
      tableScroll: input.tableScroll,
      rememberTableScroll: input.rememberTableScroll,
      onNavigate: input.onNavigate,
      formatCapabilities: input.capabilities,
      projectPreview: projectIcebergPreview,
      projectPageIntrospect: projectIcebergParquetPageIntrospect,
      projectStreamIntrospect: projectIcebergOrcStreamIntrospect,
      projectBlockDetail: projectIcebergAvroBlockDetail,
    });
  },
  projectLegacyData(input: LegacyFormatSessionDataProjectionInput): IcebergInspectorData {
    if (input.overview.targetKind !== "icebergTable") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Iceberg data projection cannot own another target kind",
      );
    }
    const page = input.route.root === "file" && input.route.file.kind === "icebergTable"
      ? input.route.file.page
      : null;
    const fileReference = addressedFileReference(input.route);
    const physical = page?.page === "file-identity" ? page.physical : null;
    const rawReference = input.session.icebergRevision.activeRawValueRef;
    return {
      targetKind: "icebergTable",
      overview: input.overview,
      quickLook: input.quickLook,
      revisionRoot: input.session.icebergRevision.root,
      revisionRootPending: input.session.icebergRevision.rootPending !== null,
      revisionRootError: input.session.icebergRevision.rootError,
      currentPage: input.session.icebergRevision.routePage.committed,
      currentPagePending: input.session.icebergRevision.routePage.pending,
      currentPageError: input.session.icebergRevision.routePage.error,
      outlinePages: input.session.icebergRevision.outlinePages,
      retainedValue: rawReference
        ? input.session.icebergRevision.rawValueWindows[rawReference] ?? null
        : null,
      retainedValuePending: rawReference !== null
        && input.session.icebergRevision.rawValuePending?.valueRef === rawReference,
      retainedValueError: input.session.icebergRevision.rawValueError,
      nested: fileReference && !physical
        ? input.metadata.parquetSubjectKey === addressedParquetSubjectKey(input.route)
          ? {
              rowGroups: input.metadata.rowGroups,
              rowGroupOffset: input.metadata.rowGroupOffset,
              rowGroupLimit: input.metadata.rowGroupLimit,
              rowGroupTotal: input.metadata.rowGroupTotal,
              columnPaths: input.metadata.columnPaths,
              columnChunks: input.metadata.columnChunks,
              pages: input.metadata.pages,
            }
          : EMPTY_PARQUET_LEVELS
        : null,
      nestedOrc: fileReference
        && (physical?.kind === "orcFile" || physical === null)
        && input.metadata.formatSubjectKey === `file:${fileReference}`
        ? {
            fileEvidence: input.metadata.orcFileEvidence,
            schema: input.metadata.orcSchema,
            stripes: input.metadata.orcStripes,
            columns: input.metadata.orcColumns,
            streams: input.metadata.orcStreams,
            streamDetails: input.metadata.orcStreamDetails,
            streamDetail: input.metadata.orcStreamDetail,
            preview: input.preview,
            pageDetail: null,
          }
        : null,
      nestedAvro: fileReference
        && (physical?.kind === "avroFile" || physical === null)
        && input.metadata.formatSubjectKey === `file:${fileReference}`
        ? {
            fileEvidence: input.metadata.avroFileEvidence,
            header: input.metadata.avroHeader,
            schema: input.metadata.avroSchema,
            blocks: input.metadata.avroBlocks,
            blockDetails: input.metadata.avroBlockDetails,
            blockDetail: input.metadata.avroBlockDetail,
            preview: input.preview,
            pageDetail: null,
          }
        : null,
      preview: input.preview,
      pageDetail: input.pageDetail,
      query: input.query,
    };
  },
  projectPreview(route: FileRoute, capabilities: FormatCapabilities) {
    if (route.kind !== "icebergTable") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Iceberg Preview cannot project another format's File Route",
      );
    }
    return projectIcebergPreview(capabilities, route.page);
  },
  readPreview(input: FormatPreviewReadInput) {
    if (
      input.route.kind !== "icebergTable"
      || input.route.page.page !== "file-identity"
      || input.route.page.fileRef === null
      || input.scope.kind !== "file"
    ) {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Iceberg Preview requires one admitted member-file scope",
      );
    }
    const page = input.route.page;
    const format = page.within !== null
      ? "parquet"
      : page.physical?.kind === "orcFile"
        ? "orc"
        : page.physical?.kind === "avroFile"
          ? "avro"
          : page.fileFormat;
    if (format === "parquet") {
      return inspectorApi.previewParquetData(
        input.sessionId,
        input.scope,
        input.offset,
        input.limit,
        page.fileRef ?? undefined,
      );
    }
    if (format === "orc") {
      return inspectorApi.previewOrcData(
        input.sessionId,
        input.offset,
        input.limit,
        page.fileRef ?? undefined,
      );
    }
    if (format === "avro") {
      return inspectorApi.previewAvroData(
        input.sessionId,
        input.offset,
        input.limit,
        page.fileRef ?? undefined,
      );
    }
    throw new FormatFrontendError(
      "projectionTargetMismatch",
      "Iceberg member format is unavailable for Preview",
    );
  },
  projectQuickLook(route: FileRoute, capabilities: FormatCapabilities) {
    if (route.kind !== "icebergTable") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Iceberg Quick Look cannot project another format's File Route",
      );
    }
    const asked = icebergQuickLookSubject(route.page);
    if (asked === null) {
      return Object.freeze({
        action: notApplicableFormatNativeAction("icebergTable", "quickLook"),
        request: null,
      });
    }
    return Object.freeze({
      action: projectFormatNativeAction(
        capabilities,
        "icebergTable",
        "quickLook",
        asked.fileReference === undefined
          ? "iceberg.quick-look"
          : "iceberg.child.parquet.structure",
      ),
      request: Object.freeze({ subject: asked.subject, detail: "folded" as const }),
      ...(asked.fileReference === undefined ? {} : { fileReference: asked.fileReference }),
    });
  },
  projectPageIntrospect(route: FileRoute, capabilities: FormatCapabilities) {
    if (route.kind !== "icebergTable") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Iceberg Page Introspect cannot project another format's File Route",
      );
    }
    const page = route.page.page === "file-identity"
      && route.page.within?.page === "page-stored-payload"
      ? {
          ...route.page,
          within: {
            page: "page" as const,
            rowGroup: route.page.within.rowGroup,
            column: route.page.within.column,
            parquetPage: route.page.within.parquetPage,
          },
        }
      : route.page;
    return projectIcebergParquetPageIntrospect(capabilities, page);
  },
  projectStreamIntrospect(route: FileRoute, capabilities: FormatCapabilities) {
    if (route.kind !== "icebergTable") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Iceberg Stream Introspect cannot project another format's File Route",
      );
    }
    const page = route.page.page === "file-identity"
      && route.page.physical?.kind === "orcFile"
      && (route.page.physical.page.page === "stream-entries"
        || route.page.physical.page.page === "stream-stored-payload")
      ? {
          ...route.page,
          physical: {
            kind: "orcFile" as const,
            page: {
              page: "stream" as const,
              stripe: route.page.physical.page.stripe,
              stream: route.page.physical.page.stream,
            },
          },
        }
      : route.page;
    return projectIcebergOrcStreamIntrospect(capabilities, page);
  },
  projectBlockDetail(route: FileRoute, capabilities: FormatCapabilities) {
    if (route.kind !== "icebergTable") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Iceberg Block Detail cannot project another format's File Route",
      );
    }
    const page = route.page.page === "file-identity"
      && route.page.physical?.kind === "avroFile"
      && route.page.physical.page.page === "block-stored-payload"
      ? {
          ...route.page,
          physical: {
            kind: "avroFile" as const,
            page: {
              page: "block" as const,
              block: route.page.physical.page.block,
            },
          },
        }
      : route.page;
    return projectIcebergAvroBlockDetail(capabilities, page);
  },
  createSessionIO(runtime: LegacyFormatSessionIORuntime) {
    return createIcebergSessionIO(runtime as IcebergSessionIORuntime);
  },
  bindActions(input: FormatSessionActionBindingInput) {
    if (input.targetKind !== "icebergTable") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Iceberg actions cannot bind another target kind",
      );
    }
    return Object.freeze({
      ...input.sharedActions,
      ...input.parquetLevelActions,
      ...input.icebergLevelActions,
      targetKind: "icebergTable" as const,
    });
  },
  routeLabel(route: FileRoute, t: Translate) {
    if (route.kind !== "icebergTable") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Iceberg route label cannot name another format's File Route",
      );
    }
    const page = route.page;
    if (page.page === "file-identity" && page.within) {
      switch (page.within.page) {
        case "overview": return t("nav.overview");
        case "schema":
        case "schema-field": return t("nav.schema");
        case "row-groups": return t("nav.rowGroups");
        case "row-group": return t("workspace.outlineRowGroup", {
          rowGroup: page.within.rowGroup,
        });
        case "column-chunk": return t("workspace.outlineColumnChunk", {
          column: page.within.column,
        });
        case "page": return t("workspace.outlinePage", {
          ordinal: page.within.parquetPage,
        });
        case "page-stored-payload": return t("pages.byteViewerStoredLayer");
      }
    }
    return icebergRouteTitle(page, t);
  },
  defaultQuery(overview: FileOverview) {
    if (overview.targetKind !== "icebergTable") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Iceberg Query draft cannot use another target's overview",
      );
    }
    return "SELECT\n  *\nFROM data";
  },
  projectLegacySectionRoute(
    session: InspectionSessionState,
    _route: InspectionRoute,
    section: SectionKey,
  ): InspectionRoute {
    if (session.overview.targetKind !== "icebergTable") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Iceberg Section navigation cannot use another target kind",
      );
    }
    const page = section === "snapshot"
      ? "bound-snapshot"
      : section === "schema"
        ? "schema"
        : section === "manifests"
          ? "manifest-occurrences"
          : section === "row-groups" || section === "columns" || section === "stripes"
            ? "file-identities"
            : "overview";
    return { root: "file", file: { kind: "icebergTable", page: { page } } };
  },
  queryCompletionFields(data: InspectorData): readonly string[] {
    if (data.targetKind !== "icebergTable") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Iceberg SQL completion cannot use another target kind",
      );
    }
    return data.currentPage?.kind === "schemaFields"
      ? data.currentPage.items
        .filter((item) => item.kind === "schemaField")
        .map((field) => field.name)
      : [];
  },
  projectQuickLookOutlineIds(
    session: InspectionSessionBinding,
  ): ReadonlyMap<string, string> {
    if (session.data.targetKind !== "icebergTable") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Iceberg Quick Look Outline cannot use another target kind",
      );
    }
    return ICEBERG_QUICK_LOOK_OUTLINE_IDS;
  },
  projectNavigation: projectIcebergNavigation,
  projectOutline: projectIcebergOutline,
  outlineAncestorIds: icebergOutlineAncestorIds,
  outlineLoadIsAvailable: icebergOutlineLoadIsAvailable,
  outlineRouteAllowsExpansion: icebergOutlineRouteAllowsExpansion,
  projectBreadcrumbs: projectIcebergBreadcrumbs,
});
