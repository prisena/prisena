import { defaultQueryForColumns } from "../../queryDraftBase";
import type { DocumentOverview, DocumentSessionView, DocumentTreeNode } from "../../types";
import { DOCUMENT_BOUNDS, documentColumnHints, resolveDocumentPage } from "./documentModel";
import { documentCompletionFields, type DocumentPluginFrontend } from "./documentPlugin";
import { renderParquetQuickLook } from "./parquetQuickLook";

/**
 * The Parquet plugin's frontend module (ADR-0155 decision 5). Its pages are
 * the Inspection Document its Worker adapter publishes (`parquet_document.rs`)
 * and the one renderer draws them; this module adds the Quick Look picture,
 * which the blocks cannot express, and the plugin's SQL defaults.
 */

/** The file's top-level fields: the columns its file-scope rows block names. */
function topLevelFields(overview: DocumentOverview): readonly string[] {
  return documentColumnHints(overview.document).map((column) => column.label);
}

/** Every leaf path of the Schema page's tree, once the Session projected it. */
function schemaLeafPaths(view: DocumentSessionView): readonly string[] {
  const schema = resolveDocumentPage(view, "schema")?.page;
  const paths: string[] = [];
  const visit = (node: DocumentTreeNode, prefix: readonly string[]) => {
    const path = [...prefix, node.label];
    const children = node.children ?? [];
    if (children.length === 0) paths.push(path.join("."));
    for (const child of children) visit(child, path);
  };
  for (const block of schema?.blocks ?? []) {
    if (block.type !== "tree") continue;
    // The root names the file; its children are the top-level fields.
    for (const field of block.root.children ?? []) visit(field, []);
  }
  return paths;
}

export const parquetFrontend: DocumentPluginFrontend = /* @__PURE__ */ Object.freeze({
  blockRenderers: Object.freeze({ "parquet.quick-look": renderParquetQuickLook }),
  query: Object.freeze({
    defaultQuery: (overview: DocumentOverview) => defaultQueryForColumns(topLevelFields(overview)),
    queryCompletionFields: (view: DocumentSessionView) => [
      ...new Set([...documentCompletionFields(view), ...schemaLeafPaths(view)]),
    ].slice(0, DOCUMENT_BOUNDS.columnsHint),
  }),
});
