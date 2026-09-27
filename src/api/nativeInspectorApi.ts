import { invoke } from "@tauri-apps/api/core";
import { BUILD_GENERATOR, isBuiltFormatId } from "../buildSelection";
import {
  FormatFrontendError,
  type FormatCapabilities,
  type FormatFunctionId,
} from "../formats/frontend/types";
import {
  formatFunctionId,
  formatIdOfFunction,
  isKnownFormatFunctionId,
  targetKindOfFormat,
  type FormatId,
} from "../formats/frontend/catalog";
import type { QualifiedFunctionImplementation } from "../formats/frontend/directory";
import {
  DEFAULT_INSPECTION_PREVIEW_LIMIT,
  MAX_INSPECTION_PREVIEW_LIMIT,
} from "../shared/previewPolicy";
import type {
  ColumnChunk,
  DocumentOperationRef,
  DocumentRowsWindow,
  FileOverview,
  GeneratedOutput,
  GenerationDirectory,
  GenerationFailure,
  GenerationFormat,
  GenerationPhase,
  GenerationRequest,
  GenerationSnapshot,
  GenerationTable,
  InspectionDataPreview,
  OpenAttemptPhase,
  OpenAttemptSnapshot,
  ParquetPageDetail,
  ParquetPagePage,
  ParquetPreviewScope,
  QueryRun,
  QuickLookAccount,
  QuickLookRequest,
  RowGroup,
  RunTargetBinding,
  TargetKind,
  WorkerPresentationBinding,
  WorkspaceActivation,
  WorkspaceEntry,
  WorkspaceEntryPage,
  WorkspaceEntryRecognitionBatch,
  WorkspaceRoot,
  WorkspaceRootRemoteFacts,
} from "../types";
import type { MountedRootOpenResult, OpenRootDisposition, Page, PickResult, WorkspaceRootPickResult } from "./types";
import {
  DEFAULT_PARQUET_PAGE_LIMIT,
  MAX_PARQUET_PAGE_LIMIT,
  effectiveRequestLimit,
  normalizeWorkerPresentationBinding,
  normalizeWorkspaceEntryPage,
  normalizeWorkspaceEntryRecognitionBatch,
  normalizeWorkspaceRoot,
  record,
  requiredNonNegativeInteger,
  requiredText,
  text,
  validateParquetPreviewScope,
} from "./decode";
import {
  FormatJobFailure,
  claimFormatJobBinaryResult,
  claimFormatJobResult,
  cancelFormatJob,
  cancelFormatSubmission,
  discardFormatJobResult,
  closeFormatSession,
  dispatchFormatGeneration,
  dispatchFormatOperation,
  dispatchFormatQuery,
  formatHostErrorMessage,
  projectRetainedFormatEvidence,
  runFormatJob,
  waitForFormatJobPoll,
  type FormatDispatchResponse,
  type FormatAckDisposition,
  type FormatJobSnapshot,
  type FormatOperationTransport,
  type PublishedGenerationBinding,
} from "./formatOperation";
import { QueryCanceledError, queryJobReading, type QueryCancelDisposition, type QueryOperationObserver } from "./queryOperation";
import {
  enabledPluginPerformanceContext,
  observePluginPerformance,
  pluginPerformanceNow,
  safePluginPerformanceId,
  type PluginPerformanceContext,
} from "./pluginPerformance";
import { flushNativePluginPerformance } from "./pluginPerformanceNative";
import { decodeGenerationDirectory, requireGenerationSnapshot, validateGenerationRequest } from "./generatorDecode";
import type { GeneratorApi } from "./generatorApi";
import { runTargetBindingForOverview } from "./runTargetBinding";
import { decodeDocumentRowsPayload, decodePreviewPayload, decodeQueryRunPayload, queryRunFromPayload } from "./tabularPayload";
import { DOCUMENT_BOUNDS } from "../formats/frontend/documentModel";
import { isParquetMetadataDecoders, type OpenResultDecoder } from "../formats/frontend/pluginCapabilities";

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
  /** The realm's live capability facade; read on every call, never cached. */
  capabilities(): FormatCapabilities;
  transport?: FormatOperationTransport;
  wait?(milliseconds: number): Promise<void>;
  now?(): number;
}

interface OpeningRecord {
  implementation: QualifiedFunctionImplementation | null;
  openRequestId: string;
  sourceName: string | null;
  status: "selecting" | "dispatching" | "running" | "succeeded" | "failed" | "canceled";
  jobId: string | null;
  submissionSequence: number | null;
  latest: FormatJobSnapshot | null;
  cancelRequested: boolean;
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
  overview: FileOverview;
  worker: WorkerPresentationBinding;
  sourceReference: string;
  origin: SourceOrigin;
  /** The Explorer entry this Session was opened from, when it was. */
  openedFrom: { rootId: string; entryId: string } | null;
}

interface GenerationRecord {
  generationId: string;
  plugin: NonNullable<GenerationSnapshot["plugin"]>;
  jobId: string | null;
  submissionSequence: number | null;
  request: GenerationRequest;
  destinationDisplayPath: string;
  latest: FormatJobSnapshot | null;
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
}

interface WorkspaceCache {
  root: WorkspaceRoot;
  entries: Map<string, WorkspaceEntry>;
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
  const wait = dependencies.wait ?? waitForFormatJobPoll;
  const now = dependencies.now ?? (() => performance.now());
  const openings = new Map<string, OpeningRecord>();
  const queries = new Map<string, QueryRecord>();
  let querySequence = 0;
  let previewPerformanceSequence = 0;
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

  async function newImplementation(format: FormatId, kind: "open" | "generate", workerGroupId?: string): Promise<QualifiedFunctionImplementation> {
    const functionId = requiredFunction(format, kind);
    if (workerGroupId !== undefined) return implementation(functionId, { workerGroupId });
    // This native snapshot is taken once for the new request. Session-derived
    // operations supply their producer above and never consult mutable defaults.
    const selected = record(await host<unknown>("resolve_new_plugin_operation", { formatId: format, kind }));
    const group = requiredText(selected.workerGroupId, "selected plugin provider");
    const nativeFunction = requiredText(selected.functionId, "selected plugin function");
    const pluginId = requiredText(selected.pluginId, "selected plugin identity");
    const producer = dependencies.capabilities().forProvider({ workerGroupId: group })
      .frontendModule(requiredTargetKind(format)).descriptor;
    if (nativeFunction !== functionId || producer.pluginId !== pluginId || producer.formatId !== format) {
      throw new Error("The native plugin choice does not match its compiled frontend");
    }
    const impl = implementation(functionId, { workerGroupId: group });
    if (impl.operationKey !== requiredText(selected.operationKey, "selected plugin operation")) {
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

  /** One retained or live reading of a Session, routed by the Function's class. */
  async function read<T>(
    owner: SessionRecord,
    name: string,
    payload: unknown,
    decode: (value: unknown) => T,
    performanceContext?: PluginPerformanceContext,
  ): Promise<T> {
    const functionId = requiredFunction(owner.formatId, name);
    try {
      const impl = implementation(functionId, owner.worker);
      if (impl.class === "retainedProjection") {
        return decode(await projectRetainedFormatEvidence(impl.operationKey, owner.handle, payload, transport));
      }
      if (impl.class !== "liveRead") {
        throw new Error(`${functionId} is not a Session read`);
      }
      const outcome = await runFormatJob(
        () => dispatchFormatOperation(impl.operationKey, { kind: "session", sessionHandle: owner.handle }, payload, transport),
        { transport, wait, performance: performanceContext },
      );
      return (await claimFormatJobResult(outcome.jobId, (value) => decode(value), transport, performanceContext)).value;
    } finally {
      if (performanceContext) void flushNativePluginPerformance(transport);
    }
  }

  /**
   * One live read whose result is a binary tabular frame (a Preview window),
   * fetched as raw bytes and decoded by the shared tabular decoder.
   */
  async function readTabular<T>(
    owner: SessionRecord,
    name: string,
    payload: unknown,
    decode: (bytes: Uint8Array) => T,
    performanceContext?: PluginPerformanceContext,
    /** Checked after the Function is known callable and before any Job starts. */
    admit?: () => void,
  ): Promise<T> {
    const functionId = requiredFunction(owner.formatId, name);
    try {
      const impl = implementation(functionId, owner.worker);
      if (impl.class !== "liveRead") throw new Error(`${functionId} is not a live Session read`);
      admit?.();
      const outcome = await runFormatJob(
        () => dispatchFormatOperation(impl.operationKey, { kind: "session", sessionHandle: owner.handle }, payload, transport),
        { transport, wait, performance: performanceContext },
      );
      return (await claimFormatJobBinaryResult(outcome.jobId, (bytes) => decode(bytes), transport, performanceContext)).value;
    } finally {
      if (performanceContext) void flushNativePluginPerformance(transport);
    }
  }

  /** The Session producer's own compiled module; its contributions decode its reads. */
  function producerModule(owner: SessionRecord) {
    return dependencies.capabilities().forProvider(owner.worker).frontendModule(owner.overview.targetKind);
  }

  /**
   * The producing plugin's Parquet-structure metadata decoders; a plugin
   * without metadata Preview, or one presenting an Inspection Document,
   * decodes none of these reads.
   */
  function metadataDecoders(sessionId: string) {
    const contribution = producerModule(session(sessionId)).pluginContributions.metadataPreview;
    if (!contribution || !isParquetMetadataDecoders(contribution.decode)) {
      throw new Error("This plugin does not provide Parquet metadata Preview");
    }
    return contribution.decode;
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
      submissionSequence: null,
      latest: null,
      cancelRequested: false,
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
  ): Promise<FileOverview> {
    let performanceContext: PluginPerformanceContext | undefined;
    try {
      const impl = opening.implementation ?? await selectOpenImplementation(opening, formatId);
      performanceContext = enabledPluginPerformanceContext(
        "open", impl.workerGroupId, opening.openRequestId,
      );
      const targetKind = requiredTargetKind(formatId);
      const open = dependencies.capabilities().forProvider(impl)
        .frontendModule(targetKind).pluginContributions.open;
      if (impl.class !== "open") throw new Error(`${formatId}.open is not an Open operation`);
      if (opening.cancelRequested) {
        throw new FormatJobFailure("", "canceled", null);
      }
      opening.status = "dispatching";
      opening.dispatchedAt = now();
      const outcome = await runFormatJob(
        () => dispatchFormatOperation(
          impl.operationKey,
          { kind: "opening", openRequestId: opening.openRequestId },
          {},
          transport,
        ),
        {
          transport,
          wait,
          performance: performanceContext,
          onJob: (jobId, submissionSequence) => {
            opening.jobId = jobId;
            opening.submissionSequence = submissionSequence;
            opening.status = "running";
            if (opening.cancelRequested) {
              void cancelFormatJob(jobId, transport).catch(() => {
                // A cancel that the host refuses leaves the Job to finish; its
                // terminal state is what the caller sees.
              });
            }
          },
          onSnapshot: (snapshot) => {
            opening.latest = snapshot;
          },
        },
      );
      const claimed = await claimFormatJobResult(
        outcome.jobId,
        (payload) => decodeOpenResult(formatId, targetKind, payload, origin, open.decode, open.resultSchemaVersion),
        transport,
        performanceContext,
      );
      const attachment = claimed.receipt.attachment;
      if (attachment === undefined) {
        throw new Error(`The Open did not attach a Session (${claimed.receipt.disposition})`);
      }
      const worker = normalizeWorkerPresentationBinding(attachment.worker);
      if (worker === null) throw new Error("The Open attached no Worker binding");
      if (worker.workerGroupId !== impl.workerGroupId || worker.entryReference !== impl.entryReference) {
        throw new Error("The Open attached a different provider than the accepted selection");
      }
      const overview: FileOverview = {
        ...claimed.value,
        sessionId: attachment.sessionHandle,
        worker,
      };
      sessions.set(attachment.sessionHandle, {
        handle: attachment.sessionHandle,
        formatId,
        overview,
        worker,
        sourceReference: attachment.sourceReference,
        origin,
        openedFrom,
      });
      opening.status = "succeeded";
      return overview;
    } catch (error) {
      return settleOpening(opening, error);
    } finally {
      if (performanceContext) void flushNativePluginPerformance(transport);
    }
  }

  function openingSnapshot(opening: OpeningRecord): OpenAttemptSnapshot {
    const latest = opening.latest;
    const status: OpenAttemptSnapshot["status"] = opening.status === "selecting"
      ? "selecting"
      : opening.status === "dispatching"
        ? "queued"
        : opening.status === "running"
          ? latest === null || latest.state === "unseen" || latest.state === "queued"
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
      progress: reading && latest !== null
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
      const raw = record(await host<unknown>("read_session_presentation", { sessionHandle: handle }));
      return raw.state === "live";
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

  function workspaceSelection(rootId: string, entry: WorkspaceEntry): Record<string, unknown> {
    if (entry.structuralKind !== "file") throw new Error("A file format source must be a file");
    return { kind: "standaloneFile", rootId, entryId: entry.entryId };
  }

  function rememberWorkspacePage(rootId: string, items: readonly WorkspaceEntry[]): void {
    const cache = workspaces.get(rootId);
    if (!cache) return;
    for (const item of items) cache.entries.set(item.entryId, item);
  }

  function rememberRoot(root: WorkspaceRoot): void {
    if (!workspaces.has(root.rootId)) workspaces.set(root.rootId, { root, entries: new Map() });
  }

  /** Register a caller-bound Root before discovery can return its entries. */
  function workspaceRootOpenResult(envelope: Record<string, unknown>): MountedRootOpenResult {
    if (envelope.kind === "boundCaller" && envelope.root != null) {
      const root = normalizeWorkspaceRoot(envelope.root);
      rememberRoot(root);
      return { kind: "boundCaller", root };
    }
    if (envelope.kind === "focusedExisting" || envelope.kind === "openedWindow") {
      return { kind: envelope.kind, windowId: requiredText(envelope.windowId, "windowId") };
    }
    throw new Error("Native Workspace Root open returned an invalid response");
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
    return requireGenerationSnapshot({
      jobId: active.generationId,
      plugin: active.plugin,
      phase: active.phase,
      scaleFactor: active.request.scaleFactor,
      tables: [...tables],
      formats: [...formats],
      formatOptions: active.request.formatOptions,
      directoryName: active.request.directoryName,
      destinationDisplayPath: active.destinationDisplayPath,
      currentTable: currentTable !== null && currentFormat !== null ? currentTable : null,
      currentFormat: currentTable !== null && currentFormat !== null ? currentFormat : null,
      rowsWritten: latest?.acknowledgedRows ?? 0,
      completedOutputs: active.phase === "completed" ? totalOutputs : Math.min(latest?.completedOutputs ?? 0, totalOutputs),
      totalOutputs,
      outputs,
      error: active.error,
    });
  }

  function generationPhaseOf(snapshot: FormatJobSnapshot): GenerationPhase {
    switch (snapshot.state) {
      case "canceling": return "canceling";
      case "canceled": return "canceled";
      case "failed": return "failed";
      case "succeeded": return "finalizing";
      case "running":
      case "awaitingCredentials":
        return snapshot.phase === "generating"
          ? "generating"
          : snapshot.phase === "verifying" || snapshot.phase === "publishing"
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

  async function followGeneration(active: GenerationRecord, dispatch: () => Promise<FormatDispatchResponse>): Promise<void> {
    try {
      const outcome = await runFormatJob(dispatch, {
        transport,
        wait,
        onJob: (jobId, submissionSequence) => {
          active.jobId = jobId;
          active.submissionSequence = submissionSequence;
          if (active.cancelRequested) {
            void cancelFormatJob(jobId, transport).catch(() => {});
          }
        },
        onSnapshot: (snapshot) => {
          active.latest = snapshot;
          active.phase = generationPhaseOf(snapshot);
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
      const raw = record(await host<unknown>("pick_generation_directory"));
      if (raw.kind === "canceled") return null;
      if (raw.kind !== "selected") throw new Error("Native generation directory picker returned an invalid response");
      const directory = decodeGenerationDirectory(raw.directory);
      if (directory) pickedDirectories.set(directory.directoryId, directory);
      return directory;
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
        submissionSequence: null,
        request,
        destinationDisplayPath: `${destinationRoot}/${request.directoryName}`,
        latest: null,
        phase: "preparing",
        published: null,
        error: null,
        cancelRequested: false,
      };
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
      }, transport);
      generation = active;
      void followGeneration(active, async () => dispatched);
      return generationSnapshot(active);
    },
    async cancelGeneration(jobId) {
      if (generation === null || generation.generationId !== jobId) {
        throw new Error("That generation is not running in this Window");
      }
      const active = generation;
      active.cancelRequested = true;
      if (active.jobId !== null) await cancelFormatJob(active.jobId, transport);
      else if (active.submissionSequence !== null) await cancelFormatSubmission(active.submissionSequence, transport);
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
        await host("accept_published_generation_output", {
          request: { operationKey: impl.operationKey, workerGroupId: impl.workerGroupId, outputReference: outputId, openRequestId },
        });
      } catch (error) {
        settleOpening(opening, error);
      }
      return openTracked(opening, formatId);
    },
    async revealGenerationDirectory(jobId) {
      if (generation === null || generation.generationId !== jobId) {
        throw new Error("That generation is not known to this Window");
      }
      await host("reveal_published_generation", { request: { generationId: jobId } });
    },
  } : {
    getGenerationState: async () => null,
    pickGenerationDirectory: async () => null,
    startGeneration: async () => { throw new Error("Generate is not in this application build"); },
    cancelGeneration: async () => { throw new Error("Generate is not in this application build"); },
    openGeneratedTarget: async () => { throw new Error("Generate is not in this application build"); },
    revealGenerationDirectory: async () => { throw new Error("Generate is not in this application build"); },
  };

  // -------------------------------------------------------------------------
  // The API
  // -------------------------------------------------------------------------

  return {
    generator,

    async pickWorkspaceRoot(): Promise<WorkspaceRootPickResult> {
      const envelope = record(await host<unknown>("pick_local_workspace_root"));
      if (envelope.kind === "canceled") return { kind: "canceled" };
      return workspaceRootOpenResult(envelope);
    },

    async openMountedRoot(mountId: string, disposition: OpenRootDisposition = "focusOrOpen"): Promise<MountedRootOpenResult> {
      if (mountId.length === 0) throw new Error("Mounted Root identity is required");
      return workspaceRootOpenResult(record(await host<unknown>("open_mounted_root", { mountId, disposition })));
    },

    async getWindowWorkspaceRoot(): Promise<WorkspaceRoot | null> {
      const raw = await host<unknown>("get_window_workspace_root");
      if (raw == null) return null;
      const root = normalizeWorkspaceRoot(raw);
      rememberRoot(root);
      return root;
    },

    async listWorkspaceEntries(rootId: string, parentEntryId: string | undefined, cursor: string | undefined, limit: number): Promise<WorkspaceEntryPage> {
      const page = normalizeWorkspaceEntryPage(
        await host<unknown>("list_workspace_entries", {
          rootId,
          parentEntryId: parentEntryId ?? null,
          cursor: cursor ?? null,
          limit,
        }),
        rootId,
        parentEntryId,
      );
      rememberWorkspacePage(rootId, page.items);
      return page;
    },

    async recognizeWorkspaceEntries(rootId: string, generation: number): Promise<WorkspaceEntryRecognitionBatch> {
      const batch = normalizeWorkspaceEntryRecognitionBatch(
        await host<unknown>("recognize_workspace_entries", { rootId, generation, limit: 16 }),
        rootId,
        generation,
      );
      rememberWorkspacePage(rootId, batch.items);
      return batch;
    },

    async removeWorkspaceRoot(rootId: string): Promise<boolean> {
      const raw = await host<unknown>("remove_workspace_root", { rootId });
      if (typeof raw !== "boolean") throw new Error("Native Workspace Root removal returned an invalid response");
      if (raw) workspaces.delete(rootId);
      return raw;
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
      if (mode === "focusOrOpen") {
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
        const selection = workspaceSelection(rootId, entry);
        opening.implementation = chosen;
        await host("accept_workspace_entry_source", {
          request: { operationKey: chosen.operationKey, workerGroupId: chosen.workerGroupId, openRequestId, selection },
        });
      } catch (error) {
        settleOpening(opening, error);
      }
      return { kind: "opened", overview: await openTracked(opening, formatId, origin, { rootId, entryId }) };
    },

    /** One native picker, recognition and Open for the formats named. */
    async pickSource(
      openRequestId: string,
      kind: "file" | "directory",
      formats: readonly FormatId[],
      presentingWindow?: string,
      workerGroupId?: string,
    ): Promise<PickResult> {
      const opening = trackOpening(openRequestId, null);
      let accepted: Record<string, unknown>;
      const selections = new Map<FormatId, QualifiedFunctionImplementation>();
      try {
        for (const format of formats) selections.set(format, await newImplementation(format, "open", workerGroupId));
        if (opening.cancelRequested) {
          opening.status = "canceled";
          return { canceled: true, file: null };
        }
        const raw = record(await host<unknown>("pick_local_open_source", {
          request: {
            openRequestId,
            kind,
            operationKeys: Object.fromEntries([...selections].map(([format, selected]) => [format, selected.operationKey])),
            workerGroupIds: Object.fromEntries([...selections].map(([format, selected]) => [format, selected.workerGroupId])),
            ...(presentingWindow === undefined ? {} : { presentingWindow }),
          },
        }));
        if (raw.kind === "canceled") {
          opening.status = "canceled";
          return { canceled: true, file: null };
        }
        if (raw.kind === "notRecognized") {
          throw new Error(`${text(raw.displayPath)} is not a ${formats.join("/")} source`);
        }
        if (raw.kind === "unavailable") {
          throw new Error(`${text(raw.displayPath)} could not be read (${text(raw.code)})`);
        }
        if (raw.kind !== "accepted") throw new Error("Native source picker returned an invalid response");
        accepted = raw;
      } catch (error) {
        settleOpening(opening, error);
      }
      const formatId = builtFormat(text(accepted.formatId), "Picked source");
      opening.implementation = selections.get(formatId) ?? null;
      if (opening.implementation === null) throw new Error("The picker accepted an unselected format");
      opening.sourceName = text(accepted.displayName) || null;
      return { canceled: false, file: await openTracked(opening, formatId) };
    },

    async openLatestRevision(sessionId: string, openRequestId: string): Promise<FileOverview> {
      const owner = session(sessionId);
      const opening = trackOpening(openRequestId, owner.overview.sourceName);
      try {
        await selectOpenImplementation(opening, owner.formatId, owner.worker.workerGroupId);
        await host("reopen_session_source", { request: { sessionHandle: owner.handle, openRequestId } });
      } catch (error) {
        settleOpening(opening, error);
      }
      return openTracked(opening, owner.formatId, owner.origin, owner.openedFrom);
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
      if (opening.submissionSequence !== null) {
        await cancelFormatSubmission(opening.submissionSequence, transport);
      }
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

    // ----- Parquet -----------------------------------------------------------

    async getRowGroups(sessionId: string, offset: number, limit: number): Promise<Page<RowGroup>> {
      return read(session(sessionId), "row-groups", { offset, limit },
        (value) => metadataDecoders(sessionId).rowGroups(value, offset, limit));
    },

    async getColumnChunks(sessionId: string, rowGroup: number, offset: number, limit: number): Promise<Page<ColumnChunk>> {
      return read(session(sessionId), "column-chunks", { rowGroup, offset, limit },
        (value) => metadataDecoders(sessionId).columnChunks(value, rowGroup, offset, limit));
    },

    async getParquetPages(sessionId: string, rowGroup: number, column: number, offset: number, limit: number): Promise<ParquetPagePage> {
      requiredNonNegativeInteger(rowGroup, "requested Page rowGroup");
      requiredNonNegativeInteger(column, "requested Page column");
      requiredNonNegativeInteger(offset, "requested Page window offset");
      const effectiveLimit = effectiveRequestLimit(limit, DEFAULT_PARQUET_PAGE_LIMIT, MAX_PARQUET_PAGE_LIMIT, "requested Page window limit");
      return read(session(sessionId), "pages", { rowGroup, column, offset, limit: effectiveLimit },
        (value) => metadataDecoders(sessionId).pages(value, rowGroup, column, offset, effectiveLimit));
    },

    async getParquetPageDetail(sessionId: string, rowGroup: number, column: number, page: number): Promise<ParquetPageDetail> {
      requiredNonNegativeInteger(rowGroup, "requested Page Detail rowGroup");
      requiredNonNegativeInteger(column, "requested Page Detail column");
      requiredNonNegativeInteger(page, "requested Page Detail page");
      return read(session(sessionId), "page-introspect", { rowGroup, column, page },
        (value) => metadataDecoders(sessionId).pageDetail(value, rowGroup, column, page));
    },

    async previewParquetData(sessionId: string, scope: ParquetPreviewScope, offset: number, limit: number,
      diagnosticAttemptId?: string): Promise<InspectionDataPreview> {
      validateParquetPreviewScope(scope);
      requiredNonNegativeInteger(offset, "requested preview offset");
      const effectiveLimit = effectiveRequestLimit(limit, DEFAULT_INSPECTION_PREVIEW_LIMIT, MAX_INSPECTION_PREVIEW_LIMIT, "requested preview limit");
      const owner = session(sessionId);
      const performanceContext = enabledPluginPerformanceContext("dataPreview", owner.worker.workerGroupId,
        safePluginPerformanceId(diagnosticAttemptId)
          ?? `preview-read-${++previewPerformanceSequence}`,
        owner.worker.epochReference);
      return readTabular(owner, "preview", { scope, offset, limit: effectiveLimit },
        (bytes) => decodePreviewPayload(bytes, { scope, offset, limit: effectiveLimit }),
        performanceContext, () => {
          if (!producerModule(owner).pluginContributions.dataPreview) {
            throw new Error("This plugin does not provide data Preview");
          }
        });
    },

    // ----- Inspection Document -----------------------------------------------

    /** One deferred page (or table continuation) a Session's document names, as private JSON. */
    async projectDocumentPage(sessionId: string, operation: DocumentOperationRef): Promise<unknown> {
      const owner = session(sessionId);
      const impl = documentImplementation(owner, operation, ["retainedProjection"]);
      return projectRetainedFormatEvidence(impl.operationKey, owner.handle, operation.request, transport);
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
      const outcome = await runFormatJob(
        () => dispatchFormatOperation(impl.operationKey, { kind: "session", sessionHandle: owner.handle },
          { request: operation.request, offset, limit }, transport),
        { transport, wait },
      );
      return (await claimFormatJobBinaryResult(outcome.jobId,
        (bytes) => decodeDocumentRowsPayload(bytes, { offset, limit }), transport)).value;
    },

    // ----- Quick Look --------------------------------------------------------

    async getQuickLookAccount(sessionId: string, request: QuickLookRequest): Promise<QuickLookAccount> {
      const owner = session(sessionId);
      const decoders = producerModule(owner).pluginContributions.metadataPreview?.decode;
      const decode = decoders && isParquetMetadataDecoders(decoders) ? decoders.quickLook : undefined;
      if (!decode) throw new Error("This plugin does not provide Quick Look");
      return read(owner, "quick-look", { subject: request.subject, detail: request.detail }, decode);
    },

    // ----- Query -------------------------------------------------------------

    async runQuery(
      sessionId: string,
      sql: string,
      observer?: QueryOperationObserver,
    ): Promise<QueryRun> {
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
      };
      queries.set(sessionId, active);
      let settlement: "completed" | "canceled" | "failed" = "failed";
      try {
        const targetBinding: RunTargetBinding = runTargetBindingForOverview(owner.overview);
        const startedAt = now();
        const outcome = await runFormatJob(
          () => dispatchFormatQuery(functionId, owner.handle, { sql }, transport),
          {
            transport, wait, performance: performanceContext,
            onJob(jobId) {
              active.jobId = jobId;
              if (active.cancelRequested) requestQueryCancel(active);
              active.resolveJobReady(jobId);
            },
            onSnapshot(snapshot) {
              const reading = queryJobReading(snapshot);
              if (reading) observer?.onProgress(reading);
            },
          },
        );
        if (active.cancelPromise && queryCancelAccepted(await active.cancelPromise)) {
          await discardFormatJobResult(outcome.jobId, transport);
          throw new QueryCanceledError();
        }
        const durationMs = Math.max(0, Math.round(now() - startedAt));
        const declaresQuery = producerModule(owner).descriptor.capabilities.includes("query");
        const claimed = await claimFormatJobBinaryResult(outcome.jobId, (payload, result) => {
          if (result.queryRun === undefined || result.queryRun.runId !== result.workerJobId) {
            throw new Error("Query Run envelope does not name this Job");
          }
          if (!declaresQuery) throw new Error("This plugin does not provide Query results");
          // The Worker restates the accepted statement and Session Revision; a
          // result computed for another Job, statement or Revision is refused.
          const decoded = decodeQueryRunPayload(payload, {
            runId: result.workerJobId,
            sql,
            targetRevision: targetBinding.sourceRevision,
          });
          return queryRunFromPayload(decoded, {
            runId: outcome.jobId,
            durationMs,
            sql,
            targetBinding,
            providerId: owner.worker.workerGroupId,
          }, result.encodedPayloadBytes);
        }, transport, performanceContext);
        settlement = "completed";
        return claimed.value;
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
        void flushNativePluginPerformance(transport);
        active.resolveJobReady(null);
        if (queries.get(sessionId) === active) queries.delete(sessionId);
      }
    },

    async cancelQuery(sessionId: string, attemptId: string): Promise<QueryCancelDisposition> {
      const active = queries.get(sessionId);
      if (!active || active.attemptId !== attemptId) return "notRegistered";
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
        void flushNativePluginPerformance(transport);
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
      return accepted ? "accepted" : "tooLate";
    },
  };
}

export type NativeInspectorApi = ReturnType<typeof createNativeInspectorApi>;

/**
 * The Worker's Open result, decoded through the same Overview decoder the
 * Browser Mock is held to. The Session Handle is not known until the receipt
 * attaches, so the identity is validated with a placeholder and replaced by
 * the caller.
 */
function decodeOpenResult(
  formatId: FormatId,
  targetKind: TargetKind,
  payload: unknown,
  origin: SourceOrigin,
  decodeOverview: OpenResultDecoder,
  resultSchemaVersion: string,
): FileOverview {
  const result = record(payload);
  if (result.schemaVersion !== resultSchemaVersion) {
    throw new Error(`${formatId} Open returned an unsupported result`);
  }
  const published = record(result.overview);
  const overview = decodeOverview({
    ...published,
    targetKind,
    sessionId: "session-handle-pending",
    sourceAccess: origin.kind === "local"
      ? { kind: "local" }
      : remoteSourceAccess(origin.facts, typeof published.sourceRevision === "string" ? published.sourceRevision : ""),
    worker: undefined,
  }, result);
  if (overview === null) throw new Error(`${formatId} Open returned no Overview`);
  return overview;
}

/**
 * The remote source access a Worker-owned Session presents: the Connection
 * facts the Mount was opened under, and the revision guard the Worker bound
 * the Session to. An object's revision arrives as `etag-<digest>` or
 * `version-<digest>`; any other revision contributes the first twelve hex
 * characters it carries. The fingerprint is a correlation label, not evidence.
 */
function remoteSourceAccess(facts: WorkspaceRootRemoteFacts, sourceRevision: string) {
  const object = /^(etag|version)-([0-9a-f]{12})[0-9a-f]*$/.exec(sourceRevision);
  const embedded = /[0-9a-f]{12}/.exec(sourceRevision);
  const guardStrength = object?.[1] === "version" ? "versionQualified" : "etagConditioned";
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
