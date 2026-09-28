import { defaultQueryForColumns } from "../../queryDraftBase";
import type { DocumentOverview, DocumentSessionView, DocumentTreeTableRow } from "../../types";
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

/**
 * Every leaf path of the Schema page's Columns table, once the Session
 * projected it: a row no other row names as its parent, spelled by its own
 * and its ancestors' names (each row's first cell).
 */
export function schemaLeafPaths(view: DocumentSessionView): readonly string[] {
  const schema = resolveDocumentPage(view, "schema")?.page;
  const paths: string[] = [];
  for (const block of schema?.blocks ?? []) {
    if (block.type !== "treeTable") continue;
    const byId = new Map(block.rows.map((row) => [row.id, row]));
    const parents = new Set(block.rows.flatMap((row) => (row.parentId === undefined ? [] : [row.parentId])));
    const name = (row: DocumentTreeTableRow) => {
      const cell = row.cells[0];
      return cell?.kind === "text" ? cell.value : cell?.kind === "link" ? cell.label : row.id;
    };
    for (const row of block.rows) {
      if (parents.has(row.id)) continue;
      const segments = [name(row)];
      for (let parent = row.parentId; parent !== undefined;) {
        const ancestor = byId.get(parent);
        if (!ancestor) break;
        segments.unshift(name(ancestor));
        parent = ancestor.parentId;
      }
      paths.push(segments.join("."));
    }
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
