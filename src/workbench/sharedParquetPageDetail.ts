import type { FileTabRoute, InspectionPageDetailState } from "../types";
import {
  addressedParquetPage,
  addressedParquetSubjectKey,
} from "./inspectionRoute";
import type { InspectorWorkspaceAction } from "./workspaceActions";

type DetailAction = Extract<InspectorWorkspaceAction, {
  type: "page-detail/started" | "page-detail/loaded" | "page-detail/failed";
}> | Extract<InspectorWorkspaceAction, { type: "page-detail/dismissed" }>;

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

/**
 * Page Detail of a File Tab whose File slot declares no Page Detail
 * transition: a producer-less Tab (a Browser Mock Session before its mock
 * Worker has an epoch, or a test seed), or a plugin that keeps no Page Detail
 * of its own. A plugin that declares the transition owns it instead.
 *
 * Kept only for those producer-less Sessions, which have no compiled plugin to
 * own their File state; the page addresses it reduces are the Parquet page
 * structure every current plugin presents (ADR-0155 P5 replaces them). It
 * never dispatches on a target kind.
 */
export function reduceSharedParquetPageDetail(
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
