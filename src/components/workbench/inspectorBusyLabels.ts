import type { MessageKey } from "../../i18n";
import type { SessionBusy } from "../../types";

export type InspectorBusyToken = NonNullable<SessionBusy>;

/**
 * `busy` is an internal token, and the Evidence rail is the one surface that
 * reports it as a sentence — a Session-wide state belongs beside the Session's
 * other facts. A page's own reads declare `pending` on their own cards
 * (ADR-0075). Holding the copy here is what stops the rail from printing the
 * raw slug.
 */
export function inspectorBusyMessageKey(busy: InspectorBusyToken): MessageKey {
  switch (busy) {
    case "opening": return "workspace.openingMessage";
    case "page": return "document.pageLoading";
    case "outline": return "document.outlineLoading";
    case "rows": return "document.rowsLoading";
    case "preview": return "preview.loading";
    case "query": return "query.running";
  }
}
