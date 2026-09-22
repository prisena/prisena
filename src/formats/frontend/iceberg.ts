import { createElement } from "react";
import type {
  AvroFileRoute,
  IcebergInspectorActions,
  IcebergInspectorData,
  IcebergTableRoute,
  InspectionSessionBinding,
  OrcFileRoute,
  ParquetFileRoute,
  ParquetLevels,
} from "../../types";
import { dispatchFormatOperation } from "../../api/formatOperation";
import { IcebergFileRouteView } from "../../components/iceberg/IcebergFileRouteView";
import {
  addressedFileReference,
  addressedParquetSubjectKey,
} from "../../workbench/inspectionRoute";
import { projectIcebergNavigation } from "./icebergNavigation";
import { projectIcebergBreadcrumbs } from "./icebergBreadcrumbs";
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
  type FormatSessionDataProjectionInput,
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

export const icebergFrontendModule: FormatFrontendModule = Object.freeze({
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
    });
  },
  projectData(input: FormatSessionDataProjectionInput): IcebergInspectorData {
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
  projectNavigation: projectIcebergNavigation,
  projectOutline: projectIcebergOutline,
  outlineAncestorIds: icebergOutlineAncestorIds,
  outlineLoadIsAvailable: icebergOutlineLoadIsAvailable,
  outlineRouteAllowsExpansion: icebergOutlineRouteAllowsExpansion,
  projectBreadcrumbs: projectIcebergBreadcrumbs,
});
