import { invoke } from "@tauri-apps/api/core";
import {
  BUILD_FORMAT_DELTA, BUILD_FORMAT_HUDI, BUILD_FORMAT_ICEBERG, BUILD_FORMAT_PAIMON,
  BUILD_GENERATOR, isBuiltInspectionFormat,
} from "../buildSelection";
import {
  FormatFrontendError,
  type FormatCapabilities,
  type FormatFunctionId,
} from "../formats/frontend/types";
import type { QualifiedFunctionImplementation } from "../formats/frontend/directory";
import { admitOfferedRunPages } from "../formats/frontend/pluginCapabilities";
import {
  DEFAULT_INSPECTION_PREVIEW_LIMIT,
  MAX_INSPECTION_PREVIEW_LIMIT,
  MAX_PAIMON_PREVIEW_OFFSET,
} from "../shared/previewPolicy";
import type {
  AvroBlock,
  AvroBlockDetail,
  AvroFileEvidence,
  AvroHeaderEvidence,
  AvroSchemaNode,
  BoundedPage,
  ColumnChunk,
  DeltaArenaRoot,
  DeltaCapabilityStatus,
  DeltaPage,
  DeltaPageRequest,
  DeltaRetainedRawRequest,
  DeltaRetainedRawWindow,
  FileOverview,
  GeneratedOutput,
  GenerationDirectory,
  GenerationFailure,
  GenerationFormat,
  GenerationPhase,
  GenerationRequest,
  GenerationSnapshot,
  GenerationTable,
  HudiAccountPage,
  HudiArenaRoot,
  HudiPageRequest,
  HudiQueryAvailability,
  HudiRawRequest,
  HudiRawWindow,
  IcebergPage,
  IcebergPageRequest,
  IcebergQueryAvailability,
  IcebergRetainedValueRequest,
  IcebergRetainedValueWindow,
  IcebergRevisionRoot,
  InspectionDataPreview,
  OpenAttemptPhase,
  OpenAttemptSnapshot,
  OrcColumn,
  OrcFileEvidence,
  OrcSchemaNode,
  OrcStream,
  OrcStreamDetail,
  OrcStripe,
  PaimonAccountItemLocationRequest,
  PaimonAccountPage,
  PaimonAccountPageRequest,
  PaimonCurrentRevisionRoot,
  PaimonManifestEntryPage,
  PaimonManifestPage,
  PaimonPreviewScope,
  PaimonRetainedValueWindow,
  ParquetPageDetail,
  ParquetPagePage,
  ParquetPreviewScope,
  QueryResult,
  RetainedRun,
  QuickLookAccount,
  QuickLookRequest,
  RowGroup,
  RunTargetBinding,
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
  decodePageEnvelope,
  effectiveRequestLimit,
  normalizeAvroBlock,
  normalizeAvroBlockDetail,
  normalizeAvroFileEvidence,
  normalizeAvroHeader,
  normalizeAvroSchemaNode,
  normalizeBoundedPage,
  normalizeColumnChunk,
  normalizeEntryAvailability,
  normalizeFormatPreview,
  normalizeManifest,
  normalizeManifestEntry,
  normalizeOrcColumn,
  normalizeOrcFileEvidence,
  normalizeOrcSchemaNode,
  normalizeOrcStream,
  normalizeOrcStreamDetail,
  normalizeOrcStripe,
  normalizeOverview,
  normalizePaimonRowsPreview,
  normalizeParquetPageDetail,
  normalizeParquetPagePage,
  normalizeParquetPreview,
  normalizeQuery,
  normalizeRowGroup,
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
  deltaPageKindFromParentReference,
  normalizeDeltaArenaRoot,
  normalizeDeltaPage,
  normalizeDeltaRetainedRawWindow,
  validateDeltaPageRequest,
  validateDeltaRetainedRawRequest,
} from "./deltaDecode";
import {
  FormatJobFailure,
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
import {
  normalizeHudiArenaRoot,
  normalizeHudiPage,
  normalizeHudiRaw,
  validateHudiPageRequest,
  validateHudiRawRequest,
} from "./hudiDecode";
import {
  normalizeIcebergPage,
  normalizeIcebergRetainedValueWindow,
  normalizeIcebergRevisionRoot,
  validateIcebergPageRequest,
  validateIcebergRetainedValueRequest,
} from "./icebergDecode";
import {
  PAIMON_DEPENDENCY_REVISION,
  normalizePaimonAccountPage,
  normalizePaimonCurrentRevisionRoot,
  normalizePaimonLocatedAccountPage,
  normalizePaimonReference,
  validatePaimonAccountItemLocationRequest,
  validatePaimonAccountPageRequest,
} from "./paimonDecode";
import { normalizeQuickLookAccount, notApplicableQuickLookAccount } from "./quickLookDecode";
import { runTargetBindingForOverview } from "./runTargetBinding";
import { parquetMetadataDecoders } from "../formats/frontend/parquetCapabilityDecoders";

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

export type ManagedFormatId =
  | "parquet"
  | "orc"
  | "avro"
  | "csv"
  | "paimon"
  | "iceberg"
  | "delta"
  | "hudi";

type ChildFormat = "parquet" | "orc" | "avro";

const TARGET_KIND_BY_FORMAT = {
  parquet: "parquetFile",
  orc: "orcFile",
  avro: "avroFile",
  csv: "csvFile",
  paimon: "paimonTable",
  iceberg: "icebergTable",
  delta: "deltaTable",
  hudi: "hudiTable",
} as const satisfies Record<ManagedFormatId, FileOverview["targetKind"]>;

const FORMAT_BY_TARGET_KIND = Object.fromEntries(
  Object.entries(TARGET_KIND_BY_FORMAT).map(([format, kind]) => [kind, format]),
) as Record<FileOverview["targetKind"], ManagedFormatId>;

const FILE_FORMATS: ReadonlySet<ManagedFormatId> = new Set(["parquet", "orc", "avro", "csv"]);
const MANAGED_FORMATS: ReadonlySet<string> = new Set(Object.keys(TARGET_KIND_BY_FORMAT));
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

interface MemberIdentity {
  relativePath: string;
  format: ChildFormat | "unknown";
}

/** Where a Session's source authority came from: the local file system or one Mounted Root. */
type SourceOrigin =
  | { kind: "local" }
  | { kind: "remote"; facts: WorkspaceRootRemoteFacts };

interface SessionRecord {
  handle: string;
  formatId: ManagedFormatId;
  overview: FileOverview;
  /** The Worker's own overview record, for evidence the decoded Overview folds. */
  rawOverview: Record<string, unknown>;
  worker: WorkerPresentationBinding;
  sourceReference: string;
  origin: SourceOrigin;
  /** The Explorer entry this Session was opened from, when it was. */
  openedFrom: { rootId: string; entryId: string } | null;
  /** Members this Window has seen listed, addressed the way a standalone Open takes them. */
  members: Map<string, MemberIdentity>;
}

interface GenerationRecord {
  generationId: string;
  plugin: GenerationSnapshot["plugin"] | null;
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

function formatOf(targetKind: FileOverview["targetKind"]): ManagedFormatId {
  return FORMAT_BY_TARGET_KIND[targetKind];
}

function managedFormat(value: string, subject: string): ManagedFormatId {
  if (!MANAGED_FORMATS.has(value) || !isBuiltInspectionFormat(value)) {
    throw new Error(`${subject} names a format outside this application build: ${value}`);
  }
  return value as ManagedFormatId;
}

function relativeTo(location: string, root: string): string | null {
  const base = root.endsWith("/") ? root : `${root}/`;
  return location.startsWith(base) ? location.slice(base.length) : null;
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

  function implementation(functionId: string, producer?: { workerGroupId: string; entryReference?: string; epochReference?: string }): QualifiedFunctionImplementation {
    const global = dependencies.capabilities();
    const capabilities = producer === undefined ? global : global.forProvider(producer);
    const projection = capabilities.requireRequestable(functionId as FormatFunctionId);
    if (projection.implementation === null) {
      throw new FormatFrontendError(
        "functionUnavailable",
        `The Worker directory names no implementation for ${functionId}`,
      );
    }
    return projection.implementation;
  }

  async function newImplementation(format: ManagedFormatId, kind: "open" | "generate", workerGroupId?: string): Promise<QualifiedFunctionImplementation> {
    const functionId = `${format}.${kind}` as FormatFunctionId;
    if (format !== "parquet" || workerGroupId !== undefined) {
      return implementation(functionId, workerGroupId === undefined ? undefined : { workerGroupId });
    }
    // This native snapshot is taken once for the new request. Session-derived
    // operations supply their producer above and never consult mutable defaults.
    const selected = record(await host<unknown>("resolve_new_parquet_operation", { kind }));
    const group = requiredText(selected.workerGroupId, "selected plugin provider");
    const nativeFunction = requiredText(selected.functionId, "selected plugin function");
    const pluginId = requiredText(selected.pluginId, "selected plugin identity");
    const scoped = dependencies.capabilities().forProvider({ workerGroupId: group });
    if (nativeFunction !== functionId || scoped.frontendModule("parquetFile").descriptor.pluginId !== pluginId) {
      throw new Error("The native plugin choice does not match its compiled frontend");
    }
    const impl = implementation(functionId, { workerGroupId: group });
    if (impl.operationKey !== requiredText(selected.operationKey, "selected plugin operation")) {
      throw new Error("The native plugin operation does not match its admitted declaration");
    }
    return impl;
  }

  async function selectOpenImplementation(opening: OpeningRecord, format: ManagedFormatId, workerGroupId?: string) {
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
    functionId: string,
    payload: unknown,
    decode: (value: unknown) => T,
    performanceContext?: PluginPerformanceContext,
  ): Promise<T> {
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

  /** The Function that reads one physical subject: the Session's own format, or a member's. */
  function subjectFunction(
    owner: SessionRecord,
    child: ChildFormat,
    operation: string,
    fileReference: string | undefined,
  ): { functionId: string; member: boolean } {
    if (fileReference === undefined) {
      if (owner.formatId !== child) {
        throw new Error(`This ${owner.formatId} Session has no standalone ${child} structure`);
      }
      return { functionId: `${child}.${operation}`, member: false };
    }
    if (FILE_FORMATS.has(owner.formatId)) {
      throw new Error("A standalone file Session owns no member files");
    }
    return { functionId: `${owner.formatId}.child.${child}.${operation}`, member: true };
  }

  async function readSubject<T>(
    sessionId: string,
    child: ChildFormat,
    operation: "structure" | "preview" | "page-introspect" | "stream-introspect" | "block-detail",
    standaloneOperation: string,
    fileReference: string | undefined,
    standalonePayload: unknown,
    memberPayload: unknown,
    decode: (value: unknown) => T,
    performanceContext?: PluginPerformanceContext,
  ): Promise<T> {
    const owner = session(sessionId);
    const subject = subjectFunction(owner, child, fileReference === undefined ? standaloneOperation : operation, fileReference);
    return read(owner, subject.functionId, subject.member ? memberPayload : standalonePayload,
      decode, performanceContext);
  }

  function parquetDecoders(sessionId: string, fileReference?: string) {
    const owner = session(sessionId);
    if (fileReference !== undefined) {
      if (BUILD_FORMAT_PAIMON || BUILD_FORMAT_ICEBERG || BUILD_FORMAT_DELTA || BUILD_FORMAT_HUDI) {
        return parquetMetadataDecoders;
      }
      throw new Error("This build has no private Parquet reader");
    }
    const contribution = dependencies.capabilities().forProvider(owner.worker)
      .frontendModule("parquetFile").pluginContributions?.metadataPreview;
    if (!contribution) throw new Error("This plugin does not provide metadata Preview");
    return contribution.decode;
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
    formatId: ManagedFormatId,
    openRequest: unknown,
    origin: SourceOrigin = { kind: "local" },
    openedFrom: { rootId: string; entryId: string } | null = null,
  ): Promise<FileOverview> {
    let performanceContext: PluginPerformanceContext | undefined;
    try {
      const impl = opening.implementation ?? await selectOpenImplementation(opening, formatId);
      if (formatId === "parquet") {
        performanceContext = enabledPluginPerformanceContext(
          "open", impl.workerGroupId, opening.openRequestId,
        );
      }
      const frontend = dependencies.capabilities().forProvider(impl)
        .frontendModule(TARGET_KIND_BY_FORMAT[formatId]);
      const pluginOpen = frontend.pluginContributions?.open.decode;
      if (frontend.descriptor.pluginId && !pluginOpen) {
        throw new Error("The selected plugin has no Open decoder");
      }
      const decodeOverview = pluginOpen ?? normalizeOverview;
      const openSchemaVersion = frontend.pluginContributions?.open.resultSchemaVersion
        ?? `prisena-${formatId}-open-result-v1`;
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
          openRequest,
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
        (payload) => decodeOpenResult(formatId, payload, origin, decodeOverview, openSchemaVersion),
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
        ...claimed.value.overview,
        sessionId: attachment.sessionHandle,
        worker,
      };
      sessions.set(attachment.sessionHandle, {
        handle: attachment.sessionHandle,
        formatId,
        overview,
        rawOverview: claimed.value.rawOverview,
        worker,
        sourceReference: attachment.sourceReference,
        origin,
        openedFrom,
        members: new Map(),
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
    const zeroVector = {
      currentRevisionRetainedBytes: 0, dataFileIdentityReferences: 0, partitionIdentities: 0,
      bucketCoordinates: 0, indexEntryOccurrences: 0, deletionVectorDeclarations: 0,
      artifactReferences: 0, historyRetainedBytes: 0, historyRawRootBytes: 0, historyBranches: 0,
      historySnapshots: 0, historySchemas: 0, historyTags: 0, historyGapIntervals: 0,
      historySelectorReferences: 0, remoteClosureRetainedBytes: 0, positiveObjectRevisions: 0,
      negativeObservations: 0, closureMembers: 0, physicalStructureRetainedBytes: 0,
      orcNormalizedRecords: 0, avroBlocks: 0,
    };
    const failure = opening.failure ?? latest?.failureCode;
    const parquetProducer = opening.implementation?.functionId === "parquet.open"
      ? dependencies.capabilities().forProvider(opening.implementation)
        .frontendModule("parquetFile").descriptor
      : null;
    return {
      openRequestId: opening.openRequestId,
      ...(parquetProducer?.pluginId && parquetProducer.providerId
        ? { plugin: { pluginId: parquetProducer.pluginId, workerGroupId: parquetProducer.providerId } }
        : {}),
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
            paimonRetained: { ...zeroVector },
            paimonReserved: { ...zeroVector },
            paimonPhysicalWorkingBytes: 0,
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

  function workspaceSelection(
    rootId: string,
    cache: WorkspaceCache,
    entry: WorkspaceEntry,
    formatId: ManagedFormatId,
  ): Record<string, unknown> {
    if (formatId === "iceberg") {
      if (entry.structuralKind === "directory") return { kind: "tableRoot", rootId, entryId: entry.entryId };
      const metadataDirectory = entry.parentEntryId === undefined ? undefined : cache.entries.get(entry.parentEntryId);
      const rootEntryId = metadataDirectory?.name === "metadata"
        ? metadataDirectory.parentEntryId
        : entry.parentEntryId;
      if (rootEntryId === undefined) {
        throw new Error("Open this Iceberg table from a Workspace Root above its table folder");
      }
      return { kind: "tableRootWithMetadata", rootId, rootEntryId, metadataEntryId: entry.entryId };
    }
    if (FILE_FORMATS.has(formatId)) {
      if (entry.structuralKind !== "file") throw new Error("A file format source must be a file");
      return { kind: "standaloneFile", rootId, entryId: entry.entryId };
    }
    if (entry.structuralKind !== "directory") throw new Error("A table source must be a folder");
    return { kind: "tableRoot", rootId, entryId: entry.entryId };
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

  /** Open one member of a table Session as its own standalone Target. */
  async function openMember(
    owner: SessionRecord,
    member: MemberIdentity,
    openRequestId: string,
  ): Promise<FileOverview> {
    if (member.format === "unknown") throw new Error("That member file has no format-native Open");
    if (!isBuiltInspectionFormat(member.format)) throw new Error("That member format has no standalone Open in this application build");
    const opening = trackOpening(openRequestId, member.relativePath.split("/").pop() ?? null);
    try {
      const impl = await selectOpenImplementation(opening, member.format);
      await host("reopen_session_source", {
        request: { sessionHandle: owner.handle, openRequestId, operationKey: impl.operationKey, workerGroupId: impl.workerGroupId },
      });
    } catch (error) {
      settleOpening(opening, error);
    }
    return openTracked(opening, member.format, { tableMember: member.relativePath }, owner.origin);
  }

  async function paimonMember(owner: SessionRecord, fileReference: string): Promise<MemberIdentity> {
    const cached = owner.members.get(fileReference);
    if (cached) return cached;
    const raw = record(await read(owner, "paimon.membership", { fileReference }, (value) => value));
    if (raw.fileReference !== fileReference) throw new Error("Paimon member identity does not match its reference");
    const format = raw.format;
    const member: MemberIdentity = {
      relativePath: requiredText(raw.relativePath, "relativePath"),
      format: format === "parquet" || format === "orc" || format === "avro" ? format : "unknown",
    };
    owner.members.set(fileReference, member);
    return member;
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
          targetKind: output.targetKind as FileOverview["targetKind"],
        }))
      : [];
    return requireGenerationSnapshot({
      jobId: active.generationId,
      ...(active.plugin ? { plugin: active.plugin } : {}),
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
      const frontend = dependencies.capabilities().forProvider(impl)
        .frontendModule(TARGET_KIND_BY_FORMAT[format]);
      const plugin = frontend.descriptor.pluginId
        ? { pluginId: frontend.descriptor.pluginId, workerGroupId: impl.workerGroupId }
        : null;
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
      const formatId = managedFormat(output.format, "Generated output");
      const opening = trackOpening(openRequestId, output.relativeDisplayPath.split("/").pop() ?? null);
      try {
        const impl = await selectOpenImplementation(opening, formatId);
        await host("accept_published_generation_output", {
          request: { operationKey: impl.operationKey, workerGroupId: impl.workerGroupId, outputReference: outputId, openRequestId },
        });
      } catch (error) {
        settleOpening(opening, error);
      }
      return openTracked(opening, formatId, {});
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
      const formatId = managedFormat(entry.recognition.targetKind, "Workspace entry");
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
      let openRequest: Record<string, unknown> = {};
      try {
        const selection = workspaceSelection(rootId, cache, entry, formatId);
        // A remote Iceberg Open names its metadata file relative to the table
        // root the selection carries; a local one takes the metadata path
        // from the source authority itself.
        if (origin.kind === "remote" && formatId === "iceberg" && typeof selection.rootEntryId === "string") {
          const tableRoot = cache.entries.get(selection.rootEntryId);
          const tablePrefix = tableRoot === undefined ? "" : `${tableRoot.relativeDisplayPath}/`;
          openRequest = { metadataRelativePath: relativeTo(entry.relativeDisplayPath, tablePrefix.replace(/\/$/, "")) ?? entry.relativeDisplayPath };
        }
        const impl = chosen;
        opening.implementation = chosen;
        await host("accept_workspace_entry_source", {
          request: { operationKey: impl.operationKey, workerGroupId: impl.workerGroupId, openRequestId, selection },
        });
      } catch (error) {
        settleOpening(opening, error);
      }
      return { kind: "opened", overview: await openTracked(opening, formatId, openRequest, origin, { rootId, entryId }) };
    },

    /** One native picker, recognition and Open for the formats named. */
    async pickSource(
      openRequestId: string,
      kind: "file" | "directory",
      formats: readonly ManagedFormatId[],
      presentingWindow?: string,
      workerGroupId?: string,
    ): Promise<PickResult> {
      const opening = trackOpening(openRequestId, null);
      let accepted: Record<string, unknown>;
      const selections = new Map<ManagedFormatId, QualifiedFunctionImplementation>();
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
      const formatId = managedFormat(text(accepted.formatId), "Picked source");
      opening.implementation = selections.get(formatId) ?? null;
      if (opening.implementation === null) throw new Error("The picker accepted an unselected format");
      opening.sourceName = text(accepted.displayName) || null;
      return { canceled: false, file: await openTracked(opening, formatId, {}) };
    },

    async openTableMemberAsTarget(sessionId: string, fileReference: string, openRequestId: string): Promise<FileOverview> {
      const owner = session(sessionId);
      const member = owner.formatId === "paimon"
        ? await paimonMember(owner, fileReference)
        : owner.members.get(fileReference);
      if (member === undefined) {
        throw new Error("That member file has not been listed by this Window yet");
      }
      return openMember(owner, member, openRequestId);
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
      return openTracked(opening, owner.formatId, {}, owner.origin, owner.openedFrom);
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

    async getRowGroups(sessionId: string, offset: number, limit: number, fileReference?: string): Promise<Page<RowGroup>> {
      return readSubject(sessionId, "parquet", "structure", "row-groups", fileReference,
        { offset, limit },
        { fileReference, view: { kind: "rowGroups", offset, limit } },
        (value) => parquetDecoders(sessionId, fileReference).rowGroups(value, offset, limit));
    },

    async getColumnChunks(sessionId: string, rowGroup: number, offset: number, limit: number, fileReference?: string): Promise<Page<ColumnChunk>> {
      return readSubject(sessionId, "parquet", "structure", "column-chunks", fileReference,
        { rowGroup, offset, limit },
        { fileReference, view: { kind: "columnChunks", rowGroup, offset, limit } },
        (value) => parquetDecoders(sessionId, fileReference).columnChunks(value, rowGroup, offset, limit));
    },

    async getParquetPages(sessionId: string, rowGroup: number, column: number, offset: number, limit: number, fileReference?: string): Promise<ParquetPagePage> {
      requiredNonNegativeInteger(rowGroup, "requested Page rowGroup");
      requiredNonNegativeInteger(column, "requested Page column");
      requiredNonNegativeInteger(offset, "requested Page window offset");
      const effectiveLimit = effectiveRequestLimit(limit, DEFAULT_PARQUET_PAGE_LIMIT, MAX_PARQUET_PAGE_LIMIT, "requested Page window limit");
      return readSubject(sessionId, "parquet", "structure", "pages", fileReference,
        { rowGroup, column, offset, limit: effectiveLimit },
        { fileReference, view: { kind: "pages", rowGroup, column, offset, limit: effectiveLimit } },
        (value) => parquetDecoders(sessionId, fileReference).pages(value, rowGroup, column, offset, effectiveLimit));
    },

    async getParquetPageDetail(sessionId: string, rowGroup: number, column: number, page: number, fileReference?: string): Promise<ParquetPageDetail> {
      requiredNonNegativeInteger(rowGroup, "requested Page Detail rowGroup");
      requiredNonNegativeInteger(column, "requested Page Detail column");
      requiredNonNegativeInteger(page, "requested Page Detail page");
      return readSubject(sessionId, "parquet", "page-introspect", "page-introspect", fileReference,
        { rowGroup, column, page },
        { fileReference, rowGroup, column, page },
        (value) => parquetDecoders(sessionId, fileReference).pageDetail(value, rowGroup, column, page));
    },

    async previewParquetData(sessionId: string, scope: ParquetPreviewScope, offset: number, limit: number,
      fileReference?: string, diagnosticAttemptId?: string): Promise<InspectionDataPreview> {
      validateParquetPreviewScope(scope);
      requiredNonNegativeInteger(offset, "requested preview offset");
      const effectiveLimit = effectiveRequestLimit(limit, DEFAULT_INSPECTION_PREVIEW_LIMIT, MAX_INSPECTION_PREVIEW_LIMIT, "requested preview limit");
      const owner = session(sessionId);
      const performanceContext = fileReference === undefined
        ? enabledPluginPerformanceContext("dataPreview", owner.worker.workerGroupId,
          safePluginPerformanceId(diagnosticAttemptId)
            ?? `preview-read-${++previewPerformanceSequence}`,
          owner.worker.epochReference)
        : undefined;
      return readSubject(sessionId, "parquet", "preview", "preview", fileReference,
        { scope, offset, limit: effectiveLimit },
        { fileReference, scope, offset, limit: effectiveLimit },
        (value) => {
          if (fileReference !== undefined) return normalizeParquetPreview(value, offset, effectiveLimit, scope, true);
          const contribution = dependencies.capabilities().forProvider(session(sessionId).worker)
            .frontendModule("parquetFile").pluginContributions?.dataPreview;
          if (!contribution) throw new Error("This plugin does not provide data Preview");
          return contribution.decode(value, offset, effectiveLimit, scope, false);
        }, performanceContext);
    },

    // ----- ORC ---------------------------------------------------------------

    async getOrcSchema(sessionId: string, offset: number, limit: number, fileReference?: string): Promise<BoundedPage<OrcSchemaNode>> {
      return readSubject(sessionId, "orc", "structure", "schema", fileReference,
        { offset, limit },
        { fileReference, view: { kind: "schema", offset, limit } },
        (value) => normalizeBoundedPage(value, normalizeOrcSchemaNode));
    },

    async getOrcFileEvidence(sessionId: string, fileReference?: string): Promise<OrcFileEvidence> {
      const owner = session(sessionId);
      if (fileReference === undefined) {
        if (owner.formatId !== "orc") throw new Error("This Session is not a standalone ORC file");
        return normalizeOrcFileEvidence(owner.rawOverview);
      }
      return read(owner, subjectFunction(owner, "orc", "structure", fileReference).functionId,
        { fileReference, view: { kind: "overview" } }, normalizeOrcFileEvidence);
    },

    async getOrcStripes(sessionId: string, offset: number, limit: number, fileReference?: string): Promise<BoundedPage<OrcStripe>> {
      return readSubject(sessionId, "orc", "structure", "stripes", fileReference,
        { offset, limit },
        { fileReference, view: { kind: "stripes", offset, limit } },
        (value) => normalizeBoundedPage(value, normalizeOrcStripe));
    },

    async getOrcStripeColumns(sessionId: string, stripeOrdinal: number, offset: number, limit: number, fileReference?: string): Promise<BoundedPage<OrcColumn>> {
      return readSubject(sessionId, "orc", "structure", "streams", fileReference,
        { view: "columns", stripeOrdinal, offset, limit },
        { fileReference, view: { kind: "columns", stripeOrdinal, offset, limit } },
        (value) => normalizeBoundedPage(value, normalizeOrcColumn));
    },

    async getOrcStreams(sessionId: string, stripeOrdinal: number, columnId: number | undefined, offset: number, limit: number, fileReference?: string): Promise<BoundedPage<OrcStream>> {
      return readSubject(sessionId, "orc", "structure", "streams", fileReference,
        { view: "streams", stripeOrdinal, columnId: columnId ?? null, offset, limit },
        { fileReference, view: { kind: "streams", stripeOrdinal, columnId: columnId ?? null, offset, limit } },
        (value) => normalizeBoundedPage(value, normalizeOrcStream));
    },

    async introspectOrcStream(sessionId: string, stripeOrdinal: number, streamOrdinal: number, fileReference: string | undefined, offset: number, limit: number): Promise<OrcStreamDetail> {
      return readSubject(sessionId, "orc", "stream-introspect", "stream-introspect", fileReference,
        { stripeOrdinal, streamOrdinal, offset, limit },
        { fileReference, stripeOrdinal, streamOrdinal, offset, limit },
        normalizeOrcStreamDetail);
    },

    async previewOrcData(sessionId: string, offset: number, limit: number, fileReference?: string): Promise<InspectionDataPreview> {
      return readSubject(sessionId, "orc", "preview", "preview", fileReference,
        { offset, limit },
        { fileReference, offset, limit },
        (value) => normalizeFormatPreview(value, offset, limit));
    },

    // ----- Avro --------------------------------------------------------------

    async getAvroHeader(sessionId: string, fileReference?: string): Promise<AvroHeaderEvidence> {
      return readSubject(sessionId, "avro", "structure", "header", fileReference,
        {},
        { fileReference, view: { kind: "header" } },
        normalizeAvroHeader);
    },

    async getAvroFileEvidence(sessionId: string, fileReference?: string): Promise<AvroFileEvidence> {
      const owner = session(sessionId);
      if (fileReference === undefined) {
        if (owner.formatId !== "avro") throw new Error("This Session is not a standalone Avro file");
        return normalizeAvroFileEvidence(owner.rawOverview);
      }
      return read(owner, subjectFunction(owner, "avro", "structure", fileReference).functionId,
        { fileReference, view: { kind: "header" } },
        (value) => normalizeAvroFileEvidence(record(value).overview));
    },

    async getAvroSchema(sessionId: string, offset: number, limit: number, fileReference?: string): Promise<BoundedPage<AvroSchemaNode>> {
      return readSubject(sessionId, "avro", "structure", "schema", fileReference,
        { offset, limit },
        { fileReference, view: { kind: "schema", offset, limit } },
        (value) => normalizeBoundedPage(value, normalizeAvroSchemaNode));
    },

    async getAvroBlocks(sessionId: string, offset: number, limit: number, fileReference?: string): Promise<BoundedPage<AvroBlock>> {
      return readSubject(sessionId, "avro", "structure", "blocks", fileReference,
        { offset, limit },
        { fileReference, view: { kind: "blocks", offset, limit } },
        (value) => normalizeBoundedPage(value, normalizeAvroBlock));
    },

    async introspectAvroBlock(sessionId: string, blockOrdinal: number, fileReference?: string): Promise<AvroBlockDetail> {
      return readSubject(sessionId, "avro", "block-detail", "block-detail", fileReference,
        { blockOrdinal },
        { fileReference, blockOrdinal },
        normalizeAvroBlockDetail);
    },

    async previewAvroData(sessionId: string, offset: number, limit: number, fileReference?: string): Promise<InspectionDataPreview> {
      return readSubject(sessionId, "avro", "preview", "preview", fileReference,
        { offset, limit },
        { fileReference, offset, limit },
        (value) => normalizeFormatPreview(value, offset, limit));
    },

    // ----- CSV ---------------------------------------------------------------

    async previewCsvData(sessionId: string, offset: number, limit: number): Promise<InspectionDataPreview> {
      const owner = session(sessionId);
      if (owner.formatId !== "csv") throw new Error("This Session is not a CSV file");
      return read(owner, "csv.preview", { offset, limit }, (value) => normalizeFormatPreview(value, offset, limit));
    },

    // ----- Quick Look --------------------------------------------------------

    async getQuickLookAccount(sessionId: string, request: QuickLookRequest, fileReference?: string): Promise<QuickLookAccount> {
      const owner = session(sessionId);
      if (fileReference !== undefined) {
        return notApplicableQuickLookAccount(
          request,
          "the Worker draws a member file's picture only through its own standalone Target",
        );
      }
      const frontend = dependencies.capabilities().forProvider(owner.worker)
        .frontendModule(owner.overview.targetKind);
      const pluginDecoder = frontend.pluginContributions?.metadataPreview?.decode.quickLook;
      if (frontend.descriptor.pluginId && !pluginDecoder) {
        throw new Error("This plugin does not provide Quick Look");
      }
      return read(owner, `${owner.formatId}.quick-look`, { subject: request.subject, detail: request.detail },
        (value) => pluginDecoder ? pluginDecoder(value) : normalizeQuickLookAccount(value));
    },

    // ----- Paimon ------------------------------------------------------------

    async getPaimonManifests(sessionId: string, offset: number, limit: number): Promise<PaimonManifestPage> {
      if (!BUILD_FORMAT_PAIMON) throw new Error("Paimon is not in this application build");
      requiredNonNegativeInteger(offset, "requested manifest window offset");
      const owner = paimonSession(sessionId);
      return read(owner, "paimon.manifests", { view: "summaries", offset, limit },
        (value) => decodePageEnvelope(record(value), "Manifest page", { offset, limit }, normalizeManifest));
    },

    async getPaimonManifestEntries(sessionId: string, manifest: string, offset: number, limit: number): Promise<PaimonManifestEntryPage> {
      if (!BUILD_FORMAT_PAIMON) throw new Error("Paimon is not in this application build");
      requiredNonNegativeInteger(offset, "requested manifest entry window offset");
      const owner = paimonSession(sessionId);
      return read(owner, "paimon.manifests", { view: "entries", manifestReference: manifest, offset, limit }, (value) => {
        const raw = record(value);
        const returned = requiredText(raw.manifest, "manifest");
        if (returned !== manifest) throw new Error("Manifest entry page does not match the requested manifest");
        return {
          ...decodePageEnvelope(raw, "Manifest entry page", { offset, limit }, normalizeManifestEntry),
          manifest: returned,
          manifestFileName: text(raw.manifestFileName),
          entries: normalizeEntryAvailability(raw.entries),
        };
      });
    },

    async getPaimonCurrentRevisionAccount(sessionId: string): Promise<PaimonCurrentRevisionRoot> {
      if (!BUILD_FORMAT_PAIMON) throw new Error("Paimon is not in this application build");
      const owner = paimonSession(sessionId);
      return read(owner, "paimon.snapshot", {}, (value) => normalizePaimonCurrentRevisionRoot(record(value).currentRevision, "native"));
    },

    async getPaimonAccountPage(sessionId: string, request: PaimonAccountPageRequest): Promise<PaimonAccountPage> {
      if (!BUILD_FORMAT_PAIMON) throw new Error("Paimon is not in this application build");
      validatePaimonAccountPageRequest(request);
      const owner = paimonSession(sessionId);
      const route = paimonPageRoute(request.kind);
      const payload = route.functionId === "paimon.manifests"
        ? { view: "page", kind: request.kind, parent: request.parent, offset: request.offset, limit: request.limit }
        : { kind: request.kind, parent: request.parent, offset: request.offset, limit: request.limit };
      return read(owner, route.functionId, payload, (value) => normalizePaimonAccountPage(value, request, "native"));
    },

    async locatePaimonAccountItem(sessionId: string, request: PaimonAccountItemLocationRequest): Promise<PaimonAccountPage> {
      if (!BUILD_FORMAT_PAIMON) throw new Error("Paimon is not in this application build");
      validatePaimonAccountItemLocationRequest(request);
      const owner = paimonSession(sessionId);
      const route = paimonPageRoute(request.kind);
      const payload = route.functionId === "paimon.manifests"
        ? { view: "locate", kind: request.kind, parent: request.parent, reference: request.reference, limit: request.limit }
        : { kind: request.kind, parent: request.parent, reference: request.reference, limit: request.limit };
      return read(owner, route.functionId, payload, (value) => normalizePaimonLocatedAccountPage(value, request, "native"));
    },

    async getPaimonRetainedValue(sessionId: string, retainedValueReference: string, offset = 0, limit = 0): Promise<PaimonRetainedValueWindow> {
      if (!BUILD_FORMAT_PAIMON) throw new Error("Paimon is not in this application build");
      requiredNonNegativeInteger(offset, "requested retained-value offset");
      requiredNonNegativeInteger(limit, "requested retained-value limit");
      normalizePaimonReference(retainedValueReference, "retained-value");
      const owner = paimonSession(sessionId);
      return read(owner, "paimon.manifests", { view: "retainedValue", retainedValueReference, offset, limit },
        (value) => decodePaimonRetainedValueWindow(value, retainedValueReference, offset, limit));
    },

    async previewPaimonRows(sessionId: string, scope: PaimonPreviewScope, offset: number, limit: number): Promise<InspectionDataPreview> {
      if (!BUILD_FORMAT_PAIMON) throw new Error("Paimon is not in this application build");
      requiredNonNegativeInteger(offset, "Paimon Preview offset");
      if (offset > MAX_PAIMON_PREVIEW_OFFSET) throw new Error("Paimon Preview offset exceeds 500; use Query");
      const effectiveLimit = effectiveRequestLimit(limit, DEFAULT_INSPECTION_PREVIEW_LIMIT, MAX_INSPECTION_PREVIEW_LIMIT, "Paimon Preview limit");
      if (scope.kind === "partition") normalizePaimonReference(scope.partitionReference, "partition");
      else if (scope.kind === "bucket") normalizePaimonReference(scope.bucketReference, "bucket-coordinate");
      else if (scope.kind !== "table") throw new Error("Invalid Paimon Preview scope");
      const owner = paimonSession(sessionId);
      return read(owner, "paimon.logical-preview", { scope, offset, limit: effectiveLimit },
        (value) => normalizePaimonRowsPreview(value, offset, effectiveLimit));
    },

    async previewPaimonFileRows(sessionId: string, fileReference: string, offset: number, limit: number): Promise<InspectionDataPreview> {
      if (!BUILD_FORMAT_PAIMON) throw new Error("Paimon is not in this application build");
      requiredNonNegativeInteger(offset, "requested preview offset");
      const effectiveLimit = effectiveRequestLimit(limit, DEFAULT_INSPECTION_PREVIEW_LIMIT, MAX_INSPECTION_PREVIEW_LIMIT, "requested preview limit");
      const owner = paimonSession(sessionId);
      return read(owner, "paimon.child.parquet.preview", { fileReference, scope: { kind: "file" }, offset, limit: effectiveLimit },
        (value) => normalizeParquetPreview(value, offset, effectiveLimit, { kind: "file" }, true));
    },

    async openPaimonDataFileAsTarget(sessionId: string, fileReference: string, openRequestId: string): Promise<FileOverview> {
      if (!BUILD_FORMAT_PAIMON) throw new Error("Paimon is not in this application build");
      const owner = paimonSession(sessionId);
      return openMember(owner, await paimonMember(owner, fileReference), openRequestId);
    },

    // ----- Iceberg -----------------------------------------------------------

    async getIcebergRevisionAccount(sessionId: string): Promise<IcebergRevisionRoot> {
      if (!BUILD_FORMAT_ICEBERG) throw new Error("Iceberg is not in this application build");
      const owner = formatSession(sessionId, "iceberg");
      return read(owner, "iceberg.snapshot", {}, (value) => normalizeIcebergRevisionRoot(record(value).currentRevision));
    },

    async getIcebergAccountPage(sessionId: string, request: IcebergPageRequest): Promise<IcebergPage> {
      if (!BUILD_FORMAT_ICEBERG) throw new Error("Iceberg is not in this application build");
      validateIcebergPageRequest(request);
      const owner = formatSession(sessionId, "iceberg");
      const route = icebergPageRoute(request);
      const page = await read(owner, route.functionId, route.payload, (value) => normalizeIcebergPage(value, request));
      if (page.kind === "fileIdentities" && owner.overview.targetKind === "icebergTable") {
        const tableLocation = owner.overview.tableLocation;
        for (const item of page.items) {
          if (item.kind !== "fileIdentity" || item.fileRef === null) continue;
          const relativePath = relativeTo(item.location, tableLocation);
          if (relativePath === null) continue;
          owner.members.set(item.fileRef, {
            relativePath,
            format: item.fileFormat === "puffin" ? "unknown" : item.fileFormat,
          });
        }
      }
      return page;
    },

    async getIcebergRetainedValue(sessionId: string, request: IcebergRetainedValueRequest): Promise<IcebergRetainedValueWindow> {
      if (!BUILD_FORMAT_ICEBERG) throw new Error("Iceberg is not in this application build");
      validateIcebergRetainedValueRequest(request);
      const owner = formatSession(sessionId, "iceberg");
      return read(owner, "iceberg.retained-values",
        { view: "value", valueReference: request.valueRef, offset: request.offset, length: request.length },
        (value) => normalizeIcebergRetainedValueWindow(value, request));
    },

    // ----- Delta -------------------------------------------------------------

    async getDeltaRevisionAccount(sessionId: string): Promise<DeltaArenaRoot> {
      if (!BUILD_FORMAT_DELTA) throw new Error("Delta is not in this application build");
      const owner = formatSession(sessionId, "delta");
      return read(owner, "delta.revision", {}, (value) => normalizeDeltaArenaRoot(record(record(value).overview).format));
    },

    async getDeltaAccountPage(sessionId: string, request: DeltaPageRequest): Promise<DeltaPage> {
      if (!BUILD_FORMAT_DELTA) throw new Error("Delta is not in this application build");
      validateDeltaPageRequest(request);
      const kind = deltaPageKindFromParentReference(request.parentRef);
      if (!kind) throw new Error("Delta page parent is not a known section reference");
      const owner = formatSession(sessionId, "delta");
      const window = { cursor: request.cursor, offset: request.offset ?? null, limit: request.limit };
      const route = kind === "logArtifacts"
        ? { functionId: "delta.log", payload: { view: "artifacts", ...window } }
        : kind === "actionOccurrences"
          ? { functionId: "delta.log", payload: { view: "actions", ...window } }
          : kind === "activeFiles"
            ? { functionId: "delta.files", payload: window }
            : kind === "tombstones"
              ? { functionId: "delta.tombstones", payload: window }
              : { functionId: "delta.provider-inventory", payload: window };
      const page = await read(owner, route.functionId, route.payload, (value) => normalizeDeltaPage(value, request, kind));
      for (const item of page.items) {
        if (item.kind === "activeFile") {
          owner.members.set(item.value.fileReference, { relativePath: item.value.path, format: "parquet" });
        }
      }
      return page;
    },

    async getDeltaRetainedRaw(sessionId: string, request: DeltaRetainedRawRequest): Promise<DeltaRetainedRawWindow> {
      if (!BUILD_FORMAT_DELTA) throw new Error("Delta is not in this application build");
      validateDeltaRetainedRawRequest(request);
      const owner = formatSession(sessionId, "delta");
      return read(owner, "delta.log",
        { view: "raw", artifactReference: request.artifactRef, offset: request.offset, length: request.length },
        (value) => normalizeDeltaRetainedRawWindow(value, request));
    },

    // ----- Hudi --------------------------------------------------------------

    async getHudiRevisionAccount(sessionId: string): Promise<HudiArenaRoot> {
      if (!BUILD_FORMAT_HUDI) throw new Error("Hudi is not in this application build");
      const owner = formatSession(sessionId, "hudi");
      return read(owner, "hudi.instant", {}, (value) => normalizeHudiArenaRoot(record(record(value).overview).format));
    },

    async getHudiAccountPage(sessionId: string, request: HudiPageRequest): Promise<HudiAccountPage> {
      if (!BUILD_FORMAT_HUDI) throw new Error("Hudi is not in this application build");
      validateHudiPageRequest(request);
      const owner = formatSession(sessionId, "hudi");
      const route = hudiPageRoute(request);
      const page = await read(owner, route.functionId, route.payload, (value) => normalizeHudiPage(value, request));
      for (const item of page.items) {
        if (item.kind === "activeBaseFile") {
          owner.members.set(item.fileRef, {
            relativePath: item.relativePath,
            format: item.format === "parquet" || item.format === "orc" || item.format === "avro" ? item.format : "unknown",
          });
        }
      }
      return page;
    },

    async getHudiRetainedRaw(sessionId: string, request: HudiRawRequest): Promise<HudiRawWindow> {
      if (!BUILD_FORMAT_HUDI) throw new Error("Hudi is not in this application build");
      validateHudiRawRequest(request);
      const owner = formatSession(sessionId, "hudi");
      return read(owner, "hudi.raw-values",
        { view: "window", valueReference: request.valueRef, offset: request.offset, length: request.length },
        (value) => normalizeHudiRaw(value, request));
    },

    // ----- Query -------------------------------------------------------------

    async runQuery(
      sessionId: string,
      sql: string,
      icebergQuery?: IcebergQueryAvailability,
      deltaQuery?: DeltaCapabilityStatus,
      hudiQuery?: HudiQueryAvailability,
      observer?: QueryOperationObserver,
    ): Promise<RetainedRun> {
      if (icebergQuery?.status === "disabled") throw new Error(icebergQuery.reason);
      if (deltaQuery !== undefined && deltaQuery !== "available") throw new Error(`Delta Query is ${deltaQuery}.`);
      if (hudiQuery?.status === "disabled") throw new Error(hudiQuery.reason);
      const owner = session(sessionId);
      const functionId = `${owner.formatId}.query`;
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
        const plugin = dependencies.capabilities().forProvider(owner.worker)
          .frontendModule(owner.overview.targetKind).pluginContributions;
        const claimed = await claimFormatJobResult(outcome.jobId, (payload, result) => {
          if (result.queryRun === undefined || result.queryRun.runId !== result.workerJobId) {
            throw new Error("Query Run envelope does not name this Job");
          }
          if (plugin) {
            if (!plugin.query) throw new Error("This plugin does not provide Query results");
            const privateResult = plugin.query.decode(payload, {
              runId: outcome.jobId,
              workerJobId: result.workerJobId,
              durationMs,
              sql,
              targetBinding,
            });
            const offeredRunPageKeys = admitOfferedRunPages(plugin.query, privateResult);
            return Object.freeze({
              kind: "plugin" as const,
              providerId: owner.worker.workerGroupId,
              runId: outcome.jobId,
              status: "completed" as const,
              durationMs,
              sql,
              targetBinding,
              privateResult,
              encodedPayloadBytes: result.encodedPayloadBytes,
              offeredRunPageKeys,
            });
          }
          // Legacy development formats retain their existing DataFusion adapter
          // until their own complete frontend contributions are migrated.
          const raw = record(payload);
          if (raw.schemaVersion !== "prisena-datafusion-query-result-v1") {
            throw new Error("Query returned an unsupported private result");
          }
          if (raw.runId !== result.workerJobId) {
            throw new Error("Query Run envelope does not name this Job");
          }
          const execution = record(record(raw.output).execution);
          let queryScanAccountAvailability: QueryResult["queryScanAccountAvailability"] = { status: "noPaimonScan" };
          if (BUILD_FORMAT_PAIMON && owner.formatId === "paimon") {
            queryScanAccountAvailability = {
              status: "notImplemented",
              reason: "samePassObserverUnavailable",
              dependencyRevision: PAIMON_DEPENDENCY_REVISION,
            };
          }
          return normalizeQuery({
            runId: outcome.jobId,
            status: "completed",
            durationMs,
            sql: text(raw.sql, sql),
            targetBinding,
            planEvidence: execution.planEvidence,
            columns: execution.columns,
            rows: execution.rows,
            totalRows: execution.totalRows,
            totalBatches: execution.totalBatches,
            batches: execution.batches,
            queryScanAccountAvailability,
          }, sql);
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

  function paimonSession(sessionId: string): SessionRecord {
    return formatSession(sessionId, "paimon");
  }

  function formatSession(sessionId: string, formatId: ManagedFormatId): SessionRecord {
    const owner = session(sessionId);
    if (owner.formatId !== formatId) throw new Error(`This Session is not a ${formatId} target`);
    return owner;
  }
}

export type NativeInspectorApi = ReturnType<typeof createNativeInspectorApi>;

function paimonPageRoute(kind: PaimonAccountPageRequest["kind"]): { functionId: string } {
  switch (kind) {
    case "manifestOccurrences":
    case "manifestArtifacts":
    case "manifestEntries":
      return { functionId: "paimon.manifests" };
    case "dataFileIdentities":
      return { functionId: "paimon.membership" };
    case "partitions":
    case "bucketCoordinates":
      return { functionId: "paimon.layout" };
    case "changelogEntries":
      return { functionId: "paimon.changelog" };
    case "indexEntries":
    case "deletionVectors":
      return { functionId: "paimon.indexes" };
  }
}

function icebergPageRoute(request: IcebergPageRequest): { functionId: string; payload: unknown } {
  const window = { offset: request.offset, limit: request.limit };
  switch (request.kind) {
    case "snapshotSummary":
      return { functionId: "iceberg.snapshot", payload: { view: "snapshotSummary", ...window } };
    case "schemaFields":
      return { functionId: "iceberg.schema", payload: window };
    case "partitionSpecs":
      return { functionId: "iceberg.partition-specs", payload: window };
    case "sortOrders":
      return { functionId: "iceberg.sort-orders", payload: window };
    case "manifestOccurrences":
      return { functionId: "iceberg.manifests", payload: { view: "occurrences", ...window } };
    case "manifestArtifacts":
      return { functionId: "iceberg.manifests", payload: { view: "artifacts", ...window } };
    case "manifestEntries":
      if (request.parentRef === null) throw new Error("Iceberg manifest entries need their manifest reference");
      return { functionId: "iceberg.manifests", payload: { view: "entries", manifestReference: request.parentRef, ...window } };
    case "fileIdentities":
      return { functionId: "iceberg.files", payload: window };
    case "retainedValues":
      return { functionId: "iceberg.retained-values", payload: { view: "page", ...window } };
  }
}

function hudiPageRoute(request: HudiPageRequest): { functionId: string; payload: unknown } {
  const window = { offset: request.offset, limit: request.limit };
  switch (request.kind) {
    case "timelineOccurrences":
      return { functionId: "hudi.timeline", payload: { view: "occurrences", ...window } };
    case "instantMetadata":
      return { functionId: "hudi.timeline", payload: { view: "instantMetadata", ...window } };
    case "partitions":
    case "fileGroups":
    case "fileSlices":
      return { functionId: "hudi.layout", payload: { view: request.kind, ...window } };
    case "artifacts":
    case "logBlocks":
    case "activeBaseFiles":
      return { functionId: "hudi.artifacts", payload: { view: request.kind, ...window } };
    case "rawValues":
      return { functionId: "hudi.raw-values", payload: { view: "page", ...window } };
  }
}

/**
 * The Worker's Open result, decoded through the same Overview decoder the
 * Browser Mock is held to. The Session Handle is not known until the receipt
 * attaches, so the identity is validated with a placeholder and replaced by
 * the caller.
 */
function decodeOpenResult(
  formatId: ManagedFormatId,
  payload: unknown,
  origin: SourceOrigin,
  decodeOverview: typeof normalizeOverview,
  resultSchemaVersion: string,
): { overview: FileOverview; rawOverview: Record<string, unknown> } {
  const result = record(payload);
  if (result.schemaVersion !== resultSchemaVersion) {
    throw new Error(`${formatId} Open returned an unsupported result`);
  }
  const published = record(result.overview);
  const rawOverview = formatId === "delta" || formatId === "hudi"
    ? { ...withoutKey(published, "format"), ...record(published.format) }
    : { ...published };
  const overview = decodeOverview({
    ...rawOverview,
    targetKind: TARGET_KIND_BY_FORMAT[formatId],
    sessionId: "session-handle-pending",
    sourceAccess: origin.kind === "local"
      ? { kind: "local" }
      : remoteSourceAccess(origin.facts, typeof rawOverview.sourceRevision === "string" ? rawOverview.sourceRevision : ""),
    worker: undefined,
  });
  if (overview === null) throw new Error(`${formatId} Open returned no Overview`);
  return { overview, rawOverview };
}

/**
 * The remote source access a Worker-owned Session presents: the Connection
 * facts the Mount was opened under, and the revision guard the Worker bound
 * the Session to. A standalone object's revision arrives as
 * `etag-<digest>` or `version-<digest>`; a table's revision is the format's
 * own bound revision, whose fingerprint digest is the twelve hex characters
 * it carries. The fingerprint is a correlation label, not evidence.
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

function withoutKey(value: Record<string, unknown>, key: string): Record<string, unknown> {
  const copy = { ...value };
  delete copy[key];
  return copy;
}

function decodePaimonRetainedValueWindow(
  value: unknown,
  retainedValueReference: string,
  offset: number,
  limit: number,
): PaimonRetainedValueWindow {
  const raw = record(value);
  const reference = normalizePaimonReference(raw.reference, "retained-value");
  if (reference !== retainedValueReference) {
    throw new Error("Retained value window does not match the requested reference");
  }
  const returnedOffset = requiredNonNegativeInteger(raw.offset, "retained-value offset");
  const returnedLimit = requiredNonNegativeInteger(raw.limit, "retained-value limit");
  const total = requiredNonNegativeInteger(raw.total, "retained-value total");
  if (
    returnedLimit < 1
    || returnedLimit > 64 * 1024
    || returnedOffset !== Math.min(offset, total)
    || (limit > 0 && returnedLimit !== Math.min(limit, 64 * 1024))
  ) {
    throw new Error("Retained value window does not match the requested bounds");
  }
  const bytesBase64 = requiredText(raw.bytesBase64, "bytesBase64");
  let returnedBytes: number;
  try {
    returnedBytes = atob(bytesBase64).length;
  } catch {
    throw new Error("Retained value window returned invalid base64");
  }
  if (returnedBytes > returnedLimit || returnedOffset + returnedBytes > total) {
    throw new Error("Retained value window returned impossible byte bounds");
  }
  return {
    reference,
    kind: requiredText(raw.kind, "kind"),
    offset: returnedOffset,
    limit: returnedLimit,
    total,
    bytesBase64,
  };
}

export { formatOf as nativeFormatOfTargetKind };
