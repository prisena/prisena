import type {
  InspectionPreviewState,
  InspectionSessionBinding,
} from "../../types";
import {
  projectActiveRunContext,
  type ActiveRunContext,
} from "./activeRunContext";

export type ActiveResultsContext =
  | {
      readonly kind: "filePreview";
      readonly sessionId: string;
      readonly tabId: string;
      readonly sourceName: string;
      readonly sourceRevision: string;
      readonly preview: InspectionPreviewState;
      readonly showRowGroupColumn: boolean;
    }
  | ActiveRunContext;

/**
 * Projects the bounded rows that belong to the active Tab. A File-owned
 * current-data preview takes precedence over its Latest Run while it exists;
 * dismissing that preview reveals the same File Tab's Latest Run again. A Run
 * Tab still resolves only its immutable snapshot.
 */
export function projectActiveResultsContext(
  session: InspectionSessionBinding | null,
): ActiveResultsContext | null {
  if (session?.tab.kind === "file" && session.data.preview !== null) {
    return {
      kind: "filePreview",
      sessionId: session.tab.sessionId,
      tabId: session.tab.tabId,
      sourceName: session.tab.sourceName,
      sourceRevision: session.tab.sourceRevision,
      preview: session.data.preview,
      showRowGroupColumn: session.route.root === "file"
        && session.route.file.kind === "parquetFile"
        && session.route.file.page.page === "row-groups",
    };
  }
  return projectActiveRunContext(session);
}
