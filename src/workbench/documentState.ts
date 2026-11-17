import type {
  DocumentOperationRef,
  DocumentOutlineChildren,
  DocumentOutlineListing,
  DocumentPage,
  DocumentPageDescriptor,
  DocumentPageState,
  DocumentPreviewSlot,
  DocumentReadRefusal,
  DocumentRowsState,
  WorkbenchFailure,
  DocumentRowsWindow,
} from "../types";

/**
 * The Workbench's one typed Document state (ADR-0155 decision 5): what a
 * Session has projected of its Inspection Document and what each File Tab
 * has read of its rows. Every plugin publishes a document, so there is no
 * per-format Workbench state; these pure transitions are the only writers,
 * and each one is fenced by its request id so a late reply cannot overwrite
 * a newer reading.
 */

/** Deferred pages one Session keeps opened through links and the Outline. */
export const MAX_SESSION_DEFERRED_PAGES = 128;
/** Lazily listed outline nodes one Session keeps, over every listing. */
export const MAX_SESSION_OUTLINE_NODES = 4_096;
/** Inline `rows` windows one File Tab keeps; the oldest settled one goes first. */
export const MAX_TAB_ROWS_WINDOWS = 8;

/** Session evidence: pages, the deferred pages it opened, outline listings. */
export interface DocumentSessionState {
  readonly pages: Readonly<Record<string, DocumentPageState>>;
  readonly descriptors: Readonly<Record<string, DocumentPageDescriptor>>;
  readonly outline: Readonly<Record<string, DocumentOutlineChildren>>;
}

export const EMPTY_DOCUMENT_SESSION: DocumentSessionState = Object.freeze({
  pages: Object.freeze({}),
  descriptors: Object.freeze({}),
  outline: Object.freeze({}),
});

export const EMPTY_TAB_ROWS: Readonly<Record<string, DocumentRowsState>> = Object.freeze({});

/** The File-Tab key of one inline `rows` block. */
export function documentRowsKey(pageId: string, blockIndex: number): string {
  return `${pageId}/${blockIndex}`;
}

function withEntry<Value>(
  record: Readonly<Record<string, Value>>,
  key: string,
  value: Value,
): Readonly<Record<string, Value>> {
  return Object.freeze({ ...record, [key]: value });
}

function withoutEntries<Value>(
  record: Readonly<Record<string, Value>>,
  keys: ReadonlySet<string>,
): Readonly<Record<string, Value>> {
  return Object.freeze(Object.fromEntries(Object.entries(record).filter(([key]) => !keys.has(key))));
}

// ---------------------------------------------------------------------------
// Pages
// ---------------------------------------------------------------------------

/**
 * A page projection starts; the page it replaces stays visible meanwhile.
 * With `completes`, the read is the page's detail read (ADR-0160) and
 * `completes` the page drawn now: its projection, or the page its document
 * lists whole.
 */
export function startPage(
  state: DocumentSessionState,
  pageId: string,
  requestId: string,
  completes?: DocumentPage,
): DocumentSessionState {
  const current = state.pages[pageId];
  if (current?.status === "loading") return state;
  const page = current?.page ?? completes ?? null;
  return Object.freeze({
    ...state,
    pages: withEntry(state.pages, pageId, Object.freeze({
      status: "loading", requestId, page, ...(completes === undefined ? {} : { detail: true }),
    })),
  });
}

export function finishPage(
  state: DocumentSessionState,
  pageId: string,
  requestId: string,
  page: DocumentPage,
): DocumentSessionState {
  const current = state.pages[pageId];
  if (current?.status !== "loading" || current.requestId !== requestId) return state;
  return Object.freeze({
    ...state,
    pages: withEntry(state.pages, pageId, Object.freeze({ status: "loaded", page })),
  });
}

/** A projection fails, or with `refusal` was refused before reaching the Worker. */
export function failPage(
  state: DocumentSessionState,
  pageId: string,
  requestId: string,
  error: WorkbenchFailure,
  refusal?: DocumentReadRefusal,
): DocumentSessionState {
  const current = state.pages[pageId];
  if (current?.status !== "loading" || current.requestId !== requestId) return state;
  return Object.freeze({
    ...state,
    pages: withEntry(state.pages, pageId, Object.freeze({
      status: "failed",
      requestId,
      error,
      page: current.page,
      ...(refusal === undefined ? {} : { refusal }),
      ...(current.detail ? { detail: true } : {}),
    })),
  });
}

/**
 * Keep one deferred page this Session opened. Beyond the bound the oldest
 * descriptor no Tab of the Session is showing goes, with its projection; a
 * page it named is projected again, with no source read, when it is opened
 * again.
 */
export function recordDescriptor(
  state: DocumentSessionState,
  descriptor: DocumentPageDescriptor,
  openPageIds: ReadonlySet<string>,
): DocumentSessionState {
  const held = state.descriptors[descriptor.id];
  // A page is its id and the operation that projects it; the crumbs a link
  // names it with before it lands do not make it another page.
  if (held !== undefined && sameOperation(held.load, descriptor.load)) return state;
  const ordered = Object.keys(state.descriptors).filter((id) => id !== descriptor.id);
  const excess = ordered.length + 1 - MAX_SESSION_DEFERRED_PAGES;
  const dropped = new Set<string>();
  for (const id of ordered) {
    if (dropped.size >= excess) break;
    if (!openPageIds.has(id) && state.pages[id]?.status !== "loading") dropped.add(id);
  }
  // A page whose projecting operation changed is projected again through the new one.
  if (held !== undefined) dropped.add(descriptor.id);
  const descriptors = Object.freeze({
    ...withoutEntries(state.descriptors, dropped),
    [descriptor.id]: descriptor,
  });
  return Object.freeze({
    ...state,
    descriptors,
    pages: dropped.size === 0 ? state.pages : withoutEntries(state.pages, dropped),
  });
}

/** Two operations name the same Function with the same request. */
export function sameOperation(left: DocumentOperationRef, right: DocumentOperationRef): boolean {
  return left.functionId === right.functionId && canonicalJson(left.request) === canonicalJson(right.request);
}

/**
 * A whole-page reply may replace or move an inline rows block. Keep a Tab's
 * window (including an in-flight read) only where the same operation still
 * owns that position. Dropping a pending slot also fences its late reply.
 * Other pages and the independently operation-bound Preview slot are untouched.
 */
export function retainRowsForPage(
  rows: Readonly<Record<string, DocumentRowsState>>,
  previous: DocumentPage | undefined,
  page: DocumentPage,
): Readonly<Record<string, DocumentRowsState>> {
  const prefix = `${page.id}/`;
  const dropped = new Set<string>();
  for (const key of Object.keys(rows)) {
    if (!key.startsWith(prefix)) continue;
    const index = Number(key.slice(prefix.length));
    const before = previous?.blocks[index];
    const after = page.blocks[index];
    if (before?.type !== "rows" || after?.type !== "rows"
      || before.tool !== "none" || after.tool !== "none"
      || !sameOperation(before.operation, after.operation)) dropped.add(key);
  }
  return dropped.size === 0 ? rows : withoutEntries(rows, dropped);
}

function canonicalJson(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(canonicalJson).join(",")}]`;
  if (typeof value === "object" && value !== null) {
    return `{${Object.keys(value).sort().map((key) => (
      `${JSON.stringify(key)}:${canonicalJson((value as Record<string, unknown>)[key])}`
    )).join(",")}}`;
  }
  return JSON.stringify(value) ?? "null";
}

// ---------------------------------------------------------------------------
// Outline listings
// ---------------------------------------------------------------------------

/** Lazily listed nodes the Session holds, over every listing. */
export function listedOutlineNodes(state: DocumentSessionState): number {
  return Object.values(state.outline).reduce((sum, children) => sum + children.nodes.length, 0);
}

/** A listing starts, unless one is in flight or the Session's bound is spent. */
export function startOutline(
  state: DocumentSessionState,
  nodeId: string,
  requestId: string,
): DocumentSessionState {
  const current = state.outline[nodeId];
  if (current?.status === "loading" || listedOutlineNodes(state) >= MAX_SESSION_OUTLINE_NODES) return state;
  return Object.freeze({
    ...state,
    outline: withEntry(state.outline, nodeId, Object.freeze({
      status: "loading",
      requestId,
      nodes: current?.nodes ?? Object.freeze([]),
      more: current?.more ?? null,
      truncated: false,
      error: null,
    })),
  });
}

/** A listing lands after the nodes already listed, within the Session's bound. */
export function finishOutline(
  state: DocumentSessionState,
  nodeId: string,
  requestId: string,
  listing: DocumentOutlineListing,
): DocumentSessionState {
  const current = state.outline[nodeId];
  if (current?.status !== "loading" || current.requestId !== requestId) return state;
  const room = MAX_SESSION_OUTLINE_NODES - (listedOutlineNodes(state) - current.nodes.length);
  const seen = new Set(current.nodes.map((node) => node.id));
  const fresh = listing.nodes.filter((node) => !seen.has(node.id));
  const nodes = [...current.nodes, ...fresh].slice(0, Math.max(0, room));
  const truncated = current.nodes.length + fresh.length > nodes.length;
  return Object.freeze({
    ...state,
    outline: withEntry(state.outline, nodeId, Object.freeze({
      status: "loaded",
      requestId: null,
      nodes: Object.freeze(nodes),
      more: truncated ? null : listing.more,
      truncated,
      error: null,
    })),
  });
}

export function failOutline(
  state: DocumentSessionState,
  nodeId: string,
  requestId: string,
  error: WorkbenchFailure,
): DocumentSessionState {
  const current = state.outline[nodeId];
  if (current?.status !== "loading" || current.requestId !== requestId) return state;
  return Object.freeze({
    ...state,
    outline: withEntry(state.outline, nodeId, Object.freeze({ ...current, status: "failed", requestId: null, error })),
  });
}

/**
 * Drop every in-flight reading of a lost or closing Session: a page keeps
 * what it last delivered, a listing keeps the nodes it listed.
 */
export function discardPendingDocument(state: DocumentSessionState): DocumentSessionState {
  const pages = Object.entries(state.pages).flatMap(([id, page]): [string, DocumentPageState][] => {
    if (page.status !== "loading") return [[id, page]];
    return page.page === null ? [] : [[id, Object.freeze({ status: "loaded", page: page.page })]];
  });
  const outline = Object.entries(state.outline).map(([id, children]): [string, DocumentOutlineChildren] => (
    children.status === "loading"
      ? [id, Object.freeze({ ...children, status: "loaded", requestId: null })]
      : [id, children]
  ));
  const pagesChanged = pages.length !== Object.keys(state.pages).length
    || pages.some(([id, page]) => page !== state.pages[id]);
  const outlineChanged = outline.some(([id, children]) => children !== state.outline[id]);
  if (!pagesChanged && !outlineChanged) return state;
  return Object.freeze({
    ...state,
    pages: pagesChanged ? Object.freeze(Object.fromEntries(pages)) : state.pages,
    outline: outlineChanged ? Object.freeze(Object.fromEntries(outline)) : state.outline,
  });
}

/** Whether the Session waits on any page projection or outline listing. */
export function documentHasPendingReads(state: DocumentSessionState): boolean {
  return Object.values(state.pages).some((page) => page.status === "loading")
    || Object.values(state.outline).some((children) => children.status === "loading");
}

// ---------------------------------------------------------------------------
// File-Tab windows
// ---------------------------------------------------------------------------

function rowsWindow(
  requestId: string,
  offset: number,
  limit: number,
  previous: DocumentRowsState | null,
): DocumentRowsState {
  return Object.freeze({
    requestId, offset, limit, loading: true, data: previous?.data ?? null, error: null,
  });
}

/** An inline `rows` window starts; the window it replaces stays visible meanwhile. */
export function startRows(
  rows: Readonly<Record<string, DocumentRowsState>>,
  key: string,
  requestId: string,
  offset: number,
  limit: number,
): Readonly<Record<string, DocumentRowsState>> {
  const current = rows[key] ?? null;
  if (current?.loading && current.offset === offset) return rows;
  const others = Object.keys(rows).filter((candidate) => candidate !== key);
  const excess = others.length + 1 - MAX_TAB_ROWS_WINDOWS;
  const dropped = new Set<string>();
  for (const candidate of others) {
    if (dropped.size >= excess) break;
    if (!rows[candidate]!.loading) dropped.add(candidate);
  }
  return Object.freeze({
    ...withoutEntries(rows, dropped),
    [key]: rowsWindow(requestId, offset, limit, current),
  });
}

export function finishRows(
  rows: Readonly<Record<string, DocumentRowsState>>,
  key: string,
  requestId: string,
  data: DocumentRowsWindow,
): Readonly<Record<string, DocumentRowsState>> {
  const current = rows[key];
  if (current?.requestId !== requestId) return rows;
  return withEntry(rows, key, Object.freeze({ ...current, loading: false, data, error: null }));
}

/** A window read fails, or with `refusal` was refused before reaching the Worker. */
export function failRows(
  rows: Readonly<Record<string, DocumentRowsState>>,
  key: string,
  requestId: string,
  error: WorkbenchFailure,
  refusal?: DocumentReadRefusal,
): Readonly<Record<string, DocumentRowsState>> {
  const current = rows[key];
  if (current?.requestId !== requestId) return rows;
  return withEntry(rows, key, Object.freeze({
    ...current, loading: false, error, ...(refusal === undefined ? {} : { refusal }),
  }));
}

/**
 * The Preview Tool's window starts. Paging the same operation keeps its rows
 * visible; another page's rows or another operation replace the slot.
 */
export function startPreview(
  slot: DocumentPreviewSlot | null,
  pageId: string,
  title: string,
  operation: DocumentOperationRef,
  requestId: string,
  offset: number,
  limit: number,
): DocumentPreviewSlot | null {
  const same = slot !== null && slot.pageId === pageId && sameOperation(slot.operation, operation);
  if (same && slot.rows.loading && slot.rows.offset === offset) return slot;
  return Object.freeze({
    pageId,
    title,
    operation,
    rows: rowsWindow(requestId, offset, limit, same ? slot.rows : null),
  });
}

export function finishPreview(
  slot: DocumentPreviewSlot | null,
  requestId: string,
  data: DocumentRowsWindow,
): DocumentPreviewSlot | null {
  if (slot?.rows.requestId !== requestId) return slot;
  return Object.freeze({ ...slot, rows: Object.freeze({ ...slot.rows, loading: false, data, error: null }) });
}

/** The Preview Tool's read fails, or with `refusal` was refused before reaching the Worker. */
export function failPreview(
  slot: DocumentPreviewSlot | null,
  requestId: string,
  error: WorkbenchFailure,
  refusal?: DocumentReadRefusal,
): DocumentPreviewSlot | null {
  if (slot?.rows.requestId !== requestId) return slot;
  return Object.freeze({
    ...slot,
    rows: Object.freeze({ ...slot.rows, loading: false, error, ...(refusal === undefined ? {} : { refusal }) }),
  });
}

/** A lost Session's File Tab keeps delivered windows and drops pending ones. */
export function discardPendingRows(
  rows: Readonly<Record<string, DocumentRowsState>>,
): Readonly<Record<string, DocumentRowsState>> {
  const kept = Object.entries(rows).flatMap(([key, state]): [string, DocumentRowsState][] => {
    if (!state.loading) return [[key, state]];
    return state.data === null ? [] : [[key, Object.freeze({ ...state, loading: false })]];
  });
  const changed = kept.length !== Object.keys(rows).length || kept.some(([key, state]) => state !== rows[key]);
  return changed ? Object.freeze(Object.fromEntries(kept)) : rows;
}

export function discardPendingPreview(slot: DocumentPreviewSlot | null): DocumentPreviewSlot | null {
  if (!slot?.rows.loading) return slot;
  return slot.rows.data === null
    ? null
    : Object.freeze({ ...slot, rows: Object.freeze({ ...slot.rows, loading: false }) });
}
