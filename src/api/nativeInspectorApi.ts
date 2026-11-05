import { Channel, invoke } from "@tauri-apps/api/core";
import { isTauri } from "./realm";
import type { StorageBrowserPort } from "../workbench/storageBrowserCommands";
import { BUILD_GENERATOR, isBuiltFormatId } from "../buildSelection";
import {
  FormatFrontendError,
  isRequestableCallability,
  type FormatCapabilities,
  type FormatFunctionId,
} from "../formats/frontend/types";
import {
  formatFunctionId,
  formatIdOfFunction,
  isKnownFormatFunctionId,
  targetKindOfFormat,
  selectedManifestForPlugin,
  type FormatId,
} from "../formats/frontend/catalog";
import type { QualifiedFunctionImplementation } from "../formats/frontend/directory";
import { opensLocalFile } from "../formats/frontend/targetPresentation";
import type {
  DocumentOperationRef,
  DocumentOverview,
  DocumentRowsWindow,
  GeneratedOutput,
  GenerationDirectory,
  GenerationFailure,
  GenerationFormat,
  GenerationPhase,
  GenerationRequest,
  GenerationSnapshot,
  GenerationTable,
  OpenAttemptPhase,
  OpenAttemptSnapshot,
  QueryRun,
  RunEvidence,
  RunInput,
  RemoteGuardStrength,
  RunTargetBinding,
  SourceAccess,
  SourceOpenResult,
  TargetKind,
  WorkerPresentationBinding,
  WorkspaceActivation,
  WorkspaceEntry,
  WorkspaceEntryPage,
  WorkspaceEntryRecognitionBatch,
  WorkspaceRoot,
  WorkspaceRootRemoteFacts,
} from "../types";
import type { MountedRootOpenResult, OpenRootDisposition, PickResult, WorkspaceRootPickResult } from "./types";
import {
  decodeWorkspaceEntryPage,
  decodeWorkspaceEntryRecognitionBatch,
  decodeWorkspaceRoot,
  requiredNonNegativeInteger,
} from "./decode";
import {
  validateBrowserOpenTarget,
  validateLocalOpenSourceResponse,
  validateLocalOpenSourceCancelResponse,
  validateNewPluginOperationSelection,
  validatePickGenerationDirectoryResponse,
  validatePickWorkspaceRootResponse,
  validateSessionPresentationResponse,
  validateSourceAcceptance,
  validateStorageBrowserModeResponse,
} from "../generated/wire/validators";
import type {
  DocumentBytesRequestV1,
  DocumentBytesWindowV1,
  DocumentRowsRequestV1,
  LocalOpenSourceRequest,
  LocalOpenSourceCancelRequest,
  LocalOpenSourceResponse,
  NewPluginOperationKind,
  OpenRootDisposition as WireOpenRootDisposition,
  PublishedGenerationDirectoryRequest,
  PublishedGenerationOutputRequest,
  QueryRequestV1,
  SessionSourceReopenRequest,
  WorkspaceSourceRequest,
  WorkspaceSourceSelection,
  BrowserOpenSelection,
  BrowserSourceRequest,
  SourceAcceptance,
  HostSessionSourceAccess,
} from "../generated/wire/types";

// One port and one ordered command stream per WebView document, including
// StrictMode remounts and Explorer Dock moves. Native alone selects the path.
let browserPort: StorageBrowserPort | null = null;
let browserEnabled: Promise<boolean> | null = null;
const browserModeListeners = new Set<(enabled: boolean) => void>();
export function subscribeNativeBrowserMode(listener: (enabled: boolean) => void): () => void {
  browserModeListeners.add(listener);
  return () => { browserModeListeners.delete(listener); };
}
const browserRootListeners = new Set<() => void>();

export function subscribeNativeBrowserRoot(listener: () => void): () => void {
  browserRootListeners.add(listener);
  return () => { browserRootListeners.delete(listener); };
}

export function nativeStorageBrowserEnabled(): Promise<boolean> {
  if (!isTauri()) return Promise.resolve(false);
  if (browserEnabled) return browserEnabled;
  const pending = invoke<unknown>("storage_browser_enabled").then((value) => {
    const enabled = validateWire(value, validateStorageBrowserModeResponse, "Storage Browser selection");
    for (const listener of browserModeListeners) listener(enabled);
    return enabled;
  }).catch((error: unknown) => {
    if (browserEnabled === pending) browserEnabled = null;
    throw error;
  });
  browserEnabled = pending;
  return pending;
}

// Protocol availability is a separate native decision: a default Local/S3
// Browser does not enable the existing HDFS/SFTP/FTPS development paths.
let browserOptInEnabled: Promise<boolean> | null = null;
export function nativeStorageBrowserOptInEnabled(): Promise<boolean> {
  if (!isTauri()) return Promise.resolve(false);
  if (browserOptInEnabled) return browserOptInEnabled;
  const pending = invoke<unknown>("storage_browser_opt_in_enabled").then((value) =>
    validateWire(value, validateStorageBrowserModeResponse, "Storage Browser protocol selection"),
  ).catch((error: unknown) => {
    if (browserOptInEnabled === pending) browserOptInEnabled = null;
    throw error;
  });
  browserOptInEnabled = pending;
  return pending;
}

export function nativeStorageBrowserPort(): StorageBrowserPort {
  if (browserPort) return browserPort;
  const listeners = new Set<(event: unknown) => void>();
  browserPort = {
    async observe(request) {
      // A Tauri Channel has its own transport index. Each new observation
      // gets one; updates retain that native sender instead of resetting its
      // index. The port and request sequence remain document singletons.
      const channel = request.existing ? null : new Channel<unknown>();
      if (channel) channel.onmessage = (event) => { for (const listener of listeners) listener(event); };
      const receipt = await invoke(
        request.activation === "activateForBrowsing" ? "storage_browser_gesture" : "storage_browser_observe",
        { request, onEvent: channel },
      );
      // A replacement Root can have a new native display name/URI. Read its
      // existing summary once after root observation, independently of rows.
      if (request.directory.kind === "root" && !request.existing) {
        queueMicrotask(() => { for (const listener of browserRootListeners) listener(); });
      }
      return receipt;
    },
    async received(view) {
      let confirmed: unknown;
      try { confirmed = await invoke("storage_browser_receipt_received", { view }); }
      catch { confirmed = await invoke("storage_browser_receipt_received", { view }); }
      if (typeof confirmed !== "boolean") throw new Error("Invalid Storage Browser confirmation");
      // The controller handles a retired view separately from transport loss.
      return confirmed;
    },
    advance: (request) => invoke("storage_browser_advance", { request }),
    release: (request) => invoke("storage_browser_release", { request }),
    acknowledge: (request) => invoke("storage_browser_ack", { request }),
    reset: (request) => invoke("storage_browser_reset", { request }),
    subscribe(listener) { listeners.add(listener); return () => { listeners.delete(listener); }; },
  };
  return browserPort;
}
import { validateWire } from "./wire";
import {
  FormatJobFailure,
  claimFormatJobBinaryResult,
  claimFormatJobResult,
  claimFormatJobSegmentedResult,
  cancelFormatJob,
  closeFormatSession,
  dispatchFormatGeneration,
  dispatchFormatOperation,
  dispatchFormatQuery,
  formatHostErrorMessage,
  projectRetainedFormatEvidence,
  runFormatJob,
  tauriJobChannel,
  type FormatDispatchResponse,
  type FormatAckDisposition,
  type FormatEvidenceInterruption,
  type FormatEvidenceSink,
  type FormatEvidenceStop,
  type FormatJobChannelFactory,
  type FormatJobOutcome,
  type FormatJobReading,
  type FormatOperationTransport,
  type PublishedGenerationBinding,
} from "./formatOperation";
import {
  QueryCanceledError,
  QueryFailedWithEvidence,
  QueryReleasedError,
  queryJobReading,
  type QueryCancelDisposition,
  type QueryOperationObserver,
} from "./queryOperation";
import { RunEvidenceReader, type RunEvidenceExpectation } from "./runEvidence";
import {
  enabledPluginPerformanceContext,
  measurePluginPerformance,
  observePluginPerformance,
  pluginPerformanceNow,
  safePluginPerformanceId,
  openPluginPayloadPerformance,
  withPluginPayloadPerformance,
  type PluginPayloadPerformance,
  type PluginPerformanceContext,
} from "./pluginPerformance";
import { flushNativePluginPerformance } from "./pluginPerformanceNative";
import { armPluginGridPerformance } from "./pluginRenderPerformance";
import { validateGenerationRequest } from "./generatorDecode";
import type { GeneratorApi } from "./generatorApi";
import { runTargetBindingForOverview } from "./runTargetBinding";
import { decodeDocumentRowsPayload, decodeQueryRunPayload, queryRunFromPayload } from "./tabularPayload";
import { workspaceSourcePlan } from "./localSourceSelection";
import { DOCUMENT_BOUNDS, decodeDocumentBytesWindow, decodeOpenDocument } from "../formats/frontend/documentModel";

/**
 * The native data layer: every format-owned read, Open, Query and Generation
 * of a Workbench Window, spoken to the single default host over the Worker Job
 * protocol (`./formatOperation`).
 *
 * Nothing here decides format meaning. Operation keys come from the live
 * capability directory, private payloads from the format's own request shape,
 * and every reply goes through the same strict decoder the Browser Mock's
 * fixtures are held to. What this module owns is the correlation the host
 * refuses to keep for the frontend: which Session Handle belongs to which
 * opened source, which Opening is still in flight, and which published
 * generation this Window started. Local selection, remote mounting and
 * Window synchronization also enter here so each caller-bound Root is known
 * before its discovery pages and source activations arrive.
 */

const MAX_RETAINED_OPENINGS = 64;

export interface NativeInspectorDependencies {
  /** Independent best-effort diagnostic delivery port. */
  flushPerformance?: () => Promise<void>;
  /** The realm's live capability facade; read on every call, never cached. */
  capabilities(): FormatCapabilities;
  transport?: FormatOperationTransport;
  /** The Channel each Job's events arrive on; a Tauri Channel unless a test supplies one. */
  channel?: FormatJobChannelFactory;
  now?(): number;
}

interface OpeningRecord {
  implementation: QualifiedFunctionImplementation | null;
  openRequestId: string;
  sourceName: string | null;
  status: "selecting" | "dispatching" | "running" | "succeeded" | "failed" | "canceled";
  jobId: string | null;
  latest: FormatJobReading | null;
  sourceCopyProgress?: OpenAttemptSnapshot["sourceCopyProgress"];
  cancelRequested: boolean;
  sourceAcquisitionPending: boolean;
  acceptedPendingSource: boolean;
  acceptance?: SourceAcceptance;
  dispatchedAt: number | null;
  failure: string | null;
}

/** Where a Session's source authority came from: the local file system or one Mounted Root. */
type SourceOrigin =
  | { kind: "local" }
  | { kind: "remote"; facts: WorkspaceRootRemoteFacts };

interface SessionRecord {
  handle: string;
  formatId: FormatId;
  overview: DocumentOverview;
  worker: WorkerPresentationBinding;
  sourceReference: string;
  hostSourceAccess: HostSessionSourceAccess;
  origin: SourceOrigin;
  /** The Explorer entry this Session was opened from, when it was. */
  openedFrom: { rootId: string; entryId: string } | null;
}

interface GenerationRecord {
  generationId: string;
  plugin: NonNullable<GenerationSnapshot["plugin"]>;
  jobId: string | null;
  request: GenerationRequest;
  destinationDisplayPath: string;
  latest: FormatJobReading | null;
  phase: GenerationPhase;
  published: PublishedGenerationBinding | null;
  error: GenerationFailure | null;
  cancelRequested: boolean;
}

interface QueryRecord {
  attemptId: string;
  performanceContext?: PluginPerformanceContext;
  jobId: string | null;
  jobReady: Promise<string | null>;
  resolveJobReady(jobId: string | null): void;
  cancelRequested: boolean;
  cancelPromise: Promise<FormatAckDisposition> | null;
  cancelStartedAt: number | null;
  cancelControlRecorded: boolean;
  /**
   * `running` until the Job's terminal event, then `claiming` while its
   * Results and Run Evidence are fetched (ADR-0181 decision 5). The Session
   * starts no other Run until the claim settles (#654 D1).
   */
  phase: "running" | "claiming";
  /**
   * How the reader stopped the claim: a cancel keeps what arrived, closing
   * the Run Tab releases the Job, fetching nothing more and publishing
   * nothing (#654 D9).
   */
  stop: FormatEvidenceStop | null;
}

/** Whether the Query's Run ended and its claim is under way; read afresh after an await. */
function claiming(record: QueryRecord): boolean {
  return record.phase === "claiming";
}

/** Why a claim's delivery stopped short, as a Run's evidence states it. */
function evidenceStop(why: FormatEvidenceInterruption) {
  if (why.kind === "stopped") return { kind: "canceled" } as const;
  return {
    kind: "interrupted",
    reason: why.kind === "invalid" ? "chunkInvalid"
      // The Host maps a lost Worker to its epoch failure.
      : why.code === "workerEpochFailed" ? "workerStopped" : "chunkUnavailable",
  } as const;
}

/** A Run's segment reader as the format-neutral claim feeds it. */
function evidenceSink(reader: RunEvidenceReader): FormatEvidenceSink<RunEvidence> {
  return {
    // A geometry no claim can follow — no byte yet a chunk — is refused by
    // the claim as an invalid segment; an absent one (no byte, no chunk)
    // leaves nothing to fetch.
    bytes: reader.readable ? reader.bytes : 0,
    chunks: reader.readable ? reader.chunks : 1,
    chunk: (bytes) => reader.chunk(bytes),
    complete: () => reader.complete(),
    interrupted: (why) => reader.stopped(evidenceStop(why)),
  };
}

interface WorkspaceCache {
  root: WorkspaceRoot;
  entries: Map<string, WorkspaceEntry>;
  generation: number | null;
}

const OPEN_PHASES: Record<string, OpenAttemptPhase> = {
  capture: "capturingMetadata",
  children: "capturingChildren",
  validate: "finalValidation",
  verify: "finalValidation",
  admission: "admission",
  publish: "publishing",
  publishing: "publishing",
  canceling: "canceling",
};

let boundCapabilities: (() => FormatCapabilities) | null = null;

/** The realm's store binds its live facade once; the native API reads it per call. */
export function bindNativeFormatCapabilities(capabilities: () => FormatCapabilities): void {
  boundCapabilities = capabilities;
}

export function boundNativeFormatCapabilities(): FormatCapabilities {
  if (boundCapabilities === null) {
    throw new FormatFrontendError(
      "missingCapabilityProvider",
      "The native data layer has no capability realm bound",
    );
  }
  return boundCapabilities();
}

let generationSequence = 0;
function createGenerationId(): string {
  generationSequence += 1;
  return `generation-${Date.now().toString(36)}-${generationSequence.toString(36)}`;
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : formatHostErrorMessage(error);
}

function builtFormat(value: string, subject: string): FormatId {
  if (!isBuiltFormatId(value)) {
    throw new Error(`${subject} names a format outside this application build: ${value}`);
  }
  return value;
}

/** `<formatId>.<name>` of a built format, or a typed refusal before any native call. */
function requiredFunction(formatId: FormatId, name: string): FormatFunctionId {
  const functionId = formatFunctionId(formatId, name);
  if (functionId === null) {
    throw new FormatFrontendError("unknownFunction", `No selected plugin declares ${formatId}.${name}`);
  }
  return functionId;
}

/** The target a built format's Sessions present, from its selected manifests. */
function requiredTargetKind(formatId: FormatId) {
  const targetKind = targetKindOfFormat(formatId);
  if (targetKind === undefined) throw new Error(`${formatId} has no selected plugin`);
  return targetKind;
}

export function createNativeInspectorApi(dependencies: NativeInspectorDependencies) {
  const transport: FormatOperationTransport = dependencies.transport ?? invoke;
  const flushPerformance = dependencies.flushPerformance ?? flushNativePluginPerformance;
  const channel = dependencies.channel ?? tauriJobChannel;
  const now = dependencies.now ?? (() => performance.now());
  const openings = new Map<string, OpeningRecord>();
  const queries = new Map<string, QueryRecord>();
  let querySequence = 0;
  let rowsPerformanceSequence = 0;
  const sessions = new Map<string, SessionRecord>();
  const workspaces = new Map<string, WorkspaceCache>();
  const pickedDirectories = new Map<string, GenerationDirectory>();
  let generation: GenerationRecord | null = null;

  // `alreadyApplied` is ambiguous: the Worker may mean terminal success, not
  // terminal cancellation. Only an installed fence establishes cancel intent.
  const queryCancelAccepted = (disposition: FormatAckDisposition) =>
    disposition === "accepted" || disposition === "fenced";
  const requestQueryCancel = (record: QueryRecord): Promise<FormatAckDisposition> | null => {
    if (record.jobId === null) return null;
    record.cancelPromise ??= cancelFormatJob(record.jobId, transport, record.performanceContext)
      .catch(() => "unavailable" as const);
    return record.cancelPromise;
  };

  async function host<T>(command: string, args?: Record<string, unknown>): Promise<T> {
    try {
      return await transport<T>(command, args);
    } catch (error) {
      throw new Error(formatHostErrorMessage(error), { cause: error });
    }
  }

  // -------------------------------------------------------------------------
  // Capability routing
  // -------------------------------------------------------------------------

  function implementation(functionId: FormatFunctionId, producer?: { workerGroupId: string; entryReference?: string; epochReference?: string }): QualifiedFunctionImplementation {
    const global = dependencies.capabilities();
    const capabilities = producer === undefined ? global : global.forProvider(producer);
    const projection = capabilities.requireRequestable(functionId);
    if (projection.implementation === null) {
      throw new FormatFrontendError(
        "functionUnavailable",
        `The Worker directory names no implementation for ${functionId}`,
      );
    }
    return projection.implementation;
  }

  async function newImplementation(format: FormatId, kind: NewPluginOperationKind, workerGroupId?: string): Promise<QualifiedFunctionImplementation> {
    const functionId = requiredFunction(format, kind);
    if (workerGroupId !== undefined) return implementation(functionId, { workerGroupId });
    // This native snapshot is taken once for the new request. Session-derived
    // operations supply their producer above and never consult mutable defaults.
    const selected = validateWire(
      await host<unknown>("resolve_new_plugin_operation", { formatId: format, kind }),
      validateNewPluginOperationSelection,
      "Native plugin choice",
    );
    const group = selected.workerGroupId;
    const nativeFunction = selected.functionId;
    const pluginId = selected.pluginId;
    const producer = dependencies.capabilities().forProvider({ workerGroupId: group })
      .frontendModule(requiredTargetKind(format)).descriptor;
    if (nativeFunction !== functionId || producer.pluginId !== pluginId || producer.formatId !== format) {
      throw new Error("The native plugin choice does not match its compiled frontend");
    }
    const impl = implementation(functionId, { workerGroupId: group });
    if (impl.operationKey !== selected.operationKey) {
      throw new Error("The native plugin operation does not match its admitted declaration");
    }
    return impl;
  }

  async function selectOpenImplementation(opening: OpeningRecord, format: FormatId, workerGroupId?: string) {
    const selected = await newImplementation(format, "open", workerGroupId);
    opening.implementation = selected;
    return selected;
  }

  function session(sessionId: string): SessionRecord {
    const found = sessions.get(sessionId);
    if (!found) throw new Error("That Session is not open in this Window");
    return found;
  }

  /** The Session producer's own compiled module; its contributions decode its reads. */
  function producerModule(owner: SessionRecord) {
    return dependencies.capabilities().forProvider(owner.worker).frontendModule(owner.overview.targetKind);
  }

  /**
   * One of the Session producer's own Functions, named by its Inspection
   * Document: a known Function of the Session's format whose class the caller
   * admits. The Host still checks authority and capability on the call.
   */
  function documentImplementation(
    owner: SessionRecord,
    operation: DocumentOperationRef,
    classes: readonly QualifiedFunctionImplementation["class"][],
  ): QualifiedFunctionImplementation {
    const functionId = operation.functionId;
    if (!isKnownFormatFunctionId(functionId) || formatIdOfFunction(functionId) !== owner.formatId) {
      throw new FormatFrontendError("unknownFunction", `The document names ${functionId}, which its producer does not declare`);
    }
    const impl = implementation(functionId, owner.worker);
    if (!classes.includes(impl.class)) {
      throw new Error(`${functionId} is not a document ${classes.join(" or ")} operation`);
    }
    return impl;
  }

  // -------------------------------------------------------------------------
  // Openings
  // -------------------------------------------------------------------------

  function trackOpening(openRequestId: string, sourceName: string | null): OpeningRecord {
    if (openings.has(openRequestId)) throw new Error("Open request id cannot be reused");
    const opening: OpeningRecord = {
      implementation: null,
      openRequestId,
      sourceName,
      status: "selecting",
      jobId: null,
      latest: null,
      cancelRequested: false,
      sourceAcquisitionPending: false,
      acceptedPendingSource: false,
      dispatchedAt: null,
      failure: null,
    };
    openings.set(openRequestId, opening);
    pruneOpenings();
    return opening;
  }

  function pruneOpenings(keep: ReadonlySet<string> = new Set()): void {
    const terminal = [...openings.values()].filter((opening) => (
      !keep.has(opening.openRequestId)
      && (opening.status === "succeeded" || opening.status === "failed" || opening.status === "canceled")
    ));
    while (terminal.length > 0 && openings.size > MAX_RETAINED_OPENINGS) {
      openings.delete(terminal.shift()!.openRequestId);
    }
  }

  function settleOpening(opening: OpeningRecord, error: unknown): never {
    opening.status = error instanceof FormatJobFailure && error.state === "canceled"
      ? "canceled"
      : opening.cancelRequested && opening.jobId === null
        ? "canceled"
        : "failed";
    opening.failure = errorMessage(error);
    throw error;
  }

  /**
   * Run one accepted Opening to its Session: dispatch the format's Open
   * operation, follow the Job, claim its result and fold the attachment into
   * the decoded Overview. The Session Handle becomes the Overview's session id.
   */
  async function openTracked(
    opening: OpeningRecord,
    formatId: FormatId,
    origin: SourceOrigin = { kind: "local" },
    openedFrom: { rootId: string; entryId: string } | null = null,
  ): Promise<DocumentOverview> {
    let performanceContext: PluginPerformanceContext | undefined;
    try {
      const impl = opening.implementation ?? await selectOpenImplementation(opening, formatId);
      performanceContext = enabledPluginPerformanceContext(
        "open", impl.workerGroupId, opening.openRequestId,
      );
      const targetKind = requiredTargetKind(formatId);
      // The producer's module must be compiled here; its document decodes generically.
      dependencies.capabilities().forProvider(impl).frontendModule(targetKind);
      if (impl.class !== "open") throw new Error(`${formatId}.open is not an Open operation`);
      if (opening.cancelRequested) {
        throw new FormatJobFailure("", "canceled", null);
      }
      opening.status = "dispatching";
      opening.dispatchedAt = now();
      const outcome = await runFormatJob(
        (events) => dispatchFormatOperation(
          impl.operationKey,
          { kind: "opening", openRequestId: opening.openRequestId },
          {},
          events,
          transport,
        ),
        {
          channel,
          performance: performanceContext,
          // A cancel asked for before the Host named the Job is sent now.
          onJob: (jobId) => {
            opening.jobId = jobId;
            opening.acceptedPendingSource = false;
            opening.status = "running";
            if (opening.cancelRequested) {
              void cancelFormatJob(jobId, transport).catch(() => {
                // A cancel that the host refuses leaves the Job to finish; its
                // terminal state is what the caller sees.
              });
            }
          },
          onReading: (reading) => {
            opening.latest = reading;
            if (reading.state === "copyingSource") {
              opening.sourceCopyProgress = { state: reading.state,
                completed: reading.completed ?? opening.sourceCopyProgress?.completed,
                total: reading.total ?? opening.sourceCopyProgress?.total };
            } else if (opening.sourceCopyProgress && reading.state !== "succeeded" && reading.state !== "failed" && reading.state !== "canceled") {
              opening.sourceCopyProgress = { ...opening.sourceCopyProgress, state: reading.state };
            }
          },
        },
      );
      const claimed = await claimFormatJobResult(
        outcome.jobId,
        (payload) => withPluginPayloadPerformance(
          performanceContext && { context: performanceContext, jobId: outcome.jobId },
          (performance) => decodeOpenResult(targetKind, payload, performance),
        ),
        transport,
        performanceContext,
      );
      const attachment = claimed.receipt.attachment;
      if (attachment === undefined) {
        throw new Error(`The Open did not attach a Session (${claimed.receipt.disposition})`);
      }
      const accepted = opening.acceptance;
      if (accepted?.kind === "opening") {
        const expected = accepted.sourceAccess;
        const actual = attachment.sourceAccess;
        if (attachment.sourceReference !== accepted.sourceReference || expected.kind !== actual.kind
          || (expected.kind === "capturedCopy" && actual.kind === "capturedCopy"
            && (expected.protocol !== actual.protocol || actual.sizeBytes > expected.limitBytes))) {
          throw new Error("Native attachment differs from its accepted source");
        }
      }
      const worker = attachment.worker;
      if (worker.workerGroupId !== impl.workerGroupId || worker.entryReference !== impl.entryReference) {
        throw new Error("The Open attached a different provider than the accepted selection");
      }
      const overview: DocumentOverview = Object.freeze({
        ...claimed.value,
        sessionId: attachment.sessionHandle,
        sourceAccess: attachedSourceAccess(attachment.sourceAccess, origin, claimed.value),
        worker,
      });
      sessions.set(attachment.sessionHandle, {
        handle: attachment.sessionHandle,
        formatId,
        overview,
        worker,
        sourceReference: attachment.sourceReference,
        hostSourceAccess: attachment.sourceAccess,
        origin,
        openedFrom,
      });
      opening.status = "succeeded";
      return overview;
    } catch (error) {
      if (opening.acceptedPendingSource && opening.jobId === null) {
        try { await disposePendingSource(opening); } catch { /* Window closure also retires native authority. */ }
      }
      return settleOpening(opening, error);
    } finally {
      if (performanceContext) void flushPerformance();
    }
  }

  /** A focus reply owns no new Job or Session and must never enter dispatch. */
  async function openAcceptedSource(
    opening: OpeningRecord,
    formatId: FormatId,
    origin: SourceOrigin,
    openedFrom: SessionRecord["openedFrom"] = null,
  ): Promise<SourceOpenResult> {
    try {
      const accepted = opening.acceptance;
      if (!accepted) throw new Error("Native source acceptance is missing");
      switch (accepted.kind) {
        case "opening":
          return { kind: "opened", overview: await openTracked(opening, formatId, origin, openedFrom) };
        case "focusSession": {
          const attachment = accepted.attachment;
          const existing = session(attachment.sessionHandle);
          if (existing.sourceReference !== attachment.sourceReference
            || existing.worker.workerGroupId !== attachment.worker.workerGroupId
            || existing.worker.entryReference !== attachment.worker.entryReference
            || existing.worker.epochReference !== attachment.worker.epochReference
            || !sameHostSourceAccess(existing.hostSourceAccess, attachment.sourceAccess)) {
            throw new Error("Native focus returned another source or different copy facts");
          }
          opening.status = "succeeded";
          return accepted;
        }
        default:
          return unexpectedSource(accepted);
      }
    } catch (error) { return settleOpening(opening, error); }
  }

  function openingSnapshot(opening: OpeningRecord): OpenAttemptSnapshot {
    const latest = opening.latest;
    const status: OpenAttemptSnapshot["status"] = opening.status === "selecting"
      ? "selecting"
      : opening.status === "dispatching"
        ? "queued"
        : opening.status === "running"
          ? latest === null || latest.state === "queued"
            ? "queued"
            : latest.state === "canceling"
              ? "canceling"
              : latest.state === "succeeded" || latest.state === "failed" || latest.state === "canceled"
                ? latest.state
                : "running"
          : opening.status;
    const reading = status === "running" || status === "canceling";
    const failure = opening.failure ?? latest?.failureCode;
    const producer = opening.implementation === null
      ? null
      : dependencies.capabilities().providerModule(opening.implementation.workerGroupId)?.descriptor ?? null;
    return {
      openRequestId: opening.openRequestId,
      ...(producer === null
        ? {}
        : { plugin: { pluginId: producer.pluginId, workerGroupId: producer.providerId } }),
      status,
      ...(opening.sourceCopyProgress ? { sourceCopyProgress: opening.sourceCopyProgress } : {}),
      progress: reading && latest !== null && latest.state !== "copyingSource"
        ? {
            phase: status === "canceling"
              ? "canceling"
              : OPEN_PHASES[latest.phase ?? ""] ?? "capturingMetadata",
            completedUnits: Number(latest.completed ?? "0"),
            ...(latest.total === undefined ? {} : { totalUnits: Number(latest.total) }),
            cancelRequested: opening.cancelRequested,
            deadlineExceeded: false,
            sealed: false,
            elapsedMillis: Math.max(0, Math.round(now() - (opening.dispatchedAt ?? now()))),
            retainedBytes: 0,
            reservedRetainedBytes: 0,
            workingBytes: 0,
            accountedHighWaterBytes: 0,
            // The Worker reports no byte ledger for an Open yet; an unread
            // value stays unread rather than becoming zero.
            metadataSourceReadBytes: null,
            witnessedSubjects: 0,
            providerPaths: 0,
            opaqueHandles: 0,
            inFlightBlockingTasks: 0,
            openSubjects: 0,
            outstandingReservations: 0,
          }
        : null,
      ...(opening.sourceName === null ? {} : { sourceName: opening.sourceName }),
      ...(failure === undefined || failure === null ? {} : { failure }),
    };
  }

  async function sessionIsLive(handle: string): Promise<boolean> {
    try {
      const presentation = validateWire(
        await host<unknown>("read_session_presentation", { sessionHandle: handle }),
        validateSessionPresentationResponse,
        "Session presentation",
      );
      const existing = sessions.get(handle);
      return presentation.state === "live" && existing !== undefined
        && sameHostSourceAccess(existing.hostSourceAccess, presentation.sourceAccess);
    } catch {
      return false;
    }
  }

  function workspaceEntry(rootId: string, entryId: string): { cache: WorkspaceCache; entry: WorkspaceEntry } {
    const cache = workspaces.get(rootId);
    const entry = cache?.entries.get(entryId);
    if (!cache || !entry) throw new Error("That Workspace entry is not listed in this Window");
    return { cache, entry };
  }

  function rememberWorkspacePage(rootId: string, generation: number, items: readonly WorkspaceEntry[]): void {
    const cache = workspaces.get(rootId);
    if (!cache) return;
    if (cache.generation !== null && generation < cache.generation) return;
    if (cache.generation !== generation) { cache.entries.clear(); cache.generation = generation; }
    for (const item of items) cache.entries.set(item.entryId, item);
  }

  function rememberRoot(root: WorkspaceRoot): void {
    if (!workspaces.has(root.rootId)) workspaces.set(root.rootId, { root, entries: new Map(), generation: null });
  }

  /** Decode one Root picker or Mounted Root reply, registering a caller-bound Root. */
  function workspaceRootPickResult(value: unknown): WorkspaceRootPickResult {
    const response = validateWire(value, validatePickWorkspaceRootResponse, "Native Workspace Root open");
    switch (response.kind) {
      case "canceled":
        return { kind: "canceled" };
      case "boundCaller": {
        const root = decodeWorkspaceRoot(response.root);
        rememberRoot(root);
        return { kind: "boundCaller", root };
      }
      case "focusedExisting":
      case "openedWindow":
        return { kind: response.kind, windowId: response.windowId };
    }
  }

  function workspaceRootOpenResult(value: unknown): MountedRootOpenResult {
    const result = workspaceRootPickResult(value);
    if (result.kind === "canceled") throw new Error("Native Workspace Root open returned an invalid response");
    return result;
  }

  // -------------------------------------------------------------------------
  // Generation
  // -------------------------------------------------------------------------

  function generationSnapshot(active: GenerationRecord): GenerationSnapshot {
    const latest = active.latest;
    const tables = active.request.tables;
    const formats = active.request.formats;
    const totalOutputs = latest?.totalOutputs ?? tables.length * formats.length;
    const currentTable = latest?.currentTable !== undefined && (tables as string[]).includes(latest.currentTable)
      ? latest.currentTable as GenerationTable
      : null;
    const currentFormat = latest?.currentFormat !== undefined && (formats as string[]).includes(latest.currentFormat)
      ? latest.currentFormat as GenerationFormat
      : null;
    const outputs: GeneratedOutput[] = active.phase === "completed" && active.published !== null
      ? active.published.outputs.map((output) => ({
          outputId: output.outputReference,
          table: output.table as GenerationTable,
          format: output.format as GenerationFormat,
          rowCount: output.rowCount,
          bytes: output.byteCount,
          displayPath: `${active.destinationDisplayPath}/${output.relativeDisplayPath}`,
          targetKind: requiredTargetKind(builtFormat(output.format, "Generated output")),
        }))
      : [];
    return {
      jobId: active.generationId,
      plugin: { ...active.plugin },
      phase: active.phase,
      scaleFactor: active.request.scaleFactor,
      tables: [...tables],
      formats: [...formats],
      formatOptions: structuredClone(active.request.formatOptions),
      directoryName: active.request.directoryName,
      destinationDisplayPath: active.destinationDisplayPath,
      currentTable: currentTable !== null && currentFormat !== null ? currentTable : null,
      currentFormat: currentTable !== null && currentFormat !== null ? currentFormat : null,
      rowsWritten: latest?.acknowledgedRows ?? 0,
      completedOutputs: active.phase === "completed" ? totalOutputs : Math.min(latest?.completedOutputs ?? 0, totalOutputs),
      totalOutputs,
      outputs,
      error: active.error === null ? null : { ...active.error },
    };
  }

  function generationPhaseOf(reading: FormatJobReading): GenerationPhase {
    switch (reading.state) {
      case "canceling": return "canceling";
      case "canceled": return "canceled";
      case "failed": return "failed";
      case "succeeded": return "finalizing";
      case "running":
      case "awaitingCredentials":
        return reading.phase === "generating"
          ? "generating"
          : reading.phase === "verifying" || reading.phase === "publishing"
            ? "finalizing"
            : "preparing";
      default: return "preparing";
    }
  }

  function generationFailure(error: unknown): GenerationFailure {
    const code = error instanceof FormatJobFailure ? error.code : null;
    const message = errorMessage(error);
    if (error instanceof FormatJobFailure && error.state === "canceled") {
      return { code: "canceled", message };
    }
    return {
      code: code === "runtimeUnavailable"
        ? "runtimeUnavailable"
        : code === "invalidGenerationRequest"
          ? "invalidRequest"
          : code === "operationInFlight"
            ? "busy"
            : "writeFailed",
      message,
    };
  }

  async function followGeneration(
    active: GenerationRecord,
    dispatch: Parameters<typeof runFormatJob>[0],
  ): Promise<void> {
    try {
      const outcome = await runFormatJob(dispatch, {
        channel,
        onJob: (jobId) => {
          active.jobId = jobId;
          if (active.cancelRequested) {
            void cancelFormatJob(jobId, transport).catch(() => {});
          }
        },
        onReading: (reading) => {
          if (reading.totalOutputs !== undefined
            && reading.totalOutputs !== active.request.tables.length * active.request.formats.length) {
            throw new Error("Generation output total disagrees with selections");
          }
          active.latest = reading;
          active.phase = generationPhaseOf(reading);
        },
      });
      const claimed = await claimFormatJobResult(outcome.jobId, (_payload, result) => {
        if (result.generationResult === undefined) throw new Error("The generation published no result envelope");
        return result.generationResult;
      }, transport);
      const published = claimed.receipt.publishedGeneration;
      if (published === undefined || published.generationId !== active.generationId) {
        throw new Error("The generation receipt named no published outputs");
      }
      const remainingTables = new Set<string>(active.request.tables);
      const outputIds = new Set<string>();
      for (const output of published.outputs) {
        const displayPath = `${active.destinationDisplayPath}/${output.relativeDisplayPath}`;
        if (!remainingTables.delete(output.table) || output.format !== active.request.formats[0]
          || outputIds.has(output.outputReference) || displayPath.length > 4096 || displayPath.includes("\0")) {
          throw new Error("Generation publication disagrees with the accepted request");
        }
        outputIds.add(output.outputReference);
      }
      if (remainingTables.size !== 0) throw new Error("Generation publication is incomplete");
      active.published = published;
      active.phase = "completed";
    } catch (error) {
      active.error = generationFailure(error);
      active.phase = active.error.code === "canceled" ? "canceled" : "failed";
    }
  }

  const generator: GeneratorApi = BUILD_GENERATOR ? {
    async getGenerationState() {
      return generation === null ? null : generationSnapshot(generation);
    },
    async pickGenerationDirectory() {
      const response = validateWire(
        await host<unknown>("pick_generation_directory"),
        validatePickGenerationDirectoryResponse,
        "Native generation directory picker",
      );
      if (response.kind === "canceled") return null;
      pickedDirectories.set(response.directory.directoryId, response.directory);
      return response.directory;
    },
    async startGeneration(input) {
      const request = validateGenerationRequest(input);
      if (generation !== null && (generation.phase === "preparing" || generation.phase === "generating"
        || generation.phase === "finalizing" || generation.phase === "canceling")) {
        throw new Error("A generation is already running in this Window");
      }
      const format = request.formats[0];
      if (format === undefined || request.formats.length !== 1) {
        throw new Error("A generation writes exactly one format");
      }
      const impl = await newImplementation(format, "generate");
      if (impl.class !== "generation") throw new Error(`${format}.generate is not a Generation operation`);
      const plugin = {
        pluginId: dependencies.capabilities().forProvider(impl)
          .frontendModule(requiredTargetKind(format)).descriptor.pluginId,
        workerGroupId: impl.workerGroupId,
      };
      const destinationRoot = request.destination.kind === "workspace"
        ? workspaces.get(request.destination.rootId)?.root.displayPath
        : pickedDirectories.get(request.destination.directoryId)?.displayPath;
      if (destinationRoot === undefined) throw new Error("The generation destination is not known to this Window");
      const active: GenerationRecord = {
        generationId: createGenerationId(),
        plugin,
        jobId: null,
        request,
        destinationDisplayPath: `${destinationRoot}/${request.directoryName}`,
        latest: null,
        phase: "preparing",
        published: null,
        error: null,
        cancelRequested: false,
      };
      // The Job follows its own Channel; the caller waits only for the dispatch reply.
      let dispatching = false;
      let settleDispatch!: { resolve(dispatched: FormatDispatchResponse): void; reject(error: unknown): void };
      const dispatchReply = new Promise<FormatDispatchResponse>((resolve, reject) => {
        settleDispatch = { resolve, reject };
      });
      const followed = followGeneration(active, async (events) => {
        dispatching = true;
        try {
          const dispatched = await dispatchFormatGeneration({
            operationKey: impl.operationKey,
            workerGroupId: impl.workerGroupId,
            generationId: active.generationId,
            destination: request.destination,
            directoryName: request.directoryName,
            privatePayload: {
              scaleFactor: request.scaleFactor,
              tables: request.tables,
              formats: request.formats,
              formatOptions: request.formatOptions,
            },
          }, events, transport);
          settleDispatch.resolve(dispatched);
          return dispatched;
        } catch (error) {
          settleDispatch.reject(error);
          throw error;
        }
      });
      await Promise.race([dispatchReply, followed.then(() => {
        // A follow that ended without dispatching never reached the host.
        if (!dispatching) throw new Error(active.error?.message ?? "The generation was not dispatched");
      })]);
      generation = active;
      return generationSnapshot(active);
    },
    async cancelGeneration(jobId) {
      if (generation === null || generation.generationId !== jobId) {
        throw new Error("That generation is not running in this Window");
      }
      const active = generation;
      active.cancelRequested = true;
      // Before the Host names the Job, the cancel is sent once it does.
      if (active.jobId !== null) await cancelFormatJob(active.jobId, transport);
      if (active.phase === "preparing" || active.phase === "generating" || active.phase === "finalizing") {
        active.phase = "canceling";
      }
      return generationSnapshot(active);
    },
    async openGeneratedTarget(jobId, outputId, openRequestId) {
      if (generation === null || generation.generationId !== jobId || generation.published === null) {
        throw new Error("That generation has no published outputs in this Window");
      }
      const output = generation.published.outputs.find((candidate) => candidate.outputReference === outputId);
      if (output === undefined) throw new Error("That generated output is not part of the published generation");
      const formatId = builtFormat(output.format, "Generated output");
      const opening = trackOpening(openRequestId, output.relativeDisplayPath.split("/").pop() ?? null);
      try {
        const impl = await selectOpenImplementation(opening, formatId);
        await acceptNativeSource(opening, () => host("accept_published_generation_output", {
          request: {
            operationKey: impl.operationKey, workerGroupId: impl.workerGroupId, outputReference: outputId, openRequestId,
          } satisfies PublishedGenerationOutputRequest,
        }));
      } catch (error) {
        settleOpening(opening, error);
      }
      return openTracked(opening, formatId);
    },
    async revealGenerationDirectory(jobId) {
      if (generation === null || generation.generationId !== jobId) {
        throw new Error("That generation is not known to this Window");
      }
      await host("reveal_published_generation", {
        request: { generationId: jobId } satisfies PublishedGenerationDirectoryRequest,
      });
    },
  } : {
    getGenerationState: async () => null,
    pickGenerationDirectory: async () => null,
    startGeneration: async () => { throw new Error("Generate is not in this application build"); },
    cancelGeneration: async () => { throw new Error("Generate is not in this application build"); },
    openGeneratedTarget: async () => { throw new Error("Generate is not in this application build"); },
    revealGenerationDirectory: async () => { throw new Error("Generate is not in this application build"); },
  };

  async function disposePendingSource(opening: OpeningRecord): Promise<void> {
    validateWire(await host<unknown>("cancel_local_open_source", {
      request: { openRequestId: opening.openRequestId } satisfies LocalOpenSourceCancelRequest,
    }), validateLocalOpenSourceCancelResponse, "Native source cancellation");
    opening.acceptedPendingSource = false;
  }

  /** Acceptance may have installed a source even if its reply is lost or refused. */
  async function acquiringNativeSource<T>(opening: OpeningRecord, acquire: () => Promise<T>): Promise<T> {
    if (opening.cancelRequested) throw new FormatJobFailure("", "canceled", null);
    opening.sourceAcquisitionPending = true;
    try {
      return await acquire();
    } catch (error) {
      try { await disposePendingSource(opening); } catch { /* Preserve the original refusal; owner close also fences acquisition. */ }
      throw error;
    } finally { opening.sourceAcquisitionPending = false; }
  }

  async function acceptNativeSource(opening: OpeningRecord, acquire: () => Promise<unknown>): Promise<void> {
    await acquiringNativeSource(opening, async () => {
      await acquire();
      opening.acceptedPendingSource = true;
      if (opening.cancelRequested) throw new FormatJobFailure("", "canceled", null);
    });
  }

  async function acceptTypedNativeSource(opening: OpeningRecord, acquire: () => Promise<unknown>): Promise<void> {
    await acquiringNativeSource(opening, async () => {
      const accepted = validateWire(await acquire(), validateSourceAcceptance, "Native source acceptance");
      if (accepted.kind === "opening" && accepted.openRequestId !== opening.openRequestId) {
        throw new Error("Native acceptance returned another Opening");
      }
      opening.acceptance = accepted;
      opening.acceptedPendingSource = accepted.kind === "opening";
      if (opening.cancelRequested) throw new FormatJobFailure("", "canceled", null);
    });
  }

  async function chooseNativeSource(opening: OpeningRecord, request: LocalOpenSourceRequest): Promise<Extract<LocalOpenSourceResponse, { kind: "accepted" }> | null> {
    return acquiringNativeSource(opening, async () => {
      const raw = validateWire(await host<unknown>("pick_local_open_source", { request }),
        validateLocalOpenSourceResponse, "Native source picker");
      if (raw.kind === "canceled") { opening.status = "canceled"; return null; }
      if (raw.kind === "notRecognized") throw new Error(`${raw.displayPath} is not a selected source`);
      if (raw.kind === "unavailable") throw new Error(`${raw.displayPath} could not be read (${raw.code})`);
      opening.acceptedPendingSource = true;
      if (opening.cancelRequested) {
        await disposePendingSource(opening);
        opening.status = "canceled";
        return null;
      }
      const expected = request.kind === "file" ? "standaloneFile"
        : request.kind === "directory" ? "tableRoot" : "tableRootWithMetadata";
      if (raw.selection !== expected) throw new Error("Native picker returned another source selection kind");
      return raw;
    });
  }

  async function pickSourceWithIntent(
    intent: "explicit" | "localFiles",
    openRequestId: string,
    kind: LocalOpenSourceRequest["kind"],
    formats: readonly FormatId[],
    presentingWindow?: string,
    workerGroupId?: string,
  ): Promise<PickResult> {
    const opening = trackOpening(openRequestId, null);
    let accepted: Extract<LocalOpenSourceResponse, { kind: "accepted" }>;
    const selections = new Map<FormatId, QualifiedFunctionImplementation>();
    try {
      const capabilities = dependencies.capabilities();
      for (const format of formats) {
        if (opening.cancelRequested) break;
        if (intent === "localFiles") {
          const projection = capabilities.capability(requiredFunction(format, "open"));
          if (!isRequestableCallability(projection.callability)) continue;
          const module = capabilities.frontendModule(requiredTargetKind(format));
          if (!opensLocalFile(selectedManifestForPlugin(module.descriptor.pluginId))) continue;
        }
        let selected: QualifiedFunctionImplementation;
        try {
          selected = await newImplementation(format, "open", workerGroupId);
        } catch (error) {
          // A producer can lose Callability during native default resolution.
          // Do not catch malformed native choices, transport errors or mismatches.
          if (intent === "localFiles" && error instanceof FormatFrontendError && error.code === "functionUnavailable") continue;
          throw error;
        }
        if (intent === "localFiles") {
          const module = dependencies.capabilities().forProvider(selected).frontendModule(requiredTargetKind(format));
          if (!opensLocalFile(selectedManifestForPlugin(module.descriptor.pluginId))) {
            throw new Error("The native plugin choice does not provide a local-file Open");
          }
        }
        selections.set(format, selected);
      }

      if (opening.cancelRequested) {
        opening.status = "canceled";
        return { canceled: true, file: null };
      }
      if (intent === "localFiles" && selections.size === 0) {
        throw new FormatFrontendError("functionUnavailable", "No selected local-file Open is requestable");
      }
      const raw = await chooseNativeSource(opening, {
        openRequestId, kind,
        operationKeys: Object.fromEntries([...selections].map(([format, selected]) => [format, selected.operationKey])),
        workerGroupIds: Object.fromEntries([...selections].map(([format, selected]) => [format, selected.workerGroupId])),
        ...(presentingWindow === undefined ? {} : { presentingWindow }),
      });
      if (raw === null) return { canceled: true, file: null };
      accepted = raw;
    } catch (error) {
      settleOpening(opening, error);
    }
    try {
      const formatId = builtFormat(accepted.formatId, "Picked source");
      opening.implementation = selections.get(formatId) ?? null;
      if (opening.implementation === null) throw new Error("The picker accepted an unselected format");
      opening.sourceName = accepted.displayName || null;
      return { canceled: false, file: await openTracked(opening, formatId) };
    } catch (error) {
      if (opening.acceptedPendingSource && opening.jobId === null) {
        try { await disposePendingSource(opening); } catch { /* Owner closure retires native authority. */ }
      }
      settleOpening(opening, error);
    }
  }

  // -------------------------------------------------------------------------
  // The API
  // -------------------------------------------------------------------------

  return {
    generator,

    async pickWorkspaceRoot(): Promise<WorkspaceRootPickResult> {
      return workspaceRootPickResult(await host<unknown>("pick_local_workspace_root"));
    },

    async openMountedRoot(mountId: string, disposition: OpenRootDisposition = "focusOrOpen"): Promise<MountedRootOpenResult> {
      if (mountId.length === 0) throw new Error("Mounted Root identity is required");
      return workspaceRootOpenResult(await host<unknown>("open_mounted_root", {
        mountId, disposition: disposition satisfies WireOpenRootDisposition,
      }));
    },

    async getWindowWorkspaceRoot(): Promise<WorkspaceRoot | null> {
      const raw = await host<unknown>("get_window_workspace_root");
      if (raw == null) return null;
      const root = decodeWorkspaceRoot(raw);
      rememberRoot(root);
      return root;
    },

    async listWorkspaceEntries(rootId: string, parentEntryId: string | undefined, cursor: string | undefined, limit: number): Promise<WorkspaceEntryPage> {
      const page = decodeWorkspaceEntryPage(
        await host<unknown>("list_workspace_entries", {
          rootId,
          parentEntryId: parentEntryId ?? null,
          cursor: cursor ?? null,
          limit,
        }),
        rootId,
        parentEntryId,
      );
      rememberWorkspacePage(rootId, page.generation, page.items);
      return page;
    },

    async recognizeWorkspaceEntries(rootId: string, generation: number): Promise<WorkspaceEntryRecognitionBatch> {
      const batch = decodeWorkspaceEntryRecognitionBatch(
        await host<unknown>("recognize_workspace_entries", { rootId, generation, limit: 16 }),
        rootId,
        generation,
      );
      rememberWorkspacePage(rootId, batch.generation, batch.items);
      return batch;
    },

    async removeWorkspaceRoot(rootId: string): Promise<boolean> {
      const raw = await host<unknown>("remove_workspace_root", { rootId });
      if (typeof raw !== "boolean") throw new Error("Native Workspace Root removal returned an invalid response");
      if (raw) workspaces.delete(rootId);
      return raw;
    },

    async activateBrowserSelection(selection: BrowserOpenSelection, openRequestId: string, copy?: BrowserSourceRequest["copy"]): Promise<SourceOpenResult> {
      if (copy && selection.kind !== "currentNameBinding") throw new Error("unsupportedPath");
      const target = validateWire(await host<unknown>("describe_browser_selection", { selection }), validateBrowserOpenTarget, "Browser Open target");
      if (target.entry.recognition.kind !== "candidates" || target.entry.recognition.candidates.length !== 1) {
        throw new Error("storageBrowserOpenUnavailable");
      }
      const formatId = builtFormat(target.entry.recognition.candidates[0].formatId, "Browser entry");
      const root = decodeWorkspaceRoot(await host<unknown>("get_window_workspace_root"));
      if (root.rootId !== target.root) throw new Error("storageBrowserEntryChanged");
      const opening = trackOpening(openRequestId, target.entry.name.display);
      try {
        const chosen = await newImplementation(formatId, "open");
        opening.implementation = chosen;
        if (opening.cancelRequested) throw new FormatJobFailure("", "canceled", null);
        const descriptor = dependencies.capabilities().forProvider(chosen).frontendModule(requiredTargetKind(formatId)).descriptor;
        const manifest = selectedManifestForPlugin(descriptor.pluginId);
        // Metadata-file pickers need an additional held-entry selection seam.
        if (!manifest || manifest.open.picker === "tableWithMetadata") throw new Error("storageBrowserOpenUnavailable");
        await acceptTypedNativeSource(opening, () => host("accept_browser_entry_source", {
          request: { workerGroupId: chosen.workerGroupId, operationKey: chosen.operationKey, openRequestId, selection,
            ...(copy ? { copy } : {}),
          } satisfies BrowserSourceRequest,
        }));
      } catch (error) { settleOpening(opening, error); }
      const origin: SourceOrigin = root.remote === undefined ? { kind: "local" } : { kind: "remote", facts: root.remote };
      return openAcceptedSource(opening, formatId, origin);
    },

    async activateWorkspaceEntry(
      rootId: string,
      entryId: string,
      mode: "focusOrOpen" | "fresh",
      openRequestId: string,
      workerGroupId?: string,
    ): Promise<WorkspaceActivation> {
      const { cache, entry } = workspaceEntry(rootId, entryId);
      if (entry.recognition.status !== "candidate") {
        throw new Error("That Workspace entry is not a recognized source");
      }
      const formatId = builtFormat(entry.recognition.targetKind, "Workspace entry");
      const origin: SourceOrigin = cache.root.remote === undefined
        ? { kind: "local" }
        : { kind: "remote", facts: cache.root.remote };
      const opening = trackOpening(openRequestId, entry.name);
      let chosen: QualifiedFunctionImplementation;
      try {
        chosen = await newImplementation(formatId, "open", workerGroupId);
        if (opening.cancelRequested) throw new FormatJobFailure("", "canceled", null);
      } catch (error) { settleOpening(opening, error); }
      let plan: ReturnType<typeof workspaceSourcePlan>;
      try {
        const descriptor = dependencies.capabilities().forProvider(chosen).frontendModule(requiredTargetKind(formatId)).descriptor;
        const manifest = selectedManifestForPlugin(descriptor.pluginId);
        if (!manifest) throw new Error("The selected source plugin has no declaration");
        plan = workspaceSourcePlan(rootId, entry, { targetShape: manifest.targetShape, picker: manifest.open.picker });
      } catch (error) { settleOpening(opening, error); }
      if (mode === "focusOrOpen" && plan.kind === "direct" && plan.mayFocus) {
        const matching = [...sessions.values()].filter((candidate) => (
          candidate.openedFrom?.rootId === rootId && candidate.openedFrom.entryId === entryId
          && candidate.worker.workerGroupId === chosen.workerGroupId
        ));
        const live: SessionRecord[] = [];
        for (const candidate of matching) if (await sessionIsLive(candidate.handle)) live.push(candidate);
        if (opening.cancelRequested) settleOpening(opening, new FormatJobFailure("", "canceled", null));
        if (live.length > 0) {
          openings.delete(openRequestId);
          return { kind: "existing", sessionIds: live.map((candidate) => candidate.handle), sourceRevision: live[0]!.overview.sourceRevision };
        }
      }
      try {
        opening.implementation = chosen;
        if (plan.kind === "metadataPicker") {
          if (cache.root.remote !== undefined || cache.generation === null) throw new Error("Metadata selection requires a listed local directory");
          const accepted = await chooseNativeSource(opening, {
            openRequestId, kind: "tableWithMetadata",
            operationKeys: { [formatId]: chosen.operationKey }, workerGroupIds: { [formatId]: chosen.workerGroupId },
            workspaceEntry: { rootId, entryId, generation: cache.generation },
          });
          if (accepted === null) throw new FormatJobFailure("", "canceled", null);
          if (accepted.formatId !== formatId) {
            await disposePendingSource(opening);
            throw new Error("Native metadata picker returned another format");
          }
          opening.sourceName = accepted.displayName || null;
        } else {
          await acceptNativeSource(opening, () => host("accept_workspace_entry_source", {
            request: {
              operationKey: chosen.operationKey, workerGroupId: chosen.workerGroupId, openRequestId, selection: plan.selection,
            } satisfies WorkspaceSourceRequest,
          }));
        }
      } catch (error) {
        settleOpening(opening, error);
      }
      return { kind: "opened", overview: await openTracked(opening, formatId, origin, { rootId, entryId }) };
    },

    /** One explicit format picker; its Open choice never falls back to another format. */
    async pickSource(
      openRequestId: string,
      kind: LocalOpenSourceRequest["kind"],
      formats: readonly FormatId[],
      presentingWindow?: string,
      workerGroupId?: string,
    ): Promise<PickResult> {
      return pickSourceWithIntent("explicit", openRequestId, kind, formats, presentingWindow, workerGroupId);
    },

    /** Recognize one file among current requestable, declared local-file producers. */
    async pickFileSource(openRequestId: string, formats: readonly FormatId[], presentingWindow?: string): Promise<PickResult> {
      return pickSourceWithIntent("localFiles", openRequestId, "file", formats, presentingWindow);
    },

    async openLatestRevision(sessionId: string, openRequestId: string): Promise<SourceOpenResult> {
      const owner = session(sessionId);
      const opening = trackOpening(openRequestId, owner.overview.sourceName);
      try {
        await selectOpenImplementation(opening, owner.formatId, owner.worker.workerGroupId);
        await acceptTypedNativeSource(opening, () => host("reopen_session_source", {
          request: { sessionHandle: owner.handle, openRequestId } satisfies SessionSourceReopenRequest,
        }));
      } catch (error) {
        settleOpening(opening, error);
      }
      return openAcceptedSource(opening, owner.formatId, owner.origin, owner.openedFrom);
    },

    async getOpenRequests(openRequestIds: string[]): Promise<OpenAttemptSnapshot[]> {
      pruneOpenings(new Set(openRequestIds));
      return openRequestIds.flatMap((id) => {
        const opening = openings.get(id);
        return opening ? [openingSnapshot(opening)] : [];
      });
    },

    async cancelOpenRequest(openRequestId: string): Promise<"accepted" | "alreadyRequested" | "tooLate" | "notRegistered"> {
      const opening = openings.get(openRequestId);
      if (!opening) return "notRegistered";
      if (opening.status === "succeeded" || opening.status === "failed" || opening.status === "canceled") return "tooLate";
      if (opening.cancelRequested) return "alreadyRequested";
      opening.cancelRequested = true;
      if (opening.jobId !== null) {
        const disposition = await cancelFormatJob(opening.jobId, transport);
        return disposition === "notFound" || disposition === "unavailable" || disposition === "unspecified"
          ? "tooLate"
          : "accepted";
      }
      if (opening.sourceAcquisitionPending || opening.acceptedPendingSource) {
        try { await disposePendingSource(opening); } catch { /* Retain intent; recheck after the chooser returns. */ }
      }
      // The Job is sent its cancel once the Host names it.
      return "accepted";
    },

    async closeInspectionSession(sessionId: string): Promise<boolean> {
      sessions.delete(sessionId);
      return closeFormatSession(sessionId, transport);
    },

    /** Whether one Session Handle is still attached in this Window's data layer. */
    hasSession(sessionId: string): boolean {
      return sessions.has(sessionId);
    },

    // ----- Inspection Document -----------------------------------------------

    /**
     * One operation a Session's document names, as private JSON: a retained
     * projection (a page, a table window, an outline listing or a custom
     * block's account), or, for a page the reader opened explicitly, a live
     * read. Its class is the directory's, never the caller's guess.
     */
    async readDocumentOperation(
      sessionId: string,
      operation: DocumentOperationRef,
      admits: "retainedProjection" | "page",
    ): Promise<unknown> {
      const owner = session(sessionId);
      const impl = documentImplementation(owner, operation,
        admits === "page" ? ["retainedProjection", "liveRead"] : ["retainedProjection"]);
      if (impl.class === "retainedProjection") {
        return projectRetainedFormatEvidence(impl.operationKey, owner.handle, operation.request, transport);
      }
      const outcome = await runFormatJob(
        (events) => dispatchFormatOperation(impl.operationKey, { kind: "session", sessionHandle: owner.handle },
          operation.request, events, transport),
        { channel },
      );
      return (await claimFormatJobResult(outcome.jobId, (value) => value, transport)).value;
    },

    /** One window of a document `rows` block, read by its live Function and decoded. */
    async readDocumentRows(
      sessionId: string,
      operation: DocumentOperationRef,
      offset: number,
      limit: number,
    ): Promise<DocumentRowsWindow> {
      requiredNonNegativeInteger(offset, "requested rows window offset");
      if (!Number.isSafeInteger(limit) || limit <= 0 || limit > DOCUMENT_BOUNDS.rowsWindow) {
        throw new Error("The requested rows window is outside its bound");
      }
      const owner = session(sessionId);
      const impl = documentImplementation(owner, operation, ["liveRead"]);
      // A rows read is the Session's data read: its stages are recorded,
      // data-free, under the same operation the performance gates name.
      const performanceContext = enabledPluginPerformanceContext("dataPreview", owner.worker.workerGroupId,
        `preview-read-${++rowsPerformanceSequence}`, owner.worker.epochReference);
      let startedAt: number | undefined;
      if (performanceContext) {
        try { startedAt = pluginPerformanceNow(performanceContext); } catch { /* diagnostics only */ }
      }
      try {
        const outcome = await runFormatJob(
          (events) => dispatchFormatOperation(impl.operationKey, { kind: "session", sessionHandle: owner.handle },
            { request: operation.request, offset, limit } satisfies DocumentRowsRequestV1, events, transport),
          { channel, performance: performanceContext },
        );
        const claimed = await claimFormatJobBinaryResult(outcome.jobId,
          (bytes) => withPluginPayloadPerformance(
            performanceContext && { context: performanceContext, jobId: outcome.jobId },
            (performance) => decodeDocumentRowsPayload(bytes, { offset, limit }, "native", performance),
          ), transport, performanceContext);
        if (startedAt !== undefined) {
          armPluginGridPerformance(performanceContext, { key: outcome.jobId, jobId: outcome.jobId },
            startedAt, claimed.value.table);
        }
        return claimed.value;
      } finally {
        if (performanceContext) void flushPerformance();
      }
    },

    /**
     * One window of a `bytes` block's view (ADR-0178), read by the view's
     * declared retained projection or live Function: the Worker-minted request
     * beside a window of the fixed grid, decoded against the view's length.
     */
    async readDocumentBytes(
      sessionId: string,
      operation: DocumentOperationRef,
      window: number,
      length: number,
    ): Promise<DocumentBytesWindowV1> {
      requiredNonNegativeInteger(window, "requested byte window");
      const owner = session(sessionId);
      const impl = documentImplementation(owner, operation, ["liveRead", "retainedProjection"]);
      const request = { request: operation.request, window } satisfies DocumentBytesRequestV1;
      if (impl.class === "retainedProjection") {
        const value = await projectRetainedFormatEvidence(impl.operationKey, owner.handle, request, transport);
        return decodeDocumentBytesWindow(value, { window, length });
      }
      const outcome = await runFormatJob(
        (events) => dispatchFormatOperation(impl.operationKey, { kind: "session", sessionHandle: owner.handle },
          request, events, transport),
        { channel },
      );
      return (await claimFormatJobResult(outcome.jobId,
        (value) => decodeDocumentBytesWindow(value, { window, length }), transport)).value;
    },

    // ----- Query -------------------------------------------------------------

    async runQuery(
      sessionId: string,
      input: RunInput,
      observer?: QueryOperationObserver,
    ): Promise<QueryRun> {
      const { sql } = input;
      const owner = session(sessionId);
      const functionId = requiredFunction(owner.formatId, "query");
      const impl = implementation(functionId, owner.worker);
      if (impl.class !== "engineExecution") throw new Error(`${functionId} is not a Query operation`);
      if (queries.has(sessionId)) throw new Error("A Query is already running for this Session");
      let resolveJobReady!: (jobId: string | null) => void;
      const jobReady = new Promise<string | null>((resolve) => { resolveJobReady = resolve; });
      const attemptId = observer?.attemptId ?? `native-query-${++querySequence}`;
      const performanceContext = enabledPluginPerformanceContext(
        "query", owner.worker.workerGroupId, attemptId, owner.worker.epochReference,
      );
      const active: QueryRecord = {
        attemptId,
        performanceContext,
        jobId: null,
        jobReady,
        resolveJobReady,
        cancelRequested: false,
        cancelPromise: null,
        cancelStartedAt: null,
        cancelControlRecorded: false,
        phase: "running",
        stop: null,
      };
      const targetBinding: RunTargetBinding = runTargetBindingForOverview(owner.overview);
      const declaresQuery = producerModule(owner).descriptor.capabilities.includes("query");
      // The segment's head restates the accepted statement, the Session's
      // Revision and the Run Input; a segment of another Run is refused.
      const reader = (runId: string, engineVersion: string, envelope: RunEvidenceExpectation["envelope"]) =>
        new RunEvidenceReader({
          origin: "native", runId, sql, targetRevision: targetBinding.sourceRevision,
          captureProfile: input.captureProfile, engineVersion, envelope,
        });
      /**
       * A failed or canceled Run's evidence-only result: its envelope and
       * segment, claimed once; `null` when it cannot be read or the Run Tab
       * released it. The Run then ends as its Worker reported it.
       */
      const claimLeftEvidence = async (jobId: string): Promise<RunEvidence | null> => {
        active.phase = "claiming";
        // The Run's state is already known: from here it settles as its
        // Worker reported it, whatever happens to that Worker (#654 Q5).
        if (active.stop !== "release") observer?.onDelivering?.();
        try {
          const claimed = await claimFormatJobSegmentedResult(jobId, {
            results: false,
            decode(result) {
              const queryRun = result.queryRun;
              if (queryRun === undefined || queryRun.runId !== result.workerJobId || queryRun.resultCoverage !== undefined) {
                throw new Error("Query Run envelope does not name this Job's evidence");
              }
              if (!declaresQuery) throw new Error("This plugin does not provide Query results");
              if (queryRun.engine.version.availability !== "available") {
                throw new Error("Query Run envelope names no engine version");
              }
              return { queryRun, engineVersion: queryRun.engine.version.version };
            },
            evidence: ({ queryRun, engineVersion }, result) => evidenceSink(reader(result.workerJobId, engineVersion, queryRun)),
            stopped: () => active.stop,
          }, transport, performanceContext);
          // Released: the Run Tab closed and nothing it left is read.
          return claimed?.evidence ?? null;
        } catch {
          // Unreadable evidence leaves the Run as its Worker reported it.
          return null;
        }
      };
      queries.set(sessionId, active);
      let settlement: "completed" | "canceled" | "failed" = "failed";
      try {
        const startedAt = now();
        let outcome: FormatJobOutcome;
        try {
          outcome = await runFormatJob(
            (events) => dispatchFormatQuery(functionId, owner.handle, {
              sql, captureProfile: input.captureProfile,
            } satisfies QueryRequestV1, events, transport),
            {
              channel, performance: performanceContext,
              onJob(jobId) {
                active.jobId = jobId;
                if (active.cancelRequested) requestQueryCancel(active);
                active.resolveJobReady(jobId);
                observer?.onAccepted?.(jobId);
              },
              onReading(reading) {
                const progress = queryJobReading(reading);
                if (progress) observer?.onProgress(progress);
              },
            },
          );
        } catch (error) {
          if (!(error instanceof FormatJobFailure) || error.jobId !== active.jobId) throw error;
          // A failed or canceled Run that kept partial evidence leaves it to
          // claim (ADR-0181 decision 3): its state is the Worker's, and its
          // plan phases and metrics are read as a succeeded Run's are.
          const evidence = error.resultAvailable ? await claimLeftEvidence(error.jobId) : null;
          if (error.state === "canceled") throw new QueryCanceledError(evidence);
          throw evidence ? new QueryFailedWithEvidence(error, evidence) : error;
        }
        // A cancel that reached the Query after its Results were in stopped
        // only its capture: the Worker kept the Run Succeeded, and so does
        // the Workbench (ADR-0180 decision 11, #653 Q8).
        const durationMs = Math.max(0, Math.round(now() - startedAt));
        active.phase = "claiming";
        // The header's projection and the Run built from it are one model
        // reading, though the segment's delivery comes between them.
        const payloadScope = openPluginPayloadPerformance(
          performanceContext && { context: performanceContext, jobId: outcome.jobId });
        try {
          const claimed = await claimFormatJobSegmentedResult(outcome.jobId, {
            results: true,
            decode(result) {
              const queryRun = result.queryRun;
              if (queryRun === undefined || queryRun.runId !== result.workerJobId) {
                throw new Error("Query Run envelope does not name this Job");
              }
              if (!declaresQuery) throw new Error("This plugin does not provide Query results");
              // The Worker restates the accepted statement and Session Revision; a
              // result computed for another Job, statement or Revision is refused.
              const frame = decodeQueryRunPayload(result.payload, {
                runId: result.workerJobId,
                sql,
                targetRevision: targetBinding.sourceRevision,
              }, payloadScope.sample);
              return { frame, queryRun, bytes: result.encodedPayloadBytes };
            },
            evidence: ({ frame, queryRun }, result) => evidenceSink(reader(result.workerJobId, frame.header.engineVersion, queryRun)),
            stopped: () => active.stop,
            // The Results decoded: from here its Worker's loss no longer
            // fails the Run (#654 Q5); a refused acknowledgement still does.
            onDelivering: () => observer?.onDelivering?.(),
          }, transport, performanceContext);
          settlement = "completed";
          // The Run Tab closed: the Job was released and nothing of it is
          // published; the Run ends Succeeded, a record only (#654 D9).
          if (claimed === null) throw new QueryReleasedError(outcome.jobId, durationMs);
          const { frame, queryRun, bytes } = claimed.value;
          return measurePluginPerformance(payloadScope.sample, "pluginModel", () => queryRunFromPayload(frame, {
            runId: outcome.jobId,
            durationMs,
            sql,
            targetBinding,
            providerId: owner.worker.workerGroupId,
            settings: queryRun.settings,
            resources: queryRun.resources,
            evidence: claimed.evidence,
          }, bytes));
        } finally {
          payloadScope.close();
        }
      } catch (error) {
        if (error instanceof FormatJobFailure && error.state === "canceled") {
          settlement = "canceled";
          throw new QueryCanceledError();
        }
        if (error instanceof QueryCanceledError) settlement = "canceled";
        throw error;
      } finally {
        if (active.cancelStartedAt !== null) {
          observePluginPerformance(performanceContext, "cancelDrain", active.cancelStartedAt, {
            ...(active.jobId === null ? {} : { jobId: active.jobId }),
            outcome: settlement === "canceled" ? "canceled" : "failed",
            ...(settlement === "canceled" ? {} : { safeCode: settlement === "completed" ? "tooLate" : "notCanceled" }),
          });
        }
        void flushPerformance();
        active.resolveJobReady(null);
        if (queries.get(sessionId) === active) queries.delete(sessionId);
      }
    },

    async cancelQuery(sessionId: string, attemptId: string): Promise<QueryCancelDisposition> {
      const active = queries.get(sessionId);
      if (!active || active.attemptId !== attemptId) return "notRegistered";
      // The Run ended: a cancel now stops only its evidence's delivery, which
      // keeps what arrived (ADR-0181 decision 5). Nothing reaches the Host.
      if (active.phase === "claiming") {
        active.stop ??= "keep";
        return "accepted";
      }
      active.cancelStartedAt ??= pluginPerformanceNow(active.performanceContext);
      const controlStartedAt = active.cancelStartedAt;
      const recordControl = (accepted: boolean) => {
        if (active.cancelControlRecorded) return;
        active.cancelControlRecorded = true;
        observePluginPerformance(active.performanceContext, "cancelControl", controlStartedAt, {
          ...(active.jobId === null ? {} : { jobId: active.jobId }),
          calls: 1,
          outcome: accepted ? "observed" : "failed",
          ...(accepted ? {} : { safeCode: "tooLate" }),
        });
        void flushPerformance();
      };
      active.cancelRequested = true;
      await active.jobReady;
      const pending = requestQueryCancel(active);
      if (!pending) {
        recordControl(false);
        return "tooLate";
      }
      const accepted = queryCancelAccepted(await pending);
      recordControl(accepted);
      if (!accepted && claiming(active) && queries.get(sessionId) === active) {
        // Too late for the execution, in time for its delivery.
        active.stop ??= "keep";
        return "accepted";
      }
      return accepted ? "accepted" : "tooLate";
    },

    /**
     * The Run's Tab closed (ADR-0180 decision 6): whatever the Query's phase,
     * its claim fetches nothing more and discards the Job's result instead
     * of acknowledging it (ADR-0181 decision 5, #654 D9).
     */
    releaseQuery(sessionId: string, attemptId: string): void {
      const active = queries.get(sessionId);
      if (active?.attemptId === attemptId) active.stop = "release";
    },
  };
}

export type NativeInspectorApi = ReturnType<typeof createNativeInspectorApi>;

/**
 * The Worker's Open result, decoded through the same document decoder the
 * Browser Mock is held to. The Session Handle is not known until the receipt
 * attaches, so the identity is validated with a placeholder and replaced by
 * the caller.
 */
function decodeOpenResult(
  targetKind: TargetKind,
  payload: unknown,
  performance?: PluginPayloadPerformance,
): DocumentOverview {
  const decoded = decodeOpenDocument(payload, { targetKind }, performance);
  return measurePluginPerformance(performance, "pluginModel", () => {
    // The decoder's local default is not a Host source classification.
    // Publish access facts only after the result's attachment is admitted.
    const { sourceAccess: _unattachedAccess, ...overview } = decoded;
    return Object.freeze(overview);
  });
}

function unexpectedSource(_value: never): never {
  throw new Error("Native returned an unsupported source kind");
}

function sameHostSourceAccess(expected: HostSessionSourceAccess, actual: HostSessionSourceAccess): boolean {
  switch (expected.kind) {
    case "direct": return actual.kind === "direct";
    case "capturedCopy": return actual.kind === "capturedCopy"
      && expected.protocol === actual.protocol && expected.contentRevision === actual.contentRevision
      && expected.sizeBytes === actual.sizeBytes && expected.lengthBasis === actual.lengthBasis;
    default: return unexpectedSource(expected);
  }
}

/** Complete copy facts come only from the Host attachment, after capture. */
function attachedSourceAccess(access: HostSessionSourceAccess, origin: SourceOrigin, overview: DocumentOverview): SourceAccess {
  switch (access.kind) {
    case "direct": return origin.kind === "local" ? { kind: "local" } : remoteSourceAccess(origin.facts, overview.sourceRevision);
    case "capturedCopy":
      if (access.contentRevision !== overview.sourceRevision || (overview.fileSize !== undefined && access.sizeBytes !== overview.fileSize)) {
        throw new Error("The copy attachment disagrees with the opened Document");
      }
      return access;
    default: return unexpectedSource(access);
  }
}

/**
 * The remote source access a Worker-owned Session presents: the Connection
 * facts the Mount was opened under, and the revision guard the Worker bound
 * the Session to. An object's revision arrives as `etag-<digest>` or
 * `version-<digest>`; any other revision contributes the first twelve hex
 * characters it carries. The fingerprint is a correlation label, not evidence.
 */
function remoteSourceAccess(facts: WorkspaceRootRemoteFacts, sourceRevision: string): SourceAccess {
  const object = /^(etag|version)-([0-9a-f]{12})[0-9a-f]*$/.exec(sourceRevision);
  const embedded = /[0-9a-f]{12}/.exec(sourceRevision);
  const guardStrength: RemoteGuardStrength = object?.[1] === "version" ? "versionQualified" : "etagConditioned";
  const digest = object?.[2] ?? embedded?.[0] ?? fnvFingerprint(sourceRevision);
  return {
    kind: "remote",
    connectionId: facts.connectionId,
    connectionName: facts.connectionName,
    connectionRevision: facts.connectionRevision,
    transport: facts.transport,
    guardStrength,
    revisionFingerprint: `${guardStrength === "versionQualified" ? "version" : "etag"}·${digest}`,
    httpWarning: facts.transport === "httpCleartext",
    targetRevisionId: sourceRevision.length > 0 ? sourceRevision : "unknown",
  };
}

/** Twelve hex characters of a 64-bit FNV-1a over a revision string with no digest of its own. */
function fnvFingerprint(value: string): string {
  let hash = 0xcbf29ce484222325n;
  for (const byte of new TextEncoder().encode(value)) {
    hash ^= BigInt(byte);
    hash = (hash * 0x100000001b3n) & 0xffffffffffffffffn;
  }
  return hash.toString(16).padStart(16, "0").slice(0, 12);
}
