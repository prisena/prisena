import { inspectorApi } from "../../api";
import { errorMessage } from "../../shared/errors";
import { windowOffsetFor } from "../../shared/paging";
import type { InspectionRoute } from "../../types";
import { structureWindowRows } from "../../workbench/inspectionPaging";
import {
  addressedFileReference,
  addressedParquetPage,
  inspectionRouteKey,
  parquetRoutePage,
} from "../../workbench/inspectionRoute";
import { parquetPageCollectionKey } from "../../workbench/previewScope";
import {
  getSessionState,
  getTabState,
} from "../../workbench/workspaceState";
import { sessionIsLive } from "../../workbench/workspaceState";
import { projectParquetPageIntrospect } from "./parquetActions";
import {
  FormatFrontendError,
  type FormatCapabilities,
  type FrontendScopeLease,
  type FormatSessionIOContribution,
  type FormatSessionIORuntime,
} from "./types";

export interface ParquetSessionIO extends FormatSessionIOContribution {
  loadRowGroupPage(
    sessionId: string,
    offset: number,
    fileReference?: string,
  ): Promise<void>;
  loadColumnChunkPage(
    sessionId: string,
    rowGroup: number,
    offset: number,
    fileReference?: string,
    owner?: "route" | "outline",
  ): Promise<void>;
  loadParquetPagePage(
    sessionId: string,
    route: InspectionRoute,
    rowGroup: number,
    column: number,
    offset: number,
    owner?: "route" | "outline",
  ): Promise<void>;
  loadParquetPageDetail(
    sessionId: string,
    tabId: string,
    rowGroup: number,
    column: number,
    page: number,
  ): Promise<void>;
}

function metadataRequestKey(
  ...parts: readonly (string | number | undefined)[]
): string {
  return JSON.stringify(parts.map((part) => part ?? null));
}

function parquetSubjectKey(fileReference?: string): string {
  return fileReference === undefined ? "session" : `file:${fileReference}`;
}

function requireSelectedFormatFunction(
  formatFunctions: FormatCapabilities,
  functionId: Parameters<FormatCapabilities["requireRequestable"]>[0],
): boolean {
  try {
    formatFunctions.requireRequestable(functionId);
    return true;
  } catch (error) {
    if (error instanceof FormatFrontendError && error.code === "functionUnavailable") {
      return false;
    }
    throw error;
  }
}

/**
 * The one Parquet reader used by a standalone target and by table-owned
 * private Parquet children. The host supplies lifecycle and child-authority
 * checks; this adapter owns request identity, native calls and publication.
 */
export function createParquetSessionIO(
  runtime: FormatSessionIORuntime,
): ParquetSessionIO {
  const requireStructure = (
    sessionId: string,
    standaloneFunctionId:
      | "parquet.row-groups"
      | "parquet.column-chunks"
      | "parquet.pages",
  ): boolean => {
    const session = getSessionState(runtime.getWorkspace(), sessionId);
    if (!session || !sessionIsLive(session)) return false;
    if (session.overview.targetKind === "parquetFile") {
      return requireSelectedFormatFunction(runtime.formatFunctions, standaloneFunctionId);
    }
    if (session.overview.targetKind === "paimonTable") {
      return requireSelectedFormatFunction(
        runtime.formatFunctions,
        "paimon.child.parquet.structure",
      );
    }
    if (session.overview.targetKind === "deltaTable") {
      return requireSelectedFormatFunction(runtime.formatFunctions, "delta.child.parquet.structure");
    }
    if (session.overview.targetKind === "hudiTable") {
      return requireSelectedFormatFunction(runtime.formatFunctions, "hudi.child.parquet.structure");
    }
    if (session.overview.targetKind === "icebergTable") {
      return requireSelectedFormatFunction(runtime.formatFunctions, "iceberg.child.parquet.structure");
    }
    return true;
  };

  // Temporary adapter: a standalone request holds its producing Session/epoch
  // until native completion; table-owned children keep their table authority.
  const acquireStructureLease = (
    sessionId: string,
    fileReference: string | undefined,
  ): FrontendScopeLease | null | undefined => {
    const session = getSessionState(runtime.getWorkspace(), sessionId);
    if (session?.overview.targetKind !== "parquetFile") return undefined;
    return fileReference === undefined
      ? runtime.acquireParquetSessionLease(sessionId) : null;
  };

  const loadRowGroupPage = async (
    sessionId: string,
    offset: number,
    fileReference?: string,
  ) => {
    if (!requireStructure(sessionId, "parquet.row-groups")) return;
    if (!await runtime.admitPrivateFileReference(sessionId, fileReference)) return;
    const subjectKey = parquetSubjectKey(fileReference);
    const limit = structureWindowRows();
    const key = metadataRequestKey(
      "rowGroups",
      sessionId,
      subjectKey,
      offset,
      limit,
    );
    const lease = acquireStructureLease(sessionId, fileReference);
    if (lease === null) return;
    await runtime.metadataRequests.run(
      sessionId,
      key,
      () => {
        const pending = getSessionState(runtime.getWorkspace(), sessionId)
          ?.pendingMetadata;
        return pending?.kind === "rowGroups"
          && pending.subjectKey === subjectKey
          && pending.offset === offset
          && pending.limit === limit;
      },
      async () => {
        const requestId = runtime.nextMetadataRequestId();
        if (!runtime.dispatch({
          type: "metadata/row-groups-started",
          sessionId,
          requestId,
          subjectKey,
          offset,
          limit,
        })) return;
        try {
          const page = await inspectorApi.getRowGroups(
            sessionId,
            offset,
            limit,
            fileReference,
          );
          if (lease && !lease.current()) return;
          runtime.dispatch({
            type: "metadata/row-groups-loaded",
            sessionId,
            requestId,
            subjectKey,
            page,
          });
        } catch (error) {
          if (lease && !lease.current()) return;
          runtime.dispatch({
            type: "metadata/row-groups-failed",
            sessionId,
            requestId,
            subjectKey,
            offset,
            limit,
            error: errorMessage(error),
          });
        }
      },
    ).finally(() => lease?.release());
  };

  const loadColumnChunkPage = async (
    sessionId: string,
    rowGroup: number,
    offset: number,
    fileReference?: string,
    owner: "route" | "outline" = "route",
  ) => {
    if (!requireStructure(sessionId, "parquet.column-chunks")) return;
    if (!await runtime.admitPrivateFileReference(sessionId, fileReference)) return;
    const subjectKey = parquetSubjectKey(fileReference);
    const routeOwned = owner === "route";
    const limit = structureWindowRows();
    if (
      !routeOwned
      && getSessionState(runtime.getWorkspace(), sessionId)?.metadata.parquetSubjectKey
        !== subjectKey
    ) return;
    const key = metadataRequestKey(
      routeOwned ? "columnChunks" : "outlineColumnChunks",
      sessionId,
      subjectKey,
      rowGroup,
      offset,
      limit,
    );
    const lease = acquireStructureLease(sessionId, fileReference);
    if (lease === null) return;
    await runtime.metadataRequests.run(
      routeOwned ? sessionId : `${sessionId}:outline-columns`,
      key,
      () => {
        const session = getSessionState(runtime.getWorkspace(), sessionId);
        if (routeOwned) {
          const pending = session?.pendingMetadata;
          return pending?.kind === "columnChunks"
            && pending.subjectKey === subjectKey
            && pending.rowGroup === rowGroup
            && pending.offset === offset
            && pending.limit === limit;
        }
        const pending = session?.pendingOutlineColumn;
        return pending?.subjectKey === subjectKey
          && pending.rowGroup === rowGroup
          && pending.offset === offset
          && pending.limit === limit;
      },
      async () => {
        if (
          !routeOwned
          && getSessionState(runtime.getWorkspace(), sessionId)?.metadata.parquetSubjectKey
            !== subjectKey
        ) return;
        const requestId = runtime.nextMetadataRequestId();
        const started = runtime.dispatch(routeOwned
          ? {
              type: "metadata/column-chunks-started",
              sessionId,
              requestId,
              subjectKey,
              rowGroup,
              offset,
              limit,
            }
          : {
              type: "metadata/outline-column-chunks-started",
              sessionId,
              requestId,
              subjectKey,
              rowGroup,
              offset,
              limit,
            });
        if (!started) return;
        try {
          const page = await inspectorApi.getColumnChunks(
            sessionId,
            rowGroup,
            offset,
            limit,
            fileReference,
          );
          if (lease && !lease.current()) return;
          runtime.dispatch(routeOwned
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
          if (lease && !lease.current()) return;
          runtime.dispatch(routeOwned
            ? {
                type: "metadata/column-chunks-failed",
                sessionId,
                requestId,
                subjectKey,
                rowGroup,
                offset,
                limit,
                error: errorMessage(error),
              }
            : {
                type: "metadata/outline-column-chunks-failed",
                sessionId,
                requestId,
                subjectKey,
                rowGroup,
                offset,
                limit,
                error: errorMessage(error),
              });
        }
      },
    ).finally(() => lease?.release());
  };

  const loadParquetPagePage = async (
    sessionId: string,
    route: InspectionRoute,
    rowGroup: number,
    column: number,
    offset: number,
    owner: "route" | "outline" = "route",
  ) => {
    if (!requireStructure(sessionId, "parquet.pages")) return;
    const fileReference = addressedFileReference(route);
    if (!await runtime.admitPrivateFileReference(sessionId, fileReference)) return;
    const subjectKey = parquetSubjectKey(fileReference);
    const routeOwned = owner === "route";
    const limit = structureWindowRows();
    if (
      routeOwned
        ? !runtime.routeIsOpen(sessionId, route)
        : getSessionState(runtime.getWorkspace(), sessionId)?.metadata.parquetSubjectKey
            !== subjectKey
    ) return;
    const routeKey = inspectionRouteKey(route);
    const key = metadataRequestKey(
      routeOwned ? "pages" : "outlinePages",
      sessionId,
      subjectKey,
      routeOwned ? routeKey : undefined,
      rowGroup,
      column,
      offset,
      limit,
    );
    const lease = acquireStructureLease(sessionId, fileReference);
    if (lease === null) return;
    await runtime.metadataRequests.run(
      routeOwned ? sessionId : `${sessionId}:outline`,
      key,
      () => {
        const session = getSessionState(runtime.getWorkspace(), sessionId);
        if (routeOwned) {
          const pending = session?.pendingMetadata;
          return pending?.kind === "pages"
            && inspectionRouteKey(pending.route) === routeKey
            && pending.rowGroup === rowGroup
            && pending.column === column
            && pending.offset === offset
            && pending.limit === limit;
        }
        const pending = session?.pendingOutlinePage;
        return pending?.subjectKey === subjectKey
          && pending.rowGroup === rowGroup
          && pending.column === column
          && pending.offset === offset
          && pending.limit === limit;
      },
      async () => {
        if (
          routeOwned
            ? !runtime.routeIsOpen(sessionId, route)
            : getSessionState(runtime.getWorkspace(), sessionId)?.metadata.parquetSubjectKey
                !== subjectKey
        ) return;
        const requestId = runtime.nextMetadataRequestId();
        const started = runtime.dispatch(routeOwned
          ? {
              type: "metadata/pages-started",
              sessionId,
              route,
              requestId,
              rowGroup,
              column,
              offset,
              limit,
            }
          : {
              type: "metadata/outline-pages-started",
              sessionId,
              requestId,
              subjectKey,
              rowGroup,
              column,
              offset,
              limit,
            });
        if (!started) return;
        try {
          const page = await inspectorApi.getParquetPages(
            sessionId,
            rowGroup,
            column,
            offset,
            limit,
            fileReference,
          );
          if (lease && !lease.current()) return;
          runtime.dispatch(routeOwned
            ? { type: "metadata/pages-loaded", sessionId, requestId, route, page }
            : {
                type: "metadata/outline-pages-loaded",
                sessionId,
                requestId,
                subjectKey,
                page,
              });
        } catch (error) {
          if (lease && !lease.current()) return;
          runtime.dispatch(routeOwned
            ? {
                type: "metadata/pages-failed",
                sessionId,
                requestId,
                route,
                rowGroup,
                column,
                offset,
                limit,
                error: errorMessage(error),
              }
            : {
                type: "metadata/outline-pages-failed",
                sessionId,
                requestId,
                subjectKey,
                rowGroup,
                column,
                offset,
                limit,
                error: errorMessage(error),
              });
        }
      },
    ).finally(() => lease?.release());
  };

  const loadParquetPageDetail = async (
    sessionId: string,
    tabId: string,
    rowGroup: number,
    column: number,
    page: number,
  ) => {
    const tab = getTabState(runtime.getWorkspace(), tabId);
    if (tab?.kind !== "file" || tab.sessionId !== sessionId) return;
    const routePage = addressedParquetPage(tab.route);
    if (
      routePage?.page !== "page"
      || routePage.rowGroup !== rowGroup
      || routePage.column !== column
      || routePage.parquetPage !== page
    ) return;
    if (tab.route.root !== "file") return;
    if (tab.route.file.kind === "parquetFile") {
      const projected = projectParquetPageIntrospect(
        runtime.formatFunctions,
        tab.route.file.page,
      );
      if (
        projected.kind !== "function"
        || !requireSelectedFormatFunction(
          runtime.formatFunctions,
          projected.functionId,
        )
      ) return;
    } else if (!await runtime.admitNestedDetail(sessionId, tab.route)) {
      return;
    }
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
        const requestId = runtime.nextDetailRequestId();
        if (!runtime.dispatch({
          type: "page-detail/started",
          sessionId,
          tabId,
          requestId,
          subjectKey,
          rowGroup,
          column,
          page,
        })) return;
        runtime.dispatch({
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
    const lease = tab.route.file.kind === "parquetFile"
      ? runtime.acquireParquetTabLease(sessionId, tabId) : undefined;
    if (lease === null) return;
    const requestId = runtime.nextDetailRequestId();
    if (!runtime.dispatch({
      type: "page-detail/started",
      sessionId,
      tabId,
      requestId,
      subjectKey,
      rowGroup,
      column,
      page,
    })) {
      lease?.release();
      return;
    }
    try {
      const data = await inspectorApi.getParquetPageDetail(
        sessionId,
        rowGroup,
        column,
        page,
        fileReference,
      );
      if (lease && !lease.current()) return;
      runtime.dispatch({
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
      if (lease && !lease.current()) return;
      runtime.dispatch({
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
    } finally {
      lease?.release();
    }
  };

  const ensureRouteData = async (
    sessionId: string,
    route: InspectionRoute,
  ) => {
    const session = getSessionState(runtime.getWorkspace(), sessionId);
    if (
      session?.overview.targetKind !== "parquetFile"
      || route.root !== "file"
      || route.file.kind !== "parquetFile"
      || !runtime.routeIsOpen(sessionId, route)
    ) return;
    if (!requireSelectedFormatFunction(
      runtime.formatFunctions,
      runtime.formatFunctions.projectRoute(route.file).required.functionId,
    )) return;
    await runtime.ensureQuickLook(sessionId, route);
    if (!runtime.routeIsOpen(sessionId, route)) return;
    const fileRoute = route.file.page;
    if (fileRoute.page === "row-groups") {
      // A fast navigation can leave Overview while Open's initial Quick Look
      // is pending. The Row Groups route must acquire its own first window.
      const current = getSessionState(runtime.getWorkspace(), sessionId);
      if (session.overview.rowGroupCount > 0 && current?.metadata.rowGroups.length === 0) {
        await loadRowGroupPage(sessionId, 0);
      }
      return;
    }
    if (
      fileRoute.page !== "row-group"
      && fileRoute.page !== "column-chunk"
      && fileRoute.page !== "page"
      && fileRoute.page !== "page-stored-payload"
    ) return;
    let current = getSessionState(runtime.getWorkspace(), sessionId);
    if (!current) return;
    const rowGroupOffset = windowOffsetFor(fileRoute.rowGroup, structureWindowRows());
    const groupLoaded = current.metadata.parquetSubjectKey === "session"
      && current.metadata.rowGroups.some((group) => group.ordinal === fileRoute.rowGroup);
    if (!groupLoaded) {
      await loadRowGroupPage(sessionId, rowGroupOffset);
      if (!runtime.routeIsOpen(sessionId, route)) return;
      current = getSessionState(runtime.getWorkspace(), sessionId);
      if (!current?.metadata.rowGroups.some((group) => group.ordinal === fileRoute.rowGroup)) {
        return;
      }
    }
    const requestedColumn = fileRoute.page === "column-chunk"
      || fileRoute.page === "page"
      || fileRoute.page === "page-stored-payload"
      ? fileRoute.column
      : null;
    const loadedColumns = current.metadata.parquetSubjectKey === "session"
      ? current.metadata.columnChunks[fileRoute.rowGroup]
      : undefined;
    const columnLoaded = requestedColumn === null
      ? Boolean(loadedColumns)
      : loadedColumns?.items.some((item) => item.ordinal === requestedColumn) ?? false;
    if (!columnLoaded) {
      const columnOffset = requestedColumn === null
        ? 0
        : windowOffsetFor(requestedColumn, structureWindowRows());
      await loadColumnChunkPage(sessionId, fileRoute.rowGroup, columnOffset);
      if (!runtime.routeIsOpen(sessionId, route)) return;
      const refreshed = getSessionState(runtime.getWorkspace(), sessionId)?.metadata;
      if (
        refreshed?.parquetSubjectKey !== "session"
        || (requestedColumn === null
          ? !refreshed.columnChunks[fileRoute.rowGroup]
          : !refreshed.columnChunks[fileRoute.rowGroup]?.items.some(
              (item) => item.ordinal === requestedColumn,
            ))
      ) return;
    }
    if (
      fileRoute.page !== "column-chunk"
      && fileRoute.page !== "page"
      && fileRoute.page !== "page-stored-payload"
    ) return;
    const pageKey = parquetPageCollectionKey(fileRoute.rowGroup, fileRoute.column);
    const refreshedMetadata = getSessionState(runtime.getWorkspace(), sessionId)
      ?.metadata;
    const loaded = refreshedMetadata?.parquetSubjectKey === "session"
      ? refreshedMetadata.pages[pageKey]
      : undefined;
    const requestedPage = fileRoute.page === "page"
      || fileRoute.page === "page-stored-payload"
      ? fileRoute.parquetPage
      : 0;
    if (!loaded?.items.some((item) => item.ordinal === requestedPage)) {
      await loadParquetPagePage(
        sessionId,
        route,
        fileRoute.rowGroup,
        fileRoute.column,
        windowOffsetFor(requestedPage, structureWindowRows()),
      );
    }
  };

  const initializeSession = async (
    sessionId: string,
    route: InspectionRoute,
  ) => {
    const session = getSessionState(runtime.getWorkspace(), sessionId);
    if (
      session?.overview.targetKind !== "parquetFile"
      || route.root !== "file"
      || route.file.kind !== "parquetFile"
    ) return;
    if (!requireSelectedFormatFunction(
      runtime.formatFunctions,
      runtime.formatFunctions.projectRoute(route.file).required.functionId,
    )) return;
    await runtime.ensureQuickLook(sessionId, route);
    if (!runtime.routeIsOpen(sessionId, route)) return;
    const filePage = parquetRoutePage(route.file);
    const rowGroup = filePage && (
      filePage.page === "row-group"
      || filePage.page === "column-chunk"
      || filePage.page === "page"
      || filePage.page === "page-stored-payload"
    ) ? filePage.rowGroup : 0;
    await loadRowGroupPage(
      sessionId,
      windowOffsetFor(rowGroup, structureWindowRows()),
    );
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
      ? windowOffsetFor(filePage.column, structureWindowRows())
      : 0;
    await loadColumnChunkPage(sessionId, filePage.rowGroup, columnOffset);
    if (
      filePage.page !== "column-chunk"
      && filePage.page !== "page"
      && filePage.page !== "page-stored-payload"
    ) return;
    const pageOffset = filePage.page === "page"
      || filePage.page === "page-stored-payload"
      ? windowOffsetFor(filePage.parquetPage, structureWindowRows())
      : 0;
    await loadParquetPagePage(
      sessionId,
      route,
      filePage.rowGroup,
      filePage.column,
      pageOffset,
    );
  };

  return Object.freeze({
    loadRowGroupPage,
    loadColumnChunkPage,
    loadParquetPagePage,
    loadParquetPageDetail,
    ensureRouteData,
    initializeSession,
  });
}
