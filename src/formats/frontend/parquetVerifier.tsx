import { defineCompleteFrontend } from "./completePlugin";
import { inspectionRouteKey } from "../../workbench/inspectionRoute";
import type { FileOverview, FileRoute, InspectionRoute } from "../../types";
import {
  FormatFrontendError,
  freezeRouteProjection,
  projectedFunction,
} from "./types";

export const PARQUET_VERIFIER_PROVIDER_ID = "prisena.plugin.parquet-verifier.v1";
export const PARQUET_VERIFIER_FILE_KEY = "verification";

const overviewRoute: InspectionRoute = {
  root: "file", file: { kind: "parquetFile", page: { page: "overview" } },
};
const verificationRoute: InspectionRoute = {
  root: "file", file: {
    kind: "parquetFile", page: {
      page: "plugin", providerId: PARQUET_VERIFIER_PROVIDER_ID,
      key: PARQUET_VERIFIER_FILE_KEY,
    }
  },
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
export const parquetVerifierFrontendModule = /* @__PURE__ */ defineCompleteFrontend({
  sessionState: Object.freeze({
    create: (overview: FileOverview) => Object.freeze({
      sourceRevision: overview.sourceRevision,
      verifierModel: "parquet-verifier-session-v1" as const,
    })
  }),
  fileState: Object.freeze({
    create: () => Object.freeze({
      verifierModel: "parquet-verifier-file-v1" as const,
    })
  }),
  file: {
    view: {
      kind: "source", render({ source, route, onNavigate }) {
        const page = verifierFileRoute(route);
        return (
          <section className="parquet-verifier-file" aria-label="Parquet verifier">
            <h1>{page === "overview" ? "Verified Parquet source" : "Open verification"}</h1>
            <p>{source.sourceName}</p>
            <p>{source.sourceRevision}</p>
            <button type="button" onClick={() => onNavigate(page === "overview"
              ? verificationRoute : overviewRoute)}>
              {page === "overview" ? "Open verification" : "Overview"}
            </button>
            <button type="button" onClick={() => onNavigate({ root: "query" })}>Query</button>
          </section>
        );
      }
    },
    projectRoute(route, capabilities) {
      verifierFileRoute(route);
      return freezeRouteProjection("parquetFile", projectedFunction(capabilities, "parquet.open"));
    },
    acceptPrivateFileRoute: (key) => key === PARQUET_VERIFIER_FILE_KEY,
    navigation: {
      routeLabel(route) {
        return verifierFileRoute(route) === "overview" ? "Verified source" : "Open verification";
      },
      projectSectionRoute(_session, _route, section) {
        return section === "query" ? { root: "query" } : overviewRoute;
      },
      projectNavigation(session, labels) {
        return {
          id: "verifier-file", label: session.tab.sourceName, route: overviewRoute,
          children: [
            { id: "verifier-open", label: labels.fileOverview, route: verificationRoute, children: [] },
            { id: "verifier-query", label: labels.query, route: { root: "query" }, children: [] },
          ]
        };
      },
      projectOutline(session, labels) {
        const routes = [
          { id: "verifier-file", label: labels.fileOverview, route: overviewRoute },
          { id: "verifier-verification", label: "Open verification", route: verificationRoute },
          { id: "verifier-query", label: labels.query, route: { root: "query" } as InspectionRoute },
        ];
        return routes.map(({ id, label, route }) => ({
          id, label, route, depth: 0,
          current: inspectionRouteKey(session.route) === inspectionRouteKey(route),
          expandable: false, expanded: false
        }));
      },
      outlineAncestorIds: () => [],
      outlineLoadIsAvailable: () => false,
      outlineRouteAllowsExpansion: () => false,
      projectBreadcrumbs(session, items) {
        return session.route.root === "file"
          && session.route.file.kind === "parquetFile"
          && session.route.file.page.page === "plugin"
          ? [...items, {
            key: "verifier-verification", label: "Open verification",
            tone: "file" as const
          }]
          : [...items];
      }
}
  },
  query: {
    defaultQuery: () => "SELECT COUNT(*) AS total FROM data",
    queryCompletionFields: () => []
  }
});
