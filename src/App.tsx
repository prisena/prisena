import { useCallback, useEffect, useLayoutEffect, useMemo, useRef } from "react";
import { useGenerator } from "./generator/useGenerator";
import {
  BUILD_FORMAT_PAIMON,
  BUILD_FORMAT_PARQUET,
  BUILD_QUERY,
  type ManagedBuildFormatId,
} from "./buildSelection";
import { useI18n } from "./i18n";
import { createEditorWindowHost } from "./editorWindows";
import { createNativeWorkspaceTabDrag } from "./workbench/nativeWorkspaceTabDrag";
import { createNativeWorkspaceWindowPlatform } from "./api/workspaceWindowPlatform";
import { editorTabPlacement, projectEditorWindowState } from "./workbench/editorWindowState";
import { inspectorApi, isTauri, nativeWindowLabel } from "./api";
import {
  makeMockColumnChunks,
  makeMockParquetPages,
  mockOverview,
  mockQueryResult,
  mockRowGroups,
} from "./mockData";
import { errorMessage } from "./shared/errors";
import type {
  AvroBlock,
  AvroFileRoute,
  AvroLevelActions,
  ColumnChunk,
  GenerationSnapshot,
  InspectionRoute,
  InspectorActions,
  InspectorData,
  InspectorWorkspaceActions,
  OrcColumn,
  OrcFileRoute,
  OrcLevelActions,
  OrcStream,
  OrcStripe,
  PaimonManifestEntry,
  PaimonLevelActions,
  ParquetFileRoute,
  ParquetPage,
  ParquetPreviewScope,
  QuickLookRequest,
  SectionKey,
  TargetKind,
  WorkbenchProps,
} from "./types";
import { InspectorWorkbench } from "./components/workbench/InspectorWorkbench";
import {
  preloadSqlEditor,
  releaseSqlEditorDocument,
} from "./components/sql-editor/LazyCodeMirrorEditor";
import {
  addressedFileReference,
  addressedOrcStream,
  addressedOrcSubjectKey,
  addressedParquetPage,
  avroRoute,
  csvRoute,
  icebergRoute,
  deltaRoute,
  hudiRoute,
  inspectionRouteKey,
  orcRoute,
  paimonRoute,
  parquetRoute,
  routeForPaimonDataFileIdentity,
  routeToParquetLevel,
} from "./workbench/inspectionRoute";
import { parquetPageCollectionKey } from "./workbench/previewScope";
import {
  getTabState,
  sessionTabRoute,
  getSessionState,
  projectWorkspaceRootBinding,
} from "./workbench/workspaceSelectors";
import type {
  InspectionSessionState,
  InspectorWorkspaceState,
} from "./workbench/workspaceState";
import { createWorkspacePaneBindingsProjector } from "./workbench/workspaceBindings";
import {
} from "./workbench/inspectionPaging";
import { useInspectionSessionIO } from "./workbench/useInspectionSessionIO";
import { useWorkspaceReducer } from "./workbench/useWorkspaceReducer";
import { useWorkspaceSources } from "./workbench/useWorkspaceSources";
import { executeSessionQuery } from "./workbench/queryExecution";
import { paimonDataFileRevealPathForRoute } from "./components/paimon/paimonInformationArchitecture";
import { connectNativeFileMenu } from "./nativeFileMenu";
import { structureWindowRows } from "./workbench/inspectionPaging";
import { evidenceWindowRows } from "./evidenceWindow";
import {
  bundledFormatFrontendModule,
  useFormatCapabilities,
  useFormatCapabilityStore,
  type AdmittedCapabilityDirectory,
} from "./formats/frontend";

const browser = !isTauri();
const browserParquet = browser && BUILD_FORMAT_PARQUET;
const initialMockChunks = browserParquet ? makeMockColumnChunks(0) : [];
const initialMockPages = browserParquet ? makeMockParquetPages(0, 0) : [];

const initialData: InspectorData = {
  targetKind: "parquetFile",
  overview: browserParquet ? mockOverview : null,
  quickLook: {},
  rowGroups: browserParquet ? mockRowGroups.slice(0, structureWindowRows()) : [],
  rowGroupOffset: 0,
  rowGroupLimit: structureWindowRows(),
  rowGroupTotal: browserParquet ? mockRowGroups.length : 0,
  columnPaths: browserParquet
    ? Object.fromEntries(initialMockChunks.map((column) => [
        column.ordinal,
        column.path,
      ]))
    : {},
  columnChunks: browserParquet
    ? {
        0: {
          status: "available" as const,
          offset: 0,
          limit: structureWindowRows(),
          total: initialMockChunks.length,
          items: initialMockChunks.slice(0, structureWindowRows()),
        },
      }
    : {},
  pages: browserParquet
    ? {
        [parquetPageCollectionKey(0, 0)]: {
          status: "available" as const,
          rowGroup: 0,
          column: 0,
          offset: 0,
          limit: structureWindowRows(),
          total: initialMockPages.length,
          items: initialMockPages.slice(0, structureWindowRows()),
          warnings: ["Browser preview uses illustrative Page headers."],
        },
      }
    : {},
  preview: null,
  pageDetail: null,
  query: browserParquet && BUILD_QUERY ? mockQueryResult : null,
};

export function App() {
  const { t } = useI18n();
  const formatCapabilities = useFormatCapabilities();
  const { workspace, workspaceRef, dispatch } = useWorkspaceReducer(initialData);
  // The Workspace owner alone applies epoch loss (ADR-0145): each valid
  // directory snapshot marks every Session whose exact Worker epoch ended.
  // Editor Windows receive the resulting Tab state through the owner
  // projection and never run a second reducer.
  const capabilityStore = useFormatCapabilityStore();
  useEffect(() => {
    let applied: AdmittedCapabilityDirectory | null = null;
    const sync = () => {
      const { admitted } = capabilityStore.getSnapshot();
      if (admitted === null || admitted === applied) return;
      applied = admitted;
      dispatch({
        type: "workers/directory-applied",
        directoryRevision: admitted.directory.revision,
        workers: admitted.workers.map((worker) => ({
          entryReference: worker.entry.entryReference,
          epochReference: worker.entry.epochReference,
          status: worker.entry.status,
        })),
      });
    };
    sync();
    return capabilityStore.subscribe(sync);
  }, [capabilityStore, dispatch]);
  const reportWindowError = useRef(() => {});
  reportWindowError.current = () => { dispatch({ type: "workspace/set-error", error: t("workspace.editorWindowUnavailable") }); };
  const nativeTabDrag = useMemo(() => createNativeWorkspaceTabDrag((source) => {
    const state = workspaceRef.current;
    const tab = state.tabs[source.tabId];
    return Boolean(tab && state.panes[source.paneId]?.tabIds.includes(source.tabId)
      && (!(tab.kind === "file" || tab.kind === "run") || !state.sessions[tab.sessionId]?.closeRequest));
  }), [workspaceRef]);
  const editorWindows = useMemo(() => createEditorWindowHost({
    detach: (tabId, windowId) => dispatch({ type: "editor-window/detach", tabId, windowId }),
    restore: (windowId) => { dispatch({ type: "editor-window/return", windowId }); },
    moveTab: (tabId, windowId) => { dispatch({ type: "editor-window/move-tab", tabId, windowId }); },
    focus: (windowId) => { dispatch({ type: "editor-window/focus", windowId }); },
    reportError: () => reportWindowError.current(),
    source: (tabId) => editorTabPlacement(workspaceRef.current, tabId),
    nativeWindows: isTauri() ? createNativeWorkspaceWindowPlatform(nativeWindowLabel()!) : undefined,
  }), [dispatch, workspaceRef]);
  useEffect(() => {
    const stop = editorWindows.start();
    return () => { const drag = nativeTabDrag.current(); if (drag) nativeTabDrag.cancel(drag.token); stop(); };
  }, [editorWindows, nativeTabDrag]);
  const retainedSqlSessionIdsRef = useRef(new Set(Object.keys(workspace.sessions)));
  const paimonRevealSequenceRef = useRef(0);
  const paimonRevealByTabRef = useRef(new Map<string, string>());
  useEffect(() => {
    preloadSqlEditor();
  }, []);
  useEffect(() => {
    const currentSessionIds = new Set(Object.keys(workspace.sessions));
    for (const sessionId of retainedSqlSessionIdsRef.current) {
      if (!currentSessionIds.has(sessionId)) releaseSqlEditorDocument(sessionId);
    }
    retainedSqlSessionIdsRef.current = currentSessionIds;
  }, [workspace.sessions]);
  const {
    loadRowGroupPage,
    loadColumnChunkPage,
    loadParquetPagePage,
    loadParquetPageDetail,
    loadManifestPage,
    loadManifestEntryPage,
    loadPaimonCurrentRevisionRoot,
    loadPaimonAccountPage,
    findPaimonMetadataDestination,
    findPaimonDataFileIdentityPage,
    findPaimonDataFileIdentityByFileReference,
    loadPaimonCurrentRevisionRawValue,
    loadPaimonCurrentRevisionText,
    loadPaimonOutlineStructure,
    loadIcebergRevisionRoot,
    loadIcebergPage,
    loadIcebergRetainedValue,
    loadDeltaRevisionRoot,
    loadDeltaPage,
    loadDeltaRetainedRaw,
    loadHudiRevisionRoot,loadHudiPage,loadHudiRaw,
    loadOrcSchemaPage,
    loadOrcStripePage,
    loadOrcColumnPage,
    loadOrcStreamPage,
    loadAvroSchemaPage,
    loadAvroBlockPage,
    loadPreview,
    ensureRouteData,
    loadQuickLook,
    initializeSession,
    introspectOrcStream,
    introspectAvroBlock,
  } = useInspectionSessionIO({
    workspaceRef,
    dispatch,
    formatFunctions: formatCapabilities,
  });
  const {
    loadWorkspaceEntries,
    pickWorkspaceRoot,
    openMountedRoot,
    cancelCurrentOpenAttempt,
    removeWorkspaceRoot,
    activateWorkspaceEntry,
    openFormat,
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
    retryFailedOpen,
    reopenLostSession,
    closeTab,
  } = useWorkspaceSources({
    workspaceRef,
    dispatch,
    initializeSession,
  });
  useEffect(() => {
    if (browser) return;
    let disposed = false;
    let disconnect: (() => void) | null = null;
    void connectNativeFileMenu(
      {
        openFile: async (presentingWindow) => {
          if (presentingWindow && !editorWindows.activate(presentingWindow)) return;
          await openFile({ presentingWindow });
        },
        openFolder: async (presentingWindow) => {
          if (presentingWindow && !editorWindows.activate(presentingWindow)) return;
          await pickWorkspaceRoot();
        },
      },
      undefined,
      nativeWindowLabel() ?? undefined,
    ).then((registeredDisconnect) => {
      if (disposed) registeredDisconnect();
      else disconnect = registeredDisconnect;
    }).catch((error) => {
      if (!disposed) {
        dispatch({ type: "workspace/set-error", error: errorMessage(error) });
      }
    });
    return () => {
      disposed = true;
      disconnect?.();
    };
  }, [editorWindows, openFile, pickWorkspaceRoot]);

  const navigate = useCallback((tabId: string, route: InspectionRoute) => {
    const snapshot = workspaceRef.current;
    const tab = getTabState(snapshot, tabId);
    if (!tab || (tab.kind !== "file" && tab.kind !== "run")) return;
    const sessionId = tab.sessionId;
    if (!getSessionState(snapshot, sessionId)) return;
    paimonRevealByTabRef.current.delete(tabId);
    dispatch({ type: "tab/navigate", sourceTabId: tabId, route });
    void ensureRouteData(sessionId, route);
  }, [ensureRouteData]);

  const navigateToLevel = useCallback((
    tabId: string,
    page: ParquetFileRoute,
  ) => {
    const current = sessionTabRoute(getTabState(workspaceRef.current, tabId));
    if (!current) return;
    navigate(tabId, routeToParquetLevel(current, page));
  }, [navigate]);

  const selectRowGroup = useCallback(async (tabId: string, ordinal: number) => {
    navigateToLevel(tabId, { page: "row-group", rowGroup: ordinal });
  }, [navigateToLevel]);

  const selectColumn = useCallback((tabId: string, column: ColumnChunk) => {
    navigateToLevel(tabId, {
      page: "column-chunk",
      rowGroup: column.rowGroup,
      column: column.ordinal,
    });
  }, [navigateToLevel]);

  const selectParquetPage = useCallback((
    tabId: string,
    page: ParquetPage,
  ) => {
    navigateToLevel(tabId, {
      page: "page",
      rowGroup: page.rowGroup,
      column: page.column,
      parquetPage: page.ordinal,
    });
  }, [navigateToLevel]);

  const selectSection = useCallback((tabId: string, section: SectionKey) => {
    const tab = getTabState(workspaceRef.current, tabId);
    if (!tab || (tab.kind !== "file" && tab.kind !== "run")) return;
    const sessionId = tab.sessionId;
    const session = getSessionState(workspaceRef.current, sessionId);
    if (!session) return;
    const route = routeForSection(session, tab.route, section);
    navigate(tabId, route);
  }, [navigate]);

  const runQuery = useCallback(async (
    sessionId: string,
    tabId: string,
    sql: string,
  ) => {
    await executeSessionQuery(
      workspaceRef,
      dispatch,
      sessionId,
      tabId,
      sql,
      formatCapabilities,
    );
  }, [formatCapabilities, dispatch, workspaceRef]);

  const makeSessionActions = useCallback((
    sessionId: string,
    tabId: string,
    targetKind: TargetKind,
  ): InspectorActions => {
    const routeOf = () => sessionTabRoute(getTabState(workspaceRef.current, tabId));
    // A Paimon Session reads its Parquet levels through the data file its Route
    // addresses; a Parquet Session reads its own file, and passes no reference.
    const reference = () => {
      const route = routeOf();
      return route ? addressedFileReference(route) : undefined;
    };
    const dismissCurrentOrcStreamDetail = () => {
      const route = routeOf();
      if (!route) return;
      const stream = addressedOrcStream(route);
      const subjectKey = addressedOrcSubjectKey(route);
      if (!stream || !subjectKey) return;
      dispatch({
        type: "orc/stream-detail-dismissed",
        sessionId,
        tabId,
        subjectKey,
        stripe: stream.stripe,
        stream: stream.stream,
      });
    };
    const shared = {
    selectSection(section: SectionKey) {
      selectSection(tabId, section);
    },
    loadRowGroupPage(offset: number) {
      return loadRowGroupPage(sessionId, offset, reference());
    },
    selectRowGroup(ordinal: number) {
      return selectRowGroup(tabId, ordinal);
    },
    loadColumnChunkPage(
      rowGroup: number,
      offset: number,
      owner: "route" | "outline" = "route",
    ) {
      return loadColumnChunkPage(
        sessionId,
        rowGroup,
        offset,
        reference(),
        owner,
      );
    },
    selectColumn(column: ColumnChunk) {
      selectColumn(tabId, column);
    },
    loadParquetPagePage(
      rowGroup: number,
      column: number,
      offset: number,
      owner: "route" | "outline" = "route",
    ) {
      const route = routeOf();
      return route
        ? loadParquetPagePage(
            sessionId,
            route,
            rowGroup,
            column,
            offset,
            owner,
          )
        : Promise.resolve();
    },
    selectParquetPage(page: ParquetPage) {
      selectParquetPage(tabId, page);
    },
    loadParquetPageDetail(rowGroup: number, column: number, page: number) {
      return loadParquetPageDetail(
        sessionId,
        tabId,
        rowGroup,
        column,
        page,
      );
    },
    loadPreview(scope: ParquetPreviewScope, offset: number) {
      return loadPreview(sessionId, tabId, scope, offset);
    },
    dismissPreview() {
      dispatch({ type: "preview/dismissed", sessionId, tabId });
    },
    dismissPageDetail() {
      dispatch({ type: "page-detail/dismissed", sessionId, tabId });
    },
    updateQueryDraft(sql: string) {
      dispatch({ type: "session/set-query-draft", sessionId, sql });
    },
    runQuery(sql: string) {
      return runQuery(sessionId, tabId, sql);
    },
    // The picture's three intents (ADR-0087). The account is Session state and
    // the two readings are the Tab's, which is why only the first is I/O.
    loadQuickLook(request: QuickLookRequest) {
      return loadQuickLook(sessionId, request, reference());
    },
    expandQuickLook(key: string) {
      dispatch({ type: "quick-look/expand", tabId, key });
    },
    setQuickLookHover(key: string | null) {
      dispatch({ type: "quick-look/hover", tabId, key });
    },
    setQuickLookRowFilter(key: string, text: string) {
      dispatch({ type: "quick-look/row-filter", tabId, key, text });
    },
    };
    const orcLevelActions: OrcLevelActions = {
      loadSchemaPage(offset: number) {
        return loadOrcSchemaPage(sessionId, offset);
      },
      loadStripePage(offset: number) {
        return loadOrcStripePage(sessionId, offset);
      },
      loadOrcColumnPage(stripe: number, offset: number) {
        return loadOrcColumnPage(sessionId, stripe, offset);
      },
      loadOrcStreamPage(stripe: number, column: number) {
        return loadOrcStreamPage(sessionId, stripe, column);
      },
      selectStripe(stripe: OrcStripe) {
        navigate(tabId, {
          root: "file",
          file: orcRoute({ page: "stripe", stripe: stripe.ordinal }),
        });
        return Promise.resolve();
      },
      selectOrcColumn(column: OrcColumn) {
        navigate(tabId, {
          root: "file",
          file: orcRoute({
            page: "column",
            stripe: column.stripeOrdinal,
            column: column.columnId,
          }),
        });
        return Promise.resolve();
      },
      selectOrcStream(stream: OrcStream) {
        navigate(tabId, {
          root: "file",
          file: orcRoute({
            page: "stream",
            stripe: stream.stripeOrdinal,
            stream: stream.streamOrdinal,
          }),
        });
      },
      introspectOrcStream(stripe: number, stream: number, offset = 0) {
        return introspectOrcStream(sessionId, tabId, stripe, stream, undefined, offset);
      },
      dismissOrcStreamDetail: dismissCurrentOrcStreamDetail,
    };
    const avroLevelActions: AvroLevelActions = {
      loadAvroSchemaPage(offset: number) {
        return loadAvroSchemaPage(sessionId, offset);
      },
      loadAvroBlockPage(offset: number) {
        return loadAvroBlockPage(sessionId, offset);
      },
      selectAvroBlock(block: AvroBlock) {
        navigate(tabId, {
          root: "file",
          file: avroRoute({ page: "block", block: block.ordinal }),
        });
      },
      introspectAvroBlock(block: number) {
        return introspectAvroBlock(sessionId, tabId, block);
      },
    };

    const navigatePaimonPhysical = (
      physical:
        | { kind: "orcFile"; page: OrcFileRoute }
        | { kind: "avroFile"; page: AvroFileRoute },
    ) => {
      const route = routeOf();
      if (
        route?.root !== "file"
        || route.file.kind !== "paimonTable"
        || route.file.page.page !== "data-file"
      ) return;
      navigate(tabId, {
        root: "file",
        file: paimonRoute({ ...route.file.page, within: null, physical }),
      });
    };
    const paimonLevelActions: PaimonLevelActions = {
      loadCurrentRevisionRoot() {
        return loadPaimonCurrentRevisionRoot(sessionId);
      },
      loadCurrentRevisionPage(request, owner = "route") {
        return loadPaimonAccountPage(sessionId, request, owner);
      },
      loadOutlineStructure(request) {
        return loadPaimonOutlineStructure(sessionId, request);
      },
      async revealMetadata(target) {
        const sourceTab = getTabState(workspaceRef.current, tabId);
        if (sourceTab?.kind !== "file" || sourceTab.sessionId !== sessionId) return;
        const sourceRouteKey = inspectionRouteKey(sourceTab.route);
        const requestId = `paimon-metadata-reveal-${++paimonRevealSequenceRef.current}`;
        paimonRevealByTabRef.current.set(tabId, requestId);
        const isCurrent = () => {
          const tab = getTabState(workspaceRef.current, tabId);
          const session = getSessionState(workspaceRef.current, sessionId);
          return paimonRevealByTabRef.current.get(tabId) === requestId
            && tab?.kind === "file" && tab.sessionId === sessionId
            && inspectionRouteKey(tab.route) === sourceRouteKey
            && session?.closeRequest === null;
        };
        try {
          const route = await findPaimonMetadataDestination(sessionId, target, isCurrent);
          if (!isCurrent()) return;
          if (route) navigate(tabId, route);
          else dispatch({
            type: "workspace/set-error",
            error: "The metadata member is not retained in this Current Revision lineage.",
            category: "metadata",
          });
        } catch (error) {
          if (isCurrent()) dispatch({
            type: "workspace/set-error", error: errorMessage(error), category: "metadata",
          });
        } finally {
          if (paimonRevealByTabRef.current.get(tabId) === requestId) {
            paimonRevealByTabRef.current.delete(tabId);
          }
        }
      },
      async revealDataFileIdentity(dataFileIdentityReference, revealPath) {
        const sourceTab = getTabState(workspaceRef.current, tabId);
        if (sourceTab?.kind !== "file" || sourceTab.sessionId !== sessionId) return;
        const sourceRouteKey = inspectionRouteKey(sourceTab.route);
        paimonRevealSequenceRef.current += 1;
        const requestId = `paimon-source-reveal-${paimonRevealSequenceRef.current}`;
        paimonRevealByTabRef.current.set(tabId, requestId);
        const isCurrent = () => {
          const tab = getTabState(workspaceRef.current, tabId);
          const session = getSessionState(workspaceRef.current, sessionId);
          return paimonRevealByTabRef.current.get(tabId) === requestId
            && tab?.kind === "file"
            && tab.sessionId === sessionId
            && inspectionRouteKey(tab.route) === sourceRouteKey
            && session?.closeRequest === null;
        };
        try {
          const found = await findPaimonDataFileIdentityPage(
            sessionId,
            dataFileIdentityReference,
            isCurrent,
          );
          if (!found || !isCurrent()) {
            if (isCurrent()) {
              dispatch({
                type: "workspace/set-error",
                error: "The Current Revision data identity is not retained in the bounded account.",
                category: "metadata",
              });
            }
            return;
          }
          const route = routeForPaimonDataFileIdentity(
            found.item,
            found.request,
            revealPath,
          );
          navigate(tabId, route);
        } catch (error) {
          if (isCurrent()) {
            dispatch({
              type: "workspace/set-error",
              error: errorMessage(error),
              category: "metadata",
            });
          }
        } finally {
          if (paimonRevealByTabRef.current.get(tabId) === requestId) {
            paimonRevealByTabRef.current.delete(tabId);
          }
        }
      },
      loadCurrentRevisionText(kind) {
        return loadPaimonCurrentRevisionText(sessionId, kind);
      },
      loadCurrentRevisionRawValue(retainedValueReference) {
        return loadPaimonCurrentRevisionRawValue(sessionId, retainedValueReference);
      },
      loadManifestPage(offset: number) {
        return loadManifestPage(sessionId, offset);
      },
      async selectManifest(manifest: string) {
        navigate(tabId, {
          root: "file",
          file: paimonRoute({ page: "manifests" }),
        });
        await loadManifestEntryPage(sessionId, manifest, 0);
      },
      loadManifestEntryPage(manifest: string, offset: number) {
        return loadManifestEntryPage(sessionId, manifest, offset);
      },
      async selectDataFile(manifest: string, entry: PaimonManifestEntry) {
        if (!BUILD_FORMAT_PAIMON) return;
        void manifest;
        if (entry.drillIn.status !== "available") {
          navigate(tabId, {
            root: "file",
            file: paimonRoute({ page: "current-revision" }),
          });
          return;
        }
        const revealPath = paimonDataFileRevealPathForRoute(routeOf() ?? {
          root: "file",
          file: paimonRoute({ page: "data-files" }),
        });
        try {
          const found = await findPaimonDataFileIdentityByFileReference(
            sessionId,
            entry.drillIn.fileReference,
          );
          if (!found) {
            dispatch({
              type: "workspace/set-error",
              error: "The Current Revision data identity is not retained in the bounded account.",
              category: "metadata",
            });
            return;
          }
          navigate(tabId, routeForPaimonDataFileIdentity(
            found.item,
            found.request,
            revealPath,
          ));
        } catch (error) {
          dispatch({
            type: "workspace/set-error",
            error: errorMessage(error),
            category: "metadata",
          });
        }
      },
      loadSchemaPage(offset: number) {
        const fileReference = reference();
        return fileReference
          ? loadOrcSchemaPage(sessionId, offset, fileReference)
          : Promise.resolve();
      },
      loadStripePage(offset: number) {
        const fileReference = reference();
        return fileReference
          ? loadOrcStripePage(sessionId, offset, fileReference)
          : Promise.resolve();
      },
      selectStripe(stripe: OrcStripe) {
        navigatePaimonPhysical({
          kind: "orcFile",
          page: { page: "stripe", stripe: stripe.ordinal },
        });
        return Promise.resolve();
      },
      selectOrcColumn(column: OrcColumn) {
        navigatePaimonPhysical({
          kind: "orcFile",
          page: {
            page: "column",
            stripe: column.stripeOrdinal,
            column: column.columnId,
          },
        });
        return Promise.resolve();
      },
      selectOrcStream(stream: OrcStream) {
        navigatePaimonPhysical({
          kind: "orcFile",
          page: {
            page: "stream",
            stripe: stream.stripeOrdinal,
            stream: stream.streamOrdinal,
          },
        });
      },
      introspectOrcStream(stripe: number, stream: number, offset = 0) {
        return introspectOrcStream(sessionId, tabId, stripe, stream, reference(), offset);
      },
      dismissOrcStreamDetail: dismissCurrentOrcStreamDetail,
      selectAvroBlock(block: AvroBlock) {
        navigatePaimonPhysical({
          kind: "avroFile",
          page: { page: "block", block: block.ordinal },
        });
      },
      loadAvroSchemaPage(offset: number) {
        const fileReference = reference();
        return fileReference
          ? loadAvroSchemaPage(sessionId, offset, fileReference)
          : Promise.resolve();
      },
      loadAvroBlockPage(offset: number) {
        const fileReference = reference();
        return fileReference
          ? loadAvroBlockPage(sessionId, offset, fileReference)
          : Promise.resolve();
      },
      introspectAvroBlock(block: number) {
        return introspectAvroBlock(sessionId, tabId, block, reference());
      },
      openDataFileAsTarget(entry: PaimonManifestEntry) {
        return entry.drillIn.status === "available"
          ? openDataFileAsTarget(sessionId, entry.drillIn.fileReference)
          : Promise.resolve();
      },
      openDataFileReferenceAsTarget(fileReference: string) {
        return openDataFileAsTarget(sessionId, fileReference);
      },
    };

    const formatModule = bundledFormatFrontendModule(targetKind);
    const boundActions = formatModule.bindActions?.({
      targetKind,
      sharedActions: shared,
      parquetLevelActions: shared,
      orcLevelActions,
      avroLevelActions,
      paimonLevelActions,
      openTarget: () => openFormat(formatModule.descriptor.formatId),
    });
    if (boundActions) return boundActions;
    if (targetKind === "parquetFile") {
      throw new Error("Selected Parquet frontend has no action binding");
    }
    if (targetKind === "orcFile") {
      throw new Error("Selected ORC frontend has no action binding");
    }
    if (targetKind === "avroFile") {
      throw new Error("Selected Avro frontend has no action binding");
    }
    if (targetKind === "csvFile") {
      return {
        targetKind,
        ...shared,
      };
    }
    if (targetKind === "icebergTable") {
      const navigatePhysical = (
        physical:
          | { kind: "orcFile"; page: OrcFileRoute }
          | { kind: "avroFile"; page: AvroFileRoute },
      ) => {
        const route = routeOf();
        if (
          route?.root !== "file"
          || route.file.kind !== "icebergTable"
          || route.file.page.page !== "file-identity"
        ) return;
        navigate(tabId, {
          root: "file",
          file: icebergRoute({ ...route.file.page, within: null, physical }),
        });
      };
      return {
        targetKind,
        ...shared,
        loadRevisionRoot: () => loadIcebergRevisionRoot(sessionId),
        loadRevisionPage: (request, owner = "route") => (
          loadIcebergPage(sessionId, request, owner)
        ),
        loadRetainedValue: (request) => loadIcebergRetainedValue(sessionId, request),
        loadSchemaPage(offset) {
          const fileReference = reference();
          return fileReference
            ? loadOrcSchemaPage(sessionId, offset, fileReference)
            : Promise.resolve();
        },
        loadStripePage(offset) {
          const fileReference = reference();
          return fileReference
            ? loadOrcStripePage(sessionId, offset, fileReference)
            : Promise.resolve();
        },
        selectStripe(stripe) {
          navigatePhysical({
            kind: "orcFile",
            page: { page: "stripe", stripe: stripe.ordinal },
          });
          return Promise.resolve();
        },
        selectOrcColumn(column) {
          navigatePhysical({
            kind: "orcFile",
            page: {
              page: "column",
              stripe: column.stripeOrdinal,
              column: column.columnId,
            },
          });
          return Promise.resolve();
        },
        selectOrcStream(stream) {
          navigatePhysical({
            kind: "orcFile",
            page: {
              page: "stream",
              stripe: stream.stripeOrdinal,
              stream: stream.streamOrdinal,
            },
          });
        },
        introspectOrcStream(stripe, stream, offset = 0) {
          return introspectOrcStream(
            sessionId,
            tabId,
            stripe,
            stream,
            reference(),
            offset,
          );
        },
        dismissOrcStreamDetail: dismissCurrentOrcStreamDetail,
        selectAvroBlock(block) {
          navigatePhysical({
            kind: "avroFile",
            page: { page: "block", block: block.ordinal },
          });
        },
        loadAvroSchemaPage(offset) {
          const fileReference = reference();
          return fileReference
            ? loadAvroSchemaPage(sessionId, offset, fileReference)
            : Promise.resolve();
        },
        loadAvroBlockPage(offset) {
          const fileReference = reference();
          return fileReference
            ? loadAvroBlockPage(sessionId, offset, fileReference)
            : Promise.resolve();
        },
        introspectAvroBlock(block) {
          return introspectAvroBlock(sessionId, tabId, block, reference());
        },
        openMemberAsTarget(fileReference) {
          return openDataFileAsTarget(sessionId, fileReference);
        },
      };
    }
    if (targetKind === "deltaTable") {
      return {
        targetKind,
        ...shared,
        loadRevisionRoot: () => loadDeltaRevisionRoot(sessionId),
        loadRevisionPage: (request, owner = "route") => loadDeltaPage(sessionId, request, owner),
        loadRetainedRaw: (request) => loadDeltaRetainedRaw(sessionId, request),
        openMemberAsTarget: (fileReference) => openDataFileAsTarget(sessionId, fileReference),
      };
    }
    if(targetKind==="hudiTable")return{targetKind,...shared,loadRevisionRoot:()=>loadHudiRevisionRoot(sessionId),loadRevisionPage:(request,owner="route")=>loadHudiPage(sessionId,request,owner),loadRetainedRaw:(request)=>loadHudiRaw(sessionId,request),openMemberAsTarget:(fileRef)=>openDataFileAsTarget(sessionId,fileRef)};
    if (targetKind === "paimonTable") {
      throw new Error("Selected Paimon frontend has no action binding");
    }
    throw new Error(`Selected frontend module has no action binding for ${targetKind}`);
  }, [
    introspectAvroBlock,
    introspectOrcStream,
    loadColumnChunkPage,
    loadManifestEntryPage,
    loadManifestPage,
    loadPaimonAccountPage,
    findPaimonDataFileIdentityPage,
    findPaimonMetadataDestination,
    findPaimonDataFileIdentityByFileReference,
    loadPaimonCurrentRevisionRoot,
    loadOrcSchemaPage,
    loadOrcStripePage,
    loadAvroSchemaPage,
    loadAvroBlockPage,
    loadPaimonCurrentRevisionText,
    loadPaimonCurrentRevisionRawValue,
    loadPaimonOutlineStructure,
    loadIcebergRevisionRoot,
    loadIcebergPage,
    loadIcebergRetainedValue,
    loadDeltaRevisionRoot,
    loadDeltaPage,
    loadDeltaRetainedRaw,
    loadHudiRevisionRoot,loadHudiPage,loadHudiRaw,
    loadParquetPagePage,
    loadParquetPageDetail,
    loadPreview,
    loadRowGroupPage,
    navigate,
    openDataFileAsTarget,
    openFormat,
    runQuery,
    selectColumn,
    selectParquetPage,
    selectRowGroup,
    selectSection,
    workspaceRef,
  ]);

  const projectPaneBindings = useMemo(
    () => createWorkspacePaneBindingsProjector(makeSessionActions),
    [makeSessionActions],
  );
  const panes = useMemo(
    () => projectPaneBindings(projectEditorWindowState(workspace, null)),
    [projectPaneBindings, workspace],
  );
  const workspaceRoot = useMemo(
    () => projectWorkspaceRootBinding(workspace),
    [workspace],
  );
  const showGenerationTab = useCallback((snapshot: GenerationSnapshot) => {
    dispatch({
      type: "generation/tab-opened",
      snapshot,
      paneId: workspaceRef.current.activePaneId,
    });
  }, []);
  // The Workspace owner runs the one generation controller (ADR-0121). Editor
  // Windows present the same Workspace and receive this controller with their
  // snapshot, so no window starts a second poller or claims the live job.
  const generatorController = useGenerator({
    root: workspaceRoot,
    openTarget: openGeneratedTarget,
    refreshRoot: loadWorkspaceEntries,
    showJob: showGenerationTab,
  });
  // Every Tab showing the live job follows it (ADR-0092). The reducer decides
  // whether a Tab is still following, so this only forwards.
  const generationSnapshot = generatorController.snapshot;
  useEffect(() => {
    if (generationSnapshot) dispatch({ type: "generation/tab-synced", snapshot: generationSnapshot });
  }, [generationSnapshot]);
  const workspaceActions = useMemo<InspectorWorkspaceActions>(() => ({
    nativeTabDrag,
    moveTabToNewWindow: editorWindows.open,
    moveTabAtNativePointer: browser ? undefined : editorWindows.moveAtPointer,
    openFormat,
    openFile,
    openOrc,
    openAvro,
    openCsv,
    openPaimonTable,
    openIcebergTable,
    openDeltaTable,
    openHudiTable,
    openGeneratedTarget,
    openGenerationTab: showGenerationTab,
    pickWorkspaceRoot,
    loadWorkspaceEntries,
    activateWorkspaceEntry,
    removeWorkspaceRoot,
    openMountedRoot,
    cancelOpenAttempt: cancelCurrentOpenAttempt,
    retryFailedOpen,
    activatePane(paneId) {
      dispatch({ type: "pane/activate", paneId });
    },
    activateTab(paneId, tabId) {
      dispatch({ type: "tab/activate", paneId, tabId });
    },
    closeTab,
    // Deliberately ungated on `opening`. These four move Tabs between Panes and
    // touch nothing native, and ADR-0116 turns on a publication landing in the
    // slot its Opening Tab was *moved* to. The guards predate that Tab and made
    // the promise unreachable: the strip still offered the drag, showed the drop
    // highlight, and dropped the gesture on release.
    moveTab(tabId, targetPaneId, targetIndex) {
      dispatch({ type: "tab/move", tabId, targetPaneId, targetIndex });
    },
    splitTab(tabId, targetPaneId, direction) {
      dispatch({ type: "tab/split", tabId, targetPaneId, direction });
    },
    movePaneGroup(sourcePaneId, targetPaneId) {
      dispatch({ type: "pane/move", sourcePaneId, targetPaneId });
    },
    splitPaneGroup(sourcePaneId, targetPaneId, direction) {
      dispatch({ type: "pane/split", sourcePaneId, targetPaneId, direction });
    },
    openLatestRevision,
    reopenLostSession,
    dismissError(sessionId) {
      dispatch(sessionId
        ? { type: "session/dismiss-error", sessionId }
        : { type: "workspace/set-error", error: null });
    },
    navigate,
    setSplitRatio(splitId, ratio) {
      dispatch({ type: "layout/set-split-ratio", splitId, ratio });
    },
  }), [
    editorWindows,
    nativeTabDrag,
    activateWorkspaceEntry,
    cancelCurrentOpenAttempt,
    closeTab,
    loadWorkspaceEntries,
    navigate,
    openFormat,
    openFile,
    openOrc,
    openAvro,
    openCsv,
    openPaimonTable,
    openIcebergTable,
    openDeltaTable,
    openHudiTable,
    openGeneratedTarget,
    openLatestRevision,
    openMountedRoot,
    pickWorkspaceRoot,
    removeWorkspaceRoot,
    reopenLostSession,
    showGenerationTab,
  ]);

  const workbenchProps = useMemo<WorkbenchProps>(() => ({
    browserPreview: browser,
    generatorController,
    workspaceRoot,
    panes,
    layout: workspace.layout,
    activePaneId: workspace.mainActivePaneId,
    rootSelectionInFlight: workspace.rootSelectionInFlight,
    runningSessionId: workspace.runningSessionId,
    error: workspace.error,
    errorCategory: workspace.errorCategory,
    workspaceActions,
  }), [
    generatorController,
    panes,
    workspace.error,
    workspace.errorCategory,
    workspace.layout,
    workspace.mainActivePaneId,
    workspace.rootSelectionInFlight,
    workspace.runningSessionId,
    workspaceActions,
    workspaceRoot,
  ]);
  // One projector and one actions object per Editor Window, so a child sees the
  // same identity-preserving Pane bindings the main Window does and a render
  // here does not re-render every `useWorkbenchActions` consumer over there.
  const editorWindowProjections = useRef(new Map<string, {
    factory: typeof makeSessionActions;
    project: (state: InspectorWorkspaceState) => WorkbenchProps["panes"];
    base: InspectorWorkspaceActions;
    actions: InspectorWorkspaceActions;
  }>());
  useLayoutEffect(() => {
    for (const id of editorWindowProjections.current.keys()) {
      if (!workspace.editorWindows[id]) editorWindowProjections.current.delete(id);
    }
    editorWindows.publish((id) => {
      if (!workspace.editorWindows[id]) return null;
      const previous = editorWindowProjections.current.get(id);
      const held = previous?.base === workspaceActions && previous.factory === makeSessionActions
        ? previous
        : {
            factory: makeSessionActions,
            project: previous?.factory === makeSessionActions
              ? previous.project
              : createWorkspacePaneBindingsProjector(makeSessionActions),
            base: workspaceActions,
            actions: {
              ...workspaceActions,
              ...presentingOnEditorWindow(workspaceActions, () => editorWindows.nativeLabel(id)),
              moveTabToMainWindow: (tabId: string) => {
                editorWindows.move(tabId, null);
              },
              returnToMainWindow: () => editorWindows.returnWindow(id),
            },
          };
      if (held !== previous) editorWindowProjections.current.set(id, held);
      const view = projectEditorWindowState(workspace, id);
      return {
        ...workbenchProps,
        workspaceRoot: null,
        panes: held.project(view),
        layout: view.layout,
        activePaneId: view.activePaneId,
        workspaceActions: held.actions,
      };
    });
  }, [editorWindows, makeSessionActions, workbenchProps, workspace, workspaceActions]);

  return (
    <div className="app-root">
      <InspectorWorkbench {...workbenchProps} />
    </div>
  );
}

/** The Opens that end in a native picker, and so have a sheet to present. */
const PRESENTED_OPENS = [
  "openFile", "openOrc", "openAvro", "openCsv",
  "openPaimonTable", "openIcebergTable", "openDeltaTable", "openHudiTable",
] as const;

/**
 * Re-bind those Opens for one Editor Window, so each names that window when it
 * asks the shell for a picker (ADR-0121). The action still runs in the owner's
 * realm — only the sheet moves — and the label is read when the command runs,
 * not when this object is built, so it is whatever the window reported.
 */
function presentingOnEditorWindow(
  actions: InspectorWorkspaceActions,
  nativeLabel: () => string | null,
): Pick<InspectorWorkspaceActions, (typeof PRESENTED_OPENS)[number] | "openFormat"> {
  const presented = {} as Record<
    (typeof PRESENTED_OPENS)[number], () => Promise<void>
  >;
  for (const open of PRESENTED_OPENS) {
    presented[open] = () => actions[open]({ presentingWindow: nativeLabel() ?? undefined });
  }
  return {
    ...presented,
    openFormat: (formatId: ManagedBuildFormatId) => actions.openFormat(
      formatId,
      { presentingWindow: nativeLabel() ?? undefined },
    ),
  };
}

/** The Paimon destination a section names, staying inside the open table. */
function paimonRouteForSection(section: SectionKey): InspectionRoute {
  switch (section) {
    case "snapshot":
      return { root: "file", file: paimonRoute({ page: "snapshot" }) };
    case "schema":
      return { root: "file", file: paimonRoute({ page: "schema" }) };
    case "manifests":
    case "row-groups":
    case "columns":
    case "stripes":
      return { root: "file", file: paimonRoute({ page: "manifests" }) };
    default:
      return { root: "file", file: paimonRoute({ page: "overview" }) };
  }
}

function routeForSection(
  session: InspectionSessionState,
  route: InspectionRoute,
  section: SectionKey,
): InspectionRoute {
  if (section === "query") return { root: "query" };
  // A section is a destination inside the target that is open. Building a
  // Parquet Route here for a Paimon Session would navigate it out of its own
  // target, which is the failure this whole seam exists to prevent.
  if (session.overview.targetKind === "paimonTable") {
    return paimonRouteForSection(section);
  }
  if (session.overview.targetKind === "deltaTable") {
    const page = section === "schema" ? "metadata" : section === "manifests" ? "log-artifacts" : section === "snapshot" ? "bound-version" : "overview";
    const root = session.overview;
    // One window length for every listing (ADR-0078), not a per-site constant.
    const request = page === "log-artifacts" ? { parentRef: root.sections.logArtifacts, cursor: null, offset: 0, limit: evidenceWindowRows() } : undefined;
    return { root: "file", file: deltaRoute(page === "log-artifacts" ? { page, request } : { page }) };
  }
  if(session.overview.targetKind==="hudiTable"){const page=section==="schema"?"table-contract":section==="snapshot"?"bound-instant":section==="manifests"?"timeline":"overview";return{root:"file",file:hudiRoute(page==="timeline"?{page,request:{kind:"timelineOccurrences",parentRef:null,offset:0,limit:evidenceWindowRows()}}:{page})}}
  if (session.overview.targetKind === "orcFile") {
    if (section === "schema") {
      return { root: "file", file: orcRoute({ page: "schema" }) };
    }
    if (section === "stripes" || section === "row-groups" || section === "columns") {
      return { root: "file", file: orcRoute({ page: "stripes" }) };
    }
    return { root: "file", file: orcRoute({ page: "overview" }) };
  }
  if (session.overview.targetKind === "avroFile") {
    if (section === "schema") return { root: "file", file: avroRoute({ page: "schema" }) };
    if (section === "row-groups" || section === "columns") {
      return { root: "file", file: avroRoute({ page: "blocks" }) };
    }
    return { root: "file", file: avroRoute({ page: "overview" }) };
  }
  if (session.overview.targetKind === "csvFile") {
    return {
      root: "file",
      file: csvRoute({ page: section === "overview" ? "overview" : "contract" }),
    };
  }
  switch (section) {
    case "overview":
    case "snapshot":
    case "manifests":
      return { root: "file", file: parquetRoute({ page: "overview" }) };
    case "schema":
      return { root: "file", file: parquetRoute({ page: "schema" }) };
    case "row-groups":
      return { root: "file", file: parquetRoute({ page: "row-groups" }) };
    case "columns": {
      const filePage = addressedParquetPage(route);
      const current = filePage
        && (filePage.page === "row-group"
          || filePage.page === "column-chunk"
          || filePage.page === "page"
          || filePage.page === "page-stored-payload")
        ? filePage.rowGroup
        : session.metadata.rowGroups[0]?.ordinal ?? 0;
      return {
        root: "file",
        file: parquetRoute({ page: "row-group", rowGroup: current }),
      };
    }
    case "stripes":
      return { root: "file", file: parquetRoute({ page: "overview" }) };
    case "plan":
      return { root: "run", page: "plans" };
    case "results":
      return { root: "run", page: "results" };
    case "arrow":
      return { root: "run", page: "arrow" };
  }
}
