import type { FileTabRoute, InspectionPageDetailState } from "../../types";
import {
  addressedParquetPage,
  addressedParquetSubjectKey,
} from "../../workbench/inspectionRoute";
import type { ParquetEvidenceAction } from "./parquetEvidenceContract";

type DetailAction = Extract<ParquetEvidenceAction, {
  type: "page-detail/started" | "page-detail/loaded" | "page-detail/failed";
}> | { readonly type: "page-detail/dismissed"; readonly sessionId: string; readonly tabId: string };

function matchesRoute(route: FileTabRoute, action: DetailAction): boolean {
  if (action.type === "page-detail/dismissed") return true;
  const page = addressedParquetPage(route);
  return addressedParquetSubjectKey(route) === action.subjectKey
    && page?.page === "page"
    && page.rowGroup === action.rowGroup
    && page.column === action.column
    && page.parquetPage === action.page;
}

function matchesRequest(
  current: InspectionPageDetailState | null,
  action: DetailAction,
): boolean {
  if (action.type === "page-detail/dismissed") return false;
  return current?.requestId === action.requestId
    && current.subjectKey === action.subjectKey
    && current.rowGroup === action.rowGroup
    && current.column === action.column
    && current.page === action.page;
}

/** The File Tab owns the slot; the plugin owns its request and route transition. */
export function reduceParquetPageDetail(
  current: InspectionPageDetailState | null,
  route: FileTabRoute,
  action: DetailAction,
  sessionClosing: boolean,
): InspectionPageDetailState | null {
  if (action.type === "page-detail/dismissed") return null;
  if (!matchesRoute(route, action)) return current;
  if (action.type === "page-detail/started") {
    if (sessionClosing || (
      current?.loading === true
      && current.subjectKey === action.subjectKey
      && current.rowGroup === action.rowGroup
      && current.column === action.column
      && current.page === action.page
    )) return current;
    return {
      requestId: action.requestId,
      subjectKey: action.subjectKey,
      rowGroup: action.rowGroup,
      column: action.column,
      page: action.page,
      data: null,
      loading: true,
      error: null,
    };
  }
  if (!matchesRequest(current, action)) return current;
  if (action.type === "page-detail/failed") {
    return { ...current!, data: null, loading: false, error: action.error };
  }
  if (
    action.data.rowGroup !== action.rowGroup
    || action.data.column !== action.column
    || action.data.page !== action.page
  ) return current;
  return { ...current!, data: action.data, loading: false, error: null };
}
