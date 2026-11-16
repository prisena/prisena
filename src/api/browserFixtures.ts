/**
 * The in-memory stand-in for the native layer, used when the app runs in a
 * plain browser rather than inside Tauri.
 *
 * It is mutable state — open sessions, paging cursors, a connection registry —
 * because the thing it stands in for is stateful. The counters are private and
 * handed out through `next*` functions: a module-level `let` cannot be
 * assigned across a module boundary, and routing every bump through one place
 * is what keeps the browser preview's ids from colliding.
 */
import { browserOpen, cancelBrowserRequest } from "./browserOpenRequests";
import { BUILD_QUERY, SELECTED_PLUGIN_MANIFESTS, isBuiltFormatId } from "../buildSelection";
import { browserMockPublishedOverview } from "../formats/frontend/browserMock";
import { targetKindOfFormat } from "../formats/frontend/catalog";
import { browserMockDocumentOverview, browserMockDocumentQueryRun, browserMockRecordedQuery } from "./browserMockDocuments";
import { fetchRecordedFixture, type RecordedQuery } from "./browserMockRecordings";
import { decodeOpenDocument } from "../formats/frontend/documentModel";
import type { BrowserEntry, BrowserOpenSelection, BrowserSourceCopy, BrowserViewRef, FormatJobEvent, HostCopyProtocol } from "../generated/wire/types";
import { QueryFailedWithEvidence } from "./queryOperation";
import type { PickResult } from "./types";
import type {
  DocumentOverview,
  QueryRun,
  RunInput,
  SourceAccess,
  SourceOpenResult,
  WorkspaceRoot,
} from "../types";
let browserSessionSequence = 0;
let browserRunSequence = 0;
let openRequestSequence = 0;
export function createOpenRequestId(): string {
  openRequestSequence += 1;
  return `open-${Date.now().toString(36)}-${openRequestSequence.toString(36)}`;
}

interface BrowserSessionRecord {
  entryId: string | null;
  overview: DocumentOverview;
}

export const browserSessions = new Map<string, BrowserSessionRecord>();

/**
 * A Run the Browser Mock seeds after its first: its Run Input and Job, and
 * what its Query settled with, as the mock's `runQuery` settles it — its
 * Results and evidence, or the failure and evidence of a recorded Run that
 * failed part way.
 */
export interface BrowserMockSeededRun {
  readonly input: RunInput;
  readonly runId: string;
  readonly settled: QueryRun | QueryFailedWithEvidence;
}

/** The Session the Browser Mock seeds at startup, and the Runs it seeds beside it. */
export interface BrowserMockSeed {
  readonly overview: DocumentOverview;
  readonly run: QueryRun | undefined;
  /** The Runs seeded after `run`, in order; none unless the page asks for them. */
  readonly furtherRuns: readonly BrowserMockSeededRun[];
}

/** The seeded Runs' duration, as the first seeded Run's: illustrative, not recorded. */
const SEEDED_RUN_MILLIS = 1_842;

/**
 * Whether the page asks to seed every recorded Run (`?seedRuns=recorded`), so
 * the Run page of each Capture Outcome the recording holds can be looked at
 * without typing its statement. A development page alone has the
 * recordings; production builds seed nothing.
 */
function seedsRecordedRuns(): boolean {
  return typeof window !== "undefined"
    && new URLSearchParams(window.location?.search ?? "").get("seedRuns") === "recorded";
}

/**
 * The recorded Runs after the first, replayed as the mock's `runQuery`
 * replays them: the recorded statement with metrics off, then each Run of a
 * statement of its own the recording holds — the one that failed part way
 * and the one whose metrics were not kept.
 */
export async function recordedFurtherRuns(overview: DocumentOverview, recorded: RecordedQuery): Promise<BrowserMockSeededRun[]> {
  const inputs: RunInput[] = [
    { sql: recorded.sql, captureProfile: { runtimeMetrics: "off" } },
    ...[recorded.partial, recorded.notKept].flatMap((run) => (
      run === undefined ? [] : [{ sql: run.sql, captureProfile: { runtimeMetrics: "collect" as const } }]
    )),
  ];
  const runs: BrowserMockSeededRun[] = [];
  for (const [index, input] of inputs.entries()) {
    const runId = `mock-run-seeded-${index + 2}`;
    try {
      const settled = await browserMockDocumentQueryRun(overview, {
        runId, sql: input.sql, durationMs: SEEDED_RUN_MILLIS, captureProfile: input.captureProfile,
      });
      runs.push({ input, runId, settled });
    } catch (error) {
      // A recording that does not decode seeds no Run.
      if (error instanceof QueryFailedWithEvidence) runs.push({ input, runId, settled: error });
    }
  }
  return runs;
}

let seed: Promise<BrowserMockSeed | null> | null = null;

/**
 * The one Session the Browser Mock seeds at startup: the recorded Open of the
 * first selected plugin that has a recording, published as its producer
 * publishes it, with the recorded Query as its Run when the build compiles
 * Query — and, when the page asks, every other recorded Run after it. A
 * build with no recording starts empty.
 */
export function loadBrowserMockSeed(): Promise<BrowserMockSeed | null> {
  seed ??= (async () => {
    for (const manifest of SELECTED_PLUGIN_MANIFESTS) {
      let template: DocumentOverview;
      try {
        template = await browserMockDocumentOverview(manifest.targetKind);
      } catch {
        continue;
      }
      const overview = freshMockOverview(template);
      const recorded = BUILD_QUERY ? await browserMockRecordedQuery(manifest.targetKind) : null;
      // The seeded Run is accepted as a newly opened file's are: metrics
      // collected (ADR-0180 decision 9).
      const run = recorded === null ? undefined : await browserMockDocumentQueryRun(overview, {
        runId: "mock-run-seeded",
        sql: recorded.sql,
        durationMs: SEEDED_RUN_MILLIS,
        captureProfile: { runtimeMetrics: "collect" },
      }).catch(() => undefined);
      const furtherRuns = recorded !== null && run !== undefined && seedsRecordedRuns()
        ? await recordedFurtherRuns(overview, recorded) : [];
      return { overview, run, furtherRuns };
    }
    return null;
  })();
  return seed;
}
export const browserWorkspaceRoots = new Set<string>();
let browserBoundRoot: WorkspaceRoot | null = null;

export function setBrowserWindowWorkspaceRoot(root: WorkspaceRoot | null): void { browserBoundRoot = root; }
export function forgetBrowserWindowWorkspaceRoot(rootId: string): void {
  if (browserBoundRoot?.rootId === rootId) browserBoundRoot = null;
  for (const [lease, view] of browserStorageViews) if (view.rootId === rootId) browserStorageViews.delete(lease);
}

export function getBrowserWindowWorkspaceRoot(): WorkspaceRoot | null { return browserBoundRoot; }

/** D8: 已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正. Mock display only. */
export const BROWSER_MOCK_COPY_LIMIT_BYTES = 512 * 1024 * 1024;

/** The mock observation port's retained views; these references grant no native access. */
const browserStorageViews = new Map<string, { rootId: string; epoch: number; entries: readonly BrowserEntry[] }>();
export function rememberBrowserStorageView(rootId: string, view: BrowserViewRef, entries: readonly BrowserEntry[]): void {
  browserStorageViews.set(view.lease, { rootId, epoch: view.epoch, entries });
}
export function forgetBrowserStorageView(lease: string): void { browserStorageViews.delete(lease); }

/** Ordinary Browser rows replay their producer's recorded Open through the same view reference. */
export async function browserOpenStorageSelection(selection: BrowserOpenSelection, openRequestId: string): Promise<SourceOpenResult> {
  const view = browserStorageViews.get(selection.view.lease);
  const entry = view?.epoch === selection.view.epoch ? view.entries.find((item) => item.displayId === selection.displayId) : undefined;
  const root = browserBoundRoot;
  if (!root || root.rootId !== view?.rootId || !entry || entry.kind !== "file"
    || root.remote !== undefined
    || entry.recognition.kind !== "candidates" || entry.recognition.candidates.length !== 1) throw new Error("storageBrowserOpenUnavailable");
  const format = entry.recognition.candidates[0]!.formatId;
  if (!isBuiltFormatId(format)) throw new Error("storageBrowserOpenUnavailable");
  const target = targetKindOfFormat(format);
  if (!target) throw new Error("storageBrowserOpenUnavailable");
  const key = JSON.stringify([root.rootId, selection.view.lease, entry.displayId, entry.observationGeneration]);
  const existing = [...browserSessions.values()].find((item) => item.entryId === key);
  if (existing?.overview.worker && existing.overview.sourceAccess) return { kind: "focusSession", attachment: {
    sessionHandle: existing.overview.sessionId, sourceReference: `mock-browser-source-${existing.overview.sessionId}`,
    worker: existing.overview.worker, sourceAccess: { kind: "direct" },
  } };
  return browserOpen(openRequestId, async () => {
    const recorded = await browserMockDocumentOverview(target);
    return { kind: "opened", overview: freshMockOverview({ ...recorded, sourceAccess: { kind: "local" } }, key) };
  }, 260, discardBrowserOpenResult);
}

export function discardBrowserOpenResult(value: unknown): void {
  if (!value || typeof value !== "object") return;
  if ("sessionId" in value && typeof value.sessionId === "string") browserSessions.delete(value.sessionId);
  else if ("file" in value) discardBrowserOpenResult(value.file);
  else if ("kind" in value && value.kind === "opened" && "overview" in value) discardBrowserOpenResult(value.overview);
}

export function cancelBrowserOpen(openRequestId: string): void { cancelBrowserRequest(openRequestId); }
export async function mockPick(
  openRequestId: string,
  create: () => PickResult | Promise<PickResult>,
  milliseconds: number,
): Promise<PickResult> {
  return browserOpen(openRequestId, create, milliseconds, discardBrowserOpenResult);
}

/**
 * Publish one new Browser Mock Session from a fixture. A new Open follows the
 * Settings default; Open Latest passes `keepProducer` so the new Session keeps
 * the source Session's plugin.
 */
export function freshMockOverview(
  template: DocumentOverview,
  entryId: string | null = null,
  options: { readonly keepProducer?: boolean } = {},
): DocumentOverview {
  browserSessionSequence += 1;
  const overview = browserMockPublishedOverview({
    ...template,
    sessionId: `${template.sessionId}-open-${browserSessionSequence}`,
  }, options);
  browserSessions.set(overview.sessionId, { entryId, overview });
  return overview;
}

export function browserSession(sessionId: string): BrowserSessionRecord {
  const session = browserSessions.get(sessionId);
  if (!session) throw new Error("Mock Inspection Session is not open");
  return session;
}

export function nextBrowserRun(): number {
  browserRunSequence += 1;
  return browserRunSequence;
}

/** Replaces the whole snapshot; a settings reset is not an edit. */
