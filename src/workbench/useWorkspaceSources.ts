import { useCallback, useEffect, useRef, type RefObject } from "react";
import { createOpenRequestId, inspectorApi, isTauri } from "../api";
import { nativeStorageBrowserEnabled, subscribeNativeBrowserRoot } from "../api/nativeInspectorApi";
import {
  enabledPluginPerformanceContext,
  observePluginPerformance,
  pluginPerformanceNow,
} from "../api/pluginPerformance";
import { pluginRenderPerformance } from "../api/pluginRenderPerformance";
import { connectConnectionRegistryChanges } from "../connectionRegistryEvents";
import { useI18n } from "../i18n";
import { errorMessage } from "../shared/errors";
import { MAX_WINDOW_PENDING_OPENS } from "../shared/openPolicy";
import type {
  DocumentOverview,
  InspectionRoute,
  OpeningTarget,
  SourceOpenPresentation,
  StorageBrowserOpenOptions,
  SourceOpenResult,
  TargetKind,
  WorkspaceEntryActivationOptions,
} from "../types";
import type { PickResult } from "../api/types";
import { targetKindOfFormat, type FormatId } from "../formats/frontend/catalog";
import { openableFormatManifests } from "../formats/frontend/targetPresentation";
import { overviewFileRoute, routeForLatestRevision } from "./inspectionRoute";
import { getLeafPaneIds } from "./layoutTree";
import {
  monitorOpenRequests,
  waitForOpenAttemptPoll,
} from "./openAttemptMonitor";
import {
  findRunOnlyActivationSession,
  findTabPaneId,
  findWorkspaceActivationSession,
  getSessionState,
  getTabState,
  resolveWorkspaceEntryPlacement,
  sessionTabReferenceCount,
} from "./workspaceSelectors";
import {
  EMPTY_OPENING_TARGET,
  isSessionTab,
  type InspectorWorkspaceState,
  type SessionOpenPlacement,
} from "./workspaceState";
import type { WorkspaceDispatch } from "./useWorkspaceReducer";
import {
  cancelSessionQuery,
  executeSessionQuery,
  releaseSessionQuery,
  SELECT_ALL_SQL,
  sessionQuerySettled,
} from "./queryExecution";
import { runStateIsPending } from "./runRecords";
import { notePriorSqlDraft } from "../components/sql-editor/sqlDraftHistory";
import { browserOpenFailureKey, openCopyFailureKey } from "../components/explorer/storageBrowserRows";
import { FormatJobFailure, hostRefusalCode } from "../api/formatOperation";
import { openCopyFailureCode } from "../api/openCopyFailure";
import { capturedCopyServer } from "./sourceAccessPresentation";
import { isRequestableCallability, useFormatCapabilities } from "../formats/frontend";

export function useWorkspaceSources({
  workspaceRef,
  dispatch,
  initializeSession,
}: {
  workspaceRef: RefObject<InspectorWorkspaceState>;
  dispatch: WorkspaceDispatch;
  initializeSession(sessionId: string, route: InspectionRoute): Promise<void>;
}) {
  // The one sentence this controller owns: the reducer enforces the pending
  // bound but cannot translate its outcome, and native never sees the request.
  const { t, formats } = useI18n();
  const formatCapabilities = useFormatCapabilities();
  const workspaceRootRemovalSequenceRef = useRef(0);
  const sessionCloseSequenceRef = useRef(0);
  const workspaceEntryRequestSequenceRef = useRef(0);
  const nativeRootSyncSequenceRef = useRef(0);
  const pendingOpenCancellationRef = useRef(new Map<string, Promise<boolean>>());
  const unregisteredOpenCancellationRef = useRef(new Set<string>());
  /**
   * The failed Tab a Retry is re-entering, between arming it and the Open that
   * consumes it.
   *
   * Armed only by `retryFailedOpen` and read-and-cleared only by
   * `startTrackedOpen`, which every Open origin reaches in its synchronous
   * prefix — so in the ordinary case the pair is one uninterruptible turn. A
   * delegate that returns before reaching `startTrackedOpen` would otherwise
   * leave it armed in wall-clock time, and the next Open of any origin would
   * take the failed Tab's slot and erase its reason. `retryFailedOpen` clears
   * it in a `finally` rather than on each known early return, because the
   * delegates it calls are free to grow new ones.
   */
  const retryTabRef = useRef<string | undefined>(undefined);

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

  const sendCancellation = useCallback(async (openRequestId: string) => {
    const outcome = inspectorApi.cancelOpenRequest(openRequestId).then((outcome) => {
      if (outcome === "notRegistered") {
        unregisteredOpenCancellationRef.current.add(openRequestId);
        return false;
      }
      unregisteredOpenCancellationRef.current.delete(openRequestId);
      const accepted = outcome === "accepted" || outcome === "alreadyRequested";
      dispatch({ type: "workspace/open-cancel-result", openRequestId, accepted });
      return accepted;
    }, () => {
      // Transport failure is not a native refusal. Retry while the exact request lives.
      unregisteredOpenCancellationRef.current.add(openRequestId);
      return false;
    });
    pendingOpenCancellationRef.current.set(openRequestId, outcome);
    return outcome;
  }, [dispatch]);

  useEffect(() => {
    let current = true;
    void monitorOpenRequests({
      isCurrent: () => current,
      ids: () => {
        const ids = Object.keys(workspaceRef.current.openAttempts);
        for (const id of pendingOpenCancellationRef.current.keys()) if (!ids.includes(id)) pendingOpenCancellationRef.current.delete(id);
        for (const id of unregisteredOpenCancellationRef.current) if (!ids.includes(id)) unregisteredOpenCancellationRef.current.delete(id);
        return ids;
      },
      wait: waitForOpenAttemptPoll,
      read: (ids) => inspectorApi.getOpenRequests(ids),
      publish: (snapshot) => {
        const openRequestId = snapshot.openRequestId;
        dispatch({ type: "workspace/open-progress", openRequestId, snapshot });
        if (unregisteredOpenCancellationRef.current.delete(openRequestId)) void sendCancellation(openRequestId);
      },
    });
    return () => { current = false; };
  }, [dispatch, sendCancellation, workspaceRef]);

  const startTrackedOpen = useCallback((
    target: OpeningTarget = EMPTY_OPENING_TARGET,
    placement: SessionOpenPlacement = "current",
    feedbackProviderId?: string,
    feedbackEpochReference?: string,
  ) => {
    const openRequestId = createOpenRequestId();
    const feedbackContext = target.targetKind !== null
      && target.replay?.kind === "latestRevision"
      ? enabledPluginPerformanceContext("open", feedbackProviderId, openRequestId,
        feedbackEpochReference)
      : undefined;
    const feedbackKey = `feedback:${openRequestId}`;
    pluginRenderPerformance.arm(feedbackContext,
      { key: feedbackKey, kind: "feedback" }, pluginPerformanceNow(feedbackContext));
    const replaceTabId = retryTabRef.current;
    retryTabRef.current = undefined;
    // The reducer is the admission authority; a refused dispatch is the pending
    // bound, since the id is freshly minted and cannot already be registered.
    // The click is never silently discarded — see MULTI_SOURCE_OPEN_PLAN.md.
    if (!dispatch({ type: "workspace/open-started", openRequestId, target, placement, replaceTabId })) {
      pluginRenderPerformance.expire(feedbackKey, "admissionRejected", "failed");
      dispatch({
        type: "workspace/set-error",
        error: t("workspace.openTooManyPending", { limit: formats.number(MAX_WINDOW_PENDING_OPENS) }),
        category: "sourceOpen",
      });
      return null;
    }
    return openRequestId;
  }, [dispatch, formats, t]);

  const finishTrackedOpenFailure = useCallback(async (openRequestId: string, error: unknown) => {
    const accepted = await pendingOpenCancellationRef.current.get(openRequestId);
    const attempt = workspaceRef.current.openAttempts[openRequestId];
    if (!attempt) return;
    const canceled = accepted || attempt.cancelRequest === "accepted" || attempt.snapshot?.status === "canceled";
    pluginRenderPerformance.expire(`feedback:${openRequestId}`,
      canceled ? "requestCanceled" : "requestFailed", canceled ? "canceled" : "failed");
    dispatch(canceled ? { type: "workspace/open-cancelled", openRequestId }
      : { type: "workspace/open-failed", openRequestId, error: errorMessage(error) });
    pendingOpenCancellationRef.current.delete(openRequestId);
    unregisteredOpenCancellationRef.current.delete(openRequestId);
  }, [dispatch, workspaceRef]);

  const cancelCurrentOpenAttempt = useCallback(async (openRequestId: string, close = false) => {
    if (!workspaceRef.current.openAttempts[openRequestId]) return;
    dispatch({ type: "workspace/open-cancel-requested", openRequestId, close });
    await sendCancellation(openRequestId);
  }, [dispatch, sendCancellation, workspaceRef]);

  const publishOpened = useCallback(async (action: Extract<import("./workspaceActions").InspectorWorkspaceAction, { type: "session/opened" }>) => {
    const id = action.openRequestId;
    const publish = () => {
      if (id) pluginRenderPerformance.expire(`feedback:${id}`, "feedbackSuperseded", "canceled");
      const overview = action.session.overview;
      const context = id
        ? enabledPluginPerformanceContext("open", overview.worker?.workerGroupId, id,
          overview.worker?.epochReference)
        : undefined;
      const startedAt = pluginPerformanceNow(context);
      pluginRenderPerformance.arm(context, { key: overview.sessionId }, startedAt);
      const published = dispatch(action);
      observePluginPerformance(context, "statePublish", startedAt,
        { outcome: published ? "observed" : "failed" });
      if (!published) pluginRenderPerformance.expire(overview.sessionId, "publicationRejected", "failed");
      return published;
    };
    if (!id) return publish();
    await pendingOpenCancellationRef.current.get(id);
    const request = workspaceRef.current.openAttempts[id];
    if (!request || request.closeRequested) {
      pluginRenderPerformance.expire(`feedback:${id}`, "requestCanceled", "canceled");
      // Publication may have won cancellation. Release this new, unattached Session.
      try {
        await inspectorApi.closeInspectionSession(action.session.overview.sessionId);
        dispatch({ type: "workspace/open-cancelled", openRequestId: id });
        return false;
      } catch (error) {
        // Retain a handle the user can close if native release failed.
        if (request) publish();
        dispatch({ type: "workspace/set-error", error: errorMessage(error), category: "sessionLifecycle" });
        return false;
      }
    }
    pendingOpenCancellationRef.current.delete(id);
    unregisteredOpenCancellationRef.current.delete(id);
    return publish();
  }, [dispatch, workspaceRef]);

  /** A focus reply borrows an existing Session; cancellation must not close it. */
  const resolveFocusedOpen = useCallback(async (
    openRequestId: string,
    result: Extract<SourceOpenResult, { kind: "focusSession" }>,
  ) => {
    await pendingOpenCancellationRef.current.get(openRequestId);
    const current = workspaceRef.current;
    if (!current.openAttempts[openRequestId]) return;
    const sessionId = result.attachment.sessionHandle;
    const existing = current.sessions[sessionId];
    if (!existing || existing.closeRequest !== null) throw new Error("connectionChanged");
    const pending = Object.values(current.tabs).find((tab) => tab.kind === "opening" && tab.openRequestId === openRequestId);
    const paneId = pending ? findTabPaneId(current, pending.id) ?? current.activePaneId : current.activePaneId;
    const target = findWorkspaceActivationSession(current, [sessionId], existing.overview.sourceRevision, paneId);
    const resolved = target
      ? dispatch({ type: "workspace/open-resolved-existing", openRequestId, targetTabId: target.tabId })
      : dispatch({ type: "workspace/open-resolved-run-only", openRequestId, sessionId, route: overviewRoute(existing.overview) });
    if (!resolved) throw new Error("connectionChanged");
    pluginRenderPerformance.expire(`feedback:${openRequestId}`, "feedbackSuperseded", "observed");
    pendingOpenCancellationRef.current.delete(openRequestId);
    unregisteredOpenCancellationRef.current.delete(openRequestId);
  }, [dispatch, workspaceRef]);

  const loadWorkspaceEntries = useCallback(async (
    rootId: string,
    parentEntryId?: string,
    cursor?: string,
  ) => {
    try {
      if (await nativeStorageBrowserEnabled()) return;
    } catch {
      dispatch({ type: "workspace/set-error", error: t("storageBrowser.failure.transport"), category: "workspaceDiscovery" });
      return;
    }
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
  }, [dispatch, recognizeWorkspaceEntries, t]);

  const pickWorkspaceRoot = useCallback(async () => {
    nativeRootSyncSequenceRef.current += 1;
    if (!dispatch({ type: "workspace-root/selection-started" })) return;
    try {
      const picked = await inspectorApi.pickWorkspaceRoot();
      if (picked.kind !== "boundCaller") {
        dispatch({ type: "workspace-root/selection-cancelled" });
        return;
      }
      dispatch({ type: "workspace-root/added", root: picked.root });
      void loadWorkspaceEntries(picked.root.rootId);
    } catch (error) {
      dispatch({ type: "workspace-root/selection-failed", error: errorMessage(error) });
    }
  }, [dispatch, loadWorkspaceEntries]);

  const openMountedRoot = useCallback(async (
    mountId: string,
    disposition: "focusOrOpen" | "newWindow",
  ) => {
    nativeRootSyncSequenceRef.current += 1;
    if (!dispatch({ type: "workspace-root/selection-started" })) return;
    try {
      const opened = await inspectorApi.openMountedRoot(mountId, disposition);
      if (opened.kind !== "boundCaller") {
        dispatch({ type: "workspace-root/selection-cancelled" });
        return;
      }
      dispatch({ type: "workspace-root/added", root: opened.root });
      void loadWorkspaceEntries(opened.root.rootId);
    } catch (error) {
      dispatch({ type: "workspace-root/selection-failed", error: errorMessage(error) });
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
    const disconnectBrowser = subscribeNativeBrowserRoot(() => {
      if (admitted) void synchronizeWindowWorkspaceRoot();
    });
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
      disconnectBrowser();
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

  /**
   * Query Current File goes through the editor (ADR-0180 decision 4): its
   * draft becomes `SELECT * FROM data` as one undoable edit, then it starts
   * a Run as Run does. A Session whose Run is still going keeps its draft.
   */
  const queryOpenedEntry = useCallback(async (sessionId: string, tabId: string) => {
    const current = workspaceRef.current;
    if (current.sessions[sessionId]?.inFlight || current.runningSessionIds.includes(sessionId)) {
      dispatch({ type: "workspace/set-error", category: "query", error: t("query.quickRunBusy") });
      return;
    }
    // One undoable edit of the draft; the editor page shows only when this
    // File Tab is the one in front, so a reader who moved on keeps their Tab.
    notePriorSqlDraft(sessionId, current.sessions[sessionId]?.queryDraft ?? "");
    dispatch({ type: "session/set-query-draft", sessionId, sql: SELECT_ALL_SQL });
    const presented = workspaceRef.current.panes[workspaceRef.current.activePaneId]?.activeTabId === tabId;
    if (presented) dispatch({ type: "tab/navigate", sourceTabId: tabId, route: { root: "query" } });
    const outcome = await executeSessionQuery(
      workspaceRef,
      dispatch,
      sessionId,
      tabId,
      SELECT_ALL_SQL,
      formatCapabilities,
    );
    if (outcome === "busy" || outcome === "unavailable") {
      dispatch({ type: "workspace/set-error", category: "query",
        error: t(outcome === "busy" ? "query.quickRunBusy" : "query.quickRunUnavailable") });
    }
  }, [formatCapabilities, dispatch, t, workspaceRef]);

  const activateWorkspaceEntry = useCallback(async (
    rootId: string,
    entryId: string,
    options: WorkspaceEntryActivationOptions,
  ): Promise<void> => {
    const snapshot = workspaceRef.current;
    if (options.query && (snapshot.rootSelectionInFlight
      || Object.keys(snapshot.openAttempts).length > 0)) {
      dispatch({ type: "workspace/set-error", category: "query", error: t("query.quickRunBusy") });
      return;
    }
    const entry = snapshot.workspaceRoot?.root.rootId === rootId
      ? Object.values(snapshot.workspaceRoot.collections).flatMap((page) => page.items)
        .find((entry) => entry.entryId === entryId)
      : undefined;
    if (entry?.structuralKind === "file" && options.mode === "focusOrOpen" && !options.openToSide) {
      const pending = Object.values(snapshot.tabs).find((tab) => tab.kind === "opening" && tab.failure === null
        && tab.target.replay?.kind === "workspaceEntry" && tab.target.replay.rootId === rootId && tab.target.replay.entryId === entryId);
      const paneId = pending ? findTabPaneId(snapshot, pending.id) : null;
      if (pending && paneId) { dispatch({ type: "tab/activate", paneId, tabId: pending.id }); return; }
    }

    const { targetPaneId, placement } = resolveWorkspaceEntryPlacement(
      snapshot,
      options.targetPaneId,
      Boolean(options.openToSide),
    );
    const requestedMode = options.openToSide ? "fresh" : options.mode;

    const candidate = entry?.recognition.status === "candidate" ? entry.recognition.targetKind : null;
    const openRequestId = startTrackedOpen({
      sourceName: entry?.name ?? null,
      sourcePath: entry?.relativeDisplayPath ?? null,
      targetKind: candidate ? targetKindOfFormat(candidate) ?? null : null,
      remote: snapshot.workspaceRoot?.root.kind === "objectStore",
      replay: {
        kind: "workspaceEntry",
        rootId,
        entryId,
        mode: options.mode,
        openToSide: Boolean(options.openToSide),
        ...(options.query ? { query: options.query } : {}),
      },
    }, placement);
    if (!openRequestId) return;
    try {
      let activation = await inspectorApi.activateWorkspaceEntry(
        rootId,
        entryId,
        requestedMode,
        openRequestId,
      );
      const request = workspaceRef.current.openAttempts[openRequestId];
      const shouldQuery = options.query && request?.cancelRequest === "idle" && !request.closeRequested;
      if (activation.kind === "existing") {
        if (requestedMode === "fresh") {
          throw new Error("Fresh Workspace activation did not open a Session");
        }
        const current = workspaceRef.current;
        const activeId = current.panes[targetPaneId]?.activeTabId;
        const activeTab = activeId ? current.tabs[activeId] : null;
        // The temporary Tab must not erase the preference for the File Tab
        // that was active when ordinary Explorer activation began.
        const selection = activeTab?.kind === "opening" ? snapshot : current;
        const target = findWorkspaceActivationSession(
          selection, activation.sessionIds, activation.sourceRevision, targetPaneId,
        );
        const currentPaneId = target ? findTabPaneId(current, target.tabId) : null;
        if (target && currentPaneId) {
          const resolved = dispatch({ type: "workspace/open-resolved-existing", openRequestId, targetTabId: target.tabId });
          if (resolved && shouldQuery) await queryOpenedEntry(target.sessionId, target.tabId);
          return;
        }
        // A live Session that only Run Tabs still reference gets its File Tab
        // back, in the Pane the Open was asked for, rather than a second
        // Session for the same source (ADR-0180 decision 4).
        const runOnly = findRunOnlyActivationSession(current, activation.sessionIds, activation.sourceRevision);
        if (runOnly && dispatch({
          type: "workspace/open-resolved-run-only", openRequestId, sessionId: runOnly,
          route: shouldQuery ? { root: "query" } : overviewRoute(current.sessions[runOnly]!.overview),
        })) {
          const reopened = workspaceRef.current.tabs[runOnly];
          if (reopened?.kind === "file" && shouldQuery) await queryOpenedEntry(runOnly, reopened.id);
          return;
        }
        throw new Error("The matching Session was closed; retry opening this source.");
      }
      if (activation.kind !== "opened") {
        throw new Error("Fresh Workspace activation did not open a Session");
      }
      // The Route has to match what was opened: the target's own landing page,
      // or Query when the Explorer asked to run one.
      const route: InspectionRoute = options.query ? { root: "query" } : overviewRoute(activation.overview);
      if (!await publishOpened({
        type: "session/opened", openRequestId,
        placement,
        session: {
          overview: activation.overview,
          openedAt: new Date().toISOString(),
          route,
          ...(options.query ? { queryDraft: SELECT_ALL_SQL } : {}),
        },
      })) return;
      if (shouldQuery) {
        await initializeSession(activation.overview.sessionId, route);
        // Publication may replace a moved Opening Tab. Resolve the exact new
        // Session's File Tab, never whichever Tab became active while awaiting Open.
        const sessionId = activation.overview.sessionId;
        const tab = Object.values(workspaceRef.current.tabs).find((tab) => (
          tab.kind === "file" && tab.sessionId === sessionId
        ));
        if (tab) await queryOpenedEntry(activation.overview.sessionId, tab.id);
      } else void initializeSession(activation.overview.sessionId, route);
    } catch (error) {
      await finishTrackedOpenFailure(openRequestId, error);
    }
  }, [
    dispatch,
    finishTrackedOpenFailure,
    initializeSession,
    publishOpened,
    queryOpenedEntry,
    startTrackedOpen,
    workspaceRef,
    t,
  ]);

  const activateBrowserSelection = useCallback(async (
    selection: import("../generated/wire/types").BrowserOpenSelection,
    options: StorageBrowserOpenOptions = {},
  ) => {
    const { placement } = resolveWorkspaceEntryPlacement(workspaceRef.current, options.targetPaneId ?? workspaceRef.current.activePaneId, Boolean(options.openToSide));
    const openRequestId = startTrackedOpen({
      ...EMPTY_OPENING_TARGET,
      sourceName: options.sourceName ?? null,
      targetKind: options.targetKind ?? null,
      ...(options.copy ? { copyServer: options.copyServer ?? "" } : {}),
      replay: { kind: "browserSelection", selection, options },
    }, placement);
    if (!openRequestId) return;
    try {
      const result = await inspectorApi.activateBrowserSelection(selection, openRequestId, options.copy);
      if (result.kind === "focusSession") { await resolveFocusedOpen(openRequestId, result); return; }
      const overview = result.overview;
      const route = overviewRoute(overview);
      if (await publishOpened({ type: "session/opened", openRequestId, placement,
        session: { overview, openedAt: new Date().toISOString(), route } })) {
        void initializeSession(overview.sessionId, route);
      }
    } catch (error) {
      const code = options.copy ? openCopyFailureCode(error) : error instanceof FormatJobFailure ? error.code ?? ""
        : hostRefusalCode(error) ?? errorMessage(error);
      const key = options.copy ? openCopyFailureKey(code) : browserOpenFailureKey(code);
      await finishTrackedOpenFailure(openRequestId, new Error(t(key)));
    }
  }, [finishTrackedOpenFailure, initializeSession, publishOpened, resolveFocusedOpen, startTrackedOpen, t, workspaceRef]);

  /** The same tracked picker/publication lifetime, with an optional explicit format target. */
  const openPickedSource = useCallback(async (
    targetKind: TargetKind | null,
    pick: (openRequestId: string) => Promise<PickResult>,
  ) => {
    const targetPaneId = fixedPaneId(
      workspaceRef.current,
      workspaceRef.current.activePaneId,
    );
    const openRequestId = startTrackedOpen(
      { ...EMPTY_OPENING_TARGET, targetKind },
      { kind: "pane", paneId: targetPaneId },
    );
    if (!openRequestId) return;
    try {
      const picked = await pick(openRequestId);
      if (picked.canceled || !picked.file) {
        dispatch({ type: "workspace/open-cancelled", openRequestId });
        return;
      }
      if (targetKind !== null && picked.file.targetKind !== targetKind) {
        throw new Error("The explicit format picker returned another target kind");
      }
      const route = overviewRoute(picked.file);
      if (!await publishOpened({
        type: "session/opened",
        openRequestId,
        placement: { kind: "pane", paneId: targetPaneId },
        session: {
          overview: picked.file,
          openedAt: new Date().toISOString(),
          route,
        },
      })) return;
      void initializeSession(picked.file.sessionId, route);
    } catch (error) {
      await finishTrackedOpenFailure(openRequestId, error);
    }
  }, [
    dispatch,
    finishTrackedOpenFailure,
    initializeSession,
    publishOpened,
    startTrackedOpen,
    workspaceRef,
  ]);

  /** Explicit Start/format commands remain restricted to one format. */
  const openFormat = useCallback(async (formatId: FormatId, options?: SourceOpenPresentation) => {
    const manifest = openableFormatManifests().find((candidate) => candidate.formatId === formatId);
    if (!manifest) throw new Error(`${formatId} is not in this application build`);
    await openPickedSource(manifest.targetKind, (openRequestId) => inspectorApi.pickLocalOpenSource(
      openRequestId, manifest.targetKind, manifest.open.picker, options?.presentingWindow,
    ));
  }, [openPickedSource]);

  /** Generic File-menu/Workspace intent publishes the native recognizer's actual target. */
  const openFile = useCallback(async (options?: SourceOpenPresentation) => {
    await openPickedSource(null, (openRequestId) => inspectorApi.pickLocalFileOpenSource(
      openRequestId, options?.presentingWindow,
    ));
  }, [openPickedSource]);

  /** Generated targets enter the same tracked Open and File Tab lifecycle as picked files. */
  const openGeneratedTarget = useCallback(async (jobId: string, outputId: string) => {
    const targetPaneId = fixedPaneId(workspaceRef.current, workspaceRef.current.activePaneId);
    const generation = Object.values(workspaceRef.current.tabs).find(
      (tab) => tab.kind === "generation" && tab.jobId === jobId,
    );
    const output = generation?.kind === "generation"
      ? generation.snapshot.outputs.find((output) => output.outputId === outputId) : undefined;
    const openRequestId = startTrackedOpen({
      sourceName: output?.displayPath.split("/").filter(Boolean).pop() ?? null,
      sourcePath: output?.displayPath ?? null,
      targetKind: output?.targetKind ?? null,
      // A generation writes into the working tree; there is no remote read.
      remote: false,
      replay: { kind: "generatedTarget", jobId, outputId },
    }, { kind: "pane", paneId: targetPaneId });
    if (!openRequestId) return;
    try {
      const overview = await inspectorApi.openGeneratedTarget(jobId, outputId, openRequestId);
      const route = overviewRoute(overview);
      if (!await publishOpened({
        type: "session/opened", openRequestId, placement: { kind: "pane", paneId: targetPaneId },
        session: { overview, openedAt: new Date().toISOString(), route },
      })) return;
      void initializeSession(overview.sessionId, route);
    } catch (error) { await finishTrackedOpenFailure(openRequestId, error); }
  }, [dispatch, finishTrackedOpenFailure, initializeSession, publishOpened, startTrackedOpen, workspaceRef]);

  const openLatestRevision = useCallback(async (
    sourceTabId: string,
    placement: "current" | "other-column",
    /** Reopen: the new Session replaces the source one for its Run pages. */
    succession = false,
  ) => {
    const sourceTab = getTabState(workspaceRef.current, sourceTabId);
    if (!sourceTab || !isSessionTab(sourceTab)) return;
    const sourceSessionId = sourceTab.sessionId;
    const source = latestRevisionSource(workspaceRef.current, sourceTabId);
    if (!source) return;
    const originPaneId = fixedPaneId(
      workspaceRef.current,
      findTabPaneId(workspaceRef.current, sourceTabId)
        ?? workspaceRef.current.activePaneId,
    );
    const fixedPlacement = placement === "other-column"
      ? { kind: "other-column" as const, originPaneId }
      : { kind: "pane" as const, paneId: originPaneId };
    const copy = source.overview.sourceAccess?.kind === "capturedCopy" ? source.overview.sourceAccess : null;
    const openRequestId = startTrackedOpen({
      sourceName: source.overview.sourceName,
      sourcePath: copy ? null : source.overview.sourcePath,
      targetKind: source.overview.targetKind,
      remote: source.overview.sourceAccess?.kind === "remote",
      ...(copy ? { copyServer: capturedCopyServer(copy, source.overview.sourcePath) } : {}),
      replay: { kind: "latestRevision", sourceTabId, placement },
    }, fixedPlacement, source.overview.worker?.workerGroupId,
      source.overview.worker?.epochReference);
    if (!openRequestId) return;
    try {
      const result = await inspectorApi.openLatestRevision(
        sourceSessionId,
        openRequestId,
      );
      if (result.kind === "focusSession") { await resolveFocusedOpen(openRequestId, result); return; }
      const overview = result.overview;
      const route = routeForLatestRevision(sourceTab.route, overview);
      if (!await publishOpened({
        type: "session/opened", openRequestId,
        placement: fixedPlacement,
        copyFromSessionId: sourceSessionId,
        ...(succession && !copy ? { succeedsSessionId: sourceSessionId } : {}),
        session: {
          overview,
          openedAt: new Date().toISOString(),
          route,
          // Reopen hands the lost File Tab's slot over first, which may end
          // the old Session; the draft and metrics choice travel explicitly.
          queryDraft: source.queryDraft,
          runtimeMetrics: source.runtimeMetrics,
        },
      })) return;
      void initializeSession(overview.sessionId, route);
    } catch (error) {
      await finishTrackedOpenFailure(openRequestId, copy ? new Error(t(openCopyFailureKey(openCopyFailureCode(error)))) : error);
    }
  }, [
    dispatch,
    finishTrackedOpenFailure,
    initializeSession,
    publishOpened,
    resolveFocusedOpen,
    startTrackedOpen,
    workspaceRef,
    t,
  ]);

  /**
   * Ask for the same source again from a failed Open's own Tab.
   *
   * The failed Tab is released first and the retry enters the ordinary Open
   * seam, so the second attempt gets its own request id, its own placeholder,
   * and the same cancellation and publication rules — a retry is another Open,
   * not a resumed one. Only a replayable origin offers it: a native picker's
   * request *is* its dialog, and reopening the dialog asks a different question.
   * The origin is re-validated first, so a Retry whose source Tab or Session has
   * since closed leaves the failed Tab and its reason on screen.
   */
  const retryFailedOpen = useCallback(async (tabId: string) => {
    const snapshot = workspaceRef.current;
    const tab = getTabState(snapshot, tabId);
    if (tab?.kind !== "opening" || tab.failure === null) return;
    const replay = tab.target.replay;
    if (!replay) return;
    // The same predicate `openLatestRevision` admits on, not a copy of a subset
    // of it: a Retry that arms the Tab handoff for an Open its own delegate
    // then declines to start is how that handoff came to outlive its request.
    if (replay.kind === "latestRevision" && !latestRevisionSource(snapshot, replay.sourceTabId)) return;
    const paneId = findTabPaneId(snapshot, tabId) ?? snapshot.activePaneId;
    retryTabRef.current = tabId;
    try {
      if (workspaceRef.current.panes[paneId]) {
        dispatch({ type: "pane/activate", paneId, navigationOrigin: "automatic" });
      }
      switch (replay.kind) {
        case "workspaceEntry":
          await activateWorkspaceEntry(replay.rootId, replay.entryId, {
            mode: replay.mode,
            targetPaneId: paneId,
            openToSide: false,
            ...(replay.query ? { query: replay.query } : {}),
          });
          return;
        case "latestRevision":
          await openLatestRevision(replay.sourceTabId, "current");
          return;
        case "generatedTarget":
          await openGeneratedTarget(replay.jobId, replay.outputId);
          return;
        case "browserSelection":
          await activateBrowserSelection(replay.selection, { ...replay.options, targetPaneId: paneId, openToSide: false });
          return;
      }
    } finally {
      // A delegate that returned before reaching `startTrackedOpen` left this
      // armed; the next Open of any origin would then take the failed Tab's
      // slot. Clearing it here costs nothing when the handoff was consumed.
      retryTabRef.current = undefined;
    }
  }, [
    activateWorkspaceEntry,
    activateBrowserSelection,
    dispatch,
    openGeneratedTarget,
    openLatestRevision,
    workspaceRef,
  ]);

  /**
   * Reopen a lost File Tab in its exact slot (ADR-0145). The lost Tab hands
   * its slot to the new Open through the same handoff a failed Open's Retry
   * uses; SQL and validated route intent travel with `openLatestRevision`,
   * nothing else is copied. Requestable only while the format's Open Function
   * can take a request; a failed Worker sends the reader to Worker status.
   */
  const reopenLostSession = useCallback(async (tabId: string) => {
    const snapshot = workspaceRef.current;
    const tab = getTabState(snapshot, tabId);
    if (tab?.kind !== "file") return;
    const session = getSessionState(snapshot, tab.sessionId);
    if (!session || session.presentation.state !== "lost" || session.closeRequest) return;
    const open = formatCapabilities
      .projectRoute(overviewFileRoute(session.overview.targetKind))
      .required;
    if (!isRequestableCallability(open.callability)) return;
    const releaseNative = sessionTabReferenceCount(snapshot, session.id) === 1;
    retryTabRef.current = tabId;
    try {
      await openLatestRevision(tabId, "current", true);
    } finally {
      retryTabRef.current = undefined;
    }
    if (releaseNative && !workspaceRef.current.sessions[session.id]) {
      // The old epoch already ended; releasing its handle is best-effort and
      // cannot make the lost Session callable again.
      try {
        await inspectorApi.closeInspectionSession(session.id);
      } catch {
        // Nothing to recover: the Worker that owned the handle is gone.
      }
    }
  }, [formatCapabilities, openLatestRevision, workspaceRef]);

  const closeTab = useCallback(async (tabId: string) => {
    const snapshot = workspaceRef.current;
    const tab = getTabState(snapshot, tabId);
    if (!tab) return;
    if (tab.kind === "opening") {
      if (tab.failure !== null) dispatch({ type: "tab/close", tabId });
      else if (snapshot.openAttempts[tab.openRequestId]) await cancelCurrentOpenAttempt(tab.openRequestId, true);
      return;
    }
    // A generation Tab holds nothing native: closing it is one reducer step.
    if (tab.kind === "generation") {
      dispatch({ type: "tab/close", tabId });
      return;
    }
    // A queued or running Run's Tab closes only through
    // `closeRunningRunTab`, once the reader confirmed (ADR-0180 decision 6).
    if (tab.kind === "run" && runStateIsPending(tab.execution.state)) return;
    const sessionId = tab.sessionId;
    if (!getSessionState(snapshot, sessionId)) return;
    if (sessionTabReferenceCount(snapshot, sessionId) > 1) {
      dispatch({ type: "tab/close", tabId });
      return;
    }
    // The Session's last Tab closes the native Session, which waits until
    // its Query has settled.
    if (snapshot.runningSessionIds.includes(sessionId)) return;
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
    cancelCurrentOpenAttempt,
    dispatch,
    workspaceRef,
  ]);

  /**
   * Cancel a queued or running Run and close its Tab (ADR-0180 decision 6),
   * after the reader confirmed. A late cancel still closes it, and a Run
   * whose result is being claimed stops fetching it, releases its Job and
   * publishes nothing of it (ADR-0181 decision 5, #654 D9). The Session's
   * last Tab waits for the Run to settle, then closes the Session.
   */
  const closeRunningRunTab = useCallback(async (tabId: string) => {
    const tab = getTabState(workspaceRef.current, tabId);
    if (tab?.kind !== "run") return;
    if (!runStateIsPending(tab.execution.state)) {
      await closeTab(tabId);
      return;
    }
    const sessionId = tab.sessionId;
    // Nobody will read what the Run leaves: its claim fetches nothing more
    // and publishes nothing. Released first, so the cancel below can never
    // turn the closed Tab's Run into a kept, canceled-while-keeping one.
    releaseSessionQuery(workspaceRef.current, sessionId, tab.execution.runId);
    await cancelSessionQuery(workspaceRef, dispatch, sessionId, tabId);
    if (sessionTabReferenceCount(workspaceRef.current, sessionId) > 1) {
      dispatch({ type: "tab/close", tabId, cancelingRun: true });
      return;
    }
    await sessionQuerySettled(sessionId);
    await closeTab(tabId);
  }, [closeTab, dispatch, workspaceRef]);

  return {
    loadWorkspaceEntries,
    pickWorkspaceRoot,
    openMountedRoot,
    cancelCurrentOpenAttempt,
    removeWorkspaceRoot,
    activateWorkspaceEntry,
    activateBrowserSelection,
    openFormat,
    openFile,
    openGeneratedTarget,
    openLatestRevision,
    retryFailedOpen,
    reopenLostSession,
    closeTab,
    closeRunningRunTab,
  };
}

/** The Route a freshly opened target starts on, matched to its kind. */
function overviewRoute(overview: DocumentOverview): InspectionRoute {
  return { root: "file", file: overviewFileRoute(overview.targetKind) };
}

/**
 * The Session an Open Latest would read from, or `null` when it cannot run.
 *
 * Shared with `retryFailedOpen`'s pre-check so the Retry and the Open it
 * delegates to answer "can this origin still be replayed?" the same way. The
 * pre-check existed as a hand-copied weaker subset, which let a Retry commit to
 * reusing a failed Tab's slot for an Open that then returned without starting.
 */
function latestRevisionSource(
  workspace: InspectorWorkspaceState,
  sourceTabId: string,
) {
  const sourceTab = getTabState(workspace, sourceTabId);
  if (!sourceTab || !isSessionTab(sourceTab)) return null;
  const source = getSessionState(workspace, sourceTab.sessionId);
  return source && !source.closeRequest ? source : null;
}

function fixedPaneId(
  workspace: InspectorWorkspaceState,
  preferredPaneId: string,
) {
  return workspace.panes[preferredPaneId]
    ? preferredPaneId
    : getLeafPaneIds(workspace.layout)[0];
}
