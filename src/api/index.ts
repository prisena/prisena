import { requiredNonNegativeInteger } from "./decode";
import type { BrowserOpenSelection, BrowserSourceCopy, LocalPickKind } from "../generated/wire/types";
import { browserOpen, browserOpenSnapshots, cancelBrowserRequest, setBrowserQueryRunning } from "./browserOpenRequests";
import { BUILD_GENERATOR, BUILD_REMOTE_SOURCES, isBuiltFormatId } from "../buildSelection";
import { selectedManifestForTargetKind, targetKindOfFormat, type FormatId, type PluginManifest } from "../formats/frontend/catalog";
import { openableFormatManifests, opensLocalFile } from "../formats/frontend/targetPresentation";
/**
 * The command surface the frontend calls, and the module every consumer
 * imports as `api`.
 *
 * Each method is one native command: name it, hand it arguments, decode the
 * reply. The browser stand-in and the decoders live in their own modules so
 * that this file reads as the list of things the app can ask for.
 */
import { evidenceWindowRows } from "../evidenceWindow";
import { createGeneratorApi, type GeneratorApi } from "./generatorApi";
import { boundNativeFormatCapabilities, createNativeInspectorApi } from "./nativeInspectorApi";
import {
  browserMockDocumentOperation,
  browserMockDocumentOverview,
  browserMockDocumentQueryRun,
  browserMockDocumentBytes,
  browserMockDocumentRows,
} from "./browserMockDocuments";
import { startNativePluginPerformance } from "./pluginPerformanceNative";
import { QueryCanceledError, type QueryCancelDisposition, type QueryOperationObserver } from "./queryOperation";
import { FormatJobFailure } from "./formatOperation";
import { BROWSER_MOCK_RECORDINGS_SERVED, replayRecordedFailedOpen } from "./browserMockRecordings";
import {
  browserOpenStorageSelection, setBrowserWindowWorkspaceRoot, forgetBrowserWindowWorkspaceRoot,
  browserSession, browserSessions, cancelBrowserOpen, discardBrowserOpenResult, mockPick,
  browserWorkspaceRoots, freshMockOverview, nextBrowserRun, getBrowserWindowWorkspaceRoot,
} from "./browserFixtures";
import {
  mockDelay,
  mockWorkspaceRoot,
} from "../mockData";
import type {
  DocumentBytesWindow,
  DocumentOperationRef,
  DocumentOverview,
  DocumentRowsWindow,
  OpenAttemptSnapshot,
  QueryRun,
  RunInput,
  SourceOpenResult,
  TargetKind,
  WorkspaceRoot,
} from "../types";
import type { PickResult, WorkspaceRootPickResult } from "./types";

import { isTauri } from "./realm";

export { isTauri } from "./realm";

/** The one field of Tauri's internals this module reads, and nothing else. */
interface NativeWindowInternals {
  metadata?: { currentWindow?: { label?: unknown } };
}

/**
 * The native label of the window this bundle is running in, e.g.
 * `prisena-editor-3`, or `null` where there is no shell. Read straight off the
 * internals rather than through `@tauri-apps/api/window`, whose
 * `getCurrentWindow()` dereferences the same object unguarded and therefore
 * throws in the Browser Mock, which has no `__TAURI_INTERNALS__` at all.
 */
export const nativeWindowLabel = (): string | null => {
  if (!isTauri()) return null;
  const label = (window.__TAURI_INTERNALS__ as NativeWindowInternals)
    .metadata?.currentWindow?.label;
  return typeof label === "string" && label.length > 0 ? label : null;
};

/**
 * Which window a native picker should present its sheet on (ADR-0121). A
 * picker command runs in the Workspace owner's realm even when an Editor
 * Window's Command Center asked for it, so the request names the window that
 * asked; the shell honours it only for a registered child of the caller. The
 * key is omitted entirely when there is nothing to say.
 */
const pickArgs = (openRequestId: string, presentingWindow?: string) => (
  presentingWindow === undefined
    ? { openRequestId }
    : { openRequestId, presentingWindow }
);

/**
 * The Worker-backed data layer of a native Window. Its capability facade is
 * bound by the realm's bootstrap; the Browser Mock never reaches it.
 */
const native = createNativeInspectorApi({ capabilities: boundNativeFormatCapabilities });
if (isTauri() && !window.location.hash.startsWith("#editor-window=")) void startNativePluginPerformance();
const browserQueries = new Map<string, { attemptId: string; cancel(): void }>();

const disabledGeneratorApi: GeneratorApi = {
  getGenerationState: async () => null,
  pickGenerationDirectory: async () => null,
  startGeneration: async () => { throw new Error("Generate is not in this application build"); },
  cancelGeneration: async () => { throw new Error("Generate is not in this application build"); },
  openGeneratedTarget: async () => { throw new Error("Generate is not in this application build"); },
  revealGenerationDirectory: async () => { throw new Error("Generate is not in this application build"); },
};

function pickBrowserDocument(openRequestId: string, manifest: PluginManifest, picker: LocalPickKind): Promise<PickResult> {
  if (BROWSER_MOCK_RECORDINGS_SERVED && picker === "file" && typeof window !== "undefined"
    && new URLSearchParams(window.location.search).get("mockOpen") === "failed") {
    return mockPick(openRequestId, () => replayRecordedFailedOpen(manifest.id), 340);
  }
  return mockPick(openRequestId, async (): Promise<PickResult> => ({
    canceled: false,
    file: freshMockOverview(await browserMockDocumentOverview(manifest.targetKind), null),
  }), 340);
}

export const inspectorApi = {
  ...(BUILD_GENERATOR ? createGeneratorApi(isTauri, native.generator) : disabledGeneratorApi),
  async pickWorkspaceRoot(): Promise<WorkspaceRootPickResult> {
    if (!isTauri()) {
      browserWorkspaceRoots.add(mockWorkspaceRoot.rootId);
      setBrowserWindowWorkspaceRoot(mockWorkspaceRoot);
      return mockDelay({ kind: "boundCaller", root: { ...mockWorkspaceRoot } }, 220);
    }
    return native.pickWorkspaceRoot();
  },

  async getWindowWorkspaceRoot(): Promise<WorkspaceRoot | null> {
    if (!isTauri()) return getBrowserWindowWorkspaceRoot();
    return native.getWindowWorkspaceRoot();
  },

  async activateBrowserSelection(selection: BrowserOpenSelection, openRequestId: string, copy?: BrowserSourceCopy,
    explicitFormatId?: FormatId): Promise<SourceOpenResult> {
    if (!isTauri()) {
      return browserOpenStorageSelection(selection, openRequestId);
    }
    return native.activateBrowserSelection(selection, openRequestId, copy, explicitFormatId);
  },

  async removeWorkspaceRoot(rootId: string): Promise<boolean> {
    if (!isTauri()) {
      forgetBrowserWindowWorkspaceRoot(rootId);
      const removed = browserWorkspaceRoots.delete(rootId);
      return mockDelay(removed, 80);
    }
    return native.removeWorkspaceRoot(rootId);
  },

  /** Generic local-file intent; native recognition chooses among requestable format Opens. */
  async pickLocalFileOpenSource(
    openRequestId: string,
    presentingWindow?: string,
  ): Promise<PickResult> {
    const manifests = openableFormatManifests().filter((manifest) => manifest.open.picker === "file");
    if (isTauri()) return native.pickFileSource(openRequestId, manifests.map((manifest) => manifest.formatId), presentingWindow);
    // Browser presentation has no native picker; retain one recorded local-file replay.
    const manifest = manifests.find(opensLocalFile);
    if (!manifest) throw new Error("No selected plugin opens a local file in this application build");
    return pickBrowserDocument(openRequestId, manifest, "file");
  },

  /**
   * One native picker, recognition and Open for one target kind's format. The
   * format comes from the selected plugin manifests; the native picker shows
   * files or directories as that plugin's manifest declares.
   */
  async pickLocalOpenSource(
    openRequestId: string,
    targetKind: TargetKind,
    picker: LocalPickKind,
    presentingWindow?: string,
  ): Promise<PickResult> {
    const manifest = selectedManifestForTargetKind(targetKind);
    if (manifest === undefined) throw new Error(`${targetKind} is not in this application build`);
    if (!isTauri()) {
      // The Browser Mock replays the recorded Open of the target's producer.
      return pickBrowserDocument(openRequestId, manifest, picker);
    }
    return native.pickSource(openRequestId, picker, [manifest.formatId], presentingWindow);
  },

  async openFinderSource(openRequestId: string, intentId: string): Promise<PickResult> {
    if (!isTauri()) throw new Error("Finder Open requires the macOS app");
    return native.openFinderSource(openRequestId, intentId);
  },

  async pickLoopbackOpenSource(openRequestId: string, presentingWindow?: string): Promise<PickResult> {
    if (!BUILD_REMOTE_SOURCES || !isTauri()) throw new Error("Loopback is unavailable in this build");
    return native.pickLoopbackSource(openRequestId, presentingWindow);
  },

  /**
   * One operation a Session's Inspection Document names, as private JSON: a
   * retained projection (a page, a table window, an outline listing, a
   * custom block's account) or, for a page the reader opened explicitly, a
   * live read. The operation's class is the directory's.
   */
  async readDocumentOperation(
    sessionId: string,
    operation: DocumentOperationRef,
    admits: "retainedProjection" | "page",
  ): Promise<unknown> {
    if (!isTauri()) {
      return mockDelay(await browserMockDocumentOperation(browserSession(sessionId).overview, operation, admits), 160);
    }
    return native.readDocumentOperation(sessionId, operation, admits);
  },

  /** One window of an Inspection Document `rows` read, on an explicit action. */
  async readDocumentRows(
    sessionId: string,
    operation: DocumentOperationRef,
    offset: number,
    limit: number,
  ): Promise<DocumentRowsWindow> {
    requiredNonNegativeInteger(offset, "requested rows window offset");
    if (!isTauri()) {
      return mockDelay(
        await browserMockDocumentRows(browserSession(sessionId).overview, operation, offset, limit),
        320,
      );
    }
    return native.readDocumentRows(sessionId, operation, offset, limit);
  },

  /**
   * One window of a `bytes` block's view (ADR-0178), as the reader browses
   * to it: the view's own read and a window of the fixed grid.
   */
  async readDocumentBytes(
    sessionId: string,
    operation: DocumentOperationRef,
    window: number,
    length: number,
  ): Promise<DocumentBytesWindow> {
    requiredNonNegativeInteger(window, "requested byte window");
    if (!isTauri()) {
      return mockDelay(
        await browserMockDocumentBytes(browserSession(sessionId).overview, operation, window, length),
        160,
      );
    }
    return native.readDocumentBytes(sessionId, operation, window, length);
  },

  async openLatestRevision(
    sessionId: string,
    openRequestId: string,
  ): Promise<SourceOpenResult> {
    if (!isTauri()) {
      return browserOpen(openRequestId, async () => {
        const source = browserSession(sessionId);
        const recorded = await browserMockDocumentOverview(source.overview.targetKind);
        const template = source.overview.sourceAccess
          ? { ...recorded, sourceAccess: source.overview.sourceAccess } : recorded;
        return mockDelay({ kind: "opened" as const, overview: freshMockOverview(
          { ...template, worker: source.overview.worker },
          source.entryId,
          { keepProducer: true },
        ) }, 340);
      }, 0, discardBrowserOpenResult);
    }
    return native.openLatestRevision(sessionId, openRequestId);
  },

  async getOpenRequests(openRequestIds: string[]): Promise<OpenAttemptSnapshot[]> {
    if (!isTauri()) return browserOpenSnapshots(openRequestIds);
    return native.getOpenRequests(openRequestIds);
  },
  async cancelOpenRequest(openRequestId: string): Promise<"accepted" | "alreadyRequested" | "tooLate" | "notRegistered"> {
    if (!isTauri()) return cancelBrowserRequest(openRequestId);
    return native.cancelOpenRequest(openRequestId);
  },

  async getOpenAttempt(openRequestId: string): Promise<OpenAttemptSnapshot> {
    if (!isTauri()) {
      throw new Error("Mock Open attempt is no longer current");
    }
    const [snapshot] = await native.getOpenRequests([openRequestId]);
    if (!snapshot) throw new Error("That Open request is not tracked by this Window");
    return snapshot;
  },

  async cancelOpenAttempt(openRequestId: string): Promise<boolean> {
    // The Browser Mock models cancellation because ADR-0116 puts two cancel
    // affordances on the Opening Tab, and the Browser Mock is the build
    // AGENTS.md requires a visual check in. Returning a flat `false` here left
    // both of them impossible to exercise anywhere but a native run.
    if (!isTauri()) {
      cancelBrowserOpen(openRequestId);
      return mockDelay(true, 40);
    }
    const outcome = await native.cancelOpenRequest(openRequestId);
    return outcome === "accepted" || outcome === "alreadyRequested";
  },

  async closeInspectionSession(sessionId: string): Promise<boolean> {
    if (!isTauri()) return mockDelay(browserSessions.delete(sessionId), 80);
    return native.closeInspectionSession(sessionId);
  },

  async runQuery(
    sessionId: string,
    input: RunInput,
    observer?: QueryOperationObserver,
  ): Promise<QueryRun> {
    if (!isTauri()) {
      // Native arbitrates Query start against Open dispatch at one Window gate,
      // so the mock's queue has to know a Query holds this Window; otherwise its
      // queued Tabs blame readers for a wait a Query is causing.
      if (observer && browserQueries.has(sessionId)) throw new Error("A Query is already running for this Session");
      const runId = `mock-run-${nextBrowserRun()} · ${sessionId}`;
      let cancel: (() => void) | null = null;
      const canceled = observer ? new Promise<never>((_resolve, reject) => {
        cancel = () => reject(new QueryCanceledError());
      }) : null;
      if (observer && cancel) {
        browserQueries.set(sessionId, { attemptId: observer.attemptId, cancel });
        // The mock Worker accepts at once, as a Host's `submitted` would.
        observer.onAccepted?.(runId);
        observer.onProgress({ state: "running", phase: "execute", completed: null, total: null });
      }
      setBrowserQueryRunning(true);
      try {
        return await (canceled ? Promise.race([browserRunQuery(runId), canceled]) : browserRunQuery(runId));
      } finally {
        if (observer && browserQueries.get(sessionId)?.attemptId === observer.attemptId) browserQueries.delete(sessionId);
        setBrowserQueryRunning(false);
      }
    }
    async function browserRunQuery(runId: string): Promise<QueryRun> {
      const overview = browserSession(sessionId).overview;
      // The mock replays the recorded Run of a statement the recorder ran
      // one for, and otherwise its recorded statement's Run whatever the
      // statement says; a statement it cannot stand in for fails as the
      // engine's planner would refuse a write.
      if (!/^\s*(select|with)\b/iu.test(input.sql)) {
        await mockDelay(null, 360);
        throw new FormatJobFailure(runId, "failed", "queryPlanningFailed", "sql", {
          message: "Browser Mock: only a read-only SELECT replays the recorded Query.",
          stage: "planning",
          truncated: false,
        }, false);
      }
      const envelope = { runId, sql: input.sql, durationMs: 1500, captureProfile: input.captureProfile };
      // The Session's producer replays its own recorded Query, recorded with
      // the same capture profile. A recorded failure ends the Run when a
      // recorded success would.
      const [replayed] = await Promise.allSettled([
        browserMockDocumentQueryRun(overview, envelope),
        mockDelay(null, 1500),
      ]);
      if (replayed.status === "rejected") throw replayed.reason;
      return replayed.value;
    }
    return native.runQuery(sessionId, input, observer);
  },

  async cancelQuery(sessionId: string, attemptId: string): Promise<QueryCancelDisposition> {
    if (isTauri()) return native.cancelQuery(sessionId, attemptId);
    const active = browserQueries.get(sessionId);
    if (!active || active.attemptId !== attemptId) return "notRegistered";
    active.cancel();
    return "accepted";
  },

  /**
   * The Run's Tab closed: its claim fetches nothing more and releases the
   * Job (ADR-0181 decision 5). The Browser Mock has no claim to stop; its
   * Run, still running, is canceled.
   */
  releaseQuery(sessionId: string, attemptId: string): void {
    if (isTauri()) {
      native.releaseQuery(sessionId, attemptId);
      return;
    }
    const active = browserQueries.get(sessionId);
    if (active?.attemptId === attemptId) active.cancel();
  },
};

// The public surface. Consumers import `api`; how it is arranged inside is
// this layer's business, not theirs.
export type * from "./types";
export { createOpenRequestId, loadBrowserMockSeed, type BrowserMockSeed } from "./browserFixtures";
export {
  acknowledgeFormatJobResult,
  cancelFormatJob,
  claimFormatJobResult,
  closeFormatSession,
  discardFormatJobResult,
  dispatchFormatGeneration,
  dispatchFormatOperation,
  dispatchFormatQuery,
  fetchFormatJobResult,
  formatHostErrorMessage,
  FormatJobFailure,
  projectRetainedFormatEvidence,
  runFormatJob,
  type FormatDispatchResponse,
  type FormatJobEvent,
  type FormatJobReading,
  type FormatJobReceipt,
  type FormatJobResult,
  type FormatJobTarget,
  type FormatOperationTransport,
  type FormatSessionAttachment,
  type PublishedGenerationBinding,
} from "./formatOperation";
export {
  bindNativeFormatCapabilities,
  createNativeInspectorApi,
  type NativeInspectorApi,
} from "./nativeInspectorApi";
