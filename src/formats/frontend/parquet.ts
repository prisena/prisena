import { createElement } from "react";
import type { FileRoute, ParquetFileRoute, ParquetInspectorData } from "../../types";
import { inspectorApi } from "../../api";
import { dispatchFormatOperation } from "../../api/formatOperation";
import { ParquetFileRouteView } from "../../components/parquet/ParquetFileRouteView";
import { projectParquetNavigation } from "./parquetNavigation";
import { projectParquetBreadcrumbs } from "./parquetBreadcrumbs";
import { parquetQuickLookSubject } from "../../components/parquet/quickLookParquet";
import {
  projectParquetPageIntrospect,
  projectParquetPreview,
  projectParquetQuickLook,
} from "./parquetActions";
import { createParquetSessionIO } from "./parquetSessionIO";
import {
  FormatFrontendError,
  freezeRouteProjection,
  projectedFunction,
  type FormatCapabilities,
  type FormatFrontendModule,
  type FormatFilePresentationInput,
  type FormatPreviewReadInput,
  type FormatSessionDataProjectionInput,
  type ParquetFunctionId,
} from "./types";

export {
  projectParquetPageIntrospect,
  projectParquetPreview,
  projectParquetQuickLook,
} from "./parquetActions";

export const PARQUET_FUNCTION_IDS = Object.freeze([
  "parquet.recognize",
  "parquet.open",
  "parquet.schema",
  "parquet.row-groups",
  "parquet.column-chunks",
  "parquet.pages",
  "parquet.quick-look",
  "parquet.preview",
  "parquet.page-introspect",
  "parquet.query",
  "parquet.generate",
] satisfies readonly ParquetFunctionId[]);

function requiredFunction(route: ParquetFileRoute): ParquetFunctionId {
  switch (route.page) {
    case "overview": return "parquet.open";
    case "schema":
    case "schema-field": return "parquet.schema";
    case "row-groups":
    case "row-group": return "parquet.row-groups";
    case "column-chunk": return "parquet.column-chunks";
    case "page": return "parquet.pages";
    case "page-stored-payload": return "parquet.page-introspect";
  }
}

export const parquetFrontendModule: FormatFrontendModule = Object.freeze({
  descriptor: Object.freeze({
    targetKind: "parquetFile",
    formatId: "parquet",
    functionIds: PARQUET_FUNCTION_IDS,
    queryFunctionId: "parquet.query",
  }),
  dispatchOperation: dispatchFormatOperation,
  projectRoute(
    route: Parameters<FormatFrontendModule["projectRoute"]>[0],
    capabilities: FormatCapabilities,
  ) {
    if (route.kind !== "parquetFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Parquet frontend cannot project another format's File Route",
      );
    }
    return freezeRouteProjection(
      "parquetFile",
      projectedFunction(capabilities, requiredFunction(route.page)),
    );
  },
  renderFile(input: FormatFilePresentationInput) {
    if (
      input.route.kind !== "parquetFile"
      || input.session.data.targetKind !== "parquetFile"
      || input.session.actions.targetKind !== "parquetFile"
    ) {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Parquet presentation cannot render another format's File Route",
      );
    }
    return createElement(ParquetFileRouteView, {
      tabId: input.session.tab.tabId,
      ui: input.session.ui,
      data: input.session.data,
      actions: input.session.actions,
      page: input.route.page,
      route: { root: "file", file: input.route },
      formatCapabilities: input.capabilities,
      tableScroll: input.tableScroll,
      rememberTableScroll: input.rememberTableScroll,
      onNavigate: input.onNavigate,
      projectPreview: projectParquetPreview,
      projectQuickLook: projectParquetQuickLook,
      projectPageIntrospect: projectParquetPageIntrospect,
    });
  },
  projectData(input: FormatSessionDataProjectionInput): ParquetInspectorData {
    if (input.overview.targetKind !== "parquetFile") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Parquet data projection cannot own another target kind",
      );
    }
    return {
      targetKind: "parquetFile",
      overview: input.overview,
      quickLook: input.quickLook,
      rowGroups: input.metadata.rowGroups,
      rowGroupOffset: input.metadata.rowGroupOffset,
      rowGroupLimit: input.metadata.rowGroupLimit,
      rowGroupTotal: input.metadata.rowGroupTotal,
      columnPaths: input.metadata.columnPaths,
      columnChunks: input.metadata.columnChunks,
      pages: input.metadata.pages,
      preview: input.preview,
      pageDetail: input.pageDetail,
      query: input.query,
    };
  },
  projectPreview(route: FileRoute, capabilities: FormatCapabilities) {
    if (route.kind !== "parquetFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Parquet Preview cannot project another format's File Route",
      );
    }
    return projectParquetPreview(capabilities, route.page);
  },
  readPreview(input: FormatPreviewReadInput) {
    if (input.route.kind !== "parquetFile" || input.scope.kind === "paimon") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "Parquet Preview cannot read another format's scope",
      );
    }
    return inspectorApi.previewParquetData(
      input.sessionId,
      input.scope,
      input.offset,
      input.limit,
    );
  },
  projectQuickLook(route: FileRoute, capabilities: FormatCapabilities) {
    if (route.kind !== "parquetFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Parquet Quick Look cannot project another format's File Route",
      );
    }
    const subject = parquetQuickLookSubject(route.page);
    return Object.freeze({
      action: projectParquetQuickLook(capabilities, route.page),
      request: subject === null
        ? null
        : Object.freeze({ subject, detail: "folded" as const }),
    });
  },
  createSessionIO: createParquetSessionIO,
  projectNavigation: projectParquetNavigation,
  projectBreadcrumbs: projectParquetBreadcrumbs,
});
