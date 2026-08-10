import { useCallback, useRef, type RefObject } from "react";
import { inspectorApi } from "../api";
import { errorMessage } from "../shared/errors";
import type { InspectionRoute, ParquetPreviewScope } from "../types";
import {
  addressedFileReference,
  addressedParquetPage,
  parquetRoutePage,
} from "./inspectionRoute";
import {
  parquetPageCollectionKey,
  parquetPreviewScopeKey,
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

/** Matches the backend's own manifest and entry page defaults. */
const MANIFEST_PAGE_SIZE = 100;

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
    fileReference?: string,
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
        fileReference,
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

  const loadManifestPage = useCallback(async (
    sessionId: string,
    offset: number,
  ) => {
    metadataRequestSequenceRef.current += 1;
    const requestId = `metadata-${metadataRequestSequenceRef.current}`;
    if (!dispatch({
      type: "metadata/manifests-started",
      sessionId,
      requestId,
      offset,
      limit: MANIFEST_PAGE_SIZE,
    })) return;
    try {
      const page = await inspectorApi.getPaimonManifests(
        sessionId,
        offset,
        MANIFEST_PAGE_SIZE,
      );
      dispatch({ type: "metadata/manifests-loaded", sessionId, requestId, page });
    } catch (error) {
      dispatch({
        type: "metadata/manifests-failed",
        sessionId,
        requestId,
        offset,
        limit: MANIFEST_PAGE_SIZE,
        error: errorMessage(error),
      });
    }
  }, [dispatch]);

  const loadManifestEntryPage = useCallback(async (
    sessionId: string,
    manifest: string,
    offset: number,
  ) => {
    metadataRequestSequenceRef.current += 1;
    const requestId = `metadata-${metadataRequestSequenceRef.current}`;
    if (!dispatch({
      type: "metadata/manifest-entries-started",
      sessionId,
      requestId,
      manifest,
      offset,
      limit: MANIFEST_PAGE_SIZE,
    })) return;
    try {
      const page = await inspectorApi.getPaimonManifestEntries(
        sessionId,
        manifest,
        offset,
        MANIFEST_PAGE_SIZE,
      );
      dispatch({
        type: "metadata/manifest-entries-loaded",
        sessionId,
        requestId,
        manifest,
        page,
      });
    } catch (error) {
      dispatch({
        type: "metadata/manifest-entries-failed",
        sessionId,
        requestId,
        manifest,
        offset,
        limit: MANIFEST_PAGE_SIZE,
        error: errorMessage(error),
      });
    }
  }, [dispatch]);

  const loadColumnChunkPage = useCallback(async (
    sessionId: string,
    rowGroup: number,
    offset: number,
    fileReference?: string,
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
        fileReference,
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
        addressedFileReference(route),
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
    // A Paimon Session previews the data file its Route addresses, and the
    // whole-file scope there means Physical File Rows, which are labelled as
    // such rather than presented as the table's rows.
    const route = getTabState(workspaceRef.current, tabId)?.route;
    const fileReference = route ? addressedFileReference(route) : undefined;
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
      const data = fileReference && scope.kind === "file"
        ? await inspectorApi.previewPaimonFileRows(
          sessionId,
          fileReference,
          offset,
          INLINE_PREVIEW_PAGE_SIZE,
        )
        : await inspectorApi.previewParquetData(
          sessionId,
          scope,
          offset,
          INLINE_PREVIEW_PAGE_SIZE,
          fileReference,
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
    // The levels a Paimon Route addresses inside a data file need the same
    // windows filled as a standalone file's do; only the reference differs.
    const fileRoute = addressedParquetPage(route);
    const fileReference = addressedFileReference(route);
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
      await loadRowGroupPage(sessionId, offset, fileReference);
      session = getSessionState(workspaceRef.current, sessionId);
      if (
        !session
        || !session.metadata.rowGroups.some(
          (group) => group.ordinal === fileRoute.rowGroup,
        )
      ) return;
    }
    const requestedColumn = fileRoute.page === "column-chunk"
      || fileRoute.page === "page"
      ? fileRoute.column
      : null;
    const loadedColumns = session.metadata.columnChunks[fileRoute.rowGroup];
    const columnLoaded = requestedColumn === null
      ? Boolean(loadedColumns)
      : loadedColumns?.items.some(
          (column) => column.ordinal === requestedColumn,
        ) ?? false;
    if (!columnLoaded) {
      const columnOffset = requestedColumn === null
        ? 0
        : Math.floor(requestedColumn / COLUMN_CHUNK_PAGE_SIZE)
          * COLUMN_CHUNK_PAGE_SIZE;
      await loadColumnChunkPage(
        sessionId,
        fileRoute.rowGroup,
        columnOffset,
        fileReference,
      );
      const refreshedColumns = getSessionState(workspaceRef.current, sessionId)
        ?.metadata.columnChunks[fileRoute.rowGroup];
      if (
        requestedColumn === null
          ? !refreshedColumns
          : !refreshedColumns?.items.some(
              (column) => column.ordinal === requestedColumn,
            )
      ) return;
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
    // Branch on what the Session is, not on what the Route claims to be. A
    // Route built for the wrong kind would otherwise send the whole
    // initialisation down the wrong path and leave the target looking empty.
    const targetKind = getSessionState(workspaceRef.current, sessionId)
      ?.overview.targetKind;
    if (targetKind === "paimonTable") {
      await loadManifestPage(sessionId, 0);
      const page = route.root === "file" && route.file.kind === "paimonTable"
        ? route.file.page
        : null;
      if (page && (page.page === "manifest" || page.page === "data-file")) {
        await loadManifestEntryPage(sessionId, page.manifest, 0);
      }
      return;
    }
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
  }, [
    loadColumnChunkPage,
    loadManifestEntryPage,
    loadManifestPage,
    loadParquetPagePage,
    loadRowGroupPage,
    workspaceRef,
  ]);

  return {
    loadRowGroupPage,
    loadColumnChunkPage,
    loadParquetPagePage,
    loadPreview,
    ensureRouteData,
    loadManifestPage,
    loadManifestEntryPage,
    initializeSession,
  };
}
