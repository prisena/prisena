import type {
  FileOverview,
  QuickLookAccount,
  QuickLookRequest,
  QuickLookState,
  RowGroup,
} from "../../types";

const FILTERED_ACCOUNT_CAP = 8;
const validatedStates = new WeakSet<object>();

export interface ParquetSessionState {
  readonly sourceRevision: string;
  readonly quickLook: Readonly<Record<string, QuickLookState>>;
  readonly rowGroupWindow: ParquetRowGroupWindow;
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
    Object.keys(value).length !== 3
    || !("sourceRevision" in value) || typeof value.sourceRevision !== "string"
    || !("quickLook" in value) || typeof value.quickLook !== "object"
    || value.quickLook === null || Array.isArray(value.quickLook)
    || !("rowGroupWindow" in value) || typeof value.rowGroupWindow !== "object"
    || value.rowGroupWindow === null || Array.isArray(value.rowGroupWindow)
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
