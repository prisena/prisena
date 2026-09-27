import { createElement } from "react";
import { normalizeSourceAccess, normalizeWorkerPresentationBinding } from "../../api/decode";
import { DocumentFileView } from "../../components/document/DocumentFileView";
import type { InspectionNavigationNode } from "../../components/workbench/inspectionNavigationModel";
import type { InspectionOutlineRow } from "../../components/workbench/inspectionOutlineModel";
import { DocumentOpenLoading } from "../../components/document/DocumentOpenLoading";
import { DocumentPreviewLoading, DocumentPreviewWindow } from "../../components/document/DocumentPreviewWindow";
import { errorMessage } from "../../shared/errors";
import type {
  DocumentOperationRef,
  DocumentOverview,
  DocumentPage,
  DocumentPageState,
  DocumentRowsState,
  DocumentSessionView,
  FileOverview,
  FileRoute,
  InspectionRoute,
  InspectionSessionBinding,
  InspectorData,
  ParquetInspectorData,
  QuickLookState,
} from "../../types";
import { documentFileRoute, inspectionRouteKey, overviewFileRoute } from "../../workbench/inspectionRoute";
import { defineCompleteFrontend, renderCompleteFile } from "./completePlugin";
import {
  documentRowsKey,
  type DocumentPageAction,
  type DocumentRowsAction,
} from "./documentEvidenceContract";
import {
  DOCUMENT_BOUNDS,
  OPEN_DOCUMENT_SCHEMA,
  decodeDocumentPage,
  decodeOpenDocument,
  documentColumnHints,
  documentPageIdOfRoute,
} from "./documentModel";
import {
  definePlugin,
  type CompiledPlugin,
  type PluginCapabilities,
  type PluginDeclaration,
} from "./pluginCapabilities";
import {
  FormatFrontendError,
  freezeRouteProjection,
  notApplicableFormatNativeAction,
  projectedFunction,
  type FormatCapabilities,
  type FormatSessionDataProjectionInput,
  type FormatSessionIOContribution,
  type ScopedSessionIORuntime,
  type Translate,
} from "./types";

/**
 * The generic Inspection Document path (ADR-0155 decision 5, P5).
 *
 * A plugin whose declaration names no frontend module is presented here: its
 * Open returns a document (`prisena-open-document-v1`), the one Document
 * renderer draws its pages, its outline and breadcrumbs come from the
 * document, deferred pages are projected through the plugin's retained
 * projections and `rows` blocks read Arrow windows through its live reads.
 * Query needs nothing here: the shared executor runs it and the Workbench
 * presents every Run. The document is the plugin's private File state held in
 * the Workbench-owned slots; this module adds no Workbench state of its own.
 */

/** Rows one `rows` block window asks for. */
export const DOCUMENT_ROWS_PAGE_SIZE = 50;

const SESSION_MODEL = "prisena-document-session-v1";
const FILE_MODEL = "prisena-document-file-v1";

interface DocumentSessionState {
  readonly model: typeof SESSION_MODEL;
  readonly pages: Readonly<Record<string, DocumentPageState>>;
}

interface DocumentFileState {
  readonly model: typeof FILE_MODEL;
  readonly rows: Readonly<Record<string, DocumentRowsState>>;
}

const EMPTY_PAGES: Readonly<Record<string, DocumentPageState>> = Object.freeze({});
const EMPTY_ROWS: Readonly<Record<string, DocumentRowsState>> = Object.freeze({});
const EMPTY_QUICK_LOOK: Record<string, QuickLookState> = Object.freeze({}) as Record<string, QuickLookState>;
const EMPTY_LEVELS = Object.freeze({
  rowGroups: Object.freeze([]) as unknown as ParquetInspectorData["rowGroups"],
  columnPaths: Object.freeze({}) as ParquetInspectorData["columnPaths"],
  columnChunks: Object.freeze({}) as ParquetInspectorData["columnChunks"],
  pages: Object.freeze({}) as ParquetInspectorData["pages"],
});

function createSessionState(): DocumentSessionState {
  return Object.freeze({ model: SESSION_MODEL, pages: EMPTY_PAGES });
}

function createFileState(): DocumentFileState {
  return Object.freeze({ model: FILE_MODEL, rows: EMPTY_ROWS });
}

function sessionState(value: unknown): DocumentSessionState {
  if (typeof value !== "object" || value === null || (value as { model?: unknown }).model !== SESSION_MODEL) {
    throw new FormatFrontendError("invalidModule", "Document Session state belongs to another producer");
  }
  return value as DocumentSessionState;
}

function fileState(value: unknown): DocumentFileState {
  if (typeof value !== "object" || value === null || (value as { model?: unknown }).model !== FILE_MODEL) {
    throw new FormatFrontendError("invalidModule", "Document File state belongs to another producer");
  }
  return value as DocumentFileState;
}

function withPage(state: DocumentSessionState, pageId: string, page: DocumentPageState): DocumentSessionState {
  return Object.freeze({ ...state, pages: Object.freeze({ ...state.pages, [pageId]: page }) });
}

/** Session evidence: deferred pages, keyed and fenced by request. */
export function transitionDocumentPages(
  state: DocumentSessionState,
  action: DocumentPageAction,
  closing: boolean,
): DocumentSessionState {
  const current = state.pages[action.pageId];
  switch (action.type) {
    case "metadata/document-page-started":
      if (closing || current?.status === "loading") return state;
      return withPage(state, action.pageId, Object.freeze({ status: "loading", requestId: action.requestId }));
    case "metadata/document-page-loaded":
      if (current?.status !== "loading" || current.requestId !== action.requestId) return state;
      return withPage(state, action.pageId, Object.freeze({ status: "loaded", page: action.page }));
    case "metadata/document-page-failed":
      if (current?.status !== "loading" || current.requestId !== action.requestId) return state;
      return withPage(state, action.pageId, Object.freeze({
        status: "failed", requestId: action.requestId, error: action.error,
      }));
  }
}

/** File-Tab evidence: one window per `rows` block, replaced in place. */
export function transitionDocumentRows(
  state: DocumentFileState,
  action: DocumentRowsAction,
  closing: boolean,
): DocumentFileState {
  const current = state.rows[action.key];
  const put = (next: DocumentRowsState) => Object.freeze({
    ...state, rows: Object.freeze({ ...state.rows, [action.key]: Object.freeze(next) }),
  });
  switch (action.type) {
    case "file-evidence/document-rows-started":
      if (closing) return state;
      return put({
        requestId: action.requestId, offset: action.offset, limit: action.limit,
        loading: true, data: current?.data ?? null, error: null,
      });
    case "file-evidence/document-rows-loaded":
      if (current?.requestId !== action.requestId) return state;
      return put({ ...current, loading: false, data: action.data, error: null });
    case "file-evidence/document-rows-failed":
      if (current?.requestId !== action.requestId) return state;
      return put({ ...current, loading: false, error: action.error });
  }
}

function discardLoadingPages(state: DocumentSessionState): DocumentSessionState {
  const kept = Object.entries(state.pages).filter(([, page]) => page.status !== "loading");
  return kept.length === Object.keys(state.pages).length
    ? state : Object.freeze({ ...state, pages: Object.freeze(Object.fromEntries(kept)) });
}

function discardLoadingRows(state: DocumentFileState): DocumentFileState {
  const kept = Object.entries(state.rows).flatMap(([key, rows]) => (
    !rows.loading ? [[key, rows] as const] : rows.data === null ? [] : [[key, { ...rows, loading: false }] as const]
  ));
  const changed = kept.length !== Object.keys(state.rows).length
    || kept.some(([key, rows]) => rows !== state.rows[key]);
  return changed ? Object.freeze({ ...state, rows: Object.freeze(Object.fromEntries(kept)) }) : state;
}

const sessionViews = new WeakMap<DocumentOverview, WeakMap<DocumentSessionState, WeakMap<DocumentFileState, DocumentSessionView>>>();
const NO_FILE_STATE = createFileState();

/**
 * One stable view per overview, Session slot and File slot, so an unchanged
 * Session projects the identical object and the Workbench's memo holds.
 */
function sessionView(
  overview: DocumentOverview,
  session: DocumentSessionState,
  file: DocumentFileState,
): DocumentSessionView {
  let bySession = sessionViews.get(overview);
  if (!bySession) sessionViews.set(overview, bySession = new WeakMap());
  let byFile = bySession.get(session);
  if (!byFile) bySession.set(session, byFile = new WeakMap());
  let view = byFile.get(file);
  if (!view) {
    view = Object.freeze({ overview, pages: session.pages, rows: file.rows });
    byFile.set(file, view);
  }
  return view;
}

function humanize(pageId: string): string {
  const words = pageId.replace(/[._:-]+/g, " ").trim();
  return words.length === 0 ? pageId : words[0]!.toUpperCase() + words.slice(1);
}

function documentOverviewOf(data: InspectorData): DocumentOverview | null {
  return data.document?.overview ?? null;
}

/** Outline row ids are namespaced so a document id cannot shadow a Workbench row. */
function outlineRowId(nodeId: string): string {
  return `document:${nodeId}`;
}

function currentDocumentPageId(session: InspectionSessionBinding, overview: DocumentOverview): string | null {
  return session.route.root === "file" ? documentPageIdOfRoute(session.route.file, overview) : null;
}

/** The outline ids from the root to the node that opens the current page. */
function outlineTrail(overview: DocumentOverview, pageId: string | null): readonly string[] {
  if (pageId === null) return [];
  const walk = (nodes: DocumentOverview["document"]["outline"], trail: readonly string[]): readonly string[] | null => {
    for (const node of nodes) {
      const here = [...trail, node.id];
      if (node.pageId === pageId) return here;
      const found = walk(node.children, here);
      if (found) return found;
    }
    return null;
  };
  return walk(overview.document.outline, []) ?? [];
}

/**
 * The Session I/O of a document plugin: route changes project deferred pages
 * (zero source I/O); a `rows` window is read only on an explicit action.
 */
export function createDocumentSessionIO(runtime: ScopedSessionIORuntime): FormatSessionIOContribution {
  const overviewOf = (sessionId: string): DocumentOverview | null => {
    const overview = runtime.readOverview(sessionId);
    return overview?.openEvidence === "document" ? overview : null;
  };
  const pagesOf = (sessionId: string): Readonly<Record<string, DocumentPageState>> => {
    const value = runtime.readPluginSession(sessionId);
    return value === null || value === undefined ? EMPTY_PAGES : sessionState(value).pages;
  };

  const loadPage = async (sessionId: string, pageId: string, blockIndex?: number): Promise<void> => {
    const overview = overviewOf(sessionId);
    const declared = overview?.document.pages.find((page) => page.id === pageId);
    if (!overview || !declared) return;
    const state = pagesOf(sessionId)[pageId];
    if (state?.status === "loading") return;
    let operation: DocumentOperationRef | undefined;
    if (blockIndex === undefined) {
      if (state?.status === "loaded") return;
      operation = declared.load;
    } else {
      const current = state?.status === "loaded" ? state.page : declared;
      const block = current.blocks[blockIndex];
      operation = block?.type === "table" ? block.more : undefined;
    }
    if (!operation) return;
    const lease = runtime.acquireParquetSessionLease(sessionId);
    if (!lease) return;
    const requestId = runtime.nextDocumentRequestId();
    try {
      if (!runtime.publishDocument({ type: "metadata/document-page-started", sessionId, pageId, requestId })) return;
      try {
        const page = decodeDocumentPage(await runtime.projectDocumentPage(sessionId, operation), pageId);
        if (lease.current()) {
          runtime.publishDocument({ type: "metadata/document-page-loaded", sessionId, pageId, requestId, page });
        }
      } catch (error) {
        if (lease.current()) {
          runtime.publishDocument({
            type: "metadata/document-page-failed", sessionId, pageId, requestId, error: errorMessage(error),
          });
        }
      }
    } finally {
      lease.release();
    }
  };

  const loadRows = async (
    sessionId: string, tabId: string, pageId: string, blockIndex: number, offset: number,
  ): Promise<void> => {
    const overview = overviewOf(sessionId);
    if (!overview || !Number.isSafeInteger(offset) || offset < 0) return;
    const declared = overview.document.pages.find((page) => page.id === pageId);
    if (!declared) return;
    const state = pagesOf(sessionId)[pageId];
    const page = state?.status === "loaded" ? state.page : declared;
    const block = page.blocks[blockIndex];
    if (block?.type !== "rows") return;
    const key = documentRowsKey(pageId, blockIndex);
    const fileValue = runtime.readPluginFile(sessionId, tabId);
    if (fileValue === null || fileValue === undefined) return;
    const held = fileState(fileValue).rows[key];
    if (held?.loading && held.offset === offset) return;
    const lease = runtime.acquireParquetTabLease(sessionId, tabId);
    if (!lease) return;
    const requestId = runtime.nextDocumentRequestId();
    const request = { sessionId, tabId, key, requestId, offset, limit: DOCUMENT_ROWS_PAGE_SIZE } as const;
    try {
      if (!runtime.publishDocument({ type: "file-evidence/document-rows-started", ...request })) return;
      try {
        const data = await runtime.readDocumentRows(
          sessionId, tabId, block.operation, offset, DOCUMENT_ROWS_PAGE_SIZE,
        );
        if (lease.current()) runtime.publishDocument({ type: "file-evidence/document-rows-loaded", ...request, data });
      } catch (error) {
        if (lease.current()) {
          runtime.publishDocument({ type: "file-evidence/document-rows-failed", ...request, error: errorMessage(error) });
        }
      }
    } finally {
      lease.release();
    }
  };

  const ensureRouteData = async (sessionId: string, route: InspectionRoute) => {
    const overview = overviewOf(sessionId);
    if (!overview || route.root !== "file") return;
    const pageId = documentPageIdOfRoute(route.file, overview);
    const declared = pageId === null ? undefined : overview.document.pages.find((page) => page.id === pageId);
    if (declared?.load !== undefined && pagesOf(sessionId)[declared.id]?.status !== "failed") {
      await loadPage(sessionId, declared.id);
    }
  };

  return Object.freeze({
    ensureRouteData,
    initializeSession: ensureRouteData,
    loadDocumentPage: loadPage,
    loadDocumentRows: loadRows,
  });
}

/**
 * Decode one Open result into a Document overview. The first argument is the
 * published overview with the Workbench's own identity facts (placeholder
 * Session handle, source access); the second the whole private result.
 */
function decodeDocumentOpenResult(
  declaration: PluginDeclaration,
  overview: unknown,
  result: Readonly<Record<string, unknown>> | undefined,
): FileOverview {
  if (result === undefined || typeof overview !== "object" || overview === null) {
    throw new FormatFrontendError("invalidModule", "A document Open needs its whole result");
  }
  const identity = overview as Readonly<Record<string, unknown>>;
  const published = typeof result.overview === "object" && result.overview !== null
    ? result.overview as Readonly<Record<string, unknown>> : {};
  const worker = normalizeWorkerPresentationBinding(identity.worker);
  return decodeOpenDocument(
    {
      ...result,
      // The Session handle replaces the Worker's own id once the Host attaches it.
      overview: { ...published, sessionId: identity.sessionId },
    },
    {
      targetKind: declaration.targetKind,
      ...(identity.sourceAccess === undefined ? {} : { sourceAccess: normalizeSourceAccess(identity.sourceAccess) }),
      ...(worker === null ? {} : { worker }),
    },
  );
}

/**
 * Register one compiled plugin whose declaration names no frontend module,
 * presented entirely by the generic Inspection Document path.
 */
export function defineDocumentPlugin(declaration: PluginDeclaration): CompiledPlugin {
  const targetKind = declaration.targetKind;
  const openFunction = declaration.functionIds.find((id) => id === `${declaration.formatId}.open`);
  if (openFunction === undefined) {
    throw new FormatFrontendError("incompleteModuleOwnership", `${declaration.pluginId} declares no Open`);
  }
  const overviewRoute: InspectionRoute = Object.freeze({
    root: "file", file: overviewFileRoute(targetKind),
  });
  const routeOverview = (route: FileRoute) => {
    if (route.kind !== targetKind || (route.page.page !== "overview" && route.page.page !== "document")) {
      throw new FormatFrontendError("routeTargetMismatch", "A document plugin presents only its own document pages");
    }
    return route;
  };

  const frontend = defineCompleteFrontend<DocumentSessionState, DocumentFileState>({
    sessionState: Object.freeze({
      create: createSessionState,
      discardPending: (value: DocumentSessionState) => discardLoadingPages(sessionState(value)),
      readStructuralPending: () => Object.freeze({
        pendingMetadata: null, pendingOutlineColumn: null, pendingOutlinePage: null,
      }),
      navigateStructure: (value: DocumentSessionState) => value,
      transitionStructure(value: DocumentSessionState, action: unknown, context) {
        const type = (action as { type?: unknown }).type;
        if (typeof type !== "string" || !type.startsWith("metadata/document-page-")) return undefined;
        return { value: transitionDocumentPages(sessionState(value), action as DocumentPageAction, context.closing) };
      },
    }),
    fileState: Object.freeze({
      create: createFileState,
      discardPending: (value: DocumentFileState) => discardLoadingRows(fileState(value)),
      transitionFileEvidence(value: DocumentFileState, _route, action: unknown, closing: boolean) {
        const type = (action as { type?: unknown }).type;
        if (typeof type !== "string" || !type.startsWith("file-evidence/document-rows-")) return undefined;
        return transitionDocumentRows(fileState(value), action as DocumentRowsAction, closing);
      },
    }),
    file: {
      view: { kind: "session", render: (input) => createElement(DocumentFileView, input) },
      projectRoute(route: FileRoute, capabilities: FormatCapabilities) {
        routeOverview(route);
        return freezeRouteProjection(targetKind, projectedFunction(capabilities, openFunction));
      },
      navigation: {
        routeLabel(route: FileRoute, t: Translate) {
          const checked = routeOverview(route);
          return checked.page.page === "document" ? humanize(checked.page.pageId) : t("nav.overview");
        },
        projectSectionRoute(_session, _route, section) {
          return section === "query" || section === "plan" || section === "results" || section === "arrow"
            ? { root: "query" } : overviewRoute;
        },
        projectNavigation(session, labels) {
          const overview = documentOverviewOf(session.data);
          if (!overview) return { id: "document-file", label: session.tab.sourceName, route: overviewRoute, children: [] };
          const landing = overview.document.pages[0]!.id;
          void labels;
          const node = (outline: DocumentOverview["document"]["outline"][number]): InspectionNavigationNode => ({
            id: outlineRowId(outline.id),
            label: outline.label,
            route: outline.pageId === undefined ? null
              : { root: "file", file: documentFileRoute(targetKind, outline.pageId, landing) },
            children: outline.children.map(node),
          });
          return {
            id: "document-file",
            label: session.tab.sourceName,
            route: overviewRoute,
            children: overview.document.outline
              .filter((outline) => outline.pageId !== landing || outline.children.length > 0)
              .map(node),
          };
        },
        projectOutline(session, labels, expandedIds) {
          const overview = documentOverviewOf(session.data);
          const currentKey = inspectionRouteKey(session.route);
          // Beside the document, as every Session's Outline has them: the
          // Revision it is bound to and, when the plugin declares it, Query.
          const sessionRows = (): InspectionOutlineRow[] => [
            { root: "revision" as const, id: "revision", label: labels.revision },
            ...(declaration.capabilities.includes("query")
              ? [{ root: "query" as const, id: "query", label: labels.query }] : []),
          ].map(({ root, id, label }) => ({
            id, label, route: { root }, depth: 0,
            current: currentKey === root, expandable: false, expanded: false,
          }));
          if (!overview) {
            return [{
              id: "document-file", label: session.tab.sourceName, route: overviewRoute, depth: 0,
              current: currentKey === inspectionRouteKey(overviewRoute), expandable: false, expanded: false,
            }, ...sessionRows()];
          }
          const landing = overview.document.pages[0]!.id;
          const rows: InspectionOutlineRow[] = [];
          const visit = (outline: DocumentOverview["document"]["outline"][number], depth: number) => {
            const id = outlineRowId(outline.id);
            const route: InspectionRoute | null = outline.pageId === undefined ? null
              : { root: "file", file: documentFileRoute(targetKind, outline.pageId, landing) };
            const expandable = outline.children.length > 0;
            const expanded = expandable && expandedIds.has(id);
            rows.push({
              id,
              label: outline.count === undefined ? outline.label : labels.counted(outline.label, outline.count),
              route,
              depth,
              current: route !== null && inspectionRouteKey(route) === currentKey,
              expandable,
              expanded,
            });
            if (expanded) for (const child of outline.children) visit(child, depth + 1);
          };
          for (const outline of overview.document.outline) visit(outline, 0);
          return [...rows, ...sessionRows()];
        },
        outlineAncestorIds(session) {
          const overview = documentOverviewOf(session.data);
          if (!overview) return [];
          const trail = outlineTrail(overview, currentDocumentPageId(session, overview));
          return trail.slice(0, -1).map(outlineRowId);
        },
        outlineLoadIsAvailable: () => false,
        outlineRouteAllowsExpansion: () => true,
        projectBreadcrumbs(session, items) {
          const overview = documentOverviewOf(session.data);
          if (!overview || session.route.root !== "file") return [...items];
          const pageId = currentDocumentPageId(session, overview);
          const page = overview.document.pages.find((candidate) => candidate.id === pageId);
          if (!page || page.id === overview.document.pages[0]!.id) return [...items];
          const crumbs = page.breadcrumbs.length > 0 ? page.breadcrumbs : [page.title];
          return [
            ...items,
            ...crumbs.map((label, index) => ({
              key: `document:${page.id}:${index}`,
              label,
              tone: "page" as const,
              ...(index === crumbs.length - 1
                ? { route: { root: "file", file: documentFileRoute(targetKind, page.id, overview.document.pages[0]!.id) } as InspectionRoute }
                : {}),
            })),
          ];
        },
      },
    },
    metadata: {
      projectData(input: FormatSessionDataProjectionInput): ParquetInspectorData {
        const overview = input.overview;
        if (overview.openEvidence !== "document" || overview.targetKind !== targetKind) {
          throw new FormatFrontendError("projectionTargetMismatch", "A document plugin projects only its own document");
        }
        const session = input.pluginSession === undefined || input.pluginSession === null
          ? createSessionState() : sessionState(input.pluginSession);
        const file = input.pluginFile === undefined || input.pluginFile === null
          ? NO_FILE_STATE : fileState(input.pluginFile);
        // Empty Parquet levels: a document carries its structure in `document`.
        return {
          targetKind,
          overview: null,
          quickLook: EMPTY_QUICK_LOOK,
          rowGroups: EMPTY_LEVELS.rowGroups,
          rowGroupOffset: 0,
          rowGroupLimit: 0,
          rowGroupTotal: 0,
          columnPaths: EMPTY_LEVELS.columnPaths,
          columnChunks: EMPTY_LEVELS.columnChunks,
          pages: EMPTY_LEVELS.pages,
          preview: null,
          pageDetail: null,
          query: input.query,
          document: sessionView(overview, session, file),
        };
      },
      createScopedSessionIO: createDocumentSessionIO,
    },
    ...(declaration.capabilities.includes("dataPreview") ? {
      preview: {
        // A document presents its rows through `rows` blocks on its own pages;
        // the fixed Preview Tool has no scope on a document route.
        projectPreview: (route: FileRoute) => {
          routeOverview(route);
          return notApplicableFormatNativeAction(targetKind, "preview");
        },
        readScopedPreview: () => Promise.reject(new FormatFrontendError(
          "routeTargetMismatch", "A document plugin reads rows through its rows blocks",
        )),
      },
    } : {}),
    ...(declaration.capabilities.includes("query") ? {
      query: {
        defaultQuery: () => "SELECT * FROM data LIMIT 100",
        queryCompletionFields(data: InspectorData) {
          const view = data.document;
          if (!view) return [];
          const names = new Set(documentColumnHints(view.overview.document).map((column) => column.id));
          for (const rows of Object.values(view.rows)) {
            for (const column of rows.data?.columns ?? []) names.add(column.name);
          }
          for (const state of Object.values(view.pages)) {
            if (state.status !== "loaded") continue;
            for (const block of state.page.blocks) {
              if (block.type === "rows") for (const column of block.columnsHint ?? []) names.add(column.id);
            }
          }
          return [...names].slice(0, DOCUMENT_BOUNDS.columnsHint);
        },
      },
    } : {}),
  });

  const renderFile = (input: Parameters<PluginCapabilities["open"]["render"]>[0]) => renderCompleteFile(frontend, input);
  const contributions: PluginCapabilities = {
    open: {
      decode: (overview, result) => decodeDocumentOpenResult(declaration, overview, result),
      resultSchemaVersion: OPEN_DOCUMENT_SCHEMA,
      render: renderFile,
      renderLoading: DocumentOpenLoading,
    },
    ...(declaration.capabilities.includes("metadataPreview") ? {
      metadataPreview: { decode: Object.freeze({ page: decodeDocumentPage }), render: renderFile },
    } : {}),
    ...(declaration.capabilities.includes("dataPreview") ? {
      dataPreview: { render: DocumentPreviewWindow, renderLoading: DocumentPreviewLoading },
    } : {}),
  };
  return definePlugin(declaration, frontend, contributions);
}
