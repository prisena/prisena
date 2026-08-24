import type {
  PaimonAccountPage,
  PaimonAccountPageRequest,
  PaimonCurrentRevisionRoot,
} from "../types";

export interface PaimonCurrentRevisionRootRequest {
  requestId: string;
  targetRevision: string;
}

export interface PaimonCurrentRevisionPageRequest {
  requestId: string;
  targetRevision: string;
  request: PaimonAccountPageRequest;
}

export interface PaimonCurrentRevisionPageSlot {
  committed: PaimonAccountPage | null;
  pending: PaimonCurrentRevisionPageRequest | null;
  error: string | null;
}

export type PaimonRetainedTextKind = "snapshotJson" | "schemaJson";

export interface PaimonRetainedTextRequest {
  requestId: string;
  targetRevision: string;
  retainedValueReference: string;
}

export interface PaimonRetainedTextSlot {
  committed: string | null;
  pending: PaimonRetainedTextRequest | null;
  error: string | null;
}

export interface PaimonCurrentRevisionState {
  root: PaimonCurrentRevisionRoot | null;
  rootPending: PaimonCurrentRevisionRootRequest | null;
  rootError: string | null;
  routePage: PaimonCurrentRevisionPageSlot;
  outlinePages: Record<string, PaimonAccountPage>;
  outlinePending: PaimonCurrentRevisionPageRequest | null;
  outlineError: string | null;
  retainedText: Record<PaimonRetainedTextKind, PaimonRetainedTextSlot>;
}

export const PAIMON_ACCOUNT_PAGE_LIMIT = 100;
export const PAIMON_ACCOUNT_PAGE_MAX_LIMIT = 500;
const OUTLINE_ACCOUNT_PAGE_WINDOW_LIMIT = 4;

export function createPaimonCurrentRevisionState(): PaimonCurrentRevisionState {
  return {
    root: null,
    rootPending: null,
    rootError: null,
    routePage: { committed: null, pending: null, error: null },
    outlinePages: {},
    outlinePending: null,
    outlineError: null,
    retainedText: {
      snapshotJson: { committed: null, pending: null, error: null },
      schemaJson: { committed: null, pending: null, error: null },
    },
  };
}

export function paimonAccountPageKey(request: PaimonAccountPageRequest): string {
  return JSON.stringify([
    request.kind,
    request.parent,
    request.offset,
    request.limit,
  ]);
}

export function samePaimonAccountPageRequest(
  left: PaimonAccountPageRequest,
  right: PaimonAccountPageRequest,
): boolean {
  return paimonAccountPageKey(left) === paimonAccountPageKey(right);
}

export function retainPaimonOutlinePage(
  current: Record<string, PaimonAccountPage>,
  request: PaimonAccountPageRequest,
  page: PaimonAccountPage,
): Record<string, PaimonAccountPage> {
  const key = paimonAccountPageKey(request);
  const entries = Object.entries(current).filter(([candidate]) => candidate !== key);
  return Object.fromEntries([
    ...entries,
    [key, page] as const,
  ].slice(-OUTLINE_ACCOUNT_PAGE_WINDOW_LIMIT));
}
