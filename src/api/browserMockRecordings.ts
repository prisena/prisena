import type { DocumentOperationRef } from "../types";

/**
 * The Browser Mock's recordings are real Worker responses, never
 * hand-written: `test-data/mock/documents/<plugin>/` holds, for a document
 * plugin, the Open result, the deferred pages, outline listings and custom
 * block projections a bounded crawl met, the first window of every `rows`
 * read, one Query Run and the operation class of every recorded Function,
 * named by `index.json` (re-recorded by the Worker crate's
 * `record_browser_mock_payloads` test). The mock replays them through the
 * same decoders as native results; it proves presentation only.
 */
export const BROWSER_MOCK_DOCUMENTS_SCHEMA = "prisena-browser-mock-documents-v1";

/** What a recorded Function costs, as the real Worker's catalog states it. */
export type RecordedOperationClass = "retainedProjection" | "liveRead";

export interface RecordedOperation {
  readonly functionId: string;
  readonly request: Readonly<Record<string, unknown>>;
  readonly file: string;
}

export interface RecordedRows extends RecordedOperation {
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
  readonly classes: Readonly<Record<string, RecordedOperationClass>>;
  readonly projections: readonly RecordedOperation[];
  readonly rows: readonly RecordedRows[];
  readonly query: RecordedQuery | null;
}

const SAFE_NAME = /^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/;
const MAX_RECORDED = 256;

function fail(message: string): never {
  throw new Error(`Browser Mock document fixture ${message}`);
}

function record(value: unknown, subject: string): Readonly<Record<string, unknown>> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) fail(`${subject} is not an object`);
  return value as Readonly<Record<string, unknown>>;
}

export function fixtureFileName(value: unknown): string {
  if (typeof value !== "string" || !SAFE_NAME.test(value) || value.includes("..")) fail("names an unsafe file");
  return value;
}

function operation(value: unknown): RecordedOperation {
  const raw = record(value, "operation");
  if (typeof raw.functionId !== "string") fail("operation names no Function");
  return { functionId: raw.functionId, request: record(raw.request, "request"), file: fixtureFileName(raw.file) };
}

function classes(value: unknown): Readonly<Record<string, RecordedOperationClass>> {
  const raw = record(value, "classes");
  const entries = Object.entries(raw);
  if (entries.length > MAX_RECORDED) fail("classes are not bounded");
  const decoded: Record<string, RecordedOperationClass> = {};
  for (const [functionId, operationClass] of entries) {
    if (operationClass !== "retainedProjection" && operationClass !== "liveRead") {
      fail(`names an unknown class for ${functionId}`);
    }
    decoded[functionId] = operationClass;
  }
  return Object.freeze(decoded);
}

/** Decode one recording index; the recorder is the only writer. */
export function decodeRecordedDocumentIndex(value: unknown): RecordedDocumentIndex {
  const raw = record(value, "index");
  if (raw.schemaVersion !== BROWSER_MOCK_DOCUMENTS_SCHEMA) fail("index names an unsupported schema");
  if (typeof raw.pluginId !== "string" || !SAFE_NAME.test(raw.pluginId)) fail("index names no plugin");
  const list = (key: string) => {
    const items = raw[key];
    if (!Array.isArray(items) || items.length > MAX_RECORDED) fail(`index ${key} is not a bounded list`);
    return items;
  };
  const recorded = {
    pluginId: raw.pluginId,
    open: fixtureFileName(raw.open),
    classes: classes(raw.classes),
    projections: list("projections").map(operation),
    rows: list("rows").map((item) => {
      const rows = record(item, "rows");
      if (!Number.isSafeInteger(rows.offset) || !Number.isSafeInteger(rows.limit)) fail("rows window is invalid");
      return { ...operation(item), offset: rows.offset as number, limit: rows.limit as number };
    }),
    query: raw.query === undefined || raw.query === null ? null : recordedQuery(raw.query),
  };
  for (const recordedOperation of [...recorded.projections, ...recorded.rows]) {
    if (recorded.classes[recordedOperation.functionId] === undefined) {
      fail(`states no class for ${recordedOperation.functionId}`);
    }
  }
  return recorded;
}

function recordedQuery(value: unknown): RecordedQuery {
  const raw = record(value, "query");
  if (typeof raw.sql !== "string" || raw.sql.length === 0 || raw.sql.length > 4_096) fail("query names no statement");
  return { sql: raw.sql, file: fixtureFileName(raw.file) };
}

function canonical(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(canonical).join(",")}]`;
  if (typeof value === "object" && value !== null) {
    return `{${Object.keys(value).sort().map((key) => (
      `${JSON.stringify(key)}:${canonical((value as Record<string, unknown>)[key])}`
    )).join(",")}}`;
  }
  return JSON.stringify(value) ?? "null";
}

/** The recorded operation a document names, or a refusal saying so. */
export function recordedOperation<T extends RecordedOperation>(
  recorded: readonly T[],
  wanted: DocumentOperationRef,
): T {
  const key = canonical(wanted.request);
  const found = recorded.find((candidate) => (
    candidate.functionId === wanted.functionId && canonical(candidate.request) === key
  ));
  if (!found) fail(`has no recording of ${wanted.functionId} ${key}`);
  return found;
}

function fixtureUrl(pluginId: string, name: string): URL {
  return new URL(
    `../../test-data/mock/documents/${fixtureFileName(pluginId)}/${fixtureFileName(name)}`,
    import.meta.url,
  );
}

export async function fetchRecordedFixture(pluginId: string, name: string): Promise<Response> {
  const response = await fetch(fixtureUrl(pluginId, name));
  if (!response.ok) fail(`${pluginId}/${name} is unavailable`);
  return response;
}

const indexes = new Map<string, Promise<RecordedDocumentIndex>>();

/** One plugin's recording index, fetched once per realm. */
export function recordedDocumentIndex(pluginId: string): Promise<RecordedDocumentIndex> {
  let index = indexes.get(pluginId);
  if (!index) {
    index = fetchRecordedFixture(pluginId, "index.json")
      .then(async (response) => decodeRecordedDocumentIndex(await response.json()));
    index.catch(() => indexes.delete(pluginId));
    indexes.set(pluginId, index);
  }
  return index;
}

/**
 * The recorded operation classes of some plugins, by Function. A plugin
 * without a recording contributes none: the mock directory then states no
 * implementation for its Functions, and the Workbench treats every one of
 * their reads as one that needs the reader's explicit action.
 */
export async function recordedOperationClasses(
  pluginIds: readonly string[],
): Promise<Readonly<Record<string, RecordedOperationClass>>> {
  const settled = await Promise.allSettled(pluginIds.map((pluginId) => recordedDocumentIndex(pluginId)));
  return Object.freeze(Object.assign({}, ...settled.flatMap((outcome) => (
    outcome.status === "fulfilled" ? [outcome.value.classes] : []
  ))));
}
