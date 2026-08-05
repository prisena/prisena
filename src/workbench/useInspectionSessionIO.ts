import { useCallback, useRef, type RefObject } from "react";
import { inspectorApi } from "../api";
import { errorMessage } from "../shared/errors";
import type { InspectionRoute, ParquetPreviewScope } from "../types";
import {
  parquetPageCollectionKey,
  parquetPreviewScopeKey,
  parquetPreviewScopeKeyForRoute,
} from "./previewScope";
import { getSessionState, getTabState } from "./workspaceSelectors";
import type { InspectorWorkspaceState } from "./workspaceState";
import type { WorkspaceDispatch } from "./useWorkspaceReducer";
import {
  COLUMN_CHUNK_PAGE_SIZE,
  INLINE_PREVIEW_PAGE_SIZE,
  PARQUET_PAGE_SIZE,
  ROW_GROUP_PAGE_SIZE,
} from "./inspectionPaging";

export function useInspectionSessionIO({
  workspaceRef,
  dispatch,
  closingSessionIdsRef,
}: {
  workspaceRef: RefObject<InspectorWorkspaceState>;
  dispatch: WorkspaceDispatch;
  closingSessionIdsRef: RefObject<Set<string>>;
}) {
  const pageRequestSequenceRef = useRef(0);
  const pageRequestsBySessionRef = useRef(new Map<
    string,
    { requestId: string; targetKey: string }
  >());
  const previewRequestSequenceRef = useRef(0);
  const previewingSessionIdsRef = useRef(new Map<string, string>());

  const failSessionRequest = useCallback((
    sessionId: string,
    busy: "row-groups" | "columns",
    error: unknown,
  ) => {
    dispatch({
      type: "session/request-failed",
      sessionId,
      busy,
      error: errorMessage(error),
    });
  }, [dispatch]);

  const loadRowGroupPage = useCallback(async (
    sessionId: string,
    offset: number,
  ) => {
    dispatch({ type: "metadata/row-groups-started", sessionId });
    try {
      const page = await inspectorApi.getRowGroups(
        sessionId,
        offset,
        ROW_GROUP_PAGE_SIZE,
      );
      dispatch({ type: "metadata/row-groups-loaded", sessionId, page });
    } catch (error) {
      failSessionRequest(sessionId, "row-groups", error);
    }
  }, [dispatch, failSessionRequest]);

  const loadColumnChunkPage = useCallback(async (
    sessionId: string,
    rowGroup: number,
    offset: number,
  ) => {
    dispatch({ type: "metadata/column-chunks-started", sessionId });
    try {
      const page = await inspectorApi.getColumnChunks(
        sessionId,
        rowGroup,
        offset,
        COLUMN_CHUNK_PAGE_SIZE,
      );
      dispatch({
        type: "metadata/column-chunks-loaded",
        sessionId,
        rowGroup,
        page,
      });
    } catch (error) {
      failSessionRequest(sessionId, "columns", error);
    }
  }, [dispatch, failSessionRequest]);

  const loadParquetPagePage = useCallback(async (
    sessionId: string,
    route: InspectionRoute,
    rowGroup: number,
    column: number,
    offset: number,
  ) => {
    if (
      !getSessionState(workspaceRef.current, sessionId)
      || closingSessionIdsRef.current.has(sessionId)
    ) return;
    const targetKey = `${rowGroup}:${column}:${offset}`;
    const activeRequest = pageRequestsBySessionRef.current.get(sessionId);
    if (activeRequest?.targetKey === targetKey) return;
    pageRequestSequenceRef.current += 1;
    const requestId = `pages-${pageRequestSequenceRef.current}`;
    pageRequestsBySessionRef.current.set(sessionId, { requestId, targetKey });
    dispatch({
      type: "metadata/pages-started",
      sessionId,
      route,
      requestId,
      rowGroup,
      column,
      offset,
    });
    try {
      const page = await inspectorApi.getParquetPages(
        sessionId,
        rowGroup,
        column,
        offset,
        PARQUET_PAGE_SIZE,
      );
      dispatch({ type: "metadata/pages-loaded", sessionId, requestId, page });
    } catch (error) {
      dispatch({
        type: "metadata/pages-failed",
        sessionId,
        requestId,
        error: errorMessage(error),
      });
    } finally {
      if (
        pageRequestsBySessionRef.current.get(sessionId)?.requestId === requestId
      ) {
        pageRequestsBySessionRef.current.delete(sessionId);
      }
    }
  }, [closingSessionIdsRef, dispatch, workspaceRef]);

  const loadPreview = useCallback(async (
    sessionId: string,
    tabId: string,
    scope: ParquetPreviewScope,
    offset: number,
  ) => {
    const snapshot = workspaceRef.current;
    const session = getSessionState(snapshot, sessionId);
    const tab = getTabState(snapshot, tabId);
    const scopeKey = parquetPreviewScopeKey(scope);
    if (
      !session
      || tab?.sessionId !== sessionId
      || snapshot.runningSessionId !== null
      || session.busy !== null
      || previewingSessionIdsRef.current.has(sessionId)
      || parquetPreviewScopeKeyForRoute(tab.route) !== scopeKey
    ) return;
    previewRequestSequenceRef.current += 1;
    const requestId = `preview-${previewRequestSequenceRef.current}`;
    previewingSessionIdsRef.current.set(sessionId, requestId);
    dispatch({ type: "preview/started", sessionId, tabId, requestId, scopeKey });
    try {
      const data = await inspectorApi.previewParquetData(
        sessionId,
        scope,
        offset,
        INLINE_PREVIEW_PAGE_SIZE,
      );
      dispatch({
        type: "preview/loaded",
        sessionId,
        tabId,
        requestId,
        scopeKey,
        data,
      });
    } catch (error) {
      dispatch({
        type: "preview/failed",
        sessionId,
        tabId,
        requestId,
        scopeKey,
        error: errorMessage(error),
      });
    } finally {
      if (previewingSessionIdsRef.current.get(sessionId) === requestId) {
        previewingSessionIdsRef.current.delete(sessionId);
      }
    }
  }, [dispatch, workspaceRef]);

  const ensureRouteData = useCallback(async (
    sessionId: string,
    route: InspectionRoute,
  ) => {
    if (route.root !== "file") return;
    const fileRoute = route.file;
    if (
      fileRoute.page !== "row-group"
      && fileRoute.page !== "column-chunk"
      && fileRoute.page !== "page"
    ) return;
    let session = getSessionState(workspaceRef.current, sessionId);
    if (!session) return;
    const offset = Math.floor(fileRoute.rowGroup / ROW_GROUP_PAGE_SIZE)
      * ROW_GROUP_PAGE_SIZE;
    const groupLoaded = session.metadata.rowGroups.some(
      (group) => group.ordinal === fileRoute.rowGroup,
    );
    if (!groupLoaded) {
      await loadRowGroupPage(sessionId, offset);
      session = getSessionState(workspaceRef.current, sessionId);
      if (!session) return;
    }
    if (!session.metadata.columnChunks[fileRoute.rowGroup]) {
      const columnOffset = fileRoute.page === "column-chunk"
        || fileRoute.page === "page"
        ? Math.floor(fileRoute.column / COLUMN_CHUNK_PAGE_SIZE)
          * COLUMN_CHUNK_PAGE_SIZE
        : 0;
      await loadColumnChunkPage(sessionId, fileRoute.rowGroup, columnOffset);
    }
    if (fileRoute.page === "column-chunk" || fileRoute.page === "page") {
      const pageKey = parquetPageCollectionKey(
        fileRoute.rowGroup,
        fileRoute.column,
      );
      const loaded = getSessionState(workspaceRef.current, sessionId)
        ?.metadata.pages[pageKey];
      const requestedPage = fileRoute.page === "page"
        ? fileRoute.parquetPage
        : 0;
      const inWindow = loaded?.items.some((page) => page.ordinal === requestedPage);
      if (!inWindow) {
        await loadParquetPagePage(
          sessionId,
          route,
          fileRoute.rowGroup,
          fileRoute.column,
          Math.floor(requestedPage / PARQUET_PAGE_SIZE) * PARQUET_PAGE_SIZE,
        );
      }
    }
  }, [loadColumnChunkPage, loadParquetPagePage, loadRowGroupPage, workspaceRef]);

  const initializeSession = useCallback(async (
    sessionId: string,
    route: InspectionRoute,
  ) => {
    const rowGroup = route.root === "file"
      && (
        route.file.page === "row-group"
        || route.file.page === "column-chunk"
        || route.file.page === "page"
      )
      ? route.file.rowGroup
      : 0;
    const offset = Math.floor(rowGroup / ROW_GROUP_PAGE_SIZE)
      * ROW_GROUP_PAGE_SIZE;
    await loadRowGroupPage(sessionId, offset);
    if (
      route.root !== "file"
      || (
        route.file.page !== "row-group"
        && route.file.page !== "column-chunk"
        && route.file.page !== "page"
      )
    ) return;
    const columnOffset = route.file.page === "column-chunk"
      || route.file.page === "page"
      ? Math.floor(route.file.column / COLUMN_CHUNK_PAGE_SIZE)
        * COLUMN_CHUNK_PAGE_SIZE
      : 0;
    await loadColumnChunkPage(sessionId, route.file.rowGroup, columnOffset);
    if (route.file.page === "column-chunk" || route.file.page === "page") {
      const pageOffset = route.file.page === "page"
        ? Math.floor(route.file.parquetPage / PARQUET_PAGE_SIZE)
          * PARQUET_PAGE_SIZE
        : 0;
      await loadParquetPagePage(
        sessionId,
        route,
        route.file.rowGroup,
        route.file.column,
        pageOffset,
      );
    }
  }, [loadColumnChunkPage, loadParquetPagePage, loadRowGroupPage]);

  const discardSessionRequests = useCallback((sessionId: string) => {
    pageRequestsBySessionRef.current.delete(sessionId);
    previewingSessionIdsRef.current.delete(sessionId);
  }, []);

  const discardPreviewRequest = useCallback((sessionId: string) => {
    previewingSessionIdsRef.current.delete(sessionId);
  }, []);

  return {
    loadRowGroupPage,
    loadColumnChunkPage,
    loadParquetPagePage,
    loadPreview,
    ensureRouteData,
    initializeSession,
    discardSessionRequests,
    discardPreviewRequest,
  };
}
