import { SELECTED_PLUGIN_MANIFESTS } from "../buildSelection";
import { browserMockDefaultPlugin } from "../formats/frontend/browserMock";
import { formatIdOfTargetKind, type PluginManifest } from "../formats/frontend/catalog";
import { decodeOpenDocument } from "../formats/frontend/documentModel";
import type {
  DocumentBytesWindow,
  DocumentOperationRef,
  DocumentOverview,
  DocumentRowsWindow,
  QueryRun,
  TargetKind,
} from "../types";
import {
  fetchRecordedFixture,
  recordedDocumentIndex,
  recordedOperation,
  type RecordedQuery,
} from "./browserMockRecordings";
import { runTargetBindingForOverview } from "./runTargetBinding";
import {
  decodeDocumentRowsPayload,
  decodeQueryRunPayload,
  queryRunFromPayload,
  type QueryRunHeader,
  type TabularResult,
} from "./tabularPayload";

/**
 * The Browser Mock replays recorded Inspection Documents
 * (`browserMockRecordings.ts`): a target's Open is its producer's recorded
 * Open, and every page, listing, custom block account, rows window and Query
 * Run the Session asks for is the recorded reply to the same operation. An
 * operation the recording does not hold is refused, saying so.
 */

/** The mock producer of one target: its format's Browser Mock default plugin. */
function producerOf(targetKind: TargetKind): PluginManifest {
  const formatId = formatIdOfTargetKind(targetKind);
  const producer = formatId === undefined ? undefined : browserMockDefaultPlugin(formatId);
  if (!producer) throw new Error(`The Browser Mock has no ${targetKind} source to open`);
  return producer;
}

/** The plugin that published one mock Session. */
function pluginOf(overview: DocumentOverview): PluginManifest {
  const provider = overview.worker?.workerGroupId;
  const producer = provider === undefined
    ? undefined : SELECTED_PLUGIN_MANIFESTS.find((manifest) => manifest.providerId === provider);
  return producer ?? producerOf(overview.targetKind);
}

/** The recorded Open of one target's producer, decoded as native results are. */
export async function browserMockDocumentOverview(targetKind: TargetKind): Promise<DocumentOverview> {
  const producer = producerOf(targetKind);
  const index = await recordedDocumentIndex(producer.id);
  const open = await (await fetchRecordedFixture(producer.id, index.open)).json();
  return decodeOpenDocument(open, { targetKind, sourceAccess: { kind: "local" } });
}

/**
 * One recorded operation of the Session's document, as private JSON. Like
 * the native API, a live read answers only a caller that admits one.
 */
export async function browserMockDocumentOperation(
  overview: DocumentOverview,
  wanted: DocumentOperationRef,
  admits: "retainedProjection" | "page",
): Promise<unknown> {
  const producer = pluginOf(overview);
  const index = await recordedDocumentIndex(producer.id);
  if (index.classes[wanted.functionId] === "liveRead" && admits !== "page") {
    throw new Error(`${wanted.functionId} reads the source; only an explicit page read may call it`);
  }
  const recorded = recordedOperation(index.projections, wanted);
  return (await fetchRecordedFixture(producer.id, recorded.file)).json();
}

/**
 * One `rows` window replayed from the recorded window of the same block:
 * the rows it holds past `offset`, and none beyond it. A window that reaches
 * rows the recording does not hold says so rather than looking complete.
 */
export function replayDocumentRows(
  recorded: DocumentRowsWindow,
  offset: number,
  limit: number,
): DocumentRowsWindow {
  const start = Math.max(0, offset - recorded.offset);
  const end = Math.min(recorded.table.numRows, start + limit);
  const clamped = recorded.total === null ? offset : Math.min(offset, recorded.total);
  const recordedEnd = recorded.offset + recorded.table.numRows;
  const wantedEnd = recorded.total === null ? offset + limit : Math.min(offset + limit, recorded.total);
  const unrecorded = offset < recorded.offset || wantedEnd > recordedEnd;
  const from = Math.min(start, recorded.table.numRows);
  const to = Math.max(from, end);
  return Object.freeze({
    ...recorded,
    offset: clamped,
    limit,
    table: recorded.table.slice(from, to),
    annotations: Object.freeze(recorded.annotations.map((annotation) => Object.freeze({
      ...annotation, values: Object.freeze(annotation.values.slice(from, to)),
    }))),
    warnings: unrecorded
      ? Object.freeze([
          ...recorded.warnings,
          `Browser Mock replays only the ${recorded.table.numRows} rows the real Worker returned for its recorded window.`,
        ])
      : recorded.warnings,
  });
}

/**
 * A byte view's further window (ADR-0178). The recordings hold each view's
 * first window inside the detail page that names it, and no other window of
 * any view, so the Browser Mock reads nothing more and says why rather than
 * inventing bytes.
 */
export async function browserMockDocumentBytes(
  overview: DocumentOverview,
  wanted: DocumentOperationRef,
  window: number,
  length: number,
): Promise<DocumentBytesWindow> {
  pluginOf(overview);
  throw new Error(
    `The Browser Mock recorded no window ${window} of this ${length}-byte view (${wanted.functionId}); it holds only the first window each page states`,
  );
}

export async function browserMockDocumentRows(
  overview: DocumentOverview,
  wanted: DocumentOperationRef,
  offset: number,
  limit: number,
): Promise<DocumentRowsWindow> {
  const producer = pluginOf(overview);
  const recorded = recordedOperation((await recordedDocumentIndex(producer.id)).rows, wanted);
  const bytes = new Uint8Array(await (await fetchRecordedFixture(producer.id, recorded.file)).arrayBuffer());
  const window = decodeDocumentRowsPayload(bytes, { offset: recorded.offset, limit: recorded.limit }, "browserMock");
  return replayDocumentRows(window, offset, limit);
}

const queries = new Map<string, Promise<TabularResult<QueryRunHeader>>>();

function recordedQueryResult(pluginId: string, recorded: RecordedQuery): Promise<TabularResult<QueryRunHeader>> {
  let result = queries.get(pluginId);
  if (!result) {
    result = fetchRecordedFixture(pluginId, recorded.file)
      .then(async (response) => decodeQueryRunPayload(new Uint8Array(await response.arrayBuffer()), null, "browserMock"));
    result.catch(() => queries.delete(pluginId));
    queries.set(pluginId, result);
  }
  return result;
}

/** The statement the recorder ran for one target's producer, when it recorded one. */
export async function browserMockRecordedQuery(targetKind: TargetKind): Promise<RecordedQuery | null> {
  return (await recordedDocumentIndex(producerOf(targetKind).id)).query;
}

/**
 * The Query Run the recorder ran for the Session's producer, replayed as that
 * producer would publish it: evidence and rows from the recording, the
 * envelope (identity, statement, duration, target and producer) from this
 * mock Run. A producer without a recorded Query refuses, as the real Worker
 * would refuse a Function it does not compile.
 */
export async function browserMockDocumentQueryRun(
  overview: DocumentOverview,
  envelope: { readonly runId: string; readonly sql: string; readonly durationMs: number },
): Promise<QueryRun> {
  const producer = pluginOf(overview);
  const index = await recordedDocumentIndex(producer.id);
  if (index.query === null) throw new Error(`Browser Mock document fixture ${producer.id} has no recorded Query`);
  const result = await recordedQueryResult(producer.id, index.query);
  return queryRunFromPayload(result, {
    runId: envelope.runId,
    durationMs: envelope.durationMs,
    sql: envelope.sql,
    targetBinding: runTargetBindingForOverview(overview),
    providerId: overview.worker?.workerGroupId ?? null,
  });
}
