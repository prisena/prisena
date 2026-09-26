import type {
  FileTabRoute,
  InspectionDataPreview,
  InspectionPreviewScope,
  InspectionPreviewState,
  PaimonPreviewScopeDisplay,
} from "../../types";
import {
  inspectionPreviewScopeKeyForRoute,
  recordInspectionPreviewOffset,
} from "../../workbench/previewScope";

type PreviewRequest = {
  readonly requestId: string;
  readonly scope: InspectionPreviewScope;
  readonly scopeKey: string;
  readonly offset: number;
  readonly limit: number;
};

export type AuditorPreviewAction =
  | (PreviewRequest & {
      readonly type: "preview/started";
      readonly scopeDisplay?: PaimonPreviewScopeDisplay;
    })
  | (PreviewRequest & {
      readonly type: "preview/loaded";
      readonly data: InspectionDataPreview;
    })
  | (PreviewRequest & {
      readonly type: "preview/failed";
      readonly error: string;
    })
  | { readonly type: "preview/dismissed" };

/** Undefined means no accepted transition; null is an explicit dismissal. */
export function reduceAuditorPreview(
  current: InspectionPreviewState | null,
  route: FileTabRoute,
  action: AuditorPreviewAction,
  busy: boolean,
): InspectionPreviewState | null | undefined {
  if (action.type === "preview/dismissed") return current === null ? undefined : null;
  if (action.type === "preview/started") {
    if (
      busy
      || inspectionPreviewScopeKeyForRoute(route) !== action.scopeKey
      || (current?.loading === true
        && current.scopeKey === action.scopeKey
        && current.offset === action.offset
        && current.limit === action.limit)
    ) return undefined;
    return {
      requestId: action.requestId,
      scope: action.scope,
      scopeKey: action.scopeKey,
      scopeDisplay: action.scopeDisplay,
      navigationOffsets: current?.scopeKey === action.scopeKey
        ? current.navigationOffsets ?? [] : [],
      offset: action.offset,
      limit: action.limit,
      data: null,
      loading: true,
      error: null,
    };
  }
  if (
    current?.requestId !== action.requestId
    || current.scopeKey !== action.scopeKey
    || current.offset !== action.offset
    || current.limit !== action.limit
  ) return undefined;
  if (action.type === "preview/failed") {
    return {
      requestId: action.requestId,
      scope: action.scope,
      scopeKey: action.scopeKey,
      offset: action.offset,
      limit: action.limit,
      data: null,
      loading: false,
      error: action.error,
      scopeDisplay: current.scopeDisplay,
      navigationOffsets: current.navigationOffsets ?? [],
    };
  }
  return {
    requestId: action.requestId,
    scope: action.scope,
    scopeKey: action.scopeKey,
    offset: action.offset,
    limit: action.limit,
    data: action.data,
    loading: false,
    error: null,
    scopeDisplay: current.scopeDisplay,
    navigationOffsets: action.data.kind === "rows"
      ? recordInspectionPreviewOffset(current.navigationOffsets ?? [], action.data.offset)
      : current.navigationOffsets ?? [],
  };
}
