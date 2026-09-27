/**
 * A synthetic source-only Parquet plugin written with the public SDK
 * (`defineCompleteFrontend`). No `plugins/formats` declaration provides it:
 * the repository declares only `parquet` and `csv`, so the Workbench's generic
 * handling of another plugin for one target (producer-owned state slots, a
 * private File page, the SDK's minimum-Open projection and producer-owned
 * Query drafts) is exercised through this fixture. It never ships.
 */
import { createElement } from "react";
import { normalizeOverview } from "../src/api/decode";
import { defineCompleteFrontend, renderCompleteFile } from "../src/formats/frontend/completePlugin";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import type { ParquetMinimumOverview } from "../src/types";
import { defineTestPlugin } from "./completePluginTestAdapter";

/** The one private File page every source-only plugin admits. */
export const SOURCE_PAGE_KEY = "source-page";
export const SOURCE_ONLY_OPEN_RESULT_SCHEMA = "prisena-source-only-open-result-v1";

export function sourceOnlyProviderId(pluginId: string): string {
  return `prisena.plugin.${pluginId}.v1`;
}

/** The private result a source-only plugin's Worker returns for its Open. */
export function sourceOnlyOpenResult() {
  return {
    schemaVersion: SOURCE_ONLY_OPEN_RESULT_SCHEMA,
    overview: {
      sessionId: "session-job-private",
      sourceName: "orders.parquet",
      sourcePath: "/workspace/orders.parquet",
      sourceRevision: "mtime·1",
      fileSize: 4096,
      modifiedAt: "2026-09-19T00:00:00Z",
      warnings: [],
    },
  };
}

/** A source-only Open publishes the source identity and Revision, nothing more. */
export function decodeSourceOnlyOpen(value: unknown): ParquetMinimumOverview {
  if (typeof value !== "object" || value === null || "rowCount" in value) {
    throw new Error("A source-only Open publishes only its source identity");
  }
  const overview = normalizeOverview(value);
  if (overview?.targetKind !== "parquetFile") {
    throw new Error("A source-only Open names a Parquet source");
  }
  return {
    targetKind: "parquetFile",
    openEvidence: "minimum",
    sessionId: overview.sessionId,
    sourceName: overview.sourceName,
    sourcePath: overview.sourcePath,
    sourceRevision: overview.sourceRevision,
    fileSize: overview.fileSize,
    modifiedAt: overview.modifiedAt,
    warnings: overview.warnings,
    ...(overview.sourceAccess ? { sourceAccess: overview.sourceAccess } : {}),
  };
}

/**
 * One source-only plugin for `parquetFile` under a synthetic identity. With
 * `defaultQuery` it also declares Query and writes its own first draft;
 * everything else (route projection, navigation, the minimum-Open data
 * projection) is the SDK's default.
 */
export function sourceOnlyPlugin(pluginId: string, options: { readonly defaultQuery?: string } = {}) {
  const { defaultQuery } = options;
  const frontend = defineCompleteFrontend({
    sessionState: {
      create: (overview) => ({ sourceRevision: overview.sourceRevision, model: `${pluginId}-session` }),
    },
    fileState: { create: () => ({ model: `${pluginId}-file` }) },
    file: {
      view: {
        kind: "source",
        render: ({ source }) => createElement("section", null,
          createElement("h1", null, source.sourceName),
          createElement("p", null, source.sourceRevision)),
      },
      acceptPrivateFileRoute: (key) => key === SOURCE_PAGE_KEY,
      navigation: {
        routeLabel: (route) => route.page.page === "plugin" ? `${pluginId} source page` : "Source",
      },
    },
    ...(defaultQuery === undefined ? {} : {
      query: { defaultQuery: () => defaultQuery, queryCompletionFields: () => [] },
    }),
  });
  return defineTestPlugin({
    ...BUNDLED_PLUGINS[0]!.declaration,
    pluginId,
    providerId: sourceOnlyProviderId(pluginId),
    capabilities: defaultQuery === undefined ? ["open"] : ["open", "query"],
    functionIds: defaultQuery === undefined
      ? ["parquet.recognize", "parquet.open"]
      : ["parquet.open", "parquet.query", "parquet.recognize"],
  }, frontend, {
    open: {
      decode: decodeSourceOnlyOpen,
      resultSchemaVersion: SOURCE_ONLY_OPEN_RESULT_SCHEMA,
      render: (input) => renderCompleteFile(frontend, input),
      renderLoading: ({ message }) => createElement("p", { role: "status" }, message),
    },
  });
}
