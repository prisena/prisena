import { useCallback, useEffect, useRef, type RefObject } from "react";
import { createOpenRequestId, inspectorApi, isTauri } from "../api";
import { connectConnectionRegistryChanges } from "../connectionRegistryEvents";
import { errorMessage } from "../shared/errors";
import type {
  FileOverview,
  InspectionRoute,
  WorkspaceEntryActivationOptions,
} from "../types";
import {
  avroRoute,
  csvRoute,
  icebergRoute,
  deltaRoute,
  hudiRoute,
  orcRoute,
  paimonRoute,
  parquetRoute,
  routeForLatestRevision,
} from "./inspectionRoute";
import { getLeafPaneIds } from "./layoutTree";
import {
  monitorOpenAttempt,
  waitForOpenAttemptPoll,
} from "./openAttemptMonitor";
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

/**
 * Which command opens one table member as its own Target.
 *
 * Paimon keeps its own, because its references are minted by the Paimon walk
 * and its command resolves remote children through the table's own closure.
 * Every other table format mints members through the shared table-member seam —
 * and naming only Iceberg here is exactly how Delta and Hudi members came to be
 * sent to a command that refuses any Session that is not a Paimon table, so
 * their "Open as independent target" could never do anything but fail.
 */
export function memberOpenSeam(
  targetKind: FileOverview["targetKind"] | undefined,
): "paimonDataFile" | "tableMember" {
  return targetKind === "paimonTable" ? "paimonDataFile" : "tableMember";
}

export function useWorkspaceSources({
  workspaceRef,
  dispatch,
  initializeSession,
}: {
  workspaceRef: RefObject<InspectorWorkspaceState>;
  dispatch: WorkspaceDispatch;
  initializeSession(sessionId: string, route: InspectionRoute): Promise<void>;
}) {
  const workspaceRootRemovalSequenceRef = useRef(0);
  const sessionCloseSequenceRef = useRef(0);
  const workspaceEntryRequestSequenceRef = useRef(0);
  const nativeRootSyncSequenceRef = useRef(0);
  const openAttemptMonitorSequenceRef = useRef(0);
  const pendingOpenCancellationRef = useRef<{
    openRequestId: string;
    outcome: Promise<boolean>;
  } | null>(null);

  useEffect(() => () => {
    openAttemptMonitorSequenceRef.current += 1;
  }, []);

  const recognizeWorkspaceEntries = useCallback(async (
    rootId: string,
    generation: number,
  ) => {
    try {
      let remaining = 1;
      while (remaining > 0) {
        const current = workspaceRef.current.workspaceRoot;
        if (
          !current
          || current.root.rootId !== rootId
          || (current.generation !== null && current.generation !== generation)
        ) return;
        const batch = await inspectorApi.recognizeWorkspaceEntries(rootId, generation);
        dispatch({ type: "workspace-entry/recognition-succeeded", batch });
        remaining = batch.remaining;
        if (batch.items.length === 0 && remaining > 0) return;
      }
    } catch (error) {
      const current = workspaceRef.current.workspaceRoot;
      if (current?.root.rootId !== rootId || current.generation !== generation) return;
      dispatch({
        type: "workspace/set-error",
        error: errorMessage(error),
        category: "workspaceDiscovery",
      });
    }
  }, [dispatch, workspaceRef]);

  const startTrackedOpen = useCallback(() => {
    const openRequestId = createOpenRequestId();
    if (!dispatch({ type: "workspace/open-started", openRequestId })) return null;
    pendingOpenCancellationRef.current = null;
    const sequence = ++openAttemptMonitorSequenceRef.current;
    if (isTauri()) {
      void monitorOpenAttempt(openRequestId, {
        isCurrent: () => {
          const state = workspaceRef.current;
          return openAttemptMonitorSequenceRef.current === sequence
            && state.opening
            && state.openAttempt?.openRequestId === openRequestId;
        },
        wait: waitForOpenAttemptPoll,
        read: (currentOpenRequestId) => (
          inspectorApi.getOpenAttempt(currentOpenRequestId)
        ),
        publish: (snapshot) => {
          dispatch({
            type: "workspace/open-progress",
            openRequestId,
            snapshot,
          });
        },
      });
    }
    return openRequestId;
  }, [dispatch, workspaceRef]);

  const finishTrackedOpenFailure = useCallback(async (
    openRequestId: string,
    error: unknown,
  ) => {
    const pendingCancellation = pendingOpenCancellationRef.current;
    const cancellationAccepted = pendingCancellation?.openRequestId === openRequestId
      ? await pendingCancellation.outcome
      : false;
    const attempt = workspaceRef.current.openAttempt;
    const cancellationWon = attempt?.openRequestId === openRequestId
      && (
        cancellationAccepted
        || attempt.cancelRequest === "accepted"
        || attempt.snapshot?.status === "canceling"
        || attempt.snapshot?.status === "canceled"
        || attempt.snapshot?.progress.cancelRequested === true
      );
    dispatch(cancellationWon
      ? { type: "workspace/open-cancelled" }
      : { type: "workspace/open-failed", error: errorMessage(error) });
    if (pendingOpenCancellationRef.current?.openRequestId === openRequestId) {
      pendingOpenCancellationRef.current = null;
    }
  }, [dispatch, workspaceRef]);

  const cancelCurrentOpenAttempt = useCallback(async () => {
    const attempt = workspaceRef.current.openAttempt;
    if (!attempt?.snapshot) return;
    const openRequestId = attempt.openRequestId;
    if (!dispatch({
      type: "workspace/open-cancel-requested",
      openRequestId,
    })) return;
    const outcome = inspectorApi.cancelOpenAttempt(openRequestId).then(
      (accepted) => accepted,
      () => false,
    );
    pendingOpenCancellationRef.current = { openRequestId, outcome };
    const accepted = await outcome;
    dispatch({
      type: "workspace/open-cancel-result",
      openRequestId,
      accepted,
    });
  }, [dispatch, workspaceRef]);

  const loadWorkspaceEntries = useCallback(async (
    rootId: string,
    parentEntryId?: string,
    cursor?: string,
  ) => {
    workspaceEntryRequestSequenceRef.current += 1;
    const requestId = `workspace-entry-${workspaceEntryRequestSequenceRef.current}`;
    if (!dispatch({
      type: "workspace-entry/load-started",
      rootId,
      parentEntryId,
      cursor,
      requestId,
    })) return;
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
      void recognizeWorkspaceEntries(rootId, page.generation);
    } catch (error) {
      dispatch({
        type: "workspace-entry/load-failed",
        rootId,
        parentEntryId,
        requestId,
        error: errorMessage(error),
      });
    }
  }, [dispatch, recognizeWorkspaceEntries]);

  const pickWorkspaceRoot = useCallback(async () => {
    nativeRootSyncSequenceRef.current += 1;
    if (!dispatch({ type: "workspace/open-started" })) return;
    try {
      const picked = await inspectorApi.pickWorkspaceRoot();
      if (picked.kind !== "boundCaller") {
        dispatch({ type: "workspace/open-cancelled" });
        return;
      }
      dispatch({ type: "workspace-root/added", root: picked.root });
      void loadWorkspaceEntries(picked.root.rootId);
    } catch (error) {
      dispatch({ type: "workspace/open-failed", error: errorMessage(error) });
    }
  }, [dispatch, loadWorkspaceEntries]);

  const openMountedRoot = useCallback(async (
    mountId: string,
    disposition: "focusOrOpen" | "newWindow",
  ) => {
    nativeRootSyncSequenceRef.current += 1;
    if (!dispatch({ type: "workspace/open-started" })) return;
    try {
      const opened = await inspectorApi.openMountedRoot(mountId, disposition);
      if (opened.kind !== "boundCaller") {
        dispatch({ type: "workspace/open-cancelled" });
        return;
      }
      dispatch({ type: "workspace-root/added", root: opened.root });
      void loadWorkspaceEntries(opened.root.rootId);
    } catch (error) {
      dispatch({ type: "workspace/open-failed", error: errorMessage(error) });
    }
  }, [dispatch, loadWorkspaceEntries]);

  const synchronizeWindowWorkspaceRoot = useCallback(async () => {
    nativeRootSyncSequenceRef.current += 1;
    const sequence = nativeRootSyncSequenceRef.current;
    try {
      const root = await inspectorApi.getWindowWorkspaceRoot();
      if (nativeRootSyncSequenceRef.current !== sequence) return;
      const previousRootId = workspaceRef.current.workspaceRoot?.root.rootId ?? null;
      const changed = dispatch({
        type: "workspace-root/native-synchronized",
        root,
      });
      if (changed && root && root.rootId !== previousRootId) {
        void loadWorkspaceEntries(root.rootId);
      }
    } catch (error) {
      if (nativeRootSyncSequenceRef.current !== sequence) return;
      dispatch({
        type: "workspace/set-error",
        error: errorMessage(error),
        category: "workspaceDiscovery",
      });
    }
  }, [dispatch, loadWorkspaceEntries, workspaceRef]);

  useEffect(() => {
    let admitted = true;
    let disconnect: (() => void) | null = null;
    void synchronizeWindowWorkspaceRoot();
    if (isTauri()) {
      void connectConnectionRegistryChanges(() => {
        if (admitted) void synchronizeWindowWorkspaceRoot();
      }).then((registeredDisconnect) => {
        if (admitted) disconnect = registeredDisconnect;
        else registeredDisconnect();
      }).catch((error) => {
        if (!admitted) return;
        dispatch({
          type: "workspace/set-error",
          error: errorMessage(error),
          category: "workspaceDiscovery",
        });
      });
    }
    return () => {
      admitted = false;
      nativeRootSyncSequenceRef.current += 1;
      disconnect?.();
    };
  }, [dispatch, synchronizeWindowWorkspaceRoot]);

  const removeWorkspaceRoot = useCallback(async (rootId: string) => {
    nativeRootSyncSequenceRef.current += 1;
    workspaceRootRemovalSequenceRef.current += 1;
    const requestId = `workspace-root-removal-${workspaceRootRemovalSequenceRef.current}`;
    if (!dispatch({
      type: "workspace-root/removal-started",
      rootId,
      requestId,
    })) return false;
    try {
      const removed = await inspectorApi.removeWorkspaceRoot(rootId);
      if (!removed) {
        dispatch({
          type: "workspace-root/removal-failed",
          rootId,
          requestId,
          error: "Workspace Root was already unavailable",
        });
        return false;
      }
      dispatch({ type: "workspace-root/removal-succeeded", rootId, requestId });
      return true;
    } catch (error) {
      dispatch({
        type: "workspace-root/removal-failed",
        rootId,
        requestId,
        error: errorMessage(error),
      });
      return false;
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
    const openRequestId = startTrackedOpen();
    if (!openRequestId) return;
    try {
      let activation = await inspectorApi.activateWorkspaceEntry(
        rootId,
        entryId,
        requestedMode,
        openRequestId,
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
        );
        if (target) {
          dispatch({
            type: "workspace-entry/focus-existing",
            sessionIds: activation.sessionIds,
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
          openRequestId,
        );
      }
      if (activation.kind !== "opened") {
        throw new Error("Fresh Workspace activation did not open a Session");
      }
      // The Route has to match what was opened. A Parquet-shaped Route on a
      // Paimon target initialises down the Parquet path and never asks for the
      // table's manifests, which then reads as a table that has none.
      const route = overviewRoute(activation.overview);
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
      await finishTrackedOpenFailure(openRequestId, error);
    }
  }, [
    dispatch,
    finishTrackedOpenFailure,
    initializeSession,
    startTrackedOpen,
    workspaceRef,
  ]);

  const openFile = useCallback(async () => {
    const targetPaneId = fixedPaneId(
      workspaceRef.current,
      workspaceRef.current.activePaneId,
    );
    const openRequestId = startTrackedOpen();
    if (!openRequestId) return;
    try {
      const picked = await inspectorApi.pickParquet(openRequestId);
      if (picked.canceled || !picked.file) {
        dispatch({ type: "workspace/open-cancelled" });
        return;
      }
      const route = overviewRoute(picked.file);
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
      await finishTrackedOpenFailure(openRequestId, error);
    }
  }, [dispatch, finishTrackedOpenFailure, initializeSession, startTrackedOpen, workspaceRef]);

  const openPaimonTable = useCallback(async () => {
    const targetPaneId = fixedPaneId(
      workspaceRef.current,
      workspaceRef.current.activePaneId,
    );
    const openRequestId = startTrackedOpen();
    if (!openRequestId) return;
    try {
      const picked = await inspectorApi.pickPaimonTable(openRequestId);
      if (picked.canceled || !picked.file) {
        dispatch({ type: "workspace/open-cancelled" });
        return;
      }
      const route = overviewRoute(picked.file);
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
      await finishTrackedOpenFailure(openRequestId, error);
    }
  }, [dispatch, finishTrackedOpenFailure, initializeSession, startTrackedOpen, workspaceRef]);

  const openIcebergTable = useCallback(async () => {
    const targetPaneId = fixedPaneId(
      workspaceRef.current,
      workspaceRef.current.activePaneId,
    );
    const openRequestId = startTrackedOpen();
    if (!openRequestId) return;
    try {
      const picked = await inspectorApi.pickIcebergTable(openRequestId);
      if (picked.canceled || !picked.file) {
        dispatch({ type: "workspace/open-cancelled" });
        return;
      }
      const route = overviewRoute(picked.file);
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
      await finishTrackedOpenFailure(openRequestId, error);
    }
  }, [dispatch, finishTrackedOpenFailure, initializeSession, startTrackedOpen, workspaceRef]);

  const openDeltaTable = useCallback(async () => {
    const targetPaneId = fixedPaneId(workspaceRef.current, workspaceRef.current.activePaneId);
    const openRequestId = startTrackedOpen(); if (!openRequestId) return;
    try {
      const picked = await inspectorApi.pickDeltaTable(openRequestId);
      if (picked.canceled || !picked.file) { dispatch({ type: "workspace/open-cancelled" }); return; }
      const route = overviewRoute(picked.file);
      dispatch({ type: "session/opened", placement: { kind: "pane", paneId: targetPaneId }, session: { overview: picked.file, openedAt: new Date().toISOString(), route } });
      void initializeSession(picked.file.sessionId, route);
    } catch (error) { await finishTrackedOpenFailure(openRequestId, error); }
  }, [dispatch, finishTrackedOpenFailure, initializeSession, startTrackedOpen, workspaceRef]);
  const openHudiTable=useCallback(async()=>{const targetPaneId=fixedPaneId(workspaceRef.current,workspaceRef.current.activePaneId),openRequestId=startTrackedOpen();if(!openRequestId)return;try{const picked=await inspectorApi.pickHudiTable(openRequestId);if(picked.canceled||!picked.file){dispatch({type:"workspace/open-cancelled"});return}const route=overviewRoute(picked.file);dispatch({type:"session/opened",placement:{kind:"pane",paneId:targetPaneId},session:{overview:picked.file,openedAt:new Date().toISOString(),route}});void initializeSession(picked.file.sessionId,route)}catch(error){await finishTrackedOpenFailure(openRequestId,error)}},[dispatch,finishTrackedOpenFailure,initializeSession,startTrackedOpen,workspaceRef]);

  const openOrc = useCallback(async () => {
    const targetPaneId = fixedPaneId(
      workspaceRef.current,
      workspaceRef.current.activePaneId,
    );
    const openRequestId = startTrackedOpen();
    if (!openRequestId) return;
    try {
      const picked = await inspectorApi.pickOrc(openRequestId);
      if (picked.canceled || !picked.file) {
        dispatch({ type: "workspace/open-cancelled" });
        return;
      }
      const route = overviewRoute(picked.file);
      dispatch({
        type: "session/opened",
        placement: { kind: "pane", paneId: targetPaneId },
        session: { overview: picked.file, openedAt: new Date().toISOString(), route },
      });
      void initializeSession(picked.file.sessionId, route);
    } catch (error) {
      await finishTrackedOpenFailure(openRequestId, error);
    }
  }, [dispatch, finishTrackedOpenFailure, initializeSession, startTrackedOpen, workspaceRef]);

  const openAvro = useCallback(async () => {
    const targetPaneId = fixedPaneId(workspaceRef.current, workspaceRef.current.activePaneId);
    const openRequestId = startTrackedOpen();
    if (!openRequestId) return;
    try {
      const picked = await inspectorApi.pickAvro(openRequestId);
      if (picked.canceled || !picked.file) {
        dispatch({ type: "workspace/open-cancelled" });
        return;
      }
      const route = overviewRoute(picked.file);
      dispatch({
        type: "session/opened",
        placement: { kind: "pane", paneId: targetPaneId },
        session: { overview: picked.file, openedAt: new Date().toISOString(), route },
      });
      void initializeSession(picked.file.sessionId, route);
    } catch (error) {
      await finishTrackedOpenFailure(openRequestId, error);
    }
  }, [dispatch, finishTrackedOpenFailure, initializeSession, startTrackedOpen, workspaceRef]);

  const openCsv = useCallback(async () => {
    const targetPaneId = fixedPaneId(workspaceRef.current, workspaceRef.current.activePaneId);
    const openRequestId = startTrackedOpen();
    if (!openRequestId) return;
    try {
      const picked = await inspectorApi.pickCsv(openRequestId);
      if (picked.canceled || !picked.file) {
        dispatch({ type: "workspace/open-cancelled" });
        return;
      }
      const route = overviewRoute(picked.file);
      dispatch({
        type: "session/opened",
        placement: { kind: "pane", paneId: targetPaneId },
        session: { overview: picked.file, openedAt: new Date().toISOString(), route },
      });
      void initializeSession(picked.file.sessionId, route);
    } catch (error) {
      await finishTrackedOpenFailure(openRequestId, error);
    }
  }, [dispatch, finishTrackedOpenFailure, initializeSession, startTrackedOpen, workspaceRef]);

  /** Generated targets enter the same tracked Open and File Tab lifecycle as picked files. */
  const openGeneratedTarget = useCallback(async (jobId: string, outputId: string) => {
    const targetPaneId = fixedPaneId(workspaceRef.current, workspaceRef.current.activePaneId);
    const openRequestId = startTrackedOpen();
    if (!openRequestId) return;
    try {
      const overview = await inspectorApi.openGeneratedTarget(jobId, outputId, openRequestId);
      const route = overviewRoute(overview);
      dispatch({
        type: "session/opened", placement: { kind: "pane", paneId: targetPaneId },
        session: { overview, openedAt: new Date().toISOString(), route },
      });
      void initializeSession(overview.sessionId, route);
    } catch (error) { await finishTrackedOpenFailure(openRequestId, error); }
  }, [dispatch, finishTrackedOpenFailure, initializeSession, startTrackedOpen, workspaceRef]);

  /** Open a table data file through its walk-minted format-specific Target. */
  const openDataFileAsTarget = useCallback(async (
    sessionId: string,
    fileReference: string,
  ) => {
    const targetPaneId = fixedPaneId(
      workspaceRef.current,
      workspaceRef.current.activePaneId,
    );
    const openRequestId = startTrackedOpen();
    if (!openRequestId) return;
    try {
      const sourceKind = workspaceRef.current.sessions[sessionId]?.overview.targetKind;
      const overview = memberOpenSeam(sourceKind) === "paimonDataFile"
        ? await inspectorApi.openPaimonDataFileAsTarget(
            sessionId,
            fileReference,
            openRequestId,
          )
        : await inspectorApi.openTableMemberAsTarget(
            sessionId,
            fileReference,
            openRequestId,
          );
      const route = overviewRoute(overview);
      dispatch({
        type: "session/opened",
        placement: { kind: "pane", paneId: targetPaneId },
        session: {
          overview,
          openedAt: new Date().toISOString(),
          route,
        },
      });
      void initializeSession(overview.sessionId, route);
    } catch (error) {
      await finishTrackedOpenFailure(openRequestId, error);
    }
  }, [dispatch, finishTrackedOpenFailure, initializeSession, startTrackedOpen, workspaceRef]);

  const openLatestRevision = useCallback(async (
    sourceTabId: string,
    placement: "current" | "other-column",
  ) => {
    const sourceTab = getTabState(workspaceRef.current, sourceTabId);
    if (!sourceTab || sourceTab.kind === "generation") return;
    const sourceSessionId = sourceTab.sessionId;
    const source = getSessionState(workspaceRef.current, sourceSessionId);
    if (!source || source.closeRequest) return;
    const originPaneId = fixedPaneId(
      workspaceRef.current,
      findTabPaneId(workspaceRef.current, sourceTabId)
        ?? workspaceRef.current.activePaneId,
    );
    const fixedPlacement = placement === "other-column"
      ? { kind: "other-column" as const, originPaneId }
      : { kind: "pane" as const, paneId: originPaneId };
    const openRequestId = startTrackedOpen();
    if (!openRequestId) return;
    try {
      const overview = await inspectorApi.openLatestRevision(
        sourceSessionId,
        openRequestId,
      );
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
      await finishTrackedOpenFailure(openRequestId, error);
    }
  }, [
    dispatch,
    finishTrackedOpenFailure,
    initializeSession,
    startTrackedOpen,
    workspaceRef,
  ]);

  const closeTab = useCallback(async (tabId: string) => {
    const snapshot = workspaceRef.current;
    const tab = getTabState(snapshot, tabId);
    if (!tab) return;
    // A generation Tab holds nothing native: closing it is one reducer step.
    if (tab.kind === "generation") {
      if (!snapshot.opening) dispatch({ type: "tab/close", tabId });
      return;
    }
    const sessionId = tab.sessionId;
    if (
      snapshot.opening
      || snapshot.runningSessionId === sessionId
      || !getSessionState(snapshot, sessionId)
    ) return;
    if (sessionTabReferenceCount(snapshot, sessionId) > 1) {
      dispatch({ type: "tab/close", tabId });
      return;
    }
    sessionCloseSequenceRef.current += 1;
    const requestId = `session-close-${sessionCloseSequenceRef.current}`;
    if (!dispatch({
      type: "session/close-started",
      sessionId,
      tabId,
      requestId,
    })) return;
    try {
      await inspectorApi.closeInspectionSession(sessionId);
      dispatch({
        type: "session/close-succeeded",
        sessionId,
        tabId,
        requestId,
      });
    } catch (error) {
      dispatch({
        type: "session/close-failed",
        sessionId,
        tabId,
        requestId,
        error: errorMessage(error),
      });
    }
  }, [
    dispatch,
    workspaceRef,
  ]);

  return {
    loadWorkspaceEntries,
    pickWorkspaceRoot,
    openMountedRoot,
    cancelCurrentOpenAttempt,
    removeWorkspaceRoot,
    activateWorkspaceEntry,
    openFile,
    openOrc,
    openAvro,
    openCsv,
    openPaimonTable,
    openIcebergTable,
    openDeltaTable,
    openHudiTable,
    openGeneratedTarget,
    openDataFileAsTarget,
    openLatestRevision,
    closeTab,
  };
}

/** The Route a freshly opened target starts on, matched to its kind. */
function overviewRoute(overview: FileOverview): InspectionRoute {
  return {
    root: "file",
    file: overview.targetKind === "paimonTable"
      ? paimonRoute({ page: "overview" })
      : overview.targetKind === "icebergTable"
        ? icebergRoute({ page: "overview" })
      : overview.targetKind === "deltaTable"
        ? deltaRoute({ page: "overview" })
      : overview.targetKind === "hudiTable"
        ? hudiRoute({page:"overview"})
      : overview.targetKind === "orcFile"
        ? orcRoute({ page: "overview" })
        : overview.targetKind === "avroFile"
          ? avroRoute({ page: "overview" })
          : overview.targetKind === "csvFile"
            ? csvRoute({ page: "overview" })
        : parquetRoute({ page: "overview" }),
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
