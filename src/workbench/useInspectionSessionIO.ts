import { useMemo, useRef, type RefObject } from "react";
import { inspectorApi } from "../api";
import { isRemoteLiveSource } from "./sourceAccessPresentation";
import {
  documentFunctionIsRequestable,
  documentOperationClass,
  type FormatCapabilities,
  type FormatFrontendModule,
} from "../formats/frontend";
import {
  DOCUMENT_BOUNDS,
  byteWindowCount,
  decodeDocumentPage,
  decodeOutlineListing,
  documentBlockTool,
  documentPageIdOfRoute,
  landingPageId,
} from "../formats/frontend/documentModel";
import { operationFailureFromError } from "../api/operationFailure";
import type {
  DocumentBlock,
  DocumentByteView,
  DocumentBytesWindow,
  DocumentLinkTarget,
  DocumentOperationRef,
  DocumentOutlineNode,
  DocumentPage,
  DocumentPreviewSource,
  DocumentReadRefusal,
  DocumentRowsWindow,
  DocumentValue,
  InspectionRoute,
  WorkbenchFailure,
} from "../types";
import { documentRowsKey, sameOperation } from "./documentState";
import { documentFileRoute } from "./inspectionRoute";
import { WorkbenchPluginLifetimes } from "./pluginLifetimeScope";
import type { WorkspaceDispatch } from "./useWorkspaceReducer";
import { getSessionState, getTabState } from "./workspaceSelectors";
import { sessionIsLive, type InspectionSessionState, type InspectorWorkspaceState } from "./workspaceState";

/**
 * The Workbench's one Session I/O (ADR-0155 decision 5): every read a File
 * Tab makes of its Session's Inspection Document, whatever the plugin.
 *
 * - A route change projects the page it shows only when that page's
 *   operation is a retained projection (zero source I/O) by the producer's
 *   directory. A page whose projection reads the source waits for the
 *   reader's explicit action: its link, or the page's own Read.
 * - A shown page that names a detail read (ADR-0160) runs it once projected:
 *   on its own when the Session reads a local source, on the page's Read
 *   when it reads a remote one. The page it returns replaces the projection,
 *   which stays drawn while it reads and if it fails.
 * - The Preview Tool, while the reader sees it, reads the rows of the page
 *   its File Tab shows (ADR-0179): on its own when the Session reads a local
 *   source, on the Tool's Read when it reads a remote one.
 * - `rows` windows, other Preview reads and custom block row reads are live
 *   reads and run only on an explicit action; a `bytes` view's windows
 *   (ADR-0178) are read as the reader browses to them.
 * - A live read asked for while the Session's own Query holds its Worker
 *   lane is refused without a native call, never dropped: the block (or the
 *   page, or the Preview Tool) records the typed refusal, and a custom block
 *   renderer's read rejects with a `DocumentReadRefusedError`.
 * - Every call names only the Session producer's own Functions, holds a
 *   frontend lease on the Session (or File Tab) and publishes only while
 *   that lease holds; the reducer fences each reply by its request id.
 */

/** Rows one window asks for, inline or in the Preview Tool. */
export const DOCUMENT_ROWS_WINDOW = 50;

/** What a refused read says where no translated copy is drawn (custom renderers, logs). */
const REFUSAL_MESSAGES: Readonly<Record<DocumentReadRefusal, string>> = Object.freeze({
  queryRunning: "This read waits for the running Query on this Session",
});

/** A live read the Workbench refused before asking the Worker, with its typed reason. */
export class DocumentReadRefusedError extends Error {
  readonly refusal: DocumentReadRefusal;

  constructor(refusal: DocumentReadRefusal) {
    super(REFUSAL_MESSAGES[refusal]);
    this.name = "DocumentReadRefusedError";
    this.refusal = refusal;
  }
}

interface InspectionSessionIODependencies {
  readonly workspaceRef: RefObject<InspectorWorkspaceState>;
  readonly dispatch: WorkspaceDispatch;
  readonly formatFunctions: FormatCapabilities;
  readonly lifetimes?: WorkbenchPluginLifetimes;
  readonly sequence?: { value: number };
}

/** A live Session, the capabilities of its frozen producer and that producer's module. */
interface ScopedSession {
  readonly session: InspectionSessionState;
  readonly capabilities: FormatCapabilities;
  readonly module: FormatFrontendModule;
}

/** The page a Session's document lists or a link opened, as far as it was projected. */
function sessionPage(session: InspectionSessionState, pageId: string): {
  readonly load: DocumentOperationRef | null;
  readonly page: DocumentPage | null;
} | null {
  const listed = session.overview.document.pages.find((page) => page.id === pageId);
  const descriptor = listed ? undefined : session.document.descriptors[pageId];
  if (!listed && !descriptor) return null;
  const projected = session.document.pages[pageId]?.page ?? null;
  const load = listed ? listed.load ?? null : descriptor!.load;
  return { load, page: projected ?? (listed && listed.load === undefined ? listed : null) };
}

function linkValues(block: DocumentBlock): readonly DocumentValue[] {
  switch (block.type) {
    case "keyValues":
      return block.rows.map((row) => row.value);
    case "table":
      return block.rows.flat();
    case "treeTable":
      return block.rows.flatMap((row) => row.cells);
    case "tree": {
      const values: DocumentValue[] = [];
      const walk = (node: typeof block.root) => {
        if (node.value) values.push(node.value);
        node.children?.forEach(walk);
      };
      walk(block.root);
      return values;
    }
    default:
      return [];
  }
}

/**
 * Whether a page offers one `rows` link, in a block or among its own actions:
 * the Preview Tool reads nothing a page does not name.
 */
function pageNamesRowsLink(page: DocumentPage, operation: DocumentOperationRef): boolean {
  const names = (target: DocumentLinkTarget | undefined) => (
    target?.kind === "rows" && sameOperation(target.operation, operation)
  );
  return (page.actions ?? []).some((value) => value.kind === "link" && names(value.target))
    || page.blocks.some((block) => (
      linkValues(block).some((value) => value.kind === "link" && names(value.target))
      || (block.type === "treeTable" && block.rows.some((row) => names(row.link)))
    ));
}

/** One outline node with the given id, among the document's and the lazily listed ones. */
function findOutlineNode(session: InspectionSessionState, nodeId: string): DocumentOutlineNode | null {
  const walk = (nodes: readonly DocumentOutlineNode[]): DocumentOutlineNode | null => {
    for (const node of nodes) {
      if (node.id === nodeId) return node;
      const found = walk(node.children ?? []);
      if (found) return found;
    }
    return null;
  };
  const listed = walk(session.overview.document.outline);
  if (listed) return listed;
  for (const children of Object.values(session.document.outline)) {
    const found = walk(children.nodes);
    if (found) return found;
  }
  return null;
}

/** The failure fields of a refused read: its typed reason and the words it logs. */
function refused(refusal: DocumentReadRefusal): { readonly error: WorkbenchFailure; readonly refusal: DocumentReadRefusal } {
  return { error: operationFailureFromError(REFUSAL_MESSAGES[refusal]), refusal };
}

/**
 * Builds the Session I/O without a React renderer, so lifecycle tests count
 * native calls at the actual admission boundary.
 */
export function createInspectionSessionIO({
  workspaceRef,
  dispatch,
  formatFunctions,
  lifetimes = new WorkbenchPluginLifetimes(() => workspaceRef.current),
  sequence = { value: 0 },
}: InspectionSessionIODependencies) {
  const nextRequestId = () => `document-${++sequence.value}`;

  function scoped(sessionId: string): ScopedSession | null {
    const session = getSessionState(workspaceRef.current, sessionId);
    if (!session || !sessionIsLive(session)) return null;
    const producer = session.overview.worker ?? null;
    const capabilities = producer ? formatFunctions.forProvider(producer) : formatFunctions;
    let module: FormatFrontendModule;
    try {
      module = capabilities.frontendModule(session.overview.targetKind);
    } catch {
      return null;
    }
    return { session, capabilities, module };
  }

  function requestable(scope: ScopedSession, operation: DocumentOperationRef): boolean {
    return documentFunctionIsRequestable(scope.capabilities, scope.module, operation.functionId);
  }

  /**
   * Whether the Workbench may run one read without the reader asking: a
   * retained projection on any source, a live read on a local one. Navigation
   * on a remote source performs no network I/O (ADR-0160, ADR-0179).
   */
  function runsUnasked(scope: ScopedSession, operation: DocumentOperationRef): boolean {
    return documentOperationClass(scope.capabilities, operation.functionId) === "retainedProjection"
      || !isRemoteLiveSource(scope.session.overview.sourceAccess);
  }

  /** A live read waits while the Session's Query holds its Worker lane. */
  function queryRunning(sessionId: string): boolean {
    return workspaceRef.current.runningSessionIds.includes(sessionId);
  }

  function fileTabOf(sessionId: string, tabId: string) {
    const tab = getTabState(workspaceRef.current, tabId);
    return tab?.kind === "file" && tab.sessionId === sessionId ? tab : null;
  }

  /** Whether one of the Session's File Tabs shows the page. */
  function pageShown(session: InspectionSessionState, pageId: string): boolean {
    return Object.values(workspaceRef.current.tabs).some((tab) => (
      tab.kind === "file" && tab.sessionId === session.id && tab.route.root === "file"
      && documentPageIdOfRoute(tab.route.file, session.overview, session.document.descriptors) === pageId
    ));
  }

  /** Project one page, or with a table's block index the page its `more` or `previous` returns. */
  async function loadPage(
    sessionId: string,
    pageId: string,
    paging?: { readonly blockIndex: number; readonly direction: "more" | "previous" },
  ): Promise<void> {
    const scope = scoped(sessionId);
    if (!scope) return;
    const target = sessionPage(scope.session, pageId);
    if (!target) return;
    const state = scope.session.document.pages[pageId];
    if (state?.status === "loading") return;
    let operation: DocumentOperationRef | null;
    if (paging === undefined) {
      operation = target.load;
    } else {
      const block = target.page?.blocks[paging.blockIndex];
      operation = block?.type === "table"
        ? (paging.direction === "more" ? block.more : block.previous) ?? null
        : block?.type === "treeTable" && paging.direction === "more"
          ? block.more ?? null
          : null;
    }
    if (operation === null || !requestable(scope, operation)) return;
    if (await project(scope, pageId, operation, false)) await ensurePageDetail(sessionId, pageId);
  }

  /**
   * Run a page's detail read (ADR-0160): the explicit Read or Retry of a
   * page that names one, or the read it makes on its own once shown. The
   * page it returns replaces the projection it completes.
   */
  async function loadPageDetail(sessionId: string, pageId: string): Promise<void> {
    const scope = scoped(sessionId);
    if (!scope) return;
    const operation = sessionPage(scope.session, pageId)?.page?.detail;
    if (operation === undefined || scope.session.document.pages[pageId]?.status === "loading") return;
    if (!requestable(scope, operation)) return;
    await project(scope, pageId, operation, true);
  }

  /**
   * The detail read a shown page makes on its own: once, when its projection
   * names one, on a local source. A remote source is read only on the page's
   * Read, as navigation there performs no network I/O. A detail read that
   * failed is the reader's to retry; one the Session's Query refused runs
   * again when the page is next shown.
   */
  async function ensurePageDetail(sessionId: string, pageId: string): Promise<void> {
    const scope = scoped(sessionId);
    if (!scope) return;
    const { session } = scope;
    const operation = sessionPage(session, pageId)?.page?.detail;
    if (operation === undefined) return;
    const state = session.document.pages[pageId];
    if (state?.status === "loading") return;
    if (state?.status === "failed" && state.detail === true && state.refusal === undefined) return;
    // The reader may have moved on while the page was projected.
    if (!runsUnasked(scope, operation) || !pageShown(session, pageId)) return;
    await loadPageDetail(sessionId, pageId);
  }

  /**
   * Run one read that projects a page whole: its load, a table's window or,
   * with `detail`, its detail read. A live read asked for while the
   * Session's Query runs is refused, not dropped: the page states why it was
   * not read. Whether the page it returned was admitted.
   */
  async function project(
    scope: ScopedSession,
    pageId: string,
    operation: DocumentOperationRef,
    detail: boolean,
  ): Promise<boolean> {
    const sessionId = scope.session.id;
    const started = (requestId: string) => dispatch({
      type: "document/page-started", sessionId, pageId, requestId, ...(detail ? { detail: true as const } : {}),
    });
    const live = documentOperationClass(scope.capabilities, operation.functionId) !== "retainedProjection";
    if (live && queryRunning(sessionId)) {
      const requestId = nextRequestId();
      if (started(requestId)) {
        dispatch({ type: "document/page-failed", sessionId, pageId, requestId, ...refused("queryRunning") });
      }
      return false;
    }
    const lease = lifetimes.acquireSession(sessionId);
    if (!lease) return false;
    const requestId = nextRequestId();
    try {
      if (!started(requestId)) return false;
      try {
        const value = await inspectorApi.readDocumentOperation(sessionId, operation, "page");
        const page = decodeDocumentPage(value, pageId, scope.session.overview.document, { detail });
        return lease.current() && dispatch({ type: "document/page-loaded", sessionId, pageId, requestId, page });
      } catch (error) {
        if (lease.current()) {
          dispatch({ type: "document/page-failed", sessionId, pageId, requestId,
            error: operationFailureFromError(error, scope.session.overview.worker) });
        }
        return false;
      }
    } finally {
      lease.release();
    }
  }

  /**
   * The reads a route change may make: the page it shows, projected only when
   * its operation is a retained projection and it has not been projected or
   * refused yet, then the detail read that page names (ADR-0160). Query,
   * Revision and Run routes read nothing.
   */
  async function ensureRouteData(sessionId: string, route: InspectionRoute): Promise<void> {
    if (route.root !== "file") return;
    const scope = scoped(sessionId);
    if (!scope) return;
    const { session } = scope;
    const pageId = documentPageIdOfRoute(route.file, session.overview, session.document.descriptors);
    if (pageId === null) return;
    const target = sessionPage(session, pageId);
    if (!target) return;
    if (target.load !== null && session.document.pages[pageId] === undefined) {
      if (documentOperationClass(scope.capabilities, target.load.functionId) !== "retainedProjection") return;
      await loadPage(sessionId, pageId);
      return;
    }
    await ensurePageDetail(sessionId, pageId);
  }

  function navigate(tabId: string, route: InspectionRoute): void {
    const tab = getTabState(workspaceRef.current, tabId);
    if (!tab || (tab.kind !== "file" && tab.kind !== "run")) return;
    if (!dispatch({ type: "tab/navigate", sourceTabId: tabId, route })) return;
    void ensureRouteData(tab.sessionId, route);
  }

  /**
   * Follow one link from a page: open the page it leads to (a deferred page
   * is projected now, the link being the reader's explicit action), or read
   * a `rows` link's window into the Preview Tool.
   */
  function openDocumentLink(
    sessionId: string,
    tabId: string,
    fromPageId: string,
    target: DocumentLinkTarget,
    label: string,
  ): void {
    const scope = scoped(sessionId);
    if (!scope || !fileTabOf(sessionId, tabId)) return;
    const { overview } = scope.session;
    const landing = landingPageId(overview);
    switch (target.kind) {
      case "page":
        if (!overview.document.pages.some((page) => page.id === target.pageId)) return;
        navigate(tabId, { root: "file", file: documentFileRoute(overview.targetKind, target.pageId, landing) });
        return;
      case "deferredPage": {
        if (overview.document.pages.some((page) => page.id === target.page.id)) {
          navigate(tabId, { root: "file", file: documentFileRoute(overview.targetKind, target.page.id, landing) });
          return;
        }
        // The page opens even when its producer cannot serve it now: it then
        // explains that instead of the link doing nothing. `loadPage` refuses
        // an operation the producer cannot take.
        dispatch({ type: "document/descriptor-recorded", sessionId, descriptor: target.page });
        navigate(tabId, { root: "file", file: documentFileRoute(overview.targetKind, target.page.id, landing) });
        const state = getSessionState(workspaceRef.current, sessionId)?.document.pages[target.page.id];
        if (state?.status !== "loaded" && state?.status !== "loading") void loadPage(sessionId, target.page.id);
        return;
      }
      case "rows":
        void readPreview(sessionId, tabId, fromPageId, { kind: "link", operation: target.operation, title: label }, 0);
        return;
    }
  }

  /** Read one window of an inline `rows` block into its File Tab. */
  async function loadDocumentRows(
    sessionId: string,
    tabId: string,
    pageId: string,
    blockIndex: number,
    offset: number,
  ): Promise<void> {
    if (!Number.isSafeInteger(offset) || offset < 0) return;
    const scope = scoped(sessionId);
    const tab = fileTabOf(sessionId, tabId);
    if (!scope || !tab) return;
    const block = sessionPage(scope.session, pageId)?.page?.blocks[blockIndex];
    if (block?.type !== "rows" || !requestable(scope, block.operation)) return;
    const key = documentRowsKey(pageId, blockIndex);
    const held = tab.rows[key];
    if (held?.loading && held.offset === offset) return;
    if (queryRunning(sessionId)) {
      // Refused, not dropped: the block states why its window was not read.
      const request = { sessionId, tabId, key, requestId: nextRequestId() } as const;
      if (dispatch({ type: "document/rows-started", ...request, offset, limit: DOCUMENT_ROWS_WINDOW })) {
        dispatch({ type: "document/rows-failed", ...request, ...refused("queryRunning") });
      }
      return;
    }
    const lease = lifetimes.acquireTab(sessionId, tabId);
    if (!lease) return;
    const requestId = nextRequestId();
    const request = { sessionId, tabId, key, requestId } as const;
    try {
      if (!dispatch({ type: "document/rows-started", ...request, offset, limit: DOCUMENT_ROWS_WINDOW })) return;
      try {
        const data = await inspectorApi.readDocumentRows(sessionId, block.operation, offset, DOCUMENT_ROWS_WINDOW);
        if (lease.current()) dispatch({ type: "document/rows-loaded", ...request, data });
      } catch (error) {
        if (lease.current()) dispatch({ type: "document/rows-failed", ...request,
          error: operationFailureFromError(error, scope.session.overview.worker) });
      }
    } finally {
      lease.release();
    }
  }

  /**
   * Read one window into the File Tab's Preview Tool: the rows of a page's
   * `preview` block, or of one `rows` link the page names. Another page's
   * window, or another read, replaces the slot.
   */
  async function readPreview(
    sessionId: string,
    tabId: string,
    pageId: string,
    source: DocumentPreviewSource,
    offset: number,
  ): Promise<void> {
    if (!Number.isSafeInteger(offset) || offset < 0) return;
    const scope = scoped(sessionId);
    const tab = fileTabOf(sessionId, tabId);
    if (!scope || !tab) return;
    const page = sessionPage(scope.session, pageId)?.page;
    if (!page) return;
    let operation: DocumentOperationRef;
    let title: string;
    if (source.kind === "block") {
      const block = page.blocks[source.blockIndex];
      if (block?.type !== "rows") return;
      operation = block.operation;
      title = block.title ?? page.title;
    } else {
      if (!pageNamesRowsLink(page, source.operation)) return;
      operation = source.operation;
      title = source.title;
    }
    if (!requestable(scope, operation)) return;
    const slot = tab.preview;
    if (slot?.rows.loading && slot.pageId === pageId && slot.rows.offset === offset
      && sameOperation(slot.operation, operation)) return;
    const started = (requestId: string) => dispatch({
      type: "document/preview-started",
      sessionId,
      tabId,
      requestId,
      pageId,
      title,
      operation,
      offset,
      limit: DOCUMENT_ROWS_WINDOW,
    });
    if (queryRunning(sessionId)) {
      // Refused, not dropped: the Preview Tool states why it read nothing.
      const requestId = nextRequestId();
      if (started(requestId)) {
        dispatch({ type: "document/preview-failed", sessionId, tabId, requestId, ...refused("queryRunning") });
      }
      return;
    }
    const lease = lifetimes.acquireTab(sessionId, tabId);
    if (!lease) return;
    const requestId = nextRequestId();
    try {
      if (!started(requestId)) return;
      try {
        const data = await inspectorApi.readDocumentRows(sessionId, operation, offset, DOCUMENT_ROWS_WINDOW);
        if (lease.current()) dispatch({ type: "document/preview-loaded", sessionId, tabId, requestId, data });
      } catch (error) {
        if (lease.current()) {
          dispatch({ type: "document/preview-failed", sessionId, tabId, requestId,
            error: operationFailureFromError(error, scope.session.overview.worker) });
        }
      }
    } finally {
      lease.release();
    }
  }

  /**
   * The read the Preview Tool makes on its own while the reader sees it
   * (ADR-0179): the first window of the `preview` rows of the page its File
   * Tab shows, when the Tab holds no window of that page, on a local source.
   * A remote source is read only on the Tool's Read. While the Session's
   * Query runs nothing is asked, so nothing is refused; a window the Query
   * refused before any row arrived is read again once it ends. A window that
   * is delivered, reading or failed stays, a failure waiting for its Retry.
   */
  async function ensurePreview(sessionId: string, tabId: string): Promise<void> {
    const scope = scoped(sessionId);
    const tab = fileTabOf(sessionId, tabId);
    if (!scope || !tab || tab.route.root !== "file" || queryRunning(sessionId)) return;
    const { session } = scope;
    const pageId = documentPageIdOfRoute(tab.route.file, session.overview, session.document.descriptors);
    const page = pageId === null ? null : sessionPage(session, pageId)?.page ?? null;
    if (pageId === null || page === null) return;
    const blockIndex = page.blocks.findIndex((block) => block.type === "rows" && documentBlockTool(block) === "preview");
    const block = page.blocks[blockIndex];
    const slot = tab.preview?.pageId === pageId ? tab.preview : null;
    if (slot !== null) {
      if (slot.rows.loading || slot.rows.refusal === undefined || slot.rows.data !== null) return;
      if (!runsUnasked(scope, slot.operation)) return;
      // The refused read again, from the page's block or the link it followed.
      const source: DocumentPreviewSource = block?.type === "rows" && sameOperation(block.operation, slot.operation)
        ? { kind: "block", blockIndex }
        : { kind: "link", operation: slot.operation, title: slot.title };
      await readPreview(sessionId, tabId, pageId, source, slot.rows.offset);
      return;
    }
    if (block?.type !== "rows" || !runsUnasked(scope, block.operation)) return;
    await readPreview(sessionId, tabId, pageId, { kind: "block", blockIndex }, 0);
  }

  /** List (more of) one outline node's children through its retained listing. */
  async function loadOutlineChildren(sessionId: string, nodeId: string): Promise<void> {
    const scope = scoped(sessionId);
    if (!scope) return;
    const held = scope.session.document.outline[nodeId];
    if (held?.status === "loading") return;
    // A listing continues from where the last one stopped; a node whose first
    // listing has not landed lists from its own operation.
    const operation = held?.more
      ?? (held === undefined || held.nodes.length === 0 ? findOutlineNode(scope.session, nodeId)?.more : null)
      ?? null;
    if (!operation || !requestable(scope, operation)) return;
    const lease = lifetimes.acquireSession(sessionId);
    if (!lease) return;
    const requestId = nextRequestId();
    try {
      if (!dispatch({ type: "document/outline-started", sessionId, nodeId, requestId })) return;
      try {
        const listing = decodeOutlineListing(
          await inspectorApi.readDocumentOperation(sessionId, operation, "retainedProjection"),
        );
        if (lease.current()) dispatch({ type: "document/outline-loaded", sessionId, nodeId, requestId, listing });
      } catch (error) {
        if (lease.current()) {
          dispatch({ type: "document/outline-failed", sessionId, nodeId, requestId,
            error: operationFailureFromError(error, scope.session.overview.worker) });
        }
      }
    } finally {
      lease.release();
    }
  }

  /**
   * A custom block renderer's retained projection of one of the producer's
   * Functions. The renderer keeps the result as its own state; nothing here
   * enters the Workbench's.
   */
  async function projectDocument(sessionId: string, operation: DocumentOperationRef): Promise<unknown> {
    const scope = scoped(sessionId);
    if (!scope || !requestable(scope, operation)) {
      throw new Error("This Session cannot project that operation now");
    }
    const lease = lifetimes.acquireSession(sessionId);
    if (!lease) throw new Error("This Session is no longer live");
    try {
      const value = await inspectorApi.readDocumentOperation(sessionId, operation, "retainedProjection");
      if (!lease.current()) throw new Error("This Session is no longer live");
      return value;
    } finally {
      lease.release();
    }
  }

  /** A custom block renderer's Arrow window of one of the producer's live reads. */
  async function readDocumentRows(
    sessionId: string,
    tabId: string,
    operation: DocumentOperationRef,
    offset: number,
    limit: number,
  ): Promise<DocumentRowsWindow> {
    const scope = scoped(sessionId);
    if (!scope || !fileTabOf(sessionId, tabId) || !requestable(scope, operation)) {
      throw new Error("This Session cannot read those rows now");
    }
    if (queryRunning(sessionId)) throw new DocumentReadRefusedError("queryRunning");
    if (!Number.isSafeInteger(offset) || offset < 0 || !Number.isSafeInteger(limit) || limit < 1) {
      throw new Error("A rows window needs a non-negative offset and a positive limit");
    }
    const lease = lifetimes.acquireTab(sessionId, tabId);
    if (!lease) throw new Error("This Session is no longer live");
    try {
      const window = await inspectorApi.readDocumentRows(
        sessionId, operation, offset, Math.min(limit, DOCUMENT_BOUNDS.rowsWindow),
      );
      if (!lease.current()) throw new Error("This Session is no longer live");
      return window;
    } finally {
      lease.release();
    }
  }

  /**
   * One window of a `bytes` block's view (ADR-0178), as the reader browses
   * to it: the producer's retained projection or live read. Only live reads
   * wait for the Session's Query; neither reads after Session loss. The
   * block keeps the windows it holds; nothing here enters the Workbench's
   * state.
   */
  async function readDocumentBytes(
    sessionId: string,
    tabId: string,
    view: DocumentByteView,
    window: number,
  ): Promise<DocumentBytesWindow> {
    const scope = scoped(sessionId);
    const operation = view.read;
    if (!scope || !fileTabOf(sessionId, tabId) || operation === undefined || !requestable(scope, operation)) {
      throw new Error("This Session cannot read those bytes now");
    }
    if (queryRunning(sessionId)
      && documentOperationClass(scope.capabilities, operation.functionId) !== "retainedProjection") {
      throw new DocumentReadRefusedError("queryRunning");
    }
    if (!Number.isSafeInteger(window) || window < 0 || window >= byteWindowCount(view.length)) {
      throw new Error("A byte window is one of its view's own windows");
    }
    const lease = lifetimes.acquireTab(sessionId, tabId);
    if (!lease) throw new Error("This Session is no longer live");
    try {
      const read = await inspectorApi.readDocumentBytes(sessionId, operation, window, view.length);
      if (!lease.current()) throw new Error("This Session is no longer live");
      return read;
    } finally {
      lease.release();
    }
  }

  return {
    ensureRouteData,
    initializeSession: ensureRouteData,
    navigate,
    loadDocumentPage: loadPage,
    readPageDetail: loadPageDetail,
    openDocumentLink,
    loadDocumentRows,
    readPreview,
    ensurePreview,
    loadOutlineChildren,
    projectDocument,
    readDocumentRows,
    readDocumentBytes,
  };
}

export type InspectionSessionIO = ReturnType<typeof createInspectionSessionIO>;

export function useInspectionSessionIO({
  workspaceRef,
  dispatch,
  formatFunctions,
  lifetimes,
}: {
  workspaceRef: RefObject<InspectorWorkspaceState>;
  dispatch: WorkspaceDispatch;
  formatFunctions: FormatCapabilities;
  lifetimes: WorkbenchPluginLifetimes;
}): InspectionSessionIO {
  const sequence = useRef({ value: 0 });
  return useMemo(() => createInspectionSessionIO({
    workspaceRef,
    dispatch,
    formatFunctions,
    lifetimes,
    sequence: sequence.current,
  }), [dispatch, formatFunctions, lifetimes, workspaceRef]);
}
