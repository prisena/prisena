import type { LegacyFormatFrontendModule } from "./legacySessionIO";
import { createElement } from "react";
import { inspectorApi } from "../../api";
import { dispatchFormatOperation } from "../../api/formatOperation";
import { HudiFileRouteView } from "../../components/hudi/HudiFileRouteView";
import { hudiRouteTitle } from "../../components/hudi/HudiStructureViews";
import { HUDI_QUICK_LOOK_OUTLINE_IDS, hudiQuickLookSubject } from "../../components/hudi/quickLookHudi";
import { evidenceWindowRows } from "../../evidenceWindow";
import type { FileOverview, FileRoute, HudiTableRoute, InspectionRoute, InspectionSessionBinding, InspectorData, ParquetFileRoute, SectionKey } from "../../types";
import type { InspectionSessionState } from "../../workbench/workspaceState";
import { projectHudiBreadcrumbs } from "./hudiBreadcrumbs";
import { projectHudiData } from "./hudiData";
import { projectHudiNavigation } from "./hudiNavigation";
import { hudiOutlineAncestorIds, hudiOutlineLoadIsAvailable, hudiOutlineRouteAllowsExpansion, projectHudiOutline } from "./hudiOutline";
import { createHudiSessionIO } from "./hudiSessionIO";
import { parquetLevelRouteLabel } from "./parquetBreadcrumbs";
import type { FormatFilePresentationInput, FormatPreviewReadInput, FormatSessionActionBindingInput, Translate } from "./types";
import {
  FormatFrontendError,
  freezeRouteProjection,
  notApplicableFormatNativeAction,
  projectFormatNativeAction,
  projectedFunction,
  type FormatCapabilities,
  type FormatFrontendModule,
  type FormatNativeActionProjection,
  type HudiFunctionId,
} from "./types";

export const HUDI_FUNCTION_IDS = Object.freeze([
  "hudi.recognize",
  "hudi.open",
  "hudi.instant",
  "hudi.timeline",
  "hudi.layout",
  "hudi.artifacts",
  "hudi.raw-values",
  "hudi.provider-inventory",
  "hudi.quick-look",
  "hudi.query",
  "hudi.child.parquet.structure",
  "hudi.child.parquet.preview",
  "hudi.child.parquet.page-introspect",
] satisfies readonly HudiFunctionId[]);

function parquetChild(route: ParquetFileRoute): HudiFunctionId {
  return route.page === "page-stored-payload"
    ? "hudi.child.parquet.page-introspect"
    : "hudi.child.parquet.structure";
}

/** The one Function that owns each Hudi Route. */
export function hudiRouteFunction(route: HudiTableRoute): HudiFunctionId {
  switch (route.page) {
    case "overview": return "hudi.open";
    case "bound-instant":
    case "table-contract":
    case "operations":
    case "capabilities":
    case "resource-account": return "hudi.instant";
    case "provider-inventory": return "hudi.provider-inventory";
    case "timeline":
    case "instant-metadata": return "hudi.timeline";
    case "partitions":
    case "file-groups":
    case "file-slices": return "hudi.layout";
    case "artifacts":
    case "artifact":
    case "log-blocks":
    case "active-base-files": return "hudi.artifacts";
    case "active-base-file": return route.within === null ? "hudi.artifacts" : parquetChild(route.within);
    case "raw-values":
    case "raw-value": return "hudi.raw-values";
  }
}

export function projectHudiQuickLook(
  capabilities: FormatCapabilities,
  route: HudiTableRoute,
): FormatNativeActionProjection<"quickLook"> {
  const asked = hudiQuickLookSubject(route);
  if (!asked) return notApplicableFormatNativeAction("hudiTable", "quickLook");
  return projectFormatNativeAction(capabilities, "hudiTable", "quickLook",
    asked.fileReference === undefined ? "hudi.quick-look" : "hudi.child.parquet.structure");
}

/** Explicit Parquet Page Introspect owned by a Hudi base-file route. */
export function projectHudiParquetPageIntrospect(
  capabilities: FormatCapabilities,
  route: HudiTableRoute,
): FormatNativeActionProjection<"pageIntrospect"> {
  if (route.page !== "active-base-file" || route.within?.page !== "page") {
    return notApplicableFormatNativeAction("hudiTable", "pageIntrospect");
  }
  return projectFormatNativeAction(
    capabilities,
    "hudiTable",
    "pageIntrospect",
    "hudi.child.parquet.page-introspect",
  );
}

function hudiPage(route: FileRoute): HudiTableRoute {
  if (route.kind !== "hudiTable") {
    throw new FormatFrontendError("routeTargetMismatch", "Hudi module cannot own another format's Route");
  }
  return route.page;
}

export function projectHudiPreview(capabilities: FormatCapabilities, page: HudiTableRoute): FormatNativeActionProjection<"preview"> {
  return page.page === "active-base-file"
    ? projectFormatNativeAction(capabilities, "hudiTable", "preview", "hudi.child.parquet.preview")
    : notApplicableFormatNativeAction("hudiTable", "preview");
}

export const hudiFrontendModule: LegacyFormatFrontendModule = Object.freeze({
  descriptor: Object.freeze({
    targetKind: "hudiTable",
    formatId: "hudi",
    functionIds: HUDI_FUNCTION_IDS,
    queryFunctionId: "hudi.query",
  }),
  dispatchOperation: dispatchFormatOperation,
  createSessionIO: createHudiSessionIO,
  projectRoute(
    route: Parameters<FormatFrontendModule["projectRoute"]>[0],
    capabilities: FormatCapabilities,
  ) {
    if (route.kind !== "hudiTable") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Hudi frontend cannot project another Session target",
      );
    }
    return freezeRouteProjection(
      "hudiTable",
      projectedFunction(capabilities, hudiRouteFunction(route.page)),
    );
  },
  renderFile(input: FormatFilePresentationInput) {
    const { session } = input;
    if (session.data.targetKind !== "hudiTable" || session.actions.targetKind !== "hudiTable") {
      throw new FormatFrontendError("projectionTargetMismatch", "Hudi presentation requires matching data and actions");
    }
    const page = hudiPage(input.route);
    return createElement(HudiFileRouteView, {
      session, data: session.data, actions: session.actions, route: page,
      tableScroll: input.tableScroll, rememberTableScroll: input.rememberTableScroll,
      onNavigate: input.onNavigate,
      policy: {
        capabilities: input.capabilities,
        preview: projectHudiPreview(input.capabilities, page),
        quickLook: projectHudiQuickLook(input.capabilities, page),
        introspect: projectHudiParquetPageIntrospect(input.capabilities, page),
      },
    });
  },
  projectLegacyData: projectHudiData,
  projectPreview(route: FileRoute, capabilities: FormatCapabilities) {
    return projectHudiPreview(capabilities, hudiPage(route));
  },
  readPreview(input: FormatPreviewReadInput) {
    const page = hudiPage(input.route);
    if (!(page.page === "active-base-file") || input.scope.kind === "paimon") {
      throw new FormatFrontendError("projectionTargetMismatch", "Hudi Preview requires a private Parquet member scope");
    }
    return inspectorApi.previewParquetData(input.sessionId, input.scope, input.offset, input.limit, page.fileRef);
  },
  projectQuickLook(route: FileRoute, capabilities: FormatCapabilities) {
    const page = hudiPage(route);
    const asked = hudiQuickLookSubject(page);
    return Object.freeze({
      action: projectHudiQuickLook(capabilities, page),
      request: asked ? { subject: asked.subject, detail: "folded" as const } : null,
      ...(asked?.fileReference === undefined ? {} : { fileReference: asked.fileReference }),
    });
  },
  projectPageIntrospect(route: FileRoute, capabilities: FormatCapabilities) {
    const page = hudiPage(route);
    const normalized = page.page === "active-base-file" && page.within?.page === "page-stored-payload"
      ? { ...page, within: { ...page.within, page: "page" as const } } : page;
    return projectHudiParquetPageIntrospect(capabilities, normalized);
  },
  bindActions(input: FormatSessionActionBindingInput) {
    if (input.targetKind !== "hudiTable") {
      throw new FormatFrontendError("projectionTargetMismatch", "Hudi actions cannot bind another target");
    }
    return Object.freeze({ ...input.sharedActions, ...input.parquetLevelActions, ...input.hudiLevelActions, targetKind: "hudiTable" as const });
  },
  routeLabel(route: FileRoute, t: Translate) {
    const page = hudiPage(route);
    return page.page === "active-base-file" && page.within
      ? parquetLevelRouteLabel(page.within, t) : hudiRouteTitle(page, t);
  },
  defaultQuery(overview: FileOverview) {
    if (overview.targetKind !== "hudiTable") {
      throw new FormatFrontendError("projectionTargetMismatch", "Hudi Query draft requires its own overview");
    }
    return "SELECT\n  *\nFROM data";
  },
  projectLegacySectionRoute(session: InspectionSessionState, _route: InspectionRoute, section: SectionKey): InspectionRoute {
    if (session.overview.targetKind !== "hudiTable") {
      throw new FormatFrontendError("projectionTargetMismatch", "Hudi Section navigation requires its own Session");
    }
    const page = section === "schema" ? "table-contract" : section === "snapshot" ? "bound-instant" : section === "manifests" ? "timeline" : "overview";
    return { root: "file", file: { kind: "hudiTable", page: page === "timeline" ? {
      page, request: { kind: "timelineOccurrences", parentRef: null, offset: 0, limit: evidenceWindowRows() },
    } : { page } } };
  },
  queryCompletionFields(data: InspectorData): readonly string[] {
    if (data.targetKind !== "hudiTable") {
      throw new FormatFrontendError("projectionTargetMismatch", "Hudi SQL completion requires its own data");
    }
    return [];
  },
  projectQuickLookOutlineIds(session: InspectionSessionBinding) {
    if (session.data.targetKind !== "hudiTable") {
      throw new FormatFrontendError("projectionTargetMismatch", "Hudi Quick Look Outline requires its own data");
    }
    return HUDI_QUICK_LOOK_OUTLINE_IDS;
  },
  projectNavigation: projectHudiNavigation,
  projectOutline: projectHudiOutline,
  outlineAncestorIds: hudiOutlineAncestorIds,
  outlineLoadIsAvailable: hudiOutlineLoadIsAvailable,
  outlineRouteAllowsExpansion: hudiOutlineRouteAllowsExpansion,
  projectBreadcrumbs: projectHudiBreadcrumbs,
});
