import { createElement } from "react";
import { inspectionRouteKey } from "../../workbench/inspectionRoute";
import type { FileOverview, FileRoute, InspectionRoute, ParquetInspectorData } from "../../types";
import {
  FormatFrontendError,
  freezeRouteProjection,
  projectedFunction,
  type FormatFrontendModule,
} from "./types";

/** Non-shipping Open-only plugin; it models only the accepted minimum Open. */
export const PARQUET_BASIC_PROVIDER_ID = "prisena.plugin.parquet-basic.v1";
export const PARQUET_BASIC_PRIVATE_KEY = "open-proof";

const overviewRoute: InspectionRoute = {
  root: "file", file: { kind: "parquetFile", page: { page: "overview" } },
};
const openProofRoute: InspectionRoute = {
  root: "file", file: { kind: "parquetFile", page: {
    page: "plugin", providerId: PARQUET_BASIC_PROVIDER_ID, key: PARQUET_BASIC_PRIVATE_KEY,
  } },
};

function basicFileRoute(route: FileRoute): "overview" | "openProof" {
  if (route.kind !== "parquetFile") {
    throw new FormatFrontendError("routeTargetMismatch", "Open-only plugin cannot render another target");
  }
  if (route.page.page === "overview") return "overview";
  if (route.page.page === "plugin"
    && route.page.providerId === PARQUET_BASIC_PROVIDER_ID
    && route.page.key === PARQUET_BASIC_PRIVATE_KEY) return "openProof";
  throw new FormatFrontendError("routeTargetMismatch", "Open-only plugin cannot own this File Route");
}

/**
 * The Open-only File model. It shares no module, state or renderer with the
 * default Parquet plugin: Open publishes a source identity and Revision, and
 * there is no structure, Preview or Query to project.
 */
export const parquetBasicFrontendModule = Object.freeze({
  descriptor: Object.freeze({ targetKind: "parquetFile" as const, formatId: "parquet" as const,
    functionIds: ["parquet.recognize", "parquet.open"] as const }),
  sessionState: Object.freeze({ create: (overview: FileOverview) => Object.freeze({
    sourceRevision: overview.sourceRevision,
    basicModel: "parquet-basic-session-v1" as const,
  }) }),
  fileState: Object.freeze({ create: () => Object.freeze({
    basicModel: "parquet-basic-file-v1" as const,
  }) }),
  acceptPrivateFileRoute: (key: string) => key === PARQUET_BASIC_PRIVATE_KEY,
  projectRoute(route, capabilities) {
    basicFileRoute(route);
    return freezeRouteProjection("parquetFile", projectedFunction(capabilities, "parquet.open"));
  },
  renderFile(input) {
    if (basicFileRoute(input.route) === "overview") {
      return createElement("section", { className: "parquet-basic-private-file" },
        createElement("h1", null, input.session.tab.sourceName),
        createElement("p", null, input.session.tab.sourceRevision),
        createElement("p", null, input.session.tab.sourcePath),
        createElement("button", { type: "button", onClick: () => input.onNavigate(openProofRoute) },
          "Open proof"),
      );
    }
    return createElement("section", { className: "parquet-basic-private-file" },
      createElement("h1", null, "Parquet Open"),
      createElement("p", null, input.session.tab.sourceName),
      createElement("p", null, input.session.tab.sourceRevision),
    );
  },
  projectData(input): ParquetInspectorData {
    if (input.overview.targetKind !== "parquetFile" || input.overview.openEvidence !== "minimum") {
      throw new FormatFrontendError("projectionTargetMismatch",
        "Open-only plugin requires its minimum Open result");
    }
    return {
      targetKind: "parquetFile", overview: null, quickLook: {},
      rowGroups: [], rowGroupOffset: 0, rowGroupLimit: 0, rowGroupTotal: 0,
      columnPaths: {}, columnChunks: {}, pages: {}, preview: null,
      pageDetail: null, query: null,
    };
  },
  projectPreview(route) {
    basicFileRoute(route);
    return { kind: "notProvided" as const, targetKind: "parquetFile" as const,
      action: "preview" as const };
  },
  createScopedSessionIO: () => ({
    async ensureRouteData() {}, async initializeSession() {},
  }),
  bindActions(input) {
    if (input.targetKind !== "parquetFile") {
      throw new FormatFrontendError("projectionTargetMismatch", "Open-only actions require Parquet");
    }
    return Object.freeze({ ...input.sharedActions, ...input.parquetLevelActions,
      targetKind: "parquetFile" as const, pickFile: input.openTarget });
  },
  routeLabel(route) {
    return basicFileRoute(route) === "overview" ? "Open-only source" : "Open proof";
  },
  projectSectionRoute() {
    return overviewRoute;
  },
  projectNavigation(session, labels) {
    return { id: "basic-file", label: session.tab.sourceName, route: overviewRoute,
      children: [
        { id: "basic-open-proof", label: labels.fileOverview, route: openProofRoute, children: [] },
      ] };
  },
  projectOutline(session, labels) {
    const routes = [
      { id: "basic-file", label: labels.fileOverview, route: overviewRoute },
      { id: "basic-open-proof", label: "Open proof", route: openProofRoute },
    ];
    return routes.map(({ id, label, route }) => ({ id, label, route, depth: 0,
      current: inspectionRouteKey(session.route) === inspectionRouteKey(route),
      expandable: false, expanded: false }));
  },
  outlineAncestorIds: () => [],
  outlineLoadIsAvailable: () => false,
  outlineRouteAllowsExpansion: () => false,
  projectBreadcrumbs(session, items) {
    return session.route.root === "file"
      && session.route.file.kind === "parquetFile"
      && session.route.file.page.page === "plugin"
      ? [...items, { key: "basic-open-proof", label: "Open proof", tone: "file" as const }]
      : [...items];
  },
} satisfies FormatFrontendModule);
