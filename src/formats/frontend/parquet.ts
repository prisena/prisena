import { defaultQueryForColumns } from "../../queryDraftBase";
import type { DocumentOverview } from "../../types";
import { documentColumnHints } from "./documentModel";
import { documentCompletionFields, type DocumentPluginFrontend } from "./documentPlugin";
import { renderParquetQuickLook } from "./parquetQuickLook";

/**
 * The Parquet plugin's frontend module (ADR-0155 decision 5). Its pages are
 * the Inspection Document its native adapter publishes (`plugins/formats/parquet/native/src/document.rs`)
 * and the one renderer draws them; this module adds the Quick Look picture,
 * which the blocks cannot express, and the plugin's first Query draft. SQL
 * completion is the generic one: the Open result states the Query table's
 * columns, struct members included.
 */

/** The file's top-level fields: the columns its file-scope rows block names. */
function topLevelFields(overview: DocumentOverview): readonly string[] {
  return documentColumnHints(overview.document).map((column) => column.label);
}

export const parquetFrontend: DocumentPluginFrontend = /* @__PURE__ */ Object.freeze({
  blockRenderers: Object.freeze({ "parquet.quick-look": renderParquetQuickLook }),
  query: Object.freeze({
    defaultQuery: (overview: DocumentOverview) => defaultQueryForColumns(topLevelFields(overview)),
    queryCompletionFields: documentCompletionFields,
  }),
});
