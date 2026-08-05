import type {
  ColumnChunkPage,
  InspectionRoute,
  InspectorErrorCategory,
  PaneId,
  ParquetDataPreview,
  ParquetPagePage,
  QueryResult,
  RowGroup,
  WorkspaceEntryPage,
  WorkspaceRoot,
} from "../types";
import type {
  InspectionSessionBusy,
  InspectionSessionSeed,
  SessionOpenPlacement,
} from "./workspaceState";

export type InspectorWorkspaceAction =
  | { type: "workspace/open-started" }
  | { type: "workspace/open-cancelled" }
  | { type: "workspace/open-failed"; error: string }
  | {
      type: "workspace/set-error";
      error: string | null;
      category?: InspectorErrorCategory;
    }
  | { type: "session/dismiss-error"; sessionId: string }
  | {
      type: "session/opened";
      session: InspectionSessionSeed;
      placement: SessionOpenPlacement;
      /** Copies only draft and route; evidence and Run remain session-local. */
      copyFromSessionId?: string;
    }
  | { type: "workspace-root/added"; root: WorkspaceRoot }
  | { type: "workspace-root/removed"; rootId: string }
  | {
      type: "workspace-entry/load-started";
      rootId: string;
      parentEntryId?: string;
      cursor?: string;
      requestId: string;
    }
  | {
      type: "workspace-entry/load-succeeded";
      rootId: string;
      parentEntryId?: string;
      cursor?: string;
      requestId: string;
      page: WorkspaceEntryPage;
    }
  | {
      type: "workspace-entry/load-failed";
      rootId: string;
      parentEntryId?: string;
      requestId: string;
      error: string;
    }
  | {
      type: "workspace-entry/focus-existing";
      sessionIds: string[];
      sourceRevision: string;
      preferredPaneId: PaneId;
    }
  | { type: "pane/activate"; paneId: PaneId }
  | { type: "tab/activate"; paneId: PaneId; tabId: string }
  | { type: "tab/navigate"; sourceTabId: string; route: InspectionRoute }
  | { type: "session/set-query-draft"; sessionId: string; sql: string }
  | {
      type: "session/set-scroll";
      sessionId: string;
      route: InspectionRoute;
      top: number;
      left: number;
    }
  | { type: "metadata/row-groups-started"; sessionId: string }
  | {
      type: "metadata/row-groups-loaded";
      sessionId: string;
      page: { items: RowGroup[]; offset: number; limit: number; total: number };
    }
  | { type: "metadata/column-chunks-started"; sessionId: string }
  | {
      type: "metadata/column-chunks-loaded";
      sessionId: string;
      rowGroup: number;
      page: ColumnChunkPage;
    }
  | {
      type: "metadata/pages-started";
      sessionId: string;
      route: InspectionRoute;
      requestId: string;
      rowGroup: number;
      column: number;
      offset: number;
    }
  | {
      type: "metadata/pages-loaded";
      sessionId: string;
      requestId: string;
      page: ParquetPagePage;
    }
  | {
      type: "metadata/pages-failed";
      sessionId: string;
      requestId: string;
      error: string;
    }
  | {
      type: "preview/started";
      sessionId: string;
      tabId: string;
      requestId: string;
      scopeKey: string;
    }
  | {
      type: "preview/loaded";
      sessionId: string;
      tabId: string;
      requestId: string;
      scopeKey: string;
      data: ParquetDataPreview;
    }
  | {
      type: "preview/failed";
      sessionId: string;
      tabId: string;
      requestId: string;
      scopeKey: string;
      error: string;
    }
  | { type: "preview/dismissed"; sessionId: string; tabId: string }
  | {
      type: "session/request-failed";
      sessionId: string;
      busy: Extract<InspectionSessionBusy, "row-groups" | "columns">;
      error: string;
    }
  | { type: "run/started"; sessionId: string; tabId: string }
  | {
      type: "run/succeeded";
      sessionId: string;
      tabId: string;
      query: QueryResult;
    }
  | { type: "run/failed"; sessionId: string; tabId: string; error: string }
  | {
      type: "tab/move";
      tabId: string;
      targetPaneId: PaneId;
      targetIndex?: number;
    }
  | { type: "tab/move-to-new-column"; tabId: string }
  | { type: "tab/close"; tabId: string }
  | { type: "layout/set-split-ratio"; splitId: string; ratio: number };
