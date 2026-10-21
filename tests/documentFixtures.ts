import { readFileSync } from "node:fs";
import {
  decodeRecordedDocumentIndex,
  recordedOperation,
  type RecordedDocumentIndex,
} from "../src/api/browserMockRecordings";
import { replayDocumentRows } from "../src/api/browserMockDocuments";
import { decodeDocumentRowsPayload } from "../src/api/tabularPayload";
import {
  decodeDocumentPage,
  decodeOpenDocument,
  decodeOutlineListing,
} from "../src/formats/frontend/documentModel";
import { mockRemoteSourceAccess } from "../src/mockData";
import type {
  DocumentOperationRef,
  DocumentOutlineListing,
  DocumentOverview,
  DocumentPage,
  DocumentRowsWindow,
  TargetKind,
} from "../src/types";

/**
 * Frontend test fixtures replayed from the recordings the real Worker wrote
 * under `test-data/mock/documents/` (`record_browser_mock_payloads`): the
 * same Open results, deferred pages, outline listings, custom block accounts
 * and rows frames the Browser Mock replays, decoded by the same decoders as
 * native results. Nothing here is hand-written evidence.
 */

const ROOT = new URL("../test-data/mock/documents/", import.meta.url);

export interface RecordedDocument {
  readonly pluginId: string;
  readonly index: RecordedDocumentIndex;
  /** The Open result exactly as the Worker returned it. */
  readonly open: unknown;
  /** The recorded reply to one projected operation, as private JSON. */
  projection(operation: DocumentOperationRef): unknown;
  /** The recorded first window of one rows read, as its framed bytes. */
  rowsFrame(operation: DocumentOperationRef): Uint8Array;
  /** The recorded Query Run's Results frame, when the plugin records one. */
  queryFrame(runtimeMetrics?: "collect" | "off"): Uint8Array;
  /** The recorded Query Run's framed-result envelope, as JSON. */
  queryEnvelope(runtimeMetrics?: "collect" | "off"): unknown;
  /** The recorded Query Run's whole Run Evidence segment. */
  queryEvidence(runtimeMetrics?: "collect" | "off"): Uint8Array;
}

function file(pluginId: string, name: string): URL {
  return new URL(`${pluginId}/${name}`, ROOT);
}

export function recordedDocument(pluginId: string): RecordedDocument {
  const index = decodeRecordedDocumentIndex(JSON.parse(readFileSync(file(pluginId, "index.json"), "utf8")));
  return {
    pluginId,
    index,
    open: JSON.parse(readFileSync(file(pluginId, index.open), "utf8")),
    projection: (operation) => JSON.parse(readFileSync(
      file(pluginId, recordedOperation(index.projections, operation).file), "utf8",
    )),
    rowsFrame: (operation) => new Uint8Array(readFileSync(
      file(pluginId, recordedOperation(index.rows, operation).file),
    )),
    queryFrame: (runtimeMetrics = "collect") => new Uint8Array(readFileSync(file(pluginId, recordedRun(runtimeMetrics).file))),
    queryEnvelope: (runtimeMetrics = "collect") => JSON.parse(readFileSync(file(pluginId, recordedRun(runtimeMetrics).envelope), "utf8")),
    queryEvidence: (runtimeMetrics = "collect") => new Uint8Array(readFileSync(file(pluginId, recordedRun(runtimeMetrics).evidence))),
  };
  function recordedRun(runtimeMetrics: "collect" | "off") {
    if (index.query === null) throw new Error(`${pluginId} records no Query`);
    return index.query[runtimeMetrics];
  }
}

export const parquetDocument = recordedDocument("parquet");
export const csvDocument = recordedDocument("csv");

/** One recorded Open, decoded as the native API decodes it, producer-less. */
export function recordedOverview(
  recorded: RecordedDocument,
  targetKind: TargetKind,
  sessionId?: string,
): DocumentOverview {
  const open = recorded.open as { overview: Record<string, unknown> };
  return decodeOpenDocument(
    sessionId === undefined ? recorded.open : { ...open, overview: { ...open.overview, sessionId } },
    { targetKind, sourceAccess: { kind: "local" } },
  );
}

/** Only the known file fixture requires facts that a generic table may omit. */
type RecordedFileOverview = DocumentOverview & Required<Pick<DocumentOverview, "fileSize" | "modifiedAt">>;
function hasRecordedFileFacts(overview: DocumentOverview): overview is RecordedFileOverview {
  return overview.fileSize !== undefined && overview.modifiedAt !== undefined;
}
function recordedFileOverview(recorded: RecordedDocument, targetKind: TargetKind, sessionId: string): RecordedFileOverview {
  const overview = recordedOverview(recorded, targetKind, sessionId);
  if (!hasRecordedFileFacts(overview)) throw new Error("The recorded file fixture must state its file facts");
  return overview;
}
/** The recorded Parquet Session every Workbench test seeds: `prisena-demo.parquet`. */
export const mockOverview = recordedFileOverview(parquetDocument, "parquetFile", "session_local_01");

/** The same recorded Session reached through a mounted object-store Root. */
export const mockRemoteOverview: DocumentOverview = Object.freeze({
  ...recordedOverview(parquetDocument, "parquetFile", "session_remote_01"),
  sourceAccess: mockRemoteSourceAccess,
});

/** The operation a recorded Parquet page is projected by. */
export function operation(functionId: string, request: Record<string, unknown> = {}): DocumentOperationRef {
  return Object.freeze({ functionId, request: Object.freeze(request) });
}

/** One recorded page projection, decoded against its document. */
export function recordedPage(
  recorded: RecordedDocument,
  load: DocumentOperationRef,
  pageId: string,
  overview: DocumentOverview = mockOverview,
): DocumentPage {
  return decodeDocumentPage(recorded.projection(load), pageId, overview.document);
}

/** One recorded outline listing, decoded. */
export function recordedListing(recorded: RecordedDocument, more: DocumentOperationRef): DocumentOutlineListing {
  return decodeOutlineListing(recorded.projection(more));
}

/** One rows window replayed from the recorded window of the same read. */
export function recordedRows(
  recorded: RecordedDocument,
  read: DocumentOperationRef,
  offset = 0,
  limit = 50,
): DocumentRowsWindow {
  const recordedRead = recordedOperation(recorded.index.rows, read);
  const window = decodeDocumentRowsPayload(
    recorded.rowsFrame(read), { offset: recordedRead.offset, limit: recordedRead.limit }, "native",
  );
  return replayDocumentRows(window, offset, limit);
}

/** The Parquet pages the tests walk, by the operations the Worker names them with. */
export const PARQUET_PAGES = Object.freeze({
  schema: operation("parquet.schema"),
  rowGroups: operation("parquet.row-groups", { limit: 100, offset: 0 }),
  rowGroup0: operation("parquet.column-chunks", { limit: 100, offset: 0, rowGroup: 0 }),
  columnChunk00: operation("parquet.pages", { column: 0, limit: 100, offset: 0, rowGroup: 0 }),
  page001: operation("parquet.pages", { column: 0, page: 1, rowGroup: 0 }),
  /** Page #1's detail read (ADR-0160), which returns `page:0:0:1` completed. */
  page001Detail: operation("parquet.page-introspect", { column: 0, page: 1, rowGroup: 0 }),
  schemaField: operation("parquet.schema", { fieldPath: "vendor_id" }),
  schemaOutline: operation("parquet.schema", { outline: { limit: 100, offset: 0 } }),
  rowGroupsOutline: operation("parquet.row-groups", { limit: 100, offset: 0, outline: true }),
  filePreview: operation("parquet.preview", { scope: { kind: "file" } }),
  rowGroupPreview: operation("parquet.preview", { scope: { kind: "rowGroup", rowGroup: 0 } }),
});
