import type { MessageKey } from "../../i18n";
import type { InspectorUiState } from "../../types";

export type InspectorBusyToken = NonNullable<InspectorUiState["busy"]>;

/**
 * `busy` is an internal token, and two surfaces report it: the route body a
 * structure read replaces, and the Evidence rail that names the Session's
 * current state. Holding the copy in one place is what stops the rail from
 * printing the raw slug the route already had a sentence for.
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
