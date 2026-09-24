import { createElement } from "react";
import { parquetFrontendModule } from "./parquet";
import {
  FormatFrontendError,
  freezeRouteProjection,
  projectedFunction,
  type FormatFrontendModule,
} from "./types";

/** Non-shipping Open-only adapter for the first private File-route proof. */
export const PARQUET_BASIC_PROVIDER_ID = "prisena.plugin.parquet-basic.v1";
export const PARQUET_BASIC_PRIVATE_KEY = "open-proof";

export const parquetBasicFrontendModule = Object.freeze({
  ...parquetFrontendModule,
  projectData(input) {
    if (input.overview.targetKind !== "parquetFile") {
      throw new FormatFrontendError("projectionTargetMismatch", "Open-only plugin cannot project another target");
    }
    if (input.overview.openEvidence !== "minimum") {
      const project = parquetFrontendModule.projectData;
      if (!project) throw new Error("Full Parquet data projector is missing");
      return project(input);
    }
    return {
      targetKind: "parquetFile" as const,
      overview: null,
      quickLook: input.quickLook,
      rowGroups: [],
      rowGroupOffset: 0,
      rowGroupLimit: 0,
      rowGroupTotal: 0,
      columnPaths: {},
      columnChunks: {},
      pages: {},
      preview: null,
      pageDetail: null,
      query: null,
    };
  },
  acceptPrivateFileRoute: (key: string) => key === PARQUET_BASIC_PRIVATE_KEY,
  projectRoute(route, capabilities) {
    if (route.kind !== "parquetFile" || route.page.page !== "plugin") {
      return parquetFrontendModule.projectRoute(route, capabilities);
    }
    if (route.page.providerId !== PARQUET_BASIC_PROVIDER_ID
      || route.page.key !== PARQUET_BASIC_PRIVATE_KEY) {
      throw new FormatFrontendError("routeTargetMismatch", "Open-only plugin cannot own this private File Route");
    }
    return freezeRouteProjection("parquetFile", projectedFunction(capabilities, "parquet.open"));
  },
  renderFile(input) {
    if (input.route.kind !== "parquetFile") {
      throw new FormatFrontendError("routeTargetMismatch", "Open-only plugin cannot render another target");
    }
    if (input.route.page.page === "overview") {
      return createElement("section", { className: "parquet-basic-private-file" },
        createElement("h1", null, input.session.tab.sourceName),
        createElement("p", null, input.session.tab.sourceRevision),
        createElement("p", null, input.session.tab.sourcePath),
        createElement("button", { type: "button", onClick: () => input.onNavigate({
          root: "file", file: { kind: "parquetFile", page: {
            page: "plugin", providerId: PARQUET_BASIC_PROVIDER_ID,
            key: PARQUET_BASIC_PRIVATE_KEY,
          } },
        }) }, "Open proof"),
      );
    }
    if (input.route.page.page !== "plugin"
      || input.route.page.providerId !== PARQUET_BASIC_PROVIDER_ID
      || input.route.page.key !== PARQUET_BASIC_PRIVATE_KEY) {
      throw new FormatFrontendError("routeTargetMismatch", "Open-only plugin cannot render this private File Route");
    }
    return createElement("section", { className: "parquet-basic-private-file" },
      createElement("h1", null, "Parquet Open"),
      createElement("p", null, input.session.tab.sourceName),
      createElement("p", null, input.session.tab.sourceRevision),
    );
  },
  routeLabel(route, t) {
    if (route.kind === "parquetFile" && route.page.page === "plugin") {
      return route.page.providerId === PARQUET_BASIC_PROVIDER_ID
        && route.page.key === PARQUET_BASIC_PRIVATE_KEY ? "Open proof" : "";
    }
    return parquetFrontendModule.routeLabel?.(route, t) ?? "";
  },
} satisfies FormatFrontendModule);
