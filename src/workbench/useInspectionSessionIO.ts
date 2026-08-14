import { useMemo, useRef, type RefObject } from "react";
import { inspectorApi } from "../api";
import { errorMessage } from "../shared/errors";
import type { InspectionRoute, ParquetPreviewScope } from "../types";
import {
  addressedFileReference,
  addressedParquetPage,
  inspectionRouteKey,
  parquetRoutePage,
} from "./inspectionRoute";
import { createMetadataRequestCoordinator } from "./metadataRequestCoordinator";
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

function metadataRequestKey(
  ...parts: readonly (string | number | undefined)[]
): string {
  return JSON.stringify(parts.map((part) => part ?? null));
}

function parquetSubjectKey(fileReference?: string): string {
  return fileReference === undefined ? "session" : `file:${fileReference}`;
}

function inspectionRouteIsOpen(
  state: InspectorWorkspaceState,
  sessionId: string,
  route: InspectionRoute,
): boolean {
  const routeKey = inspectionRouteKey(route);
  return Object.values(state.tabs).some(
    (tab) => tab.kind === "file"
      && tab.sessionId === sessionId
      && inspectionRouteKey(tab.route) === routeKey,
  );
}

interface InspectionSessionIOSequences {
  metadata: number;
  preview: number;
  pageDetail: number;
}

interface InspectionSessionIODependencies {
  readonly workspaceRef: RefObject<InspectorWorkspaceState>;
  readonly dispatch: WorkspaceDispatch;
  readonly metadataRequests?: ReturnType<typeof createMetadataRequestCoordinator>;
  readonly sequences?: InspectionSessionIOSequences;
}

interface InspectionSessionIOCallbackDependencies {
  readonly workspaceRef: RefObject<InspectorWorkspaceState>;
  readonly dispatch: WorkspaceDispatch;
  readonly metadataRequests: ReturnType<typeof createMetadataRequestCoordinator>;
  readonly sequences: InspectionSessionIOSequences;
}

/**
 * Builds the Session I/O adapter without requiring a React renderer. Keeping
 * the hooks wrapper below this seam lets lifecycle tests count native calls at
 * the actual admission boundary rather than only exercising reducer actions.
 */
export function createInspectionSessionIO({
  workspaceRef,
  dispatch,
  metadataRequests = createMetadataRequestCoordinator(),
  sequences = { metadata: 0, preview: 0, pageDetail: 0 },
}: InspectionSessionIODependencies) {
  return createInspectionSessionIOCallbacks({
    workspaceRef,
    dispatch,
    metadataRequests,
    sequences,
  });
}

export function useInspectionSessionIO({
  workspaceRef,
  dispatch,
}: {
  workspaceRef: RefObject<InspectorWorkspaceState>;
  dispatch: WorkspaceDispatch;
}) {
  const sequencesRef = useRef<InspectionSessionIOSequences>({
    metadata: 0,
    preview: 0,
    pageDetail: 0,
  });
  const metadataRequestsRef = useRef(createMetadataRequestCoordinator());

  return useMemo(() => createInspectionSessionIO({
    workspaceRef,
    dispatch,
    metadataRequests: metadataRequestsRef.current,
    sequences: sequencesRef.current,
  }), [dispatch, workspaceRef]);
}

function createInspectionSessionIOCallbacks({
  workspaceRef,
  dispatch,
  metadataRequests,
  sequences,
}: InspectionSessionIOCallbackDependencies) {

  const loadRowGroupPage = (
    sessionId: string,
    offset: number,
    fileReference?: string,
  ) => {
    const subjectKey = parquetSubjectKey(fileReference);
    const key = metadataRequestKey(
      "rowGroups",
      sessionId,
      subjectKey,
      offset,
      ROW_GROUP_PAGE_SIZE,
    );
    return metadataRequests.run(
      sessionId,
      key,
      () => {
        const pending = getSessionState(workspaceRef.current, sessionId)
          ?.pendingMetadata;
        return pending?.kind === "rowGroups"
          && pending.subjectKey === subjectKey
          && pending.offset === offset
          && pending.limit === ROW_GROUP_PAGE_SIZE;
      },
      async () => {
        sequences.metadata += 1;
        const requestId = `metadata-${sequences.metadata}`;
        if (!dispatch({
          type: "metadata/row-groups-started",
          sessionId,
          requestId,
          subjectKey,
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
            subjectKey,
            page,
          });
        } catch (error) {
          dispatch({
            type: "metadata/row-groups-failed",
            sessionId,
            requestId,
            subjectKey,
            offset,
            limit: ROW_GROUP_PAGE_SIZE,
            error: errorMessage(error),
          });
        }
      },
    );
  };

  const loadManifestPage = (
    sessionId: string,
    offset: number,
  ) => {
    const key = metadataRequestKey(
      "manifests",
      offset,
      MANIFEST_PAGE_SIZE,
    );
    return metadataRequests.run(
      sessionId,
      key,
      () => {
        const pending = getSessionState(workspaceRef.current, sessionId)
          ?.pendingMetadata;
        return pending?.kind === "manifests"
          && pending.offset === offset
          && pending.limit === MANIFEST_PAGE_SIZE;
      },
      async () => {
        sequences.metadata += 1;
        const requestId = `metadata-${sequences.metadata}`;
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
          dispatch({
            type: "metadata/manifests-loaded",
            sessionId,
            requestId,
            page,
          });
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
      },
    );
  };

  const loadManifestEntryPage = (
    sessionId: string,
    manifest: string,
    offset: number,
  ) => {
    const key = metadataRequestKey(
      "manifestEntries",
      manifest,
      offset,
      MANIFEST_PAGE_SIZE,
    );
    return metadataRequests.run(
      sessionId,
      key,
      () => {
        const pending = getSessionState(workspaceRef.current, sessionId)
          ?.pendingMetadata;
        return pending?.kind === "manifestEntries"
          && pending.manifest === manifest
          && pending.offset === offset
          && pending.limit === MANIFEST_PAGE_SIZE;
      },
      async () => {
        sequences.metadata += 1;
        const requestId = `metadata-${sequences.metadata}`;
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
      },
    );
  };

  const loadColumnChunkPage = (
    sessionId: string,
    rowGroup: number,
    offset: number,
    fileReference?: string,
    owner: "route" | "outline" = "route",
  ) => {
    const subjectKey = parquetSubjectKey(fileReference);
    const routeOwned = owner === "route";
    if (
      !routeOwned
      && getSessionState(workspaceRef.current, sessionId)?.metadata.parquetSubjectKey
        !== subjectKey
    ) return Promise.resolve();
    const key = metadataRequestKey(
      routeOwned ? "columnChunks" : "outlineColumnChunks",
      sessionId,
      subjectKey,
      rowGroup,
      offset,
      COLUMN_CHUNK_PAGE_SIZE,
    );
    return metadataRequests.run(
      routeOwned ? sessionId : `${sessionId}:outline-columns`,
      key,
      () => {
        const session = getSessionState(workspaceRef.current, sessionId);
        if (routeOwned) {
          const pending = session?.pendingMetadata;
          return pending?.kind === "columnChunks"
            && pending.subjectKey === subjectKey
            && pending.rowGroup === rowGroup
            && pending.offset === offset
            && pending.limit === COLUMN_CHUNK_PAGE_SIZE;
        }
        const pending = session?.pendingOutlineColumn;
        return pending?.subjectKey === subjectKey
          && pending.rowGroup === rowGroup
          && pending.offset === offset
          && pending.limit === COLUMN_CHUNK_PAGE_SIZE;
      },
      async () => {
        if (
          !routeOwned
          && getSessionState(workspaceRef.current, sessionId)?.metadata.parquetSubjectKey
            !== subjectKey
        ) return;
        sequences.metadata += 1;
        const requestId = `metadata-${sequences.metadata}`;
        const started = dispatch(routeOwned
          ? {
              type: "metadata/column-chunks-started",
              sessionId,
              requestId,
              subjectKey,
              rowGroup,
              offset,
              limit: COLUMN_CHUNK_PAGE_SIZE,
            }
          : {
              type: "metadata/outline-column-chunks-started",
              sessionId,
              requestId,
              subjectKey,
              rowGroup,
              offset,
              limit: COLUMN_CHUNK_PAGE_SIZE,
            });
        if (!started) return;
        try {
          const page = await inspectorApi.getColumnChunks(
            sessionId,
            rowGroup,
            offset,
            COLUMN_CHUNK_PAGE_SIZE,
            fileReference,
          );
          dispatch(routeOwned
            ? {
                type: "metadata/column-chunks-loaded",
                sessionId,
                requestId,
                subjectKey,
                rowGroup,
                page,
              }
            : {
                type: "metadata/outline-column-chunks-loaded",
                sessionId,
                requestId,
                subjectKey,
                rowGroup,
                page,
              });
        } catch (error) {
          dispatch(routeOwned
            ? {
                type: "metadata/column-chunks-failed",
                sessionId,
                requestId,
                subjectKey,
                rowGroup,
                offset,
                limit: COLUMN_CHUNK_PAGE_SIZE,
                error: errorMessage(error),
              }
            : {
                type: "metadata/outline-column-chunks-failed",
                sessionId,
                requestId,
                subjectKey,
                rowGroup,
                offset,
                limit: COLUMN_CHUNK_PAGE_SIZE,
                error: errorMessage(error),
              });
        }
      },
    );
  };

  const loadParquetPagePage = (
    sessionId: string,
    route: InspectionRoute,
    rowGroup: number,
    column: number,
    offset: number,
    owner: "route" | "outline" = "route",
  ) => {
    const fileReference = addressedFileReference(route);
    const subjectKey = parquetSubjectKey(fileReference);
    const routeOwned = owner === "route";
    if (
      routeOwned
        ? !inspectionRouteIsOpen(workspaceRef.current, sessionId, route)
        : getSessionState(workspaceRef.current, sessionId)?.metadata.parquetSubjectKey
            !== subjectKey
    ) {
      return Promise.resolve();
    }
    const key = metadataRequestKey(
      routeOwned ? "pages" : "outlinePages",
      sessionId,
      subjectKey,
      routeOwned ? inspectionRouteKey(route) : undefined,
      rowGroup,
      column,
      offset,
      PARQUET_PAGE_SIZE,
    );
    const routeKey = inspectionRouteKey(route);
    return metadataRequests.run(
      routeOwned ? sessionId : `${sessionId}:outline`,
      key,
      () => {
        const session = getSessionState(workspaceRef.current, sessionId);
        if (routeOwned) {
          const pending = session?.pendingMetadata;
          return pending?.kind === "pages"
            && inspectionRouteKey(pending.route) === routeKey
            && pending.rowGroup === rowGroup
            && pending.column === column
            && pending.offset === offset
            && pending.limit === PARQUET_PAGE_SIZE;
        }
        const pending = session?.pendingOutlinePage;
        return pending?.subjectKey === subjectKey
          && pending.rowGroup === rowGroup
          && pending.column === column
          && pending.offset === offset
          && pending.limit === PARQUET_PAGE_SIZE;
      },
      async () => {
        if (
          routeOwned
            ? !inspectionRouteIsOpen(workspaceRef.current, sessionId, route)
            : getSessionState(workspaceRef.current, sessionId)?.metadata.parquetSubjectKey
                !== subjectKey
        ) return;
        sequences.metadata += 1;
        const requestId = `metadata-${sequences.metadata}`;
        const started = routeOwned
          ? dispatch({
              type: "metadata/pages-started",
              sessionId,
              route,
              requestId,
              rowGroup,
              column,
              offset,
              limit: PARQUET_PAGE_SIZE,
            })
          : dispatch({
              type: "metadata/outline-pages-started",
              sessionId,
              requestId,
              subjectKey,
              rowGroup,
              column,
              offset,
              limit: PARQUET_PAGE_SIZE,
            });
        if (!started) return;
        try {
          const page = await inspectorApi.getParquetPages(
            sessionId,
            rowGroup,
            column,
            offset,
            PARQUET_PAGE_SIZE,
            fileReference,
          );
          if (routeOwned) {
            dispatch({
              type: "metadata/pages-loaded",
              sessionId,
              requestId,
              route,
              page,
            });
          } else {
            dispatch({
              type: "metadata/outline-pages-loaded",
              sessionId,
              requestId,
              subjectKey,
              page,
            });
          }
        } catch (error) {
          if (routeOwned) {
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
          } else {
            dispatch({
              type: "metadata/outline-pages-failed",
              sessionId,
              requestId,
              subjectKey,
              rowGroup,
              column,
              offset,
              limit: PARQUET_PAGE_SIZE,
              error: errorMessage(error),
            });
          }
        }
      },
    );
  };

  const loadPreview = async (
    sessionId: string,
    tabId: string,
    scope: ParquetPreviewScope,
    offset: number,
  ) => {
    // A Paimon Session previews the data file its Route addresses, and the
    // whole-file scope there means Physical File Rows, which are labelled as
    // such rather than presented as the table's rows.
    const route = getTabState(workspaceRef.current, tabId)?.route;
    const fileReference = route ? addressedFileReference(route) : undefined;
    const scopeKey = parquetPreviewScopeKey(scope, fileReference);
    sequences.preview += 1;
    const requestId = `preview-${sequences.preview}`;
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
  };

  const loadParquetPageDetail = async (
    sessionId: string,
    tabId: string,
    rowGroup: number,
    column: number,
    page: number,
  ) => {
    const tab = getTabState(workspaceRef.current, tabId);
    if (tab?.kind !== "file" || tab.sessionId !== sessionId) return;
    const routePage = addressedParquetPage(tab.route);
    if (
      routePage?.page !== "page"
      || routePage.rowGroup !== rowGroup
      || routePage.column !== column
      || routePage.parquetPage !== page
    ) return;
    const fileReference = addressedFileReference(tab.route);
    const subjectKey = parquetSubjectKey(fileReference);
    const retained = tab.pageDetail;
    if (
      retained?.subjectKey === subjectKey
      && retained.rowGroup === rowGroup
      && retained.column === column
      && retained.page === page
    ) {
      if (retained.loading) return;
      if (retained.data !== null) {
        // Re-activate the Tool without another native read. A fresh request ID
        // is presentation-visible so clicking Introspect again can reveal the
        // retained Physical entries after the user switched back to Preview.
        sequences.pageDetail += 1;
        const requestId = `page-detail-${sequences.pageDetail}`;
        if (!dispatch({
          type: "page-detail/started",
          sessionId,
          tabId,
          requestId,
          subjectKey,
          rowGroup,
          column,
          page,
        })) return;
        dispatch({
          type: "page-detail/loaded",
          sessionId,
          tabId,
          requestId,
          subjectKey,
          rowGroup,
          column,
          page,
          data: retained.data,
        });
        return;
      }
    }
    sequences.pageDetail += 1;
    const requestId = `page-detail-${sequences.pageDetail}`;
    if (!dispatch({
      type: "page-detail/started",
      sessionId,
      tabId,
      requestId,
      subjectKey,
      rowGroup,
      column,
      page,
    })) return;
    try {
      const data = await inspectorApi.getParquetPageDetail(
        sessionId,
        rowGroup,
        column,
        page,
        fileReference,
      );
      dispatch({
        type: "page-detail/loaded",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        rowGroup,
        column,
        page,
        data,
      });
    } catch (error) {
      dispatch({
        type: "page-detail/failed",
        sessionId,
        tabId,
        requestId,
        subjectKey,
        rowGroup,
        column,
        page,
        error: errorMessage(error),
      });
    }
  };

  const ensureRouteData = async (
    sessionId: string,
    route: InspectionRoute,
  ) => {
    if (route.root !== "file") return;
    if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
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
        && fileRoute.page !== "page-stored-payload"
      )
    ) return;
    let session = getSessionState(workspaceRef.current, sessionId);
    if (!session) return;
    const subjectKey = parquetSubjectKey(fileReference);
    const offset = Math.floor(fileRoute.rowGroup / ROW_GROUP_PAGE_SIZE)
      * ROW_GROUP_PAGE_SIZE;
    const groupLoaded = session.metadata.parquetSubjectKey === subjectKey
      && session.metadata.rowGroups.some(
        (group) => group.ordinal === fileRoute.rowGroup,
      );
    if (!groupLoaded) {
      await loadRowGroupPage(sessionId, offset, fileReference);
      if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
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
      || fileRoute.page === "page-stored-payload"
      ? fileRoute.column
      : null;
    const loadedColumns = session.metadata.parquetSubjectKey === subjectKey
      ? session.metadata.columnChunks[fileRoute.rowGroup]
      : undefined;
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
      if (!inspectionRouteIsOpen(workspaceRef.current, sessionId, route)) return;
      const refreshedColumns = getSessionState(workspaceRef.current, sessionId)
        ?.metadata;
      if (
        refreshedColumns?.parquetSubjectKey !== subjectKey
        || (requestedColumn === null
          ? !refreshedColumns.columnChunks[fileRoute.rowGroup]
          : !refreshedColumns.columnChunks[fileRoute.rowGroup]?.items.some(
              (column) => column.ordinal === requestedColumn,
            ))
      ) return;
    }
    if (
      fileRoute.page === "column-chunk"
      || fileRoute.page === "page"
      || fileRoute.page === "page-stored-payload"
    ) {
      const pageKey = parquetPageCollectionKey(
        fileRoute.rowGroup,
        fileRoute.column,
      );
      const refreshedMetadata = getSessionState(workspaceRef.current, sessionId)
        ?.metadata;
      const loaded = refreshedMetadata?.parquetSubjectKey === subjectKey
        ? refreshedMetadata.pages[pageKey]
        : undefined;
      const requestedPage = fileRoute.page === "page"
        || fileRoute.page === "page-stored-payload"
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
  };

  const initializeSession = async (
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
          || filePage.page === "page-stored-payload"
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
        && filePage.page !== "page-stored-payload"
      )
    ) return;
    const columnOffset = filePage.page === "column-chunk"
      || filePage.page === "page"
      || filePage.page === "page-stored-payload"
      ? Math.floor(filePage.column / COLUMN_CHUNK_PAGE_SIZE)
        * COLUMN_CHUNK_PAGE_SIZE
      : 0;
    await loadColumnChunkPage(sessionId, filePage.rowGroup, columnOffset);
    if (
      filePage.page === "column-chunk"
      || filePage.page === "page"
      || filePage.page === "page-stored-payload"
    ) {
      const pageOffset = filePage.page === "page"
        || filePage.page === "page-stored-payload"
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
  };

  return {
    loadRowGroupPage,
    loadColumnChunkPage,
    loadParquetPagePage,
    loadParquetPageDetail,
    loadPreview,
    ensureRouteData,
    loadManifestPage,
    loadManifestEntryPage,
    initializeSession,
  };
}
