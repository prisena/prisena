import type {
  ColumnChunkPage,
  FileOverview,
  ParquetPagePage,
  QuickLookAccount,
  QuickLookRequest,
  QuickLookState,
  RowGroup,
} from "../../types";
import { mergeParquetColumnPaths } from "../../workbench/parquetColumnPaths";
import { parquetPageCollectionKey } from "../../workbench/previewScope";

const FILTERED_ACCOUNT_CAP = 8;
const OUTLINE_PAGE_WINDOW_LIMIT = 4;
const validatedStates = new WeakSet<object>();

export interface ParquetSessionState {
  readonly sourceRevision: string;
  readonly quickLook: Readonly<Record<string, QuickLookState>>;
  readonly rowGroupWindow: ParquetRowGroupWindow;
  readonly columnPaths: Readonly<Record<number, string>>;
  readonly columnChunks: Readonly<Record<number, ColumnChunkPage>>;
  readonly pages: Readonly<Record<string, ParquetPagePage>>;
  readonly outlinePages: Readonly<Record<string, ParquetPagePage>>;
}

export interface ParquetRowGroupWindow {
  readonly items: readonly RowGroup[];
  readonly offset: number;
  readonly limit: number;
  readonly total: number;
}

type QuickLookAction =
  | { readonly type: "quick-look/started"; readonly targetRevision: string; readonly key: string; readonly requestId: string; readonly request: QuickLookRequest }
  | { readonly type: "quick-look/loaded"; readonly targetRevision: string; readonly key: string; readonly requestId: string; readonly account: QuickLookAccount }
  | { readonly type: "quick-look/failed"; readonly targetRevision: string; readonly key: string; readonly requestId: string; readonly error: string };

export function createParquetSessionState(overview: FileOverview): ParquetSessionState {
  return Object.freeze({
    sourceRevision: overview.sourceRevision,
    quickLook: Object.freeze({}),
    rowGroupWindow: Object.freeze({ items: Object.freeze([]), offset: 0, limit: 0, total: 0 }),
    columnPaths: Object.freeze({}),
    columnChunks: Object.freeze({}),
    pages: Object.freeze({}),
    outlinePages: Object.freeze({}),
  });
}

export function readParquetSessionState(value: unknown): ParquetSessionState {
  if (typeof value !== "object" || value === null) {
    throw new Error("Invalid retained Parquet Session state");
  }
  // A retained owner snapshot is read on every Tab hover. Validate each
  // immutable-by-convention snapshot once, then keep reads independent of the
  // number of unfiltered subjects the Session visited.
  if (validatedStates.has(value)) return value as ParquetSessionState;
  if (
    Object.keys(value).length !== 7
    || !("sourceRevision" in value) || typeof value.sourceRevision !== "string"
    || !("quickLook" in value) || typeof value.quickLook !== "object"
    || value.quickLook === null || Array.isArray(value.quickLook)
    || !("rowGroupWindow" in value) || typeof value.rowGroupWindow !== "object"
    || value.rowGroupWindow === null || Array.isArray(value.rowGroupWindow)
    || !("columnPaths" in value) || typeof value.columnPaths !== "object"
    || value.columnPaths === null || Array.isArray(value.columnPaths)
    || !("columnChunks" in value) || typeof value.columnChunks !== "object"
    || value.columnChunks === null || Array.isArray(value.columnChunks)
    || !("pages" in value) || typeof value.pages !== "object"
    || value.pages === null || Array.isArray(value.pages)
    || !("outlinePages" in value) || typeof value.outlinePages !== "object"
    || value.outlinePages === null || Array.isArray(value.outlinePages)
  ) throw new Error("Invalid retained Parquet Session state");
  const window = value.rowGroupWindow;
  if (
    !("items" in window) || !Array.isArray(window.items)
    || !("offset" in window) || typeof window.offset !== "number"
    || !Number.isSafeInteger(window.offset) || window.offset < 0
    || !("limit" in window) || typeof window.limit !== "number"
    || !Number.isSafeInteger(window.limit) || window.limit < 0
    || !("total" in window) || typeof window.total !== "number"
    || !Number.isSafeInteger(window.total) || window.total < 0
    || window.items.length > window.limit
  ) throw new Error("Invalid retained Parquet Row Group window");
  for (const page of Object.values(value.columnChunks)) {
    if (
      typeof page !== "object" || page === null
      || !("status" in page) || page.status !== "available"
      || !("items" in page) || !Array.isArray(page.items)
      || !("limit" in page) || typeof page.limit !== "number"
      || !Number.isSafeInteger(page.limit) || page.limit < 0
      || !("offset" in page) || typeof page.offset !== "number"
      || !Number.isSafeInteger(page.offset) || page.offset < 0
      || !("total" in page) || typeof page.total !== "number"
      || !Number.isSafeInteger(page.total) || page.total < 0
      || page.items.length > page.limit
    ) throw new Error("Invalid retained Parquet Column Chunk window");
  }
  for (const page of [
    ...Object.values(value.pages),
    ...Object.values(value.outlinePages),
  ]) {
    if (
      typeof page !== "object" || page === null
      || !("status" in page) || page.status !== "available"
      || !("items" in page) || !Array.isArray(page.items)
      || !("warnings" in page) || !Array.isArray(page.warnings)
      || !("offset" in page) || typeof page.offset !== "number"
      || !Number.isSafeInteger(page.offset) || page.offset < 0
      || !("limit" in page) || typeof page.limit !== "number"
      || !Number.isSafeInteger(page.limit) || page.limit < 0
      || !("total" in page) || typeof page.total !== "number"
      || !Number.isSafeInteger(page.total) || page.total < 0
      || page.items.length > page.limit
    ) throw new Error("Invalid retained Parquet Page window");
  }
  const entries = Object.values(value.quickLook);
  for (const entry of entries) {
    if (
      typeof entry !== "object" || entry === null
      || !("requestId" in entry) || typeof entry.requestId !== "string"
      || !("request" in entry) || typeof entry.request !== "object" || entry.request === null
      || !("loading" in entry) || typeof entry.loading !== "boolean"
      || !("error" in entry) || (entry.error !== null && typeof entry.error !== "string")
      || !("data" in entry) || (entry.data !== null && typeof entry.data !== "object")
    ) throw new Error("Invalid retained Parquet Quick Look state");
  }
  if (Object.isFrozen(value) && Object.isFrozen(value.quickLook)
    && Object.isFrozen(window) && Object.isFrozen(window.items)
    && Object.isFrozen(value.columnPaths) && Object.isFrozen(value.columnChunks)
    && Object.values(value.columnChunks).every((page) => Object.isFrozen(page)
      && typeof page === "object" && page !== null && "items" in page
      && Object.isFrozen(page.items))
    && Object.isFrozen(value.pages) && Object.isFrozen(value.outlinePages)
    && [...Object.values(value.pages), ...Object.values(value.outlinePages)]
      .every((page) => Object.isFrozen(page)
        && typeof page === "object" && page !== null
        && "items" in page && "warnings" in page
        && Object.isFrozen(page.items) && Object.isFrozen(page.warnings))
    && entries.every(Object.isFrozen)) validatedStates.add(value);
  return value as ParquetSessionState;
}

function retainQuickLook(
  state: ParquetSessionState,
  quickLook: Record<string, QuickLookState>,
): ParquetSessionState {
  return Object.freeze({ ...state, quickLook: Object.freeze(quickLook) });
}

export function withParquetRowGroupWindow(
  state: ParquetSessionState,
  page: ParquetRowGroupWindow,
): ParquetSessionState {
  if (
    !Number.isSafeInteger(page.offset) || page.offset < 0
    || !Number.isSafeInteger(page.limit) || page.limit < 0
    || !Number.isSafeInteger(page.total) || page.total < 0
    || page.items.length > page.limit
  ) throw new Error("Invalid Parquet Row Group page");
  return Object.freeze({
    ...state,
    rowGroupWindow: Object.freeze({
      items: Object.freeze([...page.items]),
      offset: page.offset,
      limit: page.limit,
      total: page.total,
    }),
  });
}

export type ParquetColumnTransition =
  | { readonly kind: "rowGroupsLoaded"; readonly sameSubject: boolean }
  | { readonly kind: "routeLoaded"; readonly rowGroup: number; readonly page: ColumnChunkPage }
  | { readonly kind: "outlineLoaded"; readonly page: ColumnChunkPage };

export function transitionParquetColumns(
  state: ParquetSessionState,
  event: ParquetColumnTransition,
): ParquetSessionState {
  if (event.kind === "rowGroupsLoaded") {
    return Object.freeze({
      ...state,
      columnPaths: event.sameSubject ? state.columnPaths : Object.freeze({}),
      columnChunks: Object.freeze({}),
    });
  }
  if (
    event.page.status !== "available"
    || !Number.isSafeInteger(event.page.offset) || event.page.offset < 0
    || !Number.isSafeInteger(event.page.limit) || event.page.limit < 0
    || !Number.isSafeInteger(event.page.total) || event.page.total < 0
    || event.page.items.length > event.page.limit
  ) throw new Error("Invalid Parquet Column Chunk page");
  const columnPaths = Object.freeze(mergeParquetColumnPaths(state.columnPaths, event.page));
  if (event.kind === "outlineLoaded") {
    return Object.freeze({ ...state, columnPaths });
  }
  if (!Number.isSafeInteger(event.rowGroup) || event.rowGroup < 0) {
    throw new Error("Invalid Parquet Row Group for Column Chunk page");
  }
  const page = Object.freeze({
    ...event.page,
    items: Object.freeze([...event.page.items]) as ColumnChunkPage["items"],
  });
  return Object.freeze({
    ...state,
    columnPaths,
    columnChunks: Object.freeze({ [event.rowGroup]: page }),
  });
}

export type ParquetPagesTransition =
  | { readonly kind: "rowGroupsLoaded" }
  | { readonly kind: "columnsLoaded" }
  | { readonly kind: "routeLoaded" | "outlineLoaded"; readonly page: ParquetPagePage };

function retainPage(page: ParquetPagePage): ParquetPagePage {
  if (
    page.status !== "available"
    || !Number.isSafeInteger(page.rowGroup) || page.rowGroup < 0
    || !Number.isSafeInteger(page.column) || page.column < 0
    || !Number.isSafeInteger(page.offset) || page.offset < 0
    || !Number.isSafeInteger(page.limit) || page.limit < 0
    || !Number.isSafeInteger(page.total) || page.total < 0
    || page.items.length > page.limit
  ) throw new Error("Invalid Parquet Page window");
  return Object.freeze({
    ...page,
    items: Object.freeze([...page.items]) as ParquetPagePage["items"],
    warnings: Object.freeze([...page.warnings]) as ParquetPagePage["warnings"],
  });
}

export function transitionParquetPages(
  state: ParquetSessionState,
  event: ParquetPagesTransition,
): ParquetSessionState {
  if (event.kind === "rowGroupsLoaded") {
    return Object.freeze({ ...state, pages: Object.freeze({}), outlinePages: Object.freeze({}) });
  }
  if (event.kind === "columnsLoaded") {
    return Object.freeze({ ...state, pages: Object.freeze({}) });
  }
  const page = retainPage(event.page);
  const key = parquetPageCollectionKey(page.rowGroup, page.column);
  if (event.kind === "routeLoaded") {
    return Object.freeze({ ...state, pages: Object.freeze({ [key]: page }) });
  }
  const entries = Object.entries(state.outlinePages).filter(([candidate]) => candidate !== key);
  const outlinePages = Object.fromEntries([...entries, [key, page] as const].slice(-OUTLINE_PAGE_WINDOW_LIMIT));
  return Object.freeze({ ...state, outlinePages: Object.freeze(outlinePages) });
}

function withinFilteredCap(
  accounts: Readonly<Record<string, QuickLookState>>,
  arriving: string,
): Readonly<Record<string, QuickLookState>> {
  const narrowed = Object.keys(accounts).filter((key) => {
    const subject = accounts[key].request.subject;
    return key !== arriving && subject.kind === "target" && subject.rowFilter !== undefined;
  });
  const held = narrowed.length + (arriving in accounts ? 0 : 1);
  const evict = held - FILTERED_ACCOUNT_CAP;
  if (evict <= 0) return accounts;
  const dropped = new Set(narrowed.slice(0, evict));
  return Object.fromEntries(Object.entries(accounts).filter(([key]) => !dropped.has(key)));
}

/** The Session owner supplies the action; the plugin enforces its Revision and request. */
export function transitionParquetQuickLook(
  state: ParquetSessionState,
  action: QuickLookAction,
  closing: boolean,
): ParquetSessionState {
  if (closing || state.sourceRevision !== action.targetRevision) return state;
  if (action.type === "quick-look/started") {
    return retainQuickLook(state, {
      ...withinFilteredCap(state.quickLook, action.key),
      [action.key]: Object.freeze({
        requestId: action.requestId,
        request: action.request,
        data: null,
        loading: true,
        error: null,
      }),
    });
  }
  const pending = state.quickLook[action.key];
  if (pending?.requestId !== action.requestId || !pending.loading) return state;
  return retainQuickLook(state, {
    ...state.quickLook,
    [action.key]: action.type === "quick-look/loaded"
      ? Object.freeze({ ...pending, data: action.account, loading: false, error: null })
      : Object.freeze({ ...pending, data: null, loading: false, error: action.error }),
  });
}

export function discardPendingParquetQuickLook(state: ParquetSessionState): ParquetSessionState {
  const retained = Object.fromEntries(
    Object.entries(state.quickLook).filter(([, value]) => !value.loading),
  );
  return Object.keys(retained).length === Object.keys(state.quickLook).length
    ? state : retainQuickLook(state, retained);
}
