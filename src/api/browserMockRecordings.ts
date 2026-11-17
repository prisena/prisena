import type {
  BrowserMockDocumentIndexV1,
  RecordedOperation,
  RecordedOperationClass,
  RecordedQuery,
  RecordedRows,
} from "../generated/wire/types";
import { validateBrowserMockDocumentIndexV1 } from "../generated/wire/validators";
import type { DocumentOperationRef } from "../types";
import { freezeWire, validateWire } from "./wire";
import { decodeFormatJobEvent, formatJobFailureOf } from "./formatOperation";

/**
 * The Browser Mock's recordings are real Worker responses, never
 * hand-written: `test-data/mock/documents/<plugin>/` holds, for a document
 * plugin, the Open result, the deferred pages, outline listings and custom
 * block projections a bounded crawl met, each byte view's first live window
 * when the page defers it, the first window of every `rows` read, its Query
 * Runs and the operation class of every recorded Function,
 * named by `index.json` (a `prisena-model` `BrowserMockDocumentIndexV1`,
 * re-recorded by the Worker crate's `record_browser_mock_payloads` test). The
 * mock replays them through the same decoders as native results; it proves
 * presentation only.
 *
 * The recordings are development evidence, never product assets. Only Vite's
 * dev server (`bun run dev:browser`, `dev-smoke`) serves them, under
 * `/__prisena-mock/`, and defines `__PRISENA_BROWSER_MOCK__` true; every build
 * (`bun run build`, `app:build`) defines it false, so the loader below is
 * removed from production code and `dist` holds no recording.
 */
declare const __PRISENA_BROWSER_MOCK__: boolean;

/** Whether this realm serves the recordings. */
export const BROWSER_MOCK_RECORDINGS_SERVED: boolean = !!import.meta.env.DEV
  || (typeof __PRISENA_BROWSER_MOCK__ !== "undefined" && __PRISENA_BROWSER_MOCK__);

/** Where the dev server serves `test-data/mock/`. */
export const BROWSER_MOCK_RECORDINGS_PATH = "/__prisena-mock/";

export type {
  RecordedOperation,
  RecordedOperationClass,
  RecordedQuery,
  RecordedRows,
};
export type RecordedDocumentIndex = BrowserMockDocumentIndexV1;

/** One path segment of a recording: the index schema's own file-name rule. */
const SAFE_NAME = /^(?!.*\.\.)[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/;

function fail(message: string): never {
  throw new Error(`Browser Mock document fixture ${message}`);
}

export function fixtureFileName(value: string): string {
  if (!SAFE_NAME.test(value)) fail("names an unsafe file");
  return value;
}

/**
 * Decode one recording index; the recorder is the only writer. Every
 * recorded operation must state its Function's class, which decides what a
 * mock read costs.
 */
export function decodeRecordedDocumentIndex(value: unknown): RecordedDocumentIndex {
  return freezeWire(validateWire(value, validateBrowserMockDocumentIndexV1, "Browser Mock document fixture index", {
    check: (index) => {
      for (const recorded of [...index.projections, ...index.rows]) {
        if (index.classes[recorded.functionId] === undefined) fail(`states no class for ${recorded.functionId}`);
      }
    },
  }));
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
export function recordedOperation<T extends RecordedOperation | RecordedRows>(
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

export async function fetchRecordedFixture(pluginId: string, name: string): Promise<Response> {
  // Every build defines the guard false, so this throw is all production
  // code keeps of the loader: the fetch below and its path are removed.
  if (!BROWSER_MOCK_RECORDINGS_SERVED) {
    throw new Error("Browser Mock document fixture recordings are served only by the development server");
  }
  const response = await fetch(
    `${BROWSER_MOCK_RECORDINGS_PATH}documents/${fixtureFileName(pluginId)}/${fixtureFileName(name)}`,
  );
  if (!response.ok) fail(`${pluginId}/${name} is unavailable`);
  return response;
}

/** The opt-in failed Open repeats a recorded terminal event in Browser Mock. */
export async function replayRecordedFailedOpen(pluginId: string): Promise<never> {
  const response = await fetchRecordedFixture(pluginId, "open-failed.json");
  const event = decodeFormatJobEvent(await response.json());
  if (event.kind !== "failed") throw new Error("The recording does not contain a failed Open");
  throw formatJobFailureOf(event);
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
