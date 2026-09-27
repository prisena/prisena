/**
 * A synthetic Parquet plugin written with the public SDK
 * (`defineDocumentPlugin`). No `plugins/formats` declaration provides it:
 * the repository declares only `parquet` and `csv`, so the Workbench's
 * generic handling of another plugin for one target (producer-bound Sessions,
 * producer-owned Query drafts, new-request defaults) is exercised through
 * this fixture. It publishes a one-page Inspection Document stating only its
 * source identity, and never ships.
 */
import { defineDocumentPlugin } from "../src/formats/frontend/documentPlugin";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";

export function sourceOnlyProviderId(pluginId: string): string {
  return `prisena.plugin.${pluginId}.v1`;
}

/** The Open result a source-only plugin's Worker returns: its identity, as one page. */
export function sourceOnlyOpenResult() {
  const overview = {
    sessionId: "session-job-private",
    sourceName: "orders.parquet",
    sourcePath: "/workspace/orders.parquet",
    sourceRevision: "mtime·1",
    fileSize: 4096,
    modifiedAt: "2026-09-19T00:00:00Z",
    warnings: [],
  };
  return {
    schemaVersion: "prisena-open-document-v1",
    overview,
    document: {
      schemaVersion: "prisena-inspection-document-v1",
      title: overview.sourceName,
      outline: [{ id: "file", label: "File", pageId: "overview", children: [] }],
      pages: [{
        id: "overview",
        title: "Overview",
        breadcrumbs: [],
        blocks: [{
          type: "keyValues",
          title: "Source",
          rows: [
            { label: "Name", value: { kind: "text", value: overview.sourceName } },
            { label: "Revision", value: { kind: "revision", value: overview.sourceRevision } },
          ],
        }],
      }],
    },
  };
}

/**
 * One source-only plugin for `parquetFile` under a synthetic identity. With
 * `defaultQuery` it also declares Query and writes its own first draft.
 */
export function sourceOnlyPlugin(pluginId: string, options: { readonly defaultQuery?: string } = {}) {
  const { defaultQuery } = options;
  return defineDocumentPlugin({
    ...BUNDLED_PLUGINS[0]!.declaration,
    pluginId,
    providerId: sourceOnlyProviderId(pluginId),
    capabilities: defaultQuery === undefined ? ["open"] : ["open", "query"],
    functionIds: defaultQuery === undefined
      ? ["parquet.recognize", "parquet.open"]
      : ["parquet.open", "parquet.query", "parquet.recognize"],
  }, defaultQuery === undefined ? {} : {
    query: { defaultQuery: () => defaultQuery, queryCompletionFields: () => [] },
  });
}
