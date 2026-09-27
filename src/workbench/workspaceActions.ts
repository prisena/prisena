import type {
  GenerationSnapshot,
  InspectionRoute,
  InspectorErrorCategory,
  PaneId,
  InspectionDataPreview,
  InspectionPreviewScope,
  QueryRun,
  QuickLookAccount,
  QuickLookRequest,
  OpeningTarget,
  WorkspaceEntryPage,
  WorkspaceEntryRecognitionBatch,
  WorkspaceRoot,
  WorkspaceSplitDirection,
} from "../types";
import type { InspectionSessionSeed, SessionOpenPlacement } from "./workspaceState";
import type { ParquetEvidenceAction } from "../formats/frontend/parquetEvidenceContract";
import type { DocumentEvidenceAction } from "../formats/frontend/documentEvidenceContract";

export interface LiveWorkerEpoch {
  readonly entryReference: string;
  readonly epochReference: string | null;
  readonly status: string;
}

export type InspectorWorkspaceAction =
  | { type: "editor-window/detach"; tabId: string; windowId: string }
  | { type: "editor-window/return"; windowId: string }
  /** One Tab into an existing window of this Workspace; `null` is the main one. */
  | { type: "editor-window/move-tab"; tabId: string; windowId: string | null }
  /** Which window the reader is in, so a new Tab lands where they are looking. */
  | { type: "editor-window/focus"; windowId: string | null }
  /*
   * Every `workspace/open-*` action names its request. Root discovery used to
   * share these three by leaving the id off, which made
   * `{ type: "workspace/open-started", target, placement }` a well-typed way to
   * silently start a Root pick that dropped both fields. It has its own
   * `workspace-root/selection-*` names below.
   */
  | {
      type: "workspace/open-started";
      openRequestId: string;
      target?: OpeningTarget;
      placement?: SessionOpenPlacement;
      replaceTabId?: string;
    }
  | {
      type: "workspace/open-progress";
      openRequestId: string;
      snapshot: import("../types").OpenAttemptSnapshot;
    }
  | { type: "workspace/open-cancel-requested"; openRequestId: string; close?: boolean }
  | {
      type: "workspace/open-cancel-result";
      openRequestId: string;
      accepted: boolean;
    }
  | { type: "workspace/open-cancelled"; openRequestId: string }
  | { type: "workspace/open-failed"; error: string; openRequestId: string }
  | { type: "workspace-root/selection-started" }
  | { type: "workspace-root/selection-cancelled" }
  | { type: "workspace-root/selection-failed"; error: string }
  | {
      type: "workspace/set-error";
      error: string | null;
      category?: InspectorErrorCategory;
    }
  | { type: "session/dismiss-error"; sessionId: string }
  | {
      type: "session/close-started";
      sessionId: string;
      tabId: string;
      requestId: string;
    }
  | {
      type: "session/close-succeeded";
      sessionId: string;
      tabId: string;
      requestId: string;
    }
  | {
      type: "session/close-failed";
      sessionId: string;
      tabId: string;
      requestId: string;
      error: string;
    }
  | {
      /**
       * One valid directory snapshot reached this Workspace owner. Every live
       * Session whose exact Worker epoch is no longer current and ready is
       * marked lost atomically; nothing else about the directory enters state.
       */
      type: "workers/directory-applied";
      directoryRevision: string;
      workers: readonly LiveWorkerEpoch[];
    }
  | {
      type: "session/opened";
      openRequestId?: string;
      session: InspectionSessionSeed;
      placement: SessionOpenPlacement;
      /** Copies only draft and route; evidence and Run remain session-local. */
      copyFromSessionId?: string;
    }
  | { type: "workspace-root/added"; root: WorkspaceRoot }
  | {
      type: "workspace-root/native-synchronized";
      root: WorkspaceRoot | null;
    }
  | {
      type: "workspace-root/removal-started";
      rootId: string;
      requestId: string;
    }
  | {
      type: "workspace-root/removal-succeeded";
      rootId: string;
      requestId: string;
    }
  | {
      type: "workspace-root/removal-failed";
      rootId: string;
      requestId: string;
      error: string;
    }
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
      type: "workspace-entry/recognition-succeeded";
      batch: WorkspaceEntryRecognitionBatch;
    }
  | { type: "pane/activate"; paneId: PaneId }
  | { type: "tab/activate"; paneId: PaneId; tabId: string }
  | { type: "tab/navigate"; sourceTabId: string; route: InspectionRoute }
  /**
   * Show a generation in a Pane (ADR-0092). A Tab already showing the same job
   * is activated instead of duplicated, so one job is one Tab.
   */
  | { type: "generation/tab-opened"; snapshot: GenerationSnapshot; paneId: PaneId }
  /** A newer reading of a running job; ignored by a Tab whose job has ended. */
  | { type: "generation/tab-synced"; snapshot: GenerationSnapshot }
  | { type: "session/set-query-draft"; sessionId: string; sql: string }
  /**
   * One Quick Look Account, keyed by `quickLookKey(request)` (ADR-0087). The
   * key travels on the action rather than being rebuilt in the reducer so the
   * map is written under exactly the key the page looks it up by; a reducer
   * that minted its own would be a second grammar for the same address.
   */
  | {
      type: "quick-look/started";
      sessionId: string;
      targetRevision: string;
      key: string;
      requestId: string;
      request: QuickLookRequest;
    }
  | {
      type: "quick-look/loaded";
      sessionId: string;
      targetRevision: string;
      key: string;
      requestId: string;
      account: QuickLookAccount;
    }
  | {
      type: "quick-look/failed";
      sessionId: string;
      targetRevision: string;
      key: string;
      requestId: string;
      error: string;
    }
  /** Tab state: the reader asked one subject's picture for the rows it capped. */
  | { type: "quick-look/expand"; tabId: string; key: string }
  /** Tab state: the one node the picture, the Outline and the page all ring. */
  | { type: "quick-look/hover"; tabId: string; key: string | null }
  /**
   * Tab state: which rows of one target's picture the reader is looking for.
   *
   * The key is the route's own unfiltered folded key, so one Tab can hold a
   * filter per subject it has visited; the text is what the input holds, and an
   * empty one removes the entry rather than storing a filter that narrows
   * nothing.
   */
  | { type: "quick-look/row-filter"; tabId: string; key: string; text: string }
  | {
      type: "session/set-scroll";
      sessionId: string;
      route: InspectionRoute;
      top: number;
      left: number;
    }
  | ParquetEvidenceAction
  /** Inspection Document pages (Session) and `rows` windows (File Tab). */
  | DocumentEvidenceAction
  | {
      type: "preview/started";
      sessionId: string;
      tabId: string;
      requestId: string;
      scope: InspectionPreviewScope;
      scopeKey: string;
      offset: number;
      limit: number;
    }
  | {
      type: "preview/loaded";
      sessionId: string;
      tabId: string;
      requestId: string;
      scope: InspectionPreviewScope;
      scopeKey: string;
      offset: number;
      limit: number;
      data: InspectionDataPreview;
    }
  | {
      type: "preview/failed";
      sessionId: string;
      tabId: string;
      requestId: string;
      scope: InspectionPreviewScope;
      scopeKey: string;
      offset: number;
      limit: number;
      error: string;
    }
  | { type: "preview/dismissed"; sessionId: string; tabId: string }
  | { type: "page-detail/dismissed"; sessionId: string; tabId: string }
  | {
      type: "run/started";
      sessionId: string;
      tabId: string;
      /** Omitted for lifecycle-only observations; no SQL or clock is inferred. */
      execution?: import("../types").QueryExecutionProgress;
    }
  | {
      type: "run/succeeded";
      sessionId: string;
      tabId: string;
      query: QueryRun;
      attemptId?: string;
    }
  | { type: "run/failed"; sessionId: string; tabId: string; error: string; attemptId?: string }
  | { type: "run/canceled"; sessionId: string; tabId: string; attemptId: string }
  | { type: "run/progress"; sessionId: string; tabId: string; attemptId: string; reading: import("../types").QueryExecutionReading }
  | { type: "run/cancel-requested"; sessionId: string; tabId: string; attemptId: string }
  | { type: "run/cancel-refused"; sessionId: string; tabId: string; attemptId: string }
  | {
      type: "tab/move";
      tabId: string;
      targetPaneId: PaneId;
      targetIndex?: number;
    }
  | {
      type: "tab/split";
      tabId: string;
      targetPaneId: PaneId;
      direction: WorkspaceSplitDirection;
    }
  | { type: "tab/close"; tabId: string }
  | {
      type: "pane/move";
      sourcePaneId: PaneId;
      targetPaneId: PaneId;
    }
  | {
      type: "pane/split";
      sourcePaneId: PaneId;
      targetPaneId: PaneId;
      direction: WorkspaceSplitDirection;
    }
  | { type: "layout/set-split-ratio"; splitId: string; ratio: number };
