import type { LegacyFormatFrontendModule } from "./legacySessionIO";
import { createElement } from "react";
import { inspectorApi } from "../../api";
import { dispatchFormatOperation } from "../../api/formatOperation";
import { DeltaFileRouteView } from "../../components/delta/DeltaFileRouteView";
import { deltaRouteTitle } from "../../components/delta/DeltaStructureViews";
import { DELTA_QUICK_LOOK_OUTLINE_IDS, deltaQuickLookSubject } from "../../components/delta/quickLookDelta";
import { evidenceWindowRows } from "../../evidenceWindow";
import type { DeltaTableRoute, FileOverview, FileRoute, InspectionRoute, InspectionSessionBinding, InspectorData, ParquetFileRoute, SectionKey } from "../../types";
import type { InspectionSessionState } from "../../workbench/workspaceState";
import { projectDeltaBreadcrumbs } from "./deltaBreadcrumbs";
import { projectDeltaData } from "./deltaData";
import { projectDeltaNavigation } from "./deltaNavigation";
import { deltaOutlineAncestorIds, deltaOutlineLoadIsAvailable, deltaOutlineRouteAllowsExpansion, projectDeltaOutline } from "./deltaOutline";
import { createDeltaSessionIO } from "./deltaSessionIO";
import { parquetLevelRouteLabel } from "./parquetBreadcrumbs";
import type { FormatFilePresentationInput, FormatPreviewReadInput, FormatSessionActionBindingInput, Translate } from "./types";
import {
  FormatFrontendError,
  freezeRouteProjection,
  notApplicableFormatNativeAction,
  projectFormatNativeAction,
  projectedFunction,
  type DeltaFunctionId,
  type FormatCapabilities,
  type FormatFrontendModule,
  type FormatNativeActionProjection,
} from "./types";

export const DELTA_FUNCTION_IDS = Object.freeze([
  "delta.recognize",
  "delta.open",
  "delta.revision",
  "delta.log",
  "delta.files",
  "delta.change-data",
  "delta.tombstones",
  "delta.provider-inventory",
  "delta.quick-look",
  "delta.query",
  "delta.generate",
  "delta.child.parquet.structure",
  "delta.child.parquet.preview",
  "delta.child.parquet.page-introspect",
] satisfies readonly DeltaFunctionId[]);

function parquetChild(route: ParquetFileRoute): DeltaFunctionId {
  return route.page === "page-stored-payload"
    ? "delta.child.parquet.page-introspect"
    : "delta.child.parquet.structure";
}

/** The one Function that owns each Delta Route. */
export function deltaRouteFunction(route: DeltaTableRoute): DeltaFunctionId {
  switch (route.page) {
    case "overview": return "delta.open";
    case "bound-version":
    case "protocol":
    case "metadata":
    case "capabilities": return "delta.revision";
    case "log-artifacts":
    case "log-artifact":
    case "retained-raw":
    case "action-occurrences":
    case "action-occurrence": return "delta.log";
    case "cdf": return "delta.change-data";
    case "cdf-file": return route.within === null ? "delta.change-data" : parquetChild(route.within);
    case "active-files":
    case "partition-values":
    case "statistics":
    case "deletion-vector": return "delta.files";
    case "active-file": return route.within === null ? "delta.files" : parquetChild(route.within);
    case "tombstones":
    case "tombstone": return "delta.tombstones";
    case "provider-inventory": return "delta.provider-inventory";
  }
}

export function projectDeltaQuickLook(
  capabilities: FormatCapabilities,
  route: DeltaTableRoute,
): FormatNativeActionProjection<"quickLook"> {
  const asked = deltaQuickLookSubject(route);
  if (!asked) return notApplicableFormatNativeAction("deltaTable", "quickLook");
  return projectFormatNativeAction(capabilities, "deltaTable", "quickLook",
    asked.fileReference === undefined ? "delta.quick-look" : "delta.child.parquet.structure");
}

/** Explicit Parquet Page Introspect owned by a Delta member-file route. */
export function projectDeltaParquetPageIntrospect(
  capabilities: FormatCapabilities,
  route: DeltaTableRoute,
): FormatNativeActionProjection<"pageIntrospect"> {
  const within = route.page === "active-file" || route.page === "cdf-file" ? route.within : null;
  if (within?.page !== "page") {
    return notApplicableFormatNativeAction("deltaTable", "pageIntrospect");
  }
  return projectFormatNativeAction(
    capabilities,
    "deltaTable",
    "pageIntrospect",
    "delta.child.parquet.page-introspect",
  );
}

function deltaPage(route: FileRoute): DeltaTableRoute {
  if (route.kind !== "deltaTable") {
    throw new FormatFrontendError("routeTargetMismatch", "Delta module cannot own another format's Route");
  }
  return route.page;
}

export function projectDeltaPreview(capabilities: FormatCapabilities, page: DeltaTableRoute): FormatNativeActionProjection<"preview"> {
  return (page.page === "active-file" || page.page === "cdf-file")
    ? projectFormatNativeAction(capabilities, "deltaTable", "preview", "delta.child.parquet.preview")
    : notApplicableFormatNativeAction("deltaTable", "preview");
}

export const deltaFrontendModule: LegacyFormatFrontendModule = Object.freeze({
  descriptor: Object.freeze({
    targetKind: "deltaTable",
    formatId: "delta",
    functionIds: DELTA_FUNCTION_IDS,
    queryFunctionId: "delta.query",
  }),
  dispatchOperation: dispatchFormatOperation,
  createSessionIO: createDeltaSessionIO,
  projectRoute(
    route: Parameters<FormatFrontendModule["projectRoute"]>[0],
    capabilities: FormatCapabilities,
  ) {
    if (route.kind !== "deltaTable") {
      throw new FormatFrontendError(
        "routeTargetMismatch",
        "Delta frontend cannot project another Session target",
      );
    }
    return freezeRouteProjection(
      "deltaTable",
      projectedFunction(capabilities, deltaRouteFunction(route.page)),
    );
  },
  renderFile(input: FormatFilePresentationInput) {
    const { session } = input;
    if (session.data.targetKind !== "deltaTable" || session.actions.targetKind !== "deltaTable") {
      throw new FormatFrontendError("projectionTargetMismatch", "Delta presentation requires matching data and actions");
    }
    const page = deltaPage(input.route);
    return createElement(DeltaFileRouteView, {
      session, data: session.data, actions: session.actions, route: page,
      tableScroll: input.tableScroll, rememberTableScroll: input.rememberTableScroll,
      onNavigate: input.onNavigate,
      policy: {
        capabilities: input.capabilities,
        preview: projectDeltaPreview(input.capabilities, page),
        quickLook: projectDeltaQuickLook(input.capabilities, page),
        introspect: projectDeltaParquetPageIntrospect(input.capabilities, page),
      },
    });
  },
  projectLegacyData: projectDeltaData,
  projectPreview(route: FileRoute, capabilities: FormatCapabilities) {
    return projectDeltaPreview(capabilities, deltaPage(route));
  },
  readPreview(input: FormatPreviewReadInput) {
    const page = deltaPage(input.route);
    if (!((page.page === "active-file" || page.page === "cdf-file")) || input.scope.kind === "paimon") {
      throw new FormatFrontendError("projectionTargetMismatch", "Delta Preview requires a private Parquet member scope");
    }
    return inspectorApi.previewParquetData(input.sessionId, input.scope, input.offset, input.limit, page.fileReference);
  },
  projectQuickLook(route: FileRoute, capabilities: FormatCapabilities) {
    const page = deltaPage(route);
    const asked = deltaQuickLookSubject(page);
    return Object.freeze({
      action: projectDeltaQuickLook(capabilities, page),
      request: asked ? { subject: asked.subject, detail: "folded" as const } : null,
      ...(asked?.fileReference === undefined ? {} : { fileReference: asked.fileReference }),
    });
  },
  projectPageIntrospect(route: FileRoute, capabilities: FormatCapabilities) {
    const page = deltaPage(route);
    const normalized = (page.page === "active-file" || page.page === "cdf-file") && page.within?.page === "page-stored-payload"
      ? { ...page, within: { ...page.within, page: "page" as const } } : page;
    return projectDeltaParquetPageIntrospect(capabilities, normalized);
  },
  bindActions(input: FormatSessionActionBindingInput) {
    if (input.targetKind !== "deltaTable") {
      throw new FormatFrontendError("projectionTargetMismatch", "Delta actions cannot bind another target");
    }
    return Object.freeze({ ...input.sharedActions, ...input.parquetLevelActions, ...input.deltaLevelActions, targetKind: "deltaTable" as const });
  },
  routeLabel(route: FileRoute, t: Translate) {
    const page = deltaPage(route);
    return (page.page === "active-file" || page.page === "cdf-file") && page.within
      ? parquetLevelRouteLabel(page.within, t) : deltaRouteTitle(page, t);
  },
  defaultQuery(overview: FileOverview) {
    if (overview.targetKind !== "deltaTable") {
      throw new FormatFrontendError("projectionTargetMismatch", "Delta Query draft requires its own overview");
    }
    return "SELECT\n  *\nFROM data";
  },
  projectLegacySectionRoute(session: InspectionSessionState, _route: InspectionRoute, section: SectionKey): InspectionRoute {
    if (session.overview.targetKind !== "deltaTable") {
      throw new FormatFrontendError("projectionTargetMismatch", "Delta Section navigation requires its own Session");
    }
    const page = section === "schema" ? "metadata" : section === "manifests" ? "log-artifacts" : section === "snapshot" ? "bound-version" : "overview";
    return { root: "file", file: { kind: "deltaTable", page: page === "log-artifacts" ? {
      page, request: { parentRef: session.overview.sections.logArtifacts, cursor: null, offset: 0, limit: evidenceWindowRows() },
    } : { page } } };
  },
  queryCompletionFields(data: InspectorData): readonly string[] {
    if (data.targetKind !== "deltaTable") {
      throw new FormatFrontendError("projectionTargetMismatch", "Delta SQL completion requires its own data");
    }
    return [];
  },
  projectQuickLookOutlineIds(session: InspectionSessionBinding) {
    if (session.data.targetKind !== "deltaTable") {
      throw new FormatFrontendError("projectionTargetMismatch", "Delta Quick Look Outline requires its own data");
    }
    return DELTA_QUICK_LOOK_OUTLINE_IDS;
  },
  projectNavigation: projectDeltaNavigation,
  projectOutline: projectDeltaOutline,
  outlineAncestorIds: deltaOutlineAncestorIds,
  outlineLoadIsAvailable: deltaOutlineLoadIsAvailable,
  outlineRouteAllowsExpansion: deltaOutlineRouteAllowsExpansion,
  projectBreadcrumbs: projectDeltaBreadcrumbs,
});
