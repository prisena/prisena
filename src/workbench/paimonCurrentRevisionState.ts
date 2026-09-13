import { evidenceWindowRows } from "../evidenceWindow";
import type {
  PaimonAccountPage,
  PaimonAccountPageFailure,
  PaimonAccountPageRequest,
  PaimonCurrentRevisionRoot,
  PaimonRetainedValueWindow,
  PaimonTypedPartitionValue,
} from "../types";

export function formatPaimonPartitionValues(
  values: readonly PaimonTypedPartitionValue[],
): string {
  return values
    .map((field) => `${field.fieldName}=${field.isNull ? "NULL" : field.value}`)
    .join(" / ");
}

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
  error: PaimonAccountPageFailure | null;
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
  activeRawValueReference: string | null;
  rawValueWindows: Record<string, PaimonRetainedValueWindow>;
  rawValuePending: PaimonRetainedTextRequest | null;
  rawValueError: string | null;
}

/**
 * The window a Paimon Account page asks for.
 *
 * A function rather than a constant so a committed Evidence window length is
 * read when the request is built, not once when this module loads.
 */
export function paimonAccountPageLimit(): number {
  return evidenceWindowRows();
}
export const PAIMON_ACCOUNT_PAGE_MAX_LIMIT = 500;
export const OUTLINE_ACCOUNT_PAGE_WINDOW_LIMIT = 32;
const RAW_VALUE_WINDOW_CACHE_LIMIT = 8;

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
    activeRawValueReference: null,
    rawValueWindows: {},
    rawValuePending: null,
    rawValueError: null,
  };
}

export function retainPaimonRawValueWindow(
  current: Record<string, PaimonRetainedValueWindow>,
  window: PaimonRetainedValueWindow,
): Record<string, PaimonRetainedValueWindow> {
  const entries = Object.entries(current).filter(([reference]) => reference !== window.reference);
  return Object.fromEntries([
    ...entries,
    [window.reference, window] as const,
  ].slice(-RAW_VALUE_WINDOW_CACHE_LIMIT));
}

/**
 * The ribbon head key a Manifest list is published under.
 *
 * The grammar is the native projection's own (`prisena-paimon`'s
 * `quick_look::ribbon`), so it is minted in exactly one place on this side:
 * a comparison spelled out at each site would keep passing after a native
 * rename, and a lineage member whose head key no longer matches silently
 * stops being navigable rather than failing.
 */
export function paimonManifestListHeadKey(manifestList: string): string {
  return `manifestList:${manifestList}`;
}

/** The ribbon head key an Index manifest is published under. */
export function paimonIndexManifestHeadKey(indexManifestFileName: string): string {
  return `indexManifest:${indexManifestFileName}`;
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

/** Whether two windows read the same format-native retained collection. */
export function samePaimonAccountPageCollection(
  left: PaimonAccountPageRequest,
  right: PaimonAccountPageRequest,
): boolean {
  return left.kind === right.kind
    && JSON.stringify(left.parent) === JSON.stringify(right.parent);
}

/** Project a failed read only on the Route for its retained collection. */
export function paimonAccountPageFailureForCollection(
  failure: PaimonAccountPageFailure | null,
  request: PaimonAccountPageRequest | null,
): string | null {
  return paimonAccountPageReadForCollection(failure, request)?.message ?? null;
}

/** Keep a pending or failed window only on the Route for its collection. */
export function paimonAccountPageReadForCollection<
  Read extends { request: PaimonAccountPageRequest },
>(
  read: Read | null,
  request: PaimonAccountPageRequest | null,
): Read | null {
  return request !== null
    && read !== null
    && samePaimonAccountPageCollection(read.request, request)
    ? read
    : null;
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
