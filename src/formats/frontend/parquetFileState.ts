import type { InspectionPageDetailState, InspectionPreviewState } from "../../types";

const MAX_TAB_KEYS = 4_096;
const MAX_KEY_CHARS = 1_024;
const MAX_FILTER_CHARS = 4_096;

/** Private payload retained by the owner Workbench's File-Tab slot. */
export interface ParquetFileState {
  readonly pageDetail: InspectionPageDetailState | null;
  readonly preview: InspectionPreviewState | null;
  readonly quickLookUi: Readonly<{
    expanded: readonly string[];
    hoverKey: string | null;
    rowFilter: Readonly<Record<string, string>>;
  }>;
}

export type ParquetQuickLookUiAction =
  | { readonly type: "quick-look/expand"; readonly key: string }
  | { readonly type: "quick-look/hover"; readonly key: string | null }
  | { readonly type: "quick-look/row-filter"; readonly key: string; readonly text: string };

export function createParquetFileState(): ParquetFileState {
  return { pageDetail: null, preview: null,
    quickLookUi: Object.freeze({
      expanded: Object.freeze([]), hoverKey: null, rowFilter: Object.freeze({}),
    }) };
}

export function readParquetFileState(value: unknown): ParquetFileState {
  if (
    typeof value !== "object"
    || value === null
    || Object.keys(value).length !== 3
    || !("pageDetail" in value)
    || !("preview" in value)
    || !("quickLookUi" in value)
  ) throw new Error("Invalid retained Parquet File state");
  const detail = value.pageDetail;
  if (detail !== null) {
    if (
      typeof detail !== "object"
      || detail === null
      || !("requestId" in detail) || typeof detail.requestId !== "string"
      || !("subjectKey" in detail) || typeof detail.subjectKey !== "string"
      || !("rowGroup" in detail) || typeof detail.rowGroup !== "number"
      || !Number.isSafeInteger(detail.rowGroup) || detail.rowGroup < 0
      || !("column" in detail) || typeof detail.column !== "number"
      || !Number.isSafeInteger(detail.column) || detail.column < 0
      || !("page" in detail) || typeof detail.page !== "number"
      || !Number.isSafeInteger(detail.page) || detail.page < 0
      || !("loading" in detail) || typeof detail.loading !== "boolean"
      || !("error" in detail) || (detail.error !== null && typeof detail.error !== "string")
      || !("data" in detail) || (detail.data !== null && typeof detail.data !== "object")
    ) throw new Error("Invalid retained Parquet Page Detail");
  }
  const preview = value.preview;
  if (preview !== null) {
    if (
      typeof preview !== "object"
      || !("requestId" in preview) || typeof preview.requestId !== "string"
      || !("scopeKey" in preview) || typeof preview.scopeKey !== "string"
      || !("offset" in preview) || typeof preview.offset !== "number"
      || !Number.isSafeInteger(preview.offset) || preview.offset < 0
      || !("limit" in preview) || typeof preview.limit !== "number"
      || !Number.isSafeInteger(preview.limit) || preview.limit < 1
      || !("loading" in preview) || typeof preview.loading !== "boolean"
      || !("error" in preview) || (preview.error !== null && typeof preview.error !== "string")
      || !("data" in preview) || (preview.data !== null && typeof preview.data !== "object")
    ) throw new Error("Invalid retained Parquet Preview");
  }
  const ui = value.quickLookUi;
  if (
    typeof ui !== "object" || ui === null || Array.isArray(ui)
    || Object.keys(ui).length !== 3
    || !("expanded" in ui) || !Array.isArray(ui.expanded)
    || ui.expanded.length > MAX_TAB_KEYS
    || ui.expanded.some((key) => typeof key !== "string" || key.length > MAX_KEY_CHARS)
    || !("hoverKey" in ui) || (ui.hoverKey !== null
      && (typeof ui.hoverKey !== "string" || ui.hoverKey.length > MAX_KEY_CHARS))
    || !("rowFilter" in ui) || typeof ui.rowFilter !== "object"
    || ui.rowFilter === null || Array.isArray(ui.rowFilter)
    || Object.keys(ui.rowFilter).length > MAX_TAB_KEYS
    || Object.keys(ui.rowFilter).some((key) => key.length > MAX_KEY_CHARS)
    || Object.values(ui.rowFilter).some((text) => typeof text !== "string"
      || text.length > MAX_FILTER_CHARS)
  ) throw new Error("Invalid retained Parquet Tab interaction state");
  return value as ParquetFileState;
}

export function transitionParquetQuickLookUi(
  state: ParquetFileState,
  action: ParquetQuickLookUiAction,
): ParquetFileState {
  const ui = state.quickLookUi;
  if (action.type === "quick-look/expand") {
    if (action.key.length > MAX_KEY_CHARS
      || ui.expanded.includes(action.key)
      || ui.expanded.length >= MAX_TAB_KEYS) return state;
    return { ...state, quickLookUi: {
      ...ui, expanded: [...ui.expanded, action.key],
    } };
  }
  if (action.type === "quick-look/hover") {
    if (action.key !== null && action.key.length > MAX_KEY_CHARS) return state;
    return ui.hoverKey === action.key ? state : {
      ...state, quickLookUi: { ...ui, hoverKey: action.key },
    };
  }
  if (action.key.length > MAX_KEY_CHARS || action.text.length > MAX_FILTER_CHARS) return state;
  const held = ui.rowFilter[action.key];
  if (action.text.trim() === "") {
    if (held === undefined) return state;
    const { [action.key]: _removed, ...rowFilter } = ui.rowFilter;
    return { ...state, quickLookUi: { ...ui, rowFilter } };
  }
  if (held === action.text) return state;
  if (held === undefined && Object.keys(ui.rowFilter).length >= MAX_TAB_KEYS) return state;
  return { ...state, quickLookUi: {
    ...ui, rowFilter: { ...ui.rowFilter, [action.key]: action.text },
  } };
}

export function withParquetPageDetail(
  state: ParquetFileState,
  pageDetail: InspectionPageDetailState | null,
): ParquetFileState {
  return state.pageDetail === pageDetail ? state : { ...state, pageDetail };
}

export function withParquetPreview(
  state: ParquetFileState,
  preview: InspectionPreviewState | null,
): ParquetFileState {
  return state.preview === preview ? state : { ...state, preview };
}
