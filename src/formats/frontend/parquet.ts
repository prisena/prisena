import { createElement } from "react";
import type { ParquetFileRoute } from "../../types";
import { dispatchFormatOperation } from "../../api/formatOperation";
import { ParquetFileRouteView } from "../../components/parquet/ParquetFileRouteView";
import { parquetQuickLookSubject } from "../../components/parquet/quickLookParquet";
import {
  FormatFrontendError,
  freezeRouteProjection,
  notApplicableFormatNativeAction,
  projectFormatNativeAction,
  projectedFunction,
  type FormatCapabilities,
  type FormatFrontendModule,
  type FormatFilePresentationInput,
  type FormatNativeActionProjection,
  type ParquetFunctionId,
} from "./types";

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

/** Explicit Page Introspect for a standalone Parquet Session. */
export function projectParquetPageIntrospect(
  capabilities: FormatCapabilities,
  route: ParquetFileRoute,
): FormatNativeActionProjection<"pageIntrospect"> {
  if (route.page !== "page") {
    return notApplicableFormatNativeAction("parquetFile", "pageIntrospect");
  }
  return projectFormatNativeAction(
    capabilities,
    "parquetFile",
    "pageIntrospect",
    "parquet.page-introspect",
  );
}

/** Every standalone Parquet structural Route retains a bounded Preview scope. */
export function projectParquetPreview(
  capabilities: FormatCapabilities,
  _route: ParquetFileRoute,
): FormatNativeActionProjection<"preview"> {
  return projectFormatNativeAction(
    capabilities,
    "parquetFile",
    "preview",
    "parquet.preview",
  );
}

/** Use the existing format-native subject mapper as the applicability owner. */
export function projectParquetQuickLook(
  capabilities: FormatCapabilities,
  route: ParquetFileRoute,
): FormatNativeActionProjection<"quickLook"> {
  if (parquetQuickLookSubject(route) === null) {
    return notApplicableFormatNativeAction("parquetFile", "quickLook");
  }
  return projectFormatNativeAction(
    capabilities,
    "parquetFile",
    "quickLook",
    "parquet.quick-look",
  );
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
});
