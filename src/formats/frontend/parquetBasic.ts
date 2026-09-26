import { defineCompleteFrontend } from "./completePlugin";
import { createElement } from "react";
import { inspectionRouteKey } from "../../workbench/inspectionRoute";
import type { FileOverview, FileRoute, InspectionRoute } from "../../types";
import {
  FormatFrontendError,
  freezeRouteProjection,
  projectedFunction,
} from "./types";

/** Non-shipping Open-only plugin; it models only the accepted minimum Open. */
export const PARQUET_BASIC_PROVIDER_ID = "prisena.plugin.parquet-basic.v1";
export const PARQUET_BASIC_PRIVATE_KEY = "open-proof";

const overviewRoute: InspectionRoute = {
  root: "file", file: { kind: "parquetFile", page: { page: "overview" } },
};
const openProofRoute: InspectionRoute = {
  root: "file", file: {
    kind: "parquetFile", page: {
      page: "plugin", providerId: PARQUET_BASIC_PROVIDER_ID, key: PARQUET_BASIC_PRIVATE_KEY,
    }
  },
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
export const parquetBasicFrontendModule = /* @__PURE__ */ defineCompleteFrontend({
  sessionState: Object.freeze({
    create: (overview: FileOverview) => Object.freeze({
      sourceRevision: overview.sourceRevision,
      basicModel: "parquet-basic-session-v1" as const,
    })
  }),
  fileState: Object.freeze({
    create: () => Object.freeze({
      basicModel: "parquet-basic-file-v1" as const,
    })
  }),
  file: {
    view: {
      kind: "source", render(input) {
        if (basicFileRoute(input.route) === "overview") {
          return createElement("section", { className: "parquet-basic-private-file" },
            createElement("h1", null, input.source.sourceName),
            createElement("p", null, input.source.sourceRevision),
            createElement("p", null, input.source.sourcePath),
            createElement("button", { type: "button", onClick: () => input.onNavigate(openProofRoute) },
              "Open proof"),
          );
        }
        return createElement("section", { className: "parquet-basic-private-file" },
          createElement("h1", null, "Parquet Open"),
          createElement("p", null, input.source.sourceName),
          createElement("p", null, input.source.sourceRevision),
        );
      }
    },
    projectRoute(route, capabilities) {
      basicFileRoute(route);
      return freezeRouteProjection("parquetFile", projectedFunction(capabilities, "parquet.open"));
    },
    acceptPrivateFileRoute: (key: string) => key === PARQUET_BASIC_PRIVATE_KEY,
    navigation: {
      routeLabel(route) {
        return basicFileRoute(route) === "overview" ? "Open-only source" : "Open proof";
      },
      projectSectionRoute() {
        return overviewRoute;
      },
      projectNavigation(session, labels) {
        return {
          id: "basic-file", label: session.tab.sourceName, route: overviewRoute,
          children: [
            { id: "basic-open-proof", label: labels.fileOverview, route: openProofRoute, children: [] },
          ]
        };
      },
      projectOutline(session, labels) {
        const routes = [
          { id: "basic-file", label: labels.fileOverview, route: overviewRoute },
          { id: "basic-open-proof", label: "Open proof", route: openProofRoute },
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
          ? [...items, { key: "basic-open-proof", label: "Open proof", tone: "file" as const }]
          : [...items];
      }
}
  }
});
