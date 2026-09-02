import type { MessageKey } from "../../i18n";
import type { InspectorUiState } from "../../types";

export type InspectorBusyToken = NonNullable<InspectorUiState["busy"]>;

/**
 * `busy` is an internal token, and the Evidence rail is the one surface that
 * reports it as a sentence — a Session-wide state belongs beside the Session's
 * other facts. The route body used to be the second: a structure read replaced
 * the whole page with this copy, which ADR-0075 ended in favour of the waiting
 * account declaring `pending` on its own card. Holding the copy here is what
 * stops the rail from printing the raw slug.
 */
export function inspectorBusyMessageKey(busy: InspectorBusyToken): MessageKey {
  switch (busy) {
    case "opening": return "workspace.openingMessage";
    case "row-groups": return "route.readingRowGroups";
    case "columns": return "route.readingColumnChunks";
    case "pages": return "route.readingPages";
    case "manifests": return "route.readingManifests";
    case "outline-pages": return "route.readingOutlinePages";
    case "preview": return "preview.loading";
    case "query": return "query.running";
  }
}
