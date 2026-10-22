import { SELECTED_PLUGIN_MANIFESTS } from "../buildSelection";
import { browserMockDefaultPlugin } from "../formats/frontend/browserMock";
import { formatIdOfTargetKind, type PluginManifest } from "../formats/frontend/catalog";
import { decodeDocumentBytesWindow, decodeOpenDocument } from "../formats/frontend/documentModel";
import type {
  DocumentBytesWindow,
  DocumentOperationRef,
  DocumentOverview,
  DocumentRowsWindow,
  QueryCaptureProfileV1,
  QueryRun,
  RunEvidence,
  TargetKind,
} from "../types";
import type {
  FormatJobEvent,
  FormatJobResultEnvelope,
  QueryRunEnvelopeV1,
  RecordedFailedQueryRun,
  RecordedQueryRun,
} from "../generated/wire/types";
import { validateFormatJobEvent, validateFormatJobResultEnvelope } from "../generated/wire/validators";
import {
  fetchRecordedFixture,
  recordedDocumentIndex,
  recordedOperation,
  type RecordedQuery,
} from "./browserMockRecordings";
import { formatJobFailureOf } from "./formatOperation";
import { QueryFailedWithEvidence } from "./queryOperation";
import { RUN_EVIDENCE_CHUNK_BYTES, RunEvidenceReader, type RunEvidenceExpectation } from "./runEvidence";
import { freezeWire, validateWire } from "./wire";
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
 * operation the recording does not hold is refused, saying so. A Query Run
 * is replayed as native claims one: its recorded Results frame, envelope
 * and Run Evidence segment, the segment fed to the production reader in
 * 1 MiB chunks. A statement the recorder ran a Run of its own for replays
 * that Run — one that failed part way, leaving its partial evidence, and one
 * whose metrics exceeded its budget — and every other statement the recorded
 * statement's Run. Nothing here fabricates evidence: a mock cancel, and any
 * other failure, leaves none, as the recording holds none.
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
 * Replay a byte window the Worker actually returned. A retained page may
 * defer its first window to its declared read; those replies are recorded beside
 * projections using the exact framed request. An unrecorded window fails.
 */
export async function browserMockDocumentBytes(
  overview: DocumentOverview,
  wanted: DocumentOperationRef,
  window: number,
  length: number,
): Promise<DocumentBytesWindow> {
  const result = await browserMockDocumentOperation(
    overview,
    { functionId: wanted.functionId, request: { request: wanted.request, window } },
    "page",
  );
  return decodeDocumentBytesWindow(result, { window, length });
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

/** One recorded Run, decoded once per realm: its Results, envelope and Run Evidence. */
interface RecordedRun {
  readonly result: TabularResult<QueryRunHeader>;
  readonly envelope: QueryRunEnvelopeV1;
  readonly evidence: RunEvidence;
}

/** One recorded Run that failed part way, decoded once per realm: its terminal event and the evidence it left. */
interface RecordedFailedRun {
  readonly event: Extract<FormatJobEvent, { kind: "failed" }>;
  readonly evidence: RunEvidence;
}

const queries = new Map<string, Promise<RecordedRun>>();
const failedQueries = new Map<string, Promise<RecordedFailedRun>>();

/** The Run Input every Run of a statement of its own was recorded with. */
const RECORDED_OUTCOME_PROFILE: QueryCaptureProfileV1 = Object.freeze({ runtimeMetrics: "collect" });

async function fixtureBytes(pluginId: string, file: string): Promise<Uint8Array> {
  return new Uint8Array(await (await fetchRecordedFixture(pluginId, file)).arrayBuffer());
}

/** Read a recorded segment one 1 MiB chunk at a time, as a native claim fetches it. */
function readRecordedSegment(
  pluginId: string,
  file: string,
  expected: RunEvidenceExpectation,
  segment: Uint8Array,
): RunEvidence {
  const reader = new RunEvidenceReader(expected);
  if (!reader.readable || reader.bytes !== segment.byteLength) {
    throw new Error(`Browser Mock document fixture ${pluginId}/${file} disagrees with its envelope`);
  }
  for (let offset = 0; offset < segment.byteLength; offset += RUN_EVIDENCE_CHUNK_BYTES) {
    reader.chunk(segment.subarray(offset, offset + RUN_EVIDENCE_CHUNK_BYTES));
  }
  return reader.complete();
}

/** A Run's statement is a recorded one when its words are, whatever spaces and line breaks separate them. */
function sameStatement(left: string, right: string): boolean {
  const words = (sql: string) => sql.trim().split(/\s+/u).join(" ");
  return words(left) === words(right);
}

/**
 * Decode one recorded Run through the production decoders: the frame and its
 * envelope as a native claim checks them, then the segment one 1 MiB chunk
 * at a time. A recording that does not decode is refused, never repaired.
 */
async function decodeRecordedRun(
  pluginId: string,
  recorded: RecordedQueryRun,
  captureProfile: QueryCaptureProfileV1,
): Promise<RecordedRun> {
  const [frame, envelopeJson, segment] = await Promise.all([
    fixtureBytes(pluginId, recorded.file),
    fetchRecordedFixture(pluginId, recorded.envelope).then((response) => response.json() as Promise<unknown>),
    fixtureBytes(pluginId, recorded.evidence),
  ]);
  const result = decodeQueryRunPayload(frame, null);
  const header = result.header;
  const framed: FormatJobResultEnvelope = validateWire(envelopeJson, validateFormatJobResultEnvelope,
    "Browser Mock Query envelope", { check: (candidate) => {
      if (candidate.payloadKind !== "binary" || candidate.payloadBytes !== frame.byteLength
        || candidate.workerJobId !== header.runId || candidate.queryRun?.runId !== header.runId) {
        throw new Error(`Browser Mock document fixture ${pluginId}/${recorded.envelope} does not frame its Run`);
      }
    } });
  const envelope = freezeWire(framed.queryRun!);
  const evidence = readRecordedSegment(pluginId, recorded.evidence, {
    origin: "browserMock",
    runId: header.runId,
    sql: header.sql,
    targetRevision: header.targetRevision,
    captureProfile,
    engineVersion: header.engineVersion,
    envelope,
  }, segment);
  return Object.freeze({ result, envelope, evidence });
}

/**
 * Decode one recorded Run that failed part way as a native claim decodes
 * an evidence-only result: its terminal event, then the result's envelope
 * — no payload, no Results coverage — and its segment, which restates the
 * recorded statement and the Session's Revision.
 */
async function decodeRecordedFailedRun(
  pluginId: string,
  recorded: RecordedFailedQueryRun,
  targetRevision: string,
): Promise<RecordedFailedRun> {
  const [eventJson, envelopeJson, segment] = await Promise.all([
    fetchRecordedFixture(pluginId, recorded.event).then((response) => response.json() as Promise<unknown>),
    fetchRecordedFixture(pluginId, recorded.envelope).then((response) => response.json() as Promise<unknown>),
    fixtureBytes(pluginId, recorded.evidence),
  ]);
  const event = validateWire(eventJson, validateFormatJobEvent, "Browser Mock Query event", { check: (candidate) => {
    if (candidate.kind !== "failed" || candidate.resultAvailable !== true) {
      throw new Error(`Browser Mock document fixture ${pluginId}/${recorded.event} does not end a Run that left its evidence`);
    }
  } });
  const framed: FormatJobResultEnvelope = validateWire(envelopeJson, validateFormatJobResultEnvelope,
    "Browser Mock Query envelope", { check: (candidate) => {
      const queryRun = candidate.queryRun;
      if (candidate.payloadKind !== "binary" || candidate.payloadBytes !== 0 || queryRun === undefined
        || queryRun.runId !== candidate.workerJobId || queryRun.resultCoverage !== undefined
        || queryRun.engine.version.availability !== "available") {
        throw new Error(`Browser Mock document fixture ${pluginId}/${recorded.envelope} does not frame an evidence-only result`);
      }
    } });
  const envelope = freezeWire(framed.queryRun!);
  if (event.kind !== "failed" || envelope.engine.version.availability !== "available") {
    throw new Error(`Browser Mock document fixture ${pluginId}/${recorded.event} does not end a Run that left its evidence`);
  }
  const evidence = readRecordedSegment(pluginId, recorded.evidence, {
    origin: "browserMock",
    runId: framed.workerJobId,
    sql: recorded.sql,
    targetRevision,
    captureProfile: RECORDED_OUTCOME_PROFILE,
    engineVersion: envelope.engine.version.version,
    envelope,
  }, segment);
  return Object.freeze({ event, evidence });
}

function recordedRun(
  pluginId: string,
  name: "collect" | "off" | "notKept",
  recorded: RecordedQueryRun,
  captureProfile: QueryCaptureProfileV1,
): Promise<RecordedRun> {
  const key = `${pluginId}\u0000${name}`;
  let run = queries.get(key);
  if (!run) {
    run = decodeRecordedRun(pluginId, recorded, captureProfile);
    run.catch(() => queries.delete(key));
    queries.set(key, run);
  }
  return run;
}

function recordedFailedRun(pluginId: string, recorded: RecordedFailedQueryRun, targetRevision: string): Promise<RecordedFailedRun> {
  const key = `${pluginId}\u0000${targetRevision}`;
  let run = failedQueries.get(key);
  if (!run) {
    run = decodeRecordedFailedRun(pluginId, recorded, targetRevision);
    run.catch(() => failedQueries.delete(key));
    failedQueries.set(key, run);
  }
  return run;
}

/** The statement the recorder ran for one target's producer, when it recorded one. */
export async function browserMockRecordedQuery(targetKind: TargetKind): Promise<RecordedQuery | null> {
  return (await recordedDocumentIndex(producerOf(targetKind).id)).query;
}

/**
 * The Query Run the recorder ran for the Session's producer, replayed as that
 * producer would publish it: rows, Run Evidence, Query settings and resources
 * from the recording, the envelope (identity, statement, duration, target
 * and producer) from this mock Run. A statement with metrics collected that
 * the recorder ran a Run of its own for replays that Run: the one that failed
 * part way rejects as native's claim does, with its Worker's failure and the
 * evidence it left (`QueryFailedWithEvidence`). Any other statement replays
 * the recorded statement's Run of the same capture profile. A producer
 * without a recorded Query refuses, as the real Worker would refuse a
 * Function it does not compile.
 */
export async function browserMockDocumentQueryRun(
  overview: DocumentOverview,
  envelope: {
    readonly runId: string;
    readonly sql: string;
    readonly durationMs: number;
    readonly captureProfile: QueryCaptureProfileV1;
  },
): Promise<QueryRun> {
  const producer = pluginOf(overview);
  const index = await recordedDocumentIndex(producer.id);
  const query = index.query;
  if (query === null) throw new Error(`Browser Mock document fixture ${producer.id} has no recorded Query`);
  const targetBinding = runTargetBindingForOverview(overview);
  const collected = envelope.captureProfile.runtimeMetrics === RECORDED_OUTCOME_PROFILE.runtimeMetrics;
  if (collected && query.partial !== undefined && sameStatement(envelope.sql, query.partial.sql)) {
    const failed = await recordedFailedRun(producer.id, query.partial, targetBinding.sourceRevision);
    throw new QueryFailedWithEvidence(formatJobFailureOf({ ...failed.event, jobId: envelope.runId }), failed.evidence);
  }
  const recorded = collected && query.notKept !== undefined && sameStatement(envelope.sql, query.notKept.sql)
    ? await recordedRun(producer.id, "notKept", query.notKept, envelope.captureProfile)
    : envelope.captureProfile.runtimeMetrics === "off"
      ? await recordedRun(producer.id, "off", query.off, envelope.captureProfile)
      : await recordedRun(producer.id, "collect", query.collect, envelope.captureProfile);
  return queryRunFromPayload(recorded.result, {
    runId: envelope.runId,
    durationMs: envelope.durationMs,
    sql: envelope.sql,
    targetBinding,
    providerId: overview.worker?.workerGroupId ?? null,
    settings: recorded.envelope.settings,
    resources: recorded.envelope.resources,
    evidence: recorded.evidence,
  });
}
