import type { DeltaArenaRoot, DeltaPage, DeltaPageRequest } from "../types";

export interface DeltaRevisionState {
  root: DeltaArenaRoot | null;
  rootPending: { requestId: string } | null;
  rootError: string | null;
  routePage: { committed: DeltaPage | null; committedRequest: DeltaPageRequest | null; pending: { requestId: string; request: DeltaPageRequest } | null; error: string | null };
  outlinePages: Readonly<Record<string, DeltaPage>>;
  outlinePending: { requestId: string; request: DeltaPageRequest } | null;
  outlineError: string | null;
  retainedRaw: import("../types").DeltaRetainedRawWindow | null;
  retainedRawPending: { requestId: string; request: import("../types").DeltaRetainedRawRequest } | null;
  retainedRawError: { request: import("../types").DeltaRetainedRawRequest; message: string } | null;
}
export function createDeltaRevisionState(): DeltaRevisionState {
  return { root: null, rootPending: null, rootError: null, routePage: { committed: null, committedRequest: null, pending: null, error: null }, outlinePages: {}, outlinePending: null, outlineError: null, retainedRaw: null, retainedRawPending: null, retainedRawError: null };
}
/**
 * What makes two window requests the same window.
 *
 * `offset` belongs in the key: two positions in one section are two different
 * windows, and a key that ignored the difference let the retained page for one
 * of them answer a request for the other.
 */
export function deltaPageKey(request: DeltaPageRequest): string {
  return JSON.stringify([request.parentRef, request.cursor, request.offset ?? 0, request.limit]);
}
export function sameDeltaPageRequest(left: DeltaPageRequest, right: DeltaPageRequest): boolean { return deltaPageKey(left) === deltaPageKey(right); }
export function retainDeltaOutlinePage(current: Readonly<Record<string, DeltaPage>>, request: DeltaPageRequest, page: DeltaPage, capacity = 32): Readonly<Record<string, DeltaPage>> {
  const key = deltaPageKey(request); const entries = Object.entries(current).filter(([candidate]) => candidate !== key); entries.push([key, page]); return Object.fromEntries(entries.slice(-Math.max(1, capacity)));
}
