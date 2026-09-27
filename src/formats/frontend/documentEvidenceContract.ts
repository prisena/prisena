import type { DocumentPage, DocumentRowsWindow } from "../../types";

/**
 * The event grammar of the generic Inspection Document path (ADR-0155 P5).
 *
 * A deferred page is Session evidence: its `metadata/document-page-*` events
 * reach the producer's Session slot through the same structural transition
 * every plugin uses. A `rows` window is File-Tab evidence, like a Preview:
 * its `file-evidence/document-rows-*` events reach the producer's File slot.
 * The Host checks the Session, its producer and, for a window, the Tab
 * before any event is dispatched.
 */
type PageRequest = {
  readonly pageId: string;
  readonly requestId: string;
};

type RowsRequest = {
  readonly tabId: string;
  /** `<pageId>/<blockIndex>`. */
  readonly key: string;
  readonly requestId: string;
  readonly offset: number;
  readonly limit: number;
};

type DocumentEvidencePayloads = {
  "metadata/document-page-started": PageRequest;
  "metadata/document-page-loaded": PageRequest & { readonly page: DocumentPage };
  "metadata/document-page-failed": PageRequest & { readonly error: string };
  "file-evidence/document-rows-started": RowsRequest;
  "file-evidence/document-rows-loaded": RowsRequest & { readonly data: DocumentRowsWindow };
  "file-evidence/document-rows-failed": RowsRequest & { readonly error: string };
};

export type DocumentEvidenceAction = {
  [Type in keyof DocumentEvidencePayloads]: Readonly<{
    type: Type;
    sessionId: string;
  } & DocumentEvidencePayloads[Type]>;
}[keyof DocumentEvidencePayloads];

export type DocumentPageAction = Extract<DocumentEvidenceAction, { type: `metadata/${string}` }>;
export type DocumentRowsAction = Extract<DocumentEvidenceAction, { type: `file-evidence/${string}` }>;

const DOCUMENT_EVIDENCE_TYPES: ReadonlySet<string> = new Set<keyof DocumentEvidencePayloads>([
  "metadata/document-page-started",
  "metadata/document-page-loaded",
  "metadata/document-page-failed",
  "file-evidence/document-rows-started",
  "file-evidence/document-rows-loaded",
  "file-evidence/document-rows-failed",
]);

export function isDocumentEvidenceAction(value: { readonly type: string }): value is DocumentEvidenceAction {
  return DOCUMENT_EVIDENCE_TYPES.has(value.type);
}

/** The block a `rows` window belongs to, as its File-Tab key. */
export function documentRowsKey(pageId: string, blockIndex: number): string {
  return `${pageId}/${blockIndex}`;
}
