import { useCallback, useRef, type RefObject } from "react";
import { inspectorApi } from "../api";
import { errorMessage } from "../shared/errors";
import type {
  InspectionRoute,
  WorkspaceEntryActivationOptions,
} from "../types";
import { routeForLatestRevision } from "./inspectionRoute";
import { getLeafPaneIds } from "./layoutTree";
import {
  findTabPaneId,
  findWorkspaceActivationSession,
  getSessionState,
  getTabState,
  resolveWorkspaceEntryPlacement,
  sessionTabReferenceCount,
} from "./workspaceSelectors";
import type { InspectorWorkspaceState } from "./workspaceState";
import type { WorkspaceDispatch } from "./useWorkspaceReducer";

export function useWorkspaceSources({
  workspaceRef,
  dispatch,
  closingSessionIdsRef,
  closingSessionTasksRef,
  initializeSession,
  discardSessionRequests,
}: {
  workspaceRef: RefObject<InspectorWorkspaceState>;
  dispatch: WorkspaceDispatch;
  closingSessionIdsRef: RefObject<Set<string>>;
  closingSessionTasksRef: RefObject<Map<string, Promise<void>>>;
  initializeSession(sessionId: string, route: InspectionRoute): Promise<void>;
  discardSessionRequests(sessionId: string): void;
}) {
  const removingWorkspaceRootIdsRef = useRef(new Set<string>());
  const workspaceEntryRequestSequenceRef = useRef(0);

  const loadWorkspaceEntries = useCallback(async (
    rootId: string,
    parentEntryId?: string,
    cursor?: string,
  ) => {
    workspaceEntryRequestSequenceRef.current += 1;
    const requestId = `workspace-entry-${workspaceEntryRequestSequenceRef.current}`;
    dispatch({
      type: "workspace-entry/load-started",
      rootId,
      parentEntryId,
      cursor,
      requestId,
    });
    try {
      const page = await inspectorApi.listWorkspaceEntries(
        rootId,
        parentEntryId,
        cursor,
      );
      dispatch({
        type: "workspace-entry/load-succeeded",
        rootId,
        parentEntryId,
        cursor,
        requestId,
        page,
      });
    } catch (error) {
      dispatch({
        type: "workspace-entry/load-failed",
        rootId,
        parentEntryId,
        requestId,
        error: errorMessage(error),
      });
    }
  }, [dispatch]);

  const pickWorkspaceRoot = useCallback(async () => {
    if (!dispatch({ type: "workspace/open-started" })) return;
    try {
      const picked = await inspectorApi.pickWorkspaceRoot();
      if (picked.canceled || !picked.root) {
        dispatch({ type: "workspace/open-cancelled" });
        return;
      }
      dispatch({ type: "workspace-root/added", root: picked.root });
      void loadWorkspaceEntries(picked.root.rootId);
    } catch (error) {
      dispatch({ type: "workspace/open-failed", error: errorMessage(error) });
    }
  }, [dispatch, loadWorkspaceEntries]);

  const removeWorkspaceRoot = useCallback(async (rootId: string) => {
    if (removingWorkspaceRootIdsRef.current.has(rootId)) return false;
    removingWorkspaceRootIdsRef.current.add(rootId);
    try {
      const removed = await inspectorApi.removeWorkspaceRoot(rootId);
      if (!removed) {
        dispatch({
          type: "workspace/set-error",
          error: "Workspace Root was already unavailable",
          category: "workspaceDiscovery",
        });
        return false;
      }
      dispatch({ type: "workspace-root/removed", rootId });
      dispatch({ type: "workspace/set-error", error: null });
      return true;
    } catch (error) {
      dispatch({
        type: "workspace/set-error",
        error: errorMessage(error),
        category: "workspaceDiscovery",
      });
      return false;
    } finally {
      removingWorkspaceRootIdsRef.current.delete(rootId);
    }
  }, [dispatch]);

  const activateWorkspaceEntry = useCallback(async (
    rootId: string,
    entryId: string,
    options: WorkspaceEntryActivationOptions,
  ) => {
    const snapshot = workspaceRef.current;
    const { targetPaneId, placement } = resolveWorkspaceEntryPlacement(
      snapshot,
      options.targetPaneId,
      Boolean(options.openToSide),
    );
    const requestedMode = options.openToSide ? "fresh" : options.mode;
    if (!dispatch({ type: "workspace/open-started" })) return;
    try {
      let activation = await inspectorApi.activateWorkspaceEntry(
        rootId,
        entryId,
        requestedMode,
      );
      if (activation.kind === "existing") {
        if (requestedMode === "fresh") {
          throw new Error("Fresh Workspace activation did not open a Session");
        }
        const target = findWorkspaceActivationSession(
          workspaceRef.current,
          activation.sessionIds,
          activation.sourceRevision,
          targetPaneId,
          closingSessionIdsRef.current,
        );
        if (target) {
          const availableSessionIds = activation.sessionIds.filter(
            (sessionId) => !closingSessionIdsRef.current.has(sessionId),
          );
          dispatch({
            type: "workspace-entry/focus-existing",
            sessionIds: availableSessionIds,
            sourceRevision: activation.sourceRevision,
            preferredPaneId: targetPaneId,
          });
          dispatch({ type: "workspace/open-cancelled" });
          return;
        }
        // A matching native Session may have closed in the frontend meanwhile.
        activation = await inspectorApi.activateWorkspaceEntry(
          rootId,
          entryId,
          "fresh",
        );
      }
      if (activation.kind !== "opened") {
        throw new Error("Fresh Workspace activation did not open a Session");
      }
      const route: InspectionRoute = { root: "file", file: { page: "overview" } };
      dispatch({
        type: "session/opened",
        placement,
        session: {
          overview: activation.overview,
          openedAt: new Date().toISOString(),
          route,
        },
      });
      void initializeSession(activation.overview.sessionId, route);
    } catch (error) {
      dispatch({ type: "workspace/open-failed", error: errorMessage(error) });
    }
  }, [
    closingSessionIdsRef,
    dispatch,
    initializeSession,
    workspaceRef,
  ]);

  const openFile = useCallback(async () => {
    const targetPaneId = fixedPaneId(
      workspaceRef.current,
      workspaceRef.current.activePaneId,
    );
    if (!dispatch({ type: "workspace/open-started" })) return;
    try {
      const picked = await inspectorApi.pickParquet();
      if (picked.canceled || !picked.file) {
        dispatch({ type: "workspace/open-cancelled" });
        return;
      }
      const route: InspectionRoute = { root: "file", file: { page: "overview" } };
      dispatch({
        type: "session/opened",
        placement: { kind: "pane", paneId: targetPaneId },
        session: {
          overview: picked.file,
          openedAt: new Date().toISOString(),
          route,
        },
      });
      void initializeSession(picked.file.sessionId, route);
    } catch (error) {
      dispatch({ type: "workspace/open-failed", error: errorMessage(error) });
    }
  }, [dispatch, initializeSession, workspaceRef]);

  const openLatestRevision = useCallback(async (
    sourceTabId: string,
    placement: "current" | "other-column",
  ) => {
    const sourceTab = getTabState(workspaceRef.current, sourceTabId);
    if (!sourceTab) return;
    const sourceSessionId = sourceTab.sessionId;
    const source = getSessionState(workspaceRef.current, sourceSessionId);
    if (!source || closingSessionIdsRef.current.has(sourceSessionId)) return;
    const originPaneId = fixedPaneId(
      workspaceRef.current,
      findTabPaneId(workspaceRef.current, sourceTabId)
        ?? workspaceRef.current.activePaneId,
    );
    const fixedPlacement = placement === "other-column"
      ? { kind: "other-column" as const, originPaneId }
      : { kind: "pane" as const, paneId: originPaneId };
    if (!dispatch({ type: "workspace/open-started" })) return;
    try {
      const overview = await inspectorApi.openLatestRevision(sourceSessionId);
      const route = routeForLatestRevision(sourceTab.route, overview);
      dispatch({
        type: "session/opened",
        placement: fixedPlacement,
        copyFromSessionId: sourceSessionId,
        session: {
          overview,
          openedAt: new Date().toISOString(),
          route,
          queryDraft: source.queryDraft,
        },
      });
      void initializeSession(overview.sessionId, route);
    } catch (error) {
      dispatch({ type: "workspace/open-failed", error: errorMessage(error) });
    }
  }, [
    closingSessionIdsRef,
    dispatch,
    initializeSession,
    workspaceRef,
  ]);

  const closeTab = useCallback(async (tabId: string) => {
    const snapshot = workspaceRef.current;
    const tab = getTabState(snapshot, tabId);
    if (!tab) return;
    const sessionId = tab.sessionId;
    if (
      snapshot.opening
      || snapshot.runningSessionId === sessionId
      || closingSessionIdsRef.current.has(sessionId)
      || !getSessionState(snapshot, sessionId)
    ) return;
    if (sessionTabReferenceCount(snapshot, sessionId) > 1) {
      dispatch({ type: "tab/close", tabId });
      return;
    }
    discardSessionRequests(sessionId);
    try {
      await closeInspectionSessionOnce(
        sessionId,
        closingSessionIdsRef.current,
        closingSessionTasksRef.current,
      );
      dispatch({ type: "workspace/set-error", error: null });
      dispatch({ type: "tab/close", tabId });
    } catch (error) {
      dispatch({
        type: "workspace/set-error",
        error: errorMessage(error),
        category: "sessionLifecycle",
      });
    }
  }, [
    closingSessionIdsRef,
    closingSessionTasksRef,
    discardSessionRequests,
    dispatch,
    workspaceRef,
  ]);

  return {
    loadWorkspaceEntries,
    pickWorkspaceRoot,
    removeWorkspaceRoot,
    activateWorkspaceEntry,
    openFile,
    openLatestRevision,
    closeTab,
  };
}

function fixedPaneId(
  workspace: InspectorWorkspaceState,
  preferredPaneId: string,
) {
  return workspace.panes[preferredPaneId]
    ? preferredPaneId
    : getLeafPaneIds(workspace.layout)[0];
}

function closeInspectionSessionOnce(
  sessionId: string,
  closingSessionIds: Set<string>,
  closingSessionTasks: Map<string, Promise<void>>,
): Promise<void> {
  const existing = closingSessionTasks.get(sessionId);
  if (existing) return existing;
  closingSessionIds.add(sessionId);
  const task = inspectorApi.closeInspectionSession(sessionId)
    .then(() => undefined)
    .finally(() => {
      closingSessionIds.delete(sessionId);
      closingSessionTasks.delete(sessionId);
    });
  closingSessionTasks.set(sessionId, task);
  return task;
}
