import { useCallback, useRef, type RefObject } from "react";
import { inspectorApi } from "../api";
import { errorMessage } from "../shared/errors";
import type { InspectionRoute, ParquetPreviewScope } from "../types";
import { parquetRoutePage } from "./inspectionRoute";
import {
  parquetPageCollectionKey,
  parquetPreviewScopeKey,
} from "./previewScope";
import { getSessionState } from "./workspaceSelectors";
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
}: {
  workspaceRef: RefObject<InspectorWorkspaceState>;
  dispatch: WorkspaceDispatch;
}) {
  const metadataRequestSequenceRef = useRef(0);
  const previewRequestSequenceRef = useRef(0);

  const loadRowGroupPage = useCallback(async (
    sessionId: string,
    offset: number,
  ) => {
    metadataRequestSequenceRef.current += 1;
    const requestId = `metadata-${metadataRequestSequenceRef.current}`;
    if (!dispatch({
      type: "metadata/row-groups-started",
      sessionId,
      requestId,
      offset,
      limit: ROW_GROUP_PAGE_SIZE,
    })) return;
    try {
      const page = await inspectorApi.getRowGroups(
        sessionId,
        offset,
        ROW_GROUP_PAGE_SIZE,
      );
      dispatch({
        type: "metadata/row-groups-loaded",
        sessionId,
        requestId,
        page,
      });
    } catch (error) {
      dispatch({
        type: "metadata/row-groups-failed",
        sessionId,
        requestId,
        offset,
        limit: ROW_GROUP_PAGE_SIZE,
        error: errorMessage(error),
      });
    }
  }, [dispatch]);

  const loadColumnChunkPage = useCallback(async (
    sessionId: string,
    rowGroup: number,
    offset: number,
  ) => {
    metadataRequestSequenceRef.current += 1;
    const requestId = `metadata-${metadataRequestSequenceRef.current}`;
    if (!dispatch({
      type: "metadata/column-chunks-started",
      sessionId,
      requestId,
      rowGroup,
      offset,
      limit: COLUMN_CHUNK_PAGE_SIZE,
    })) return;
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
        requestId,
        rowGroup,
        page,
      });
    } catch (error) {
      dispatch({
        type: "metadata/column-chunks-failed",
        sessionId,
        requestId,
        rowGroup,
        offset,
        limit: COLUMN_CHUNK_PAGE_SIZE,
        error: errorMessage(error),
      });
    }
  }, [dispatch]);

  const loadParquetPagePage = useCallback(async (
    sessionId: string,
    route: InspectionRoute,
    rowGroup: number,
    column: number,
    offset: number,
  ) => {
    if (
      !getSessionState(workspaceRef.current, sessionId)
    ) return;
    metadataRequestSequenceRef.current += 1;
    const requestId = `metadata-${metadataRequestSequenceRef.current}`;
    if (!dispatch({
      type: "metadata/pages-started",
      sessionId,
      route,
      requestId,
      rowGroup,
      column,
      offset,
      limit: PARQUET_PAGE_SIZE,
    })) return;
    try {
      const page = await inspectorApi.getParquetPages(
        sessionId,
        rowGroup,
        column,
        offset,
        PARQUET_PAGE_SIZE,
      );
      dispatch({
        type: "metadata/pages-loaded",
        sessionId,
        requestId,
        route,
        page,
      });
    } catch (error) {
      dispatch({
        type: "metadata/pages-failed",
        sessionId,
        requestId,
        route,
        rowGroup,
        column,
        offset,
        limit: PARQUET_PAGE_SIZE,
        error: errorMessage(error),
      });
    }
  }, [dispatch, workspaceRef]);

  const loadPreview = useCallback(async (
    sessionId: string,
    tabId: string,
    scope: ParquetPreviewScope,
    offset: number,
  ) => {
    const scopeKey = parquetPreviewScopeKey(scope);
    previewRequestSequenceRef.current += 1;
    const requestId = `preview-${previewRequestSequenceRef.current}`;
    if (!dispatch({
      type: "preview/started",
      sessionId,
      tabId,
      requestId,
      scope,
      scopeKey,
      offset,
      limit: INLINE_PREVIEW_PAGE_SIZE,
    })) return;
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
        scope,
        scopeKey,
        offset,
        limit: INLINE_PREVIEW_PAGE_SIZE,
        data,
      });
    } catch (error) {
      dispatch({
        type: "preview/failed",
        sessionId,
        tabId,
        requestId,
        scope,
        scopeKey,
        offset,
        limit: INLINE_PREVIEW_PAGE_SIZE,
        error: errorMessage(error),
      });
    }
  }, [dispatch, workspaceRef]);

  const ensureRouteData = useCallback(async (
    sessionId: string,
    route: InspectionRoute,
  ) => {
    if (route.root !== "file") return;
    const fileRoute = parquetRoutePage(route.file);
    if (
      !fileRoute
      || (
        fileRoute.page !== "row-group"
        && fileRoute.page !== "column-chunk"
        && fileRoute.page !== "page"
      )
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
      if (
        !session
        || !session.metadata.rowGroups.some(
          (group) => group.ordinal === fileRoute.rowGroup,
        )
      ) return;
    }
    if (!session.metadata.columnChunks[fileRoute.rowGroup]) {
      const columnOffset = fileRoute.page === "column-chunk"
        || fileRoute.page === "page"
        ? Math.floor(fileRoute.column / COLUMN_CHUNK_PAGE_SIZE)
          * COLUMN_CHUNK_PAGE_SIZE
        : 0;
      await loadColumnChunkPage(sessionId, fileRoute.rowGroup, columnOffset);
      if (!getSessionState(workspaceRef.current, sessionId)
        ?.metadata.columnChunks[fileRoute.rowGroup]) return;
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
    const filePage = route.root === "file" ? parquetRoutePage(route.file) : null;
    const rowGroup = filePage
      && (
        filePage.page === "row-group"
        || filePage.page === "column-chunk"
        || filePage.page === "page"
      )
      ? filePage.rowGroup
      : 0;
    const offset = Math.floor(rowGroup / ROW_GROUP_PAGE_SIZE)
      * ROW_GROUP_PAGE_SIZE;
    await loadRowGroupPage(sessionId, offset);
    if (
      !filePage
      || (
        filePage.page !== "row-group"
        && filePage.page !== "column-chunk"
        && filePage.page !== "page"
      )
    ) return;
    const columnOffset = filePage.page === "column-chunk"
      || filePage.page === "page"
      ? Math.floor(filePage.column / COLUMN_CHUNK_PAGE_SIZE)
        * COLUMN_CHUNK_PAGE_SIZE
      : 0;
    await loadColumnChunkPage(sessionId, filePage.rowGroup, columnOffset);
    if (filePage.page === "column-chunk" || filePage.page === "page") {
      const pageOffset = filePage.page === "page"
        ? Math.floor(filePage.parquetPage / PARQUET_PAGE_SIZE)
          * PARQUET_PAGE_SIZE
        : 0;
      await loadParquetPagePage(
        sessionId,
        route,
        filePage.rowGroup,
        filePage.column,
        pageOffset,
      );
    }
  }, [loadColumnChunkPage, loadParquetPagePage, loadRowGroupPage]);

  return {
    loadRowGroupPage,
    loadColumnChunkPage,
    loadParquetPagePage,
    loadPreview,
    ensureRouteData,
    initializeSession,
  };
}
