import { inspectionRouteKey } from "../../workbench/inspectionRoute";
import type { FileOverview, FileRoute, InspectionRoute, ParquetInspectorData } from "../../types";
import {
  FormatFrontendError,
  freezeRouteProjection,
  projectedFunction,
  type FormatFrontendModule,
} from "./types";

export const PARQUET_VERIFIER_PROVIDER_ID = "prisena.plugin.parquet-verifier.v1";
export const PARQUET_VERIFIER_FILE_KEY = "verification";

const overviewRoute: InspectionRoute = {
  root: "file", file: { kind: "parquetFile", page: { page: "overview" } },
};
const verificationRoute: InspectionRoute = {
  root: "file", file: { kind: "parquetFile", page: {
    page: "plugin", providerId: PARQUET_VERIFIER_PROVIDER_ID,
    key: PARQUET_VERIFIER_FILE_KEY,
  } },
};

function verifierFileRoute(route: FileRoute): "overview" | "verification" {
  if (route.kind !== "parquetFile") {
    throw new FormatFrontendError("routeTargetMismatch", "Verifier cannot own another format");
  }
  if (route.page.page === "overview") return "overview";
  if (route.page.page === "plugin"
    && route.page.providerId === PARQUET_VERIFIER_PROVIDER_ID
    && route.page.key === PARQUET_VERIFIER_FILE_KEY) return "verification";
  throw new FormatFrontendError("routeTargetMismatch", "Verifier did not admit this File page");
}

/** A small, independent File model; no default Parquet module or private state is reused. */
export const parquetVerifierFrontendModule = Object.freeze({
  descriptor: Object.freeze({ targetKind: "parquetFile" as const, formatId: "parquet" as const,
    functionIds: ["parquet.recognize", "parquet.open", "parquet.query", "parquet.generate"] as const,
    queryFunctionId: "parquet.query" as const }),
  sessionState: Object.freeze({ create: (overview: FileOverview) => Object.freeze({
    sourceRevision: overview.sourceRevision,
    verifierModel: "parquet-verifier-session-v1" as const,
  }) }),
  fileState: Object.freeze({ create: () => Object.freeze({
    verifierModel: "parquet-verifier-file-v1" as const,
  }) }),
  acceptPrivateFileRoute: (key) => key === PARQUET_VERIFIER_FILE_KEY,
  projectRoute(route, capabilities) {
    verifierFileRoute(route);
    return freezeRouteProjection("parquetFile", projectedFunction(capabilities, "parquet.open"));
  },
  renderFile({ session, route, onNavigate }) {
    const page = verifierFileRoute(route);
    return (
      <section className="parquet-verifier-file" aria-label="Parquet verifier">
        <h1>{page === "overview" ? "Verified Parquet source" : "Open verification"}</h1>
        <p>{session.tab.sourceName}</p>
        <p>{session.tab.sourceRevision}</p>
        <button type="button" onClick={() => onNavigate(page === "overview"
          ? verificationRoute : overviewRoute)}>
          {page === "overview" ? "Open verification" : "Overview"}
        </button>
        <button type="button" onClick={() => onNavigate({ root: "query" })}>Query</button>
      </section>
    );
  },
  projectData(input): ParquetInspectorData {
    if (input.overview.targetKind !== "parquetFile"
      || input.overview.openEvidence !== "minimum") {
      throw new FormatFrontendError("projectionTargetMismatch", "Verifier requires its minimum Open result");
    }
    return {
      targetKind: "parquetFile", overview: null, quickLook: {},
      rowGroups: [], rowGroupOffset: 0, rowGroupLimit: 0, rowGroupTotal: 0,
      columnPaths: {}, columnChunks: {}, pages: {}, preview: null,
      pageDetail: null, query: null,
    };
  },
  projectPreview(route) {
    verifierFileRoute(route);
    return { kind: "notProvided" as const, targetKind: "parquetFile" as const,
      action: "preview" as const };
  },
  createScopedSessionIO: () => ({
    async ensureRouteData() {}, async initializeSession() {},
  }),
  bindActions(input) {
    if (input.targetKind !== "parquetFile") {
      throw new FormatFrontendError("projectionTargetMismatch", "Verifier actions require Parquet");
    }
    return Object.freeze({ ...input.sharedActions, ...input.parquetLevelActions,
      targetKind: "parquetFile" as const, pickFile: input.openTarget });
  },
  routeLabel(route) {
    return verifierFileRoute(route) === "overview" ? "Verified source" : "Open verification";
  },
  defaultQuery: () => "SELECT COUNT(*) AS total FROM data",
  queryCompletionFields: () => [],
  projectSectionRoute(_session, _route, section) {
    return section === "query" ? { root: "query" } : overviewRoute;
  },
  projectNavigation(session, labels) {
    return { id: "verifier-file", label: session.tab.sourceName, route: overviewRoute,
      children: [
        { id: "verifier-open", label: labels.fileOverview, route: verificationRoute, children: [] },
        { id: "verifier-query", label: labels.query, route: { root: "query" }, children: [] },
      ] };
  },
  projectOutline(session, labels) {
    const routes = [
      { id: "verifier-file", label: labels.fileOverview, route: overviewRoute },
      { id: "verifier-verification", label: "Open verification", route: verificationRoute },
      { id: "verifier-query", label: labels.query, route: { root: "query" } as InspectionRoute },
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
      ? [...items, { key: "verifier-verification", label: "Open verification",
        tone: "file" as const }]
      : [...items];
  },
} satisfies FormatFrontendModule);
