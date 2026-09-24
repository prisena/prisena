import type { LegacyFormatFrontendModule, LegacyFormatSessionDataProjectionInput } from "./legacySessionIO";
import { createElement } from "react";
import type {
  CsvFileRoute,
  CsvInspectorData,
  FileOverview,
  FileRoute,
  InspectionRoute,
  InspectionSessionBinding,
  InspectorData,
  SectionKey,
} from "../../types";
import { inspectorApi } from "../../api";
import { dispatchFormatOperation } from "../../api/formatOperation";
import { CsvFileRouteView } from "../../components/csv/CsvFileRouteView";
import { csvQuickLookSubject } from "../../components/csv/quickLookCsv";
import { defaultQueryForColumns } from "../../queryDraftBase";
import { csvRoute } from "../../workbench/inspectionRoute";
import type { InspectionSessionState } from "../../workbench/workspaceState";
import { projectCsvNavigation } from "./csvNavigation";
import { projectCsvBreadcrumbs } from "./csvBreadcrumbs";
import {
  csvOutlineAncestorIds,
  csvOutlineLoadIsAvailable,
  csvOutlineRouteAllowsExpansion,
  projectCsvOutline,
} from "./csvOutline";
import { createCsvSessionIO } from "./csvSessionIO";
import {
  FormatFrontendError,
  freezeRouteProjection,
  projectFormatNativeAction,
  projectedFunction,
  type CsvFunctionId,
  type FormatCapabilities,
  type FormatFilePresentationInput,
  type FormatFrontendModule,
  type FormatNativeActionProjection,
  type FormatPreviewReadInput,
  type FormatSessionActionBindingInput,
  type Translate,
} from "./types";

export const CSV_FUNCTION_IDS = Object.freeze([
  "csv.recognize",
  "csv.open",
  "csv.contract",
  "csv.quick-look",
  "csv.preview",
  "csv.query",
  "csv.generate",
] satisfies readonly CsvFunctionId[]);

const NO_CSV_QUICK_LOOK_OUTLINE_IDS: ReadonlyMap<string, string> = new Map();

/** The one Function that owns each CSV Route. */
export function csvRouteFunction(route: CsvFileRoute): CsvFunctionId {
  switch (route.page) {
    case "overview": return "csv.open";
    case "contract": return "csv.contract";
  }
}

export function projectCsvPreview(
  capabilities: FormatCapabilities,
  _route: CsvFileRoute,
): FormatNativeActionProjection<"preview"> {
  return projectFormatNativeAction(capabilities, "csvFile", "preview", "csv.preview");
}

export function projectCsvQuickLook(
  capabilities: FormatCapabilities,
  _route: CsvFileRoute,
): FormatNativeActionProjection<"quickLook"> {
  return projectFormatNativeAction(capabilities, "csvFile", "quickLook", "csv.quick-look");
}

export const csvFrontendModule: LegacyFormatFrontendModule = Object.freeze({
  descriptor: Object.freeze({
    targetKind: "csvFile",
    formatId: "csv",
    functionIds: CSV_FUNCTION_IDS,
    queryFunctionId: "csv.query",
  }),
  dispatchOperation: dispatchFormatOperation,
  projectRoute(
    route: Parameters<FormatFrontendModule["projectRoute"]>[0],
    capabilities: FormatCapabilities,
  ) {
    if (route.kind !== "csvFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "CSV frontend cannot project another format's File Route",
      );
    }
    return freezeRouteProjection(
      "csvFile",
      projectedFunction(capabilities, csvRouteFunction(route.page)),
    );
  },
  renderFile(input: FormatFilePresentationInput) {
    if (
      input.route.kind !== "csvFile"
      || input.session.data.targetKind !== "csvFile"
      || input.session.actions.targetKind !== "csvFile"
    ) {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "CSV presentation cannot render another format's File Route",
      );
    }
    return createElement(CsvFileRouteView, {
      ui: input.session.ui,
      data: input.session.data,
      actions: input.session.actions,
      page: input.route.page,
      formatCapabilities: input.capabilities,
      projectPreview: projectCsvPreview,
      projectQuickLook: projectCsvQuickLook,
    });
  },
  projectLegacyData(input: LegacyFormatSessionDataProjectionInput): CsvInspectorData {
    if (input.overview.targetKind !== "csvFile") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "CSV data projection cannot own another target kind",
      );
    }
    return {
      targetKind: "csvFile",
      overview: input.overview,
      quickLook: input.quickLook,
      preview: input.preview,
      pageDetail: null,
      query: input.query,
    };
  },
  projectPreview(route: FileRoute, capabilities: FormatCapabilities) {
    if (route.kind !== "csvFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "CSV Preview cannot project another format's File Route",
      );
    }
    return projectCsvPreview(capabilities, route.page);
  },
  readPreview(input: FormatPreviewReadInput) {
    if (input.route.kind !== "csvFile" || input.scope.kind !== "file") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "CSV Preview can read only its standalone file scope",
      );
    }
    return inspectorApi.previewCsvData(input.sessionId, input.offset, input.limit);
  },
  projectQuickLook(route: FileRoute, capabilities: FormatCapabilities) {
    if (route.kind !== "csvFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "CSV Quick Look cannot project another format's File Route",
      );
    }
    return Object.freeze({
      action: projectCsvQuickLook(capabilities, route.page),
      request: Object.freeze({
        subject: csvQuickLookSubject(route.page),
        detail: "folded" as const,
      }),
    });
  },
  createSessionIO: createCsvSessionIO,
  bindActions(input: FormatSessionActionBindingInput) {
    if (input.targetKind !== "csvFile") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "CSV actions cannot bind another target kind",
      );
    }
    return Object.freeze({
      ...input.sharedActions,
      targetKind: "csvFile" as const,
    });
  },
  routeLabel(route: FileRoute, t: Translate) {
    if (route.kind !== "csvFile") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "CSV route label cannot name another format's File Route",
      );
    }
    return route.page.page === "overview" ? t("nav.overview") : t("csv.readContract");
  },
  defaultQuery(overview: FileOverview) {
    if (overview.targetKind !== "csvFile") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "CSV Query draft cannot use another target's overview",
      );
    }
    return defaultQueryForColumns(overview.fields);
  },
  projectLegacySectionRoute(
    session: InspectionSessionState,
    _route: InspectionRoute,
    section: SectionKey,
  ): InspectionRoute {
    if (session.overview.targetKind !== "csvFile") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "CSV Section navigation cannot use another target kind",
      );
    }
    return {
      root: "file",
      file: csvRoute({ page: section === "overview" ? "overview" : "contract" }),
    };
  },
  queryCompletionFields(data: InspectorData): readonly string[] {
    if (data.targetKind !== "csvFile") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "CSV SQL completion cannot use another target kind",
      );
    }
    return data.overview?.fields ?? [];
  },
  projectQuickLookOutlineIds(
    session: InspectionSessionBinding,
  ): ReadonlyMap<string, string> {
    if (session.data.targetKind !== "csvFile") {
      throw new FormatFrontendError(
        "projectionTargetMismatch",
        "CSV Quick Look Outline cannot use another target kind",
      );
    }
    return NO_CSV_QUICK_LOOK_OUTLINE_IDS;
  },
  projectNavigation: projectCsvNavigation,
  projectOutline: projectCsvOutline,
  outlineAncestorIds: csvOutlineAncestorIds,
  outlineLoadIsAvailable: csvOutlineLoadIsAvailable,
  outlineRouteAllowsExpansion: csvOutlineRouteAllowsExpansion,
  projectBreadcrumbs: projectCsvBreadcrumbs,
});
