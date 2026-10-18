import type {
  DocumentOperationRef,
  DocumentOutlineListing,
  DocumentPage,
  DocumentPageDescriptor,
  DocumentReadRefusal,
  DocumentRowsWindow,
  GenerationSnapshot,
  InspectionRoute,
  InspectorErrorCategory,
  NavigationLocation,
  NavigationOrigin,
  PaneId,
  QueryExecutionReading,
  QueryRun,
  QueryFailure,
  OpeningTarget,
  RunEvidence,
  RunInput,
  RunProfileDisclosure,
  RuntimeMetricsCapture,
  RunView,
  WorkspaceEntryPage,
  WorkspaceEntryRecognitionBatch,
  WorkspaceRoot,
  WorkspaceSplitDirection,
} from "../types";
import type { InspectionSessionSeed, SessionOpenPlacement } from "./workspaceState";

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
  | { type: "editor-window/focus"; windowId: string | null; navigationOrigin?: NavigationOrigin }
  | { type: "navigation/replay-started"; targetIndex: number; target: NavigationLocation }
  | { type: "navigation/replay-committed"; intent: number }
  | { type: "navigation/replay-aborted"; intent: number }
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
  /** A successful Open matched an existing File; resolve the placeholder atomically. */
  | { type: "workspace/open-resolved-existing"; openRequestId: string; targetTabId: string }
  /**
   * A successful Open matched a live Session that only Run Tabs reference:
   * its File Tab takes the Opening Tab's slot (ADR-0180 decision 4), and is
   * shown only under the rule a resolved existing Open follows.
   */
  | { type: "workspace/open-resolved-run-only"; openRequestId: string; sessionId: string; route: InspectionRoute }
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
      /**
       * Copies the draft, the metrics choice and the route; Runs, their
       * records and their evidence stay with the old Session (ADR-0180
       * decision 7).
       */
      copyFromSessionId?: string;
      /** Reopen: the old Session's Run pages now send their SQL to this one. */
      succeedsSessionId?: string;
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
  | { type: "pane/activate"; paneId: PaneId; navigationOrigin?: NavigationOrigin }
  | { type: "tab/activate"; paneId: PaneId; tabId: string; navigationOrigin?: NavigationOrigin }
  | { type: "tab/navigate"; sourceTabId: string; route: InspectionRoute; navigationOrigin?: NavigationOrigin }
  /**
   * Show one of a Run page's views (ADR-0182 decision 2): the Tab's own
   * address when it already shows that view, else the address last chosen in
   * it. Refused for a Run that has no evidence to show yet.
   */
  | { type: "run/view-selected"; tabId: string; view: RunView }
  /**
   * Show a generation in a Pane (ADR-0092). A Tab already showing the same job
   * is activated instead of duplicated, so one job is one Tab.
   */
  | { type: "generation/tab-opened"; snapshot: GenerationSnapshot; paneId: PaneId }
  /** A newer reading of a running job; ignored by a Tab whose job has ended. */
  | { type: "generation/tab-synced"; snapshot: GenerationSnapshot }
  | { type: "session/set-query-draft"; sessionId: string; sql: string }
  | { type: "session/set-runtime-metrics"; sessionId: string; runtimeMetrics: RuntimeMetricsCapture }
  /**
   * Go to a Session's editor page from one of its Tabs (ADR-0180): Edit SQL
   * and Use this SQL. A Run Tab of a replaced Session reaches its successor's
   * editor; a closed File Tab reopens beside the Tab that asked. With `sql`,
   * the draft becomes that SQL; with `collectMetrics`, the metrics box is
   * ticked. Nothing runs.
   */
  | {
      type: "session/editor-requested";
      sourceTabId: string;
      sql?: string;
      collectMetrics?: boolean;
    }
  /** Open a File Tab for a live Session that only Run Tabs still reference. */
  | {
      type: "session/file-tab-reopened";
      sessionId: string;
      paneId: PaneId;
      route: InspectionRoute;
    }
  | {
      type: "session/set-scroll";
      sessionId: string;
      route: InspectionRoute;
      top: number;
      left: number;
    }
  | DocumentAction
  /**
   * The editor page submitted a Query. It is not a Run until the Host and
   * Worker accept it: no Tab, no number (ADR-0180 decision 1).
   */
  | {
      type: "run/submitted";
      sessionId: string;
      /** The File Tab whose editor submitted it. */
      tabId: string;
      attemptId: string;
      input: RunInput;
      submittedAtMillis: number | null;
    }
  /** The Job's `submitted`: the submission is a Run, with its number and Tab. */
  | { type: "run/accepted"; sessionId: string; attemptId: string; runId: string; acceptedAtMillis: number | null }
  | { type: "run/progress"; sessionId: string; attemptId: string; reading: QueryExecutionReading }
  | { type: "run/cancel-requested"; sessionId: string; attemptId: string }
  | { type: "run/cancel-refused"; sessionId: string; attemptId: string }
  /**
   * The Run ended and its claim passed the point of no return (ADR-0181
   * decision 5): from here Worker loss no longer fails it as `workerLost`;
   * its claim settles it as its Worker reported it.
   */
  | { type: "run/delivering"; sessionId: string; attemptId: string }
  /** A succeeded Run's Results, with the Run Evidence delivered beside them (`query.evidence`). */
  | { type: "run/succeeded"; sessionId: string; attemptId: string; query: QueryRun }
  /**
   * A succeeded Run whose Tab closed while its result was claimed (ADR-0181
   * decision 5, #654 D9): the Job was released, so the Run ends Succeeded as
   * its Worker reported, a record only — no Results, no evidence.
   */
  | { type: "run/released"; sessionId: string; attemptId: string; runId: string; durationMs: number | null }
  /**
   * Before acceptance a failure refuses the submission; after it, the Run
   * failed, with the partial Run Evidence it left, when it left any.
   */
  | {
      type: "run/failed";
      sessionId: string;
      attemptId: string;
      error: QueryFailure;
      endedAtMillis: number | null;
      evidence?: RunEvidence | null;
    }
  | { type: "run/canceled"; sessionId: string; attemptId: string; endedAtMillis: number | null; evidence?: RunEvidence | null }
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
  /**
   * `cancelingRun` closes a queued or running Run's Tab whose cancel the
   * reader confirmed; without it such a Tab stays (ADR-0180 decision 6).
   */
  | { type: "tab/close"; tabId: string; cancelingRun?: true }
  | { type: "tab/set-run-pinned"; tabId: string; pinned: boolean }
  | { type: "run/profile-disclosure"; tabId: string; disclosure: RunProfileDisclosure }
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

/**
 * The Inspection Document's reads (ADR-0155 decision 5). Pages, descriptors
 * and outline listings are Session evidence; `rows` windows and the Preview
 * Tool's window are File-Tab evidence. Every completion names the request it
 * answers; the reducer ignores one that no longer matches.
 */
export type DocumentAction =
  | {
      type: "document/page-started";
      sessionId: string;
      pageId: string;
      requestId: string;
      /** The page's detail read, completing the projection it already has. */
      detail?: true;
    }
  | { type: "document/page-loaded"; sessionId: string; pageId: string; requestId: string; page: DocumentPage }
  | {
      type: "document/page-failed";
      sessionId: string;
      pageId: string;
      requestId: string;
      error: string;
      /** The read was refused before it reached the Worker. */
      refusal?: DocumentReadRefusal;
    }
  /** A link or an Outline node opened a page the document does not list. */
  | { type: "document/descriptor-recorded"; sessionId: string; descriptor: DocumentPageDescriptor }
  | { type: "document/outline-started"; sessionId: string; nodeId: string; requestId: string }
  | {
      type: "document/outline-loaded";
      sessionId: string;
      nodeId: string;
      requestId: string;
      listing: DocumentOutlineListing;
    }
  | { type: "document/outline-failed"; sessionId: string; nodeId: string; requestId: string; error: string }
  | {
      type: "document/rows-started";
      sessionId: string;
      tabId: string;
      key: string;
      requestId: string;
      offset: number;
      limit: number;
    }
  | {
      type: "document/rows-loaded";
      sessionId: string;
      tabId: string;
      key: string;
      requestId: string;
      data: DocumentRowsWindow;
    }
  | {
      type: "document/rows-failed";
      sessionId: string;
      tabId: string;
      key: string;
      requestId: string;
      error: string;
      refusal?: DocumentReadRefusal;
    }
  | {
      type: "document/preview-started";
      sessionId: string;
      tabId: string;
      requestId: string;
      pageId: string;
      title: string;
      operation: DocumentOperationRef;
      offset: number;
      limit: number;
    }
  | { type: "document/preview-loaded"; sessionId: string; tabId: string; requestId: string; data: DocumentRowsWindow }
  | {
      type: "document/preview-failed";
      sessionId: string;
      tabId: string;
      requestId: string;
      error: string;
      refusal?: DocumentReadRefusal;
    };
