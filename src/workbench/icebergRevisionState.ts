import type {
  IcebergPage,
  IcebergPageRequest,
  IcebergRetainedValueWindow,
  IcebergRevisionRoot,
} from "../types";

export interface IcebergRootRequest {
  requestId: string;
}

export interface IcebergPageRequestState {
  requestId: string;
  request: IcebergPageRequest;
}

export interface IcebergRawValueRequestState {
  requestId: string;
  valueRef: string;
  offset: number;
  length: number;
}

export interface IcebergRevisionState {
  root: IcebergRevisionRoot | null;
  rootPending: IcebergRootRequest | null;
  rootError: string | null;
  routePage: {
    committed: IcebergPage | null;
    pending: IcebergPageRequestState | null;
    error: string | null;
  };
  outlinePages: Readonly<Record<string, IcebergPage>>;
  outlinePending: IcebergPageRequestState | null;
  outlineError: string | null;
  activeRawValueRef: string | null;
  rawValueWindows: Readonly<Record<string, IcebergRetainedValueWindow>>;
  rawValuePending: IcebergRawValueRequestState | null;
  rawValueError: string | null;
}

export function createIcebergRevisionState(): IcebergRevisionState {
  return {
    root: null,
    rootPending: null,
    rootError: null,
    routePage: { committed: null, pending: null, error: null },
    outlinePages: {},
    outlinePending: null,
    outlineError: null,
    activeRawValueRef: null,
    rawValueWindows: {},
    rawValuePending: null,
    rawValueError: null,
  };
}

export function icebergPageKey(request: IcebergPageRequest): string {
  return JSON.stringify([
    request.kind,
    request.parentRef,
    request.offset,
    request.limit,
  ]);
}

export function sameIcebergPageRequest(
  left: IcebergPageRequest,
  right: IcebergPageRequest,
): boolean {
  return icebergPageKey(left) === icebergPageKey(right);
}

/** Keep a bounded number of independently disclosed Outline windows. */
export function retainIcebergOutlinePage(
  current: Readonly<Record<string, IcebergPage>>,
  request: IcebergPageRequest,
  page: IcebergPage,
  capacity = 32,
): Readonly<Record<string, IcebergPage>> {
  const key = icebergPageKey(request);
  const entries = Object.entries(current).filter(([candidate]) => candidate !== key);
  entries.push([key, page]);
  return Object.fromEntries(entries.slice(-Math.max(1, capacity)));
}

export function retainIcebergRawValue(
  current: Readonly<Record<string, IcebergRetainedValueWindow>>,
  window: IcebergRetainedValueWindow,
  capacity = 8,
): Readonly<Record<string, IcebergRetainedValueWindow>> {
  const entries = Object.entries(current).filter(([reference]) => reference !== window.valueRef);
  entries.push([window.valueRef, window]);
  return Object.fromEntries(entries.slice(-Math.max(1, capacity)));
}
