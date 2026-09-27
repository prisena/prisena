import { SELECTED_PLUGIN_MANIFESTS } from "../buildSelection";
import { browserMockDefaultPlugin } from "../formats/frontend/browserMock";
import { formatIdOfTargetKind, type PluginManifest } from "../formats/frontend/catalog";
import { decodeOpenDocument } from "../formats/frontend/documentModel";
import type {
  DocumentOperationRef,
  DocumentOverview,
  DocumentRowsWindow,
  FileOverview,
  QueryRun,
  TargetKind,
} from "../types";
import { runTargetBindingForOverview } from "./runTargetBinding";
import {
  decodeDocumentRowsPayload,
  decodeQueryRunPayload,
  queryRunFromPayload,
  type QueryRunHeader,
  type TabularResult,
} from "./tabularPayload";

/**
 * The Browser Mock's Inspection Documents are recorded Worker responses,
 * never hand-written: `test-data/mock/documents/<plugin>/` holds, for a
 * document plugin, the Open result, every deferred page and the first window
 * of every `rows` block its real Worker returned (re-recorded by the Worker
 * crate's `record_browser_mock_payloads` test), named by `index.json`. The
 * mock replays them through the same decoders as native results; it proves
 * presentation only, and a plugin without a recording opens nothing here.
 */
export const BROWSER_MOCK_DOCUMENTS_SCHEMA = "prisena-browser-mock-documents-v1";

interface RecordedOperation {
  readonly functionId: string;
  readonly request: Readonly<Record<string, unknown>>;
  readonly file: string;
}

interface RecordedRows extends RecordedOperation {
  readonly offset: number;
  readonly limit: number;
}

/** The one Query the recorder ran against the recorded Session, if the plugin declares Query. */
export interface RecordedQuery {
  readonly sql: string;
  readonly file: string;
}

export interface RecordedDocumentIndex {
  readonly pluginId: string;
  readonly open: string;
  readonly projections: readonly RecordedOperation[];
  readonly rows: readonly RecordedRows[];
  readonly query: RecordedQuery | null;
}

const SAFE_NAME = /^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/;

function fail(message: string): never {
  throw new Error(`Browser Mock document fixture ${message}`);
}

function record(value: unknown, subject: string): Readonly<Record<string, unknown>> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) fail(`${subject} is not an object`);
  return value as Readonly<Record<string, unknown>>;
}

function fileName(value: unknown): string {
  if (typeof value !== "string" || !SAFE_NAME.test(value) || value.includes("..")) fail("names an unsafe file");
  return value;
}

function operation(value: unknown): RecordedOperation {
  const raw = record(value, "operation");
  if (typeof raw.functionId !== "string") fail("operation names no Function");
  return { functionId: raw.functionId, request: record(raw.request, "request"), file: fileName(raw.file) };
}

/** Decode one recording index; the recorder is the only writer. */
export function decodeRecordedDocumentIndex(value: unknown): RecordedDocumentIndex {
  const raw = record(value, "index");
  if (raw.schemaVersion !== BROWSER_MOCK_DOCUMENTS_SCHEMA) fail("index names an unsupported schema");
  if (typeof raw.pluginId !== "string" || !SAFE_NAME.test(raw.pluginId)) fail("index names no plugin");
  const list = (key: string) => {
    const items = raw[key];
    if (!Array.isArray(items) || items.length > 256) fail(`index ${key} is not a bounded list`);
    return items;
  };
  return {
    pluginId: raw.pluginId,
    open: fileName(raw.open),
    projections: list("projections").map(operation),
    rows: list("rows").map((item) => {
      const rows = record(item, "rows");
      if (!Number.isSafeInteger(rows.offset) || !Number.isSafeInteger(rows.limit)) fail("rows window is invalid");
      return { ...operation(item), offset: rows.offset as number, limit: rows.limit as number };
    }),
    query: raw.query === undefined || raw.query === null ? null : recordedQuery(raw.query),
  };
}

function recordedQuery(value: unknown): RecordedQuery {
  const raw = record(value, "query");
  if (typeof raw.sql !== "string" || raw.sql.length === 0 || raw.sql.length > 4_096) fail("query names no statement");
  return { sql: raw.sql, file: fileName(raw.file) };
}

function sameRequest(left: Readonly<Record<string, unknown>>, right: Readonly<Record<string, unknown>>): boolean {
  const canonical = (value: Readonly<Record<string, unknown>>) => JSON.stringify(
    Object.fromEntries(Object.entries(value).sort(([a], [b]) => a.localeCompare(b))),
  );
  return canonical(left) === canonical(right);
}

/** The recorded operation a document names, or a refusal saying so. */
export function recordedOperation<T extends RecordedOperation>(
  recorded: readonly T[],
  wanted: DocumentOperationRef,
): T {
  const found = recorded.find((candidate) => (
    candidate.functionId === wanted.functionId && sameRequest(candidate.request, wanted.request)
  ));
  if (!found) fail(`has no recording of ${wanted.functionId}`);
  return found;
}

function fixtureUrl(pluginId: string, name: string): URL {
  return new URL(`../../test-data/mock/documents/${fileName(pluginId)}/${fileName(name)}`, import.meta.url);
}

async function fetchFixture(pluginId: string, name: string): Promise<Response> {
  const response = await fetch(fixtureUrl(pluginId, name));
  if (!response.ok) fail(`${pluginId}/${name} is unavailable`);
  return response;
}

const indexes = new Map<string, Promise<RecordedDocumentIndex>>();

function recordedIndex(pluginId: string): Promise<RecordedDocumentIndex> {
  let index = indexes.get(pluginId);
  if (!index) {
    index = fetchFixture(pluginId, "index.json")
      .then(async (response) => decodeRecordedDocumentIndex(await response.json()));
    index.catch(() => indexes.delete(pluginId));
    indexes.set(pluginId, index);
  }
  return index;
}

/** The mock producer of one target: its format's Browser Mock default plugin. */
function producerOf(targetKind: TargetKind): PluginManifest {
  const formatId = formatIdOfTargetKind(targetKind);
  const producer = formatId === undefined ? undefined : browserMockDefaultPlugin(formatId);
  if (!producer) throw new Error(`The Browser Mock has no ${targetKind} source to open`);
  return producer;
}

/** The plugin that published one mock Session. */
function pluginOf(overview: FileOverview): PluginManifest {
  const provider = overview.worker?.workerGroupId;
  const producer = provider === undefined
    ? undefined : SELECTED_PLUGIN_MANIFESTS.find((manifest) => manifest.providerId === provider);
  return producer ?? producerOf(overview.targetKind);
}

/** The recorded Open of one target's producer, decoded as native results are. */
export async function browserMockDocumentOverview(targetKind: TargetKind): Promise<DocumentOverview> {
  const producer = producerOf(targetKind);
  const index = await recordedIndex(producer.id);
  const open = await (await fetchFixture(producer.id, index.open)).json();
  return decodeOpenDocument(open, { targetKind, sourceAccess: { kind: "local" } });
}

/** One recorded deferred page of the Session's document, as private JSON. */
export async function browserMockDocumentPage(
  overview: FileOverview,
  wanted: DocumentOperationRef,
): Promise<unknown> {
  const producer = pluginOf(overview);
  const recorded = recordedOperation((await recordedIndex(producer.id)).projections, wanted);
  return (await fetchFixture(producer.id, recorded.file)).json();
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
  return Object.freeze({
    ...recorded,
    offset: clamped,
    limit,
    table: recorded.table.slice(Math.min(start, recorded.table.numRows), Math.max(start, end)),
    warnings: unrecorded
      ? Object.freeze([
          ...recorded.warnings,
          `Browser Mock replays only the ${recorded.table.numRows} rows the real Worker returned for its recorded window.`,
        ])
      : recorded.warnings,
  });
}

export async function browserMockDocumentRows(
  overview: FileOverview,
  wanted: DocumentOperationRef,
  offset: number,
  limit: number,
): Promise<DocumentRowsWindow> {
  const producer = pluginOf(overview);
  const recorded = recordedOperation((await recordedIndex(producer.id)).rows, wanted);
  const bytes = new Uint8Array(await (await fetchFixture(producer.id, recorded.file)).arrayBuffer());
  const window = decodeDocumentRowsPayload(bytes, { offset: recorded.offset, limit: recorded.limit }, "browserMock");
  return replayDocumentRows(window, offset, limit);
}

const queries = new Map<string, Promise<TabularResult<QueryRunHeader>>>();

function recordedQueryResult(pluginId: string, recorded: RecordedQuery): Promise<TabularResult<QueryRunHeader>> {
  let result = queries.get(pluginId);
  if (!result) {
    result = fetchFixture(pluginId, recorded.file)
      .then(async (response) => decodeQueryRunPayload(new Uint8Array(await response.arrayBuffer()), null, "browserMock"));
    result.catch(() => queries.delete(pluginId));
    queries.set(pluginId, result);
  }
  return result;
}

/**
 * The Query Run the recorder ran for the Session's producer, replayed as that
 * producer would publish it: evidence and rows from the recording, the
 * envelope (identity, statement, duration, target and producer) from this
 * mock Run. A producer without a recorded Query refuses, as the real Worker
 * would refuse a Function it does not compile.
 */
export async function browserMockDocumentQueryRun(
  overview: FileOverview,
  envelope: { readonly runId: string; readonly sql: string; readonly durationMs: number },
): Promise<QueryRun> {
  const producer = pluginOf(overview);
  const index = await recordedIndex(producer.id);
  if (index.query === null) fail(`${producer.id} has no recorded Query`);
  const result = await recordedQueryResult(producer.id, index.query);
  return queryRunFromPayload(result, {
    runId: envelope.runId,
    durationMs: envelope.durationMs,
    sql: envelope.sql,
    targetBinding: runTargetBindingForOverview(overview),
    providerId: overview.worker?.workerGroupId ?? null,
  });
}
