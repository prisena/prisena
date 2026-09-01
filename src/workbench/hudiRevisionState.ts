import type {
  HudiAccountPage, HudiArenaRoot, HudiPageRequest, HudiRawRequest,
  HudiRawWindow,} from "../types";

interface PendingPage {
  requestId: string;
  request: HudiPageRequest;
}

export interface HudiRevisionState {
  root: HudiArenaRoot|null;
  rootPending: {requestId: string}|null;
  rootError: string|null;
  routePage: {
    committed: HudiAccountPage|null; committedRequest : HudiPageRequest | null;
    pending : PendingPage | null;
    error : string | null;
  };
  outlinePages: Readonly<Record<string, HudiAccountPage>>;
  outlinePending: PendingPage|null;
  outlineError: string|null;
  raw: HudiRawWindow|null;
  rawPending: {requestId: string; request : HudiRawRequest}|null;
  rawError: {request: HudiRawRequest; message: string}|null;
}

export function createHudiRevisionState(): HudiRevisionState {
  return {
    root : null,
    rootPending : null,
    rootError : null,
    routePage : {
      committed : null,
      committedRequest : null,
      pending : null,
      error : null,
    },
    outlinePages : {},
    outlinePending : null,
    outlineError : null,
    raw : null,
    rawPending : null,
    rawError : null,
  };
}

export function hudiPageKey(request: HudiPageRequest): string {
  return JSON.stringify([
    request.kind,
    request.parentRef,
    request.offset,
    request.limit,
  ]);
}

export function sameHudiPageRequest(
    left: HudiPageRequest,
    right: HudiPageRequest,
    ): boolean {
  return hudiPageKey(left) === hudiPageKey(right);
}

export function retainHudiOutlinePage(
    current: Readonly<Record<string, HudiAccountPage>>,
    request: HudiPageRequest,
    page: HudiAccountPage,
    capacity = 32,
    ): Readonly<Record<string, HudiAccountPage>> {
  const key = hudiPageKey(request);
  const entries =
      Object.entries(current).filter(([ candidate ]) => candidate !== key);
  entries.push([ key, page ]);
  return Object.fromEntries(entries.slice(-Math.max(1, capacity)));
}
