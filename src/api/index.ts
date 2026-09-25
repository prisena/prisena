import { browserOpen, browserOpenSnapshots, cancelBrowserRequest, setBrowserQueryRunning } from "./browserOpenRequests";
import {
  BUILD_FORMAT_AVRO, BUILD_FORMAT_CSV, BUILD_FORMAT_DELTA, BUILD_FORMAT_HUDI,
  BUILD_FORMAT_ICEBERG, BUILD_FORMAT_ORC, BUILD_FORMAT_PAIMON, BUILD_FORMAT_PARQUET,
  BUILD_GENERATOR, isBuiltInspectionFormat,
} from "../buildSelection";
import { DEFAULT_INSPECTION_PREVIEW_LIMIT, MAX_INSPECTION_PREVIEW_LIMIT, MAX_PAIMON_PREVIEW_OFFSET } from "../shared/previewPolicy";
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
import { browserMockRun } from "../formats/frontend/browserMock";
import { startNativePluginPerformance } from "./pluginPerformanceNative";
import { QueryCanceledError, type QueryCancelDisposition, type QueryOperationObserver } from "./queryOperation";
import {
  normalizeIcebergPage,
  normalizeIcebergRetainedValueWindow,
  normalizeIcebergRevisionRoot,
  validateIcebergPageRequest,
  validateIcebergRetainedValueRequest,
} from "./icebergDecode";
import { deltaPageKindFromParentReference, normalizeDeltaArenaRoot, normalizeDeltaPage, normalizeDeltaRetainedRawWindow, validateDeltaPageRequest, validateDeltaRetainedRawRequest } from "./deltaDecode";
import { browserDeltaMemberIdentity, browserDeltaOwnsFileReference, mockDeltaOverview, mockDeltaPage, mockDeltaRetainedRawWire, mockDeltaRoot } from "./deltaBrowserFixtures";
import { normalizeHudiArenaRoot, normalizeHudiPage, normalizeHudiRaw, validateHudiPageRequest, validateHudiRawRequest } from "./hudiDecode";
import { browserHudiMemberIdentity, browserHudiOwnsFileReference, mockHudiDisabledOverview, mockHudiMorOverview, mockHudiOverview, mockHudiPage, mockHudiRaw, mockHudiRoot } from "./hudiBrowserFixtures";
import {
  browserIcebergMemberIdentity,
  browserIcebergOwnsFileReference,
  mockIcebergAvroFileRef,
  mockIcebergOrcFileRef,
  mockIcebergOverview,
  mockQueryableIcebergOverview,
  mockIcebergPage,
  mockIcebergRetainedValue,
  mockIcebergRoot,
} from "./icebergBrowserFixtures";
import {
  DEFAULT_PARQUET_PAGE_LIMIT,
  MAX_PARQUET_PAGE_LIMIT,
  RemoteSessionCommandError,
  decodePageEnvelope,
  effectiveRequestLimit,
  normalizeAvroBlock,
  normalizeAvroBlockDetail,
  normalizeAvroFileEvidence,
  normalizeAvroHeader,
  normalizeAvroSchemaNode,
  normalizeAwsBucketRegionResolutionResponse,
  normalizeBucketDiscoveryResponse,
  normalizeColumnChunk,
  normalizeConnectionAvailability,
  normalizeConnectionMutationOutcome,
  normalizeConnectionRegistryRuntime,
  normalizeCredentialVault,
  normalizeCredentialVaultOutcome,
  normalizeEntryAvailability,
  normalizeFormatPreview,
  normalizePaimonRowsPreview,
  normalizeManifest,
  normalizeManifestEntry,
  normalizeMountedRootCheckResponse,
  normalizeOrcColumn,
  normalizeOrcFileEvidence,
  normalizeBoundedPage,
  normalizeOrcSchemaNode,
  normalizeOrcStream,
  normalizeOrcStreamDetail,
  normalizeOrcStripe,
  normalizeOpenAttempt,
  normalizeOverview,
  normalizeParquetPageDetail,
  normalizeParquetPagePage,
  normalizeParquetPreview,
  normalizePortableSettingsExportResult,
  normalizeQuery,
  normalizeRegistryReplacementResult,
  normalizeRemoteOperationError,
  normalizeRowGroup,
  normalizeWorkspaceActivation,
  normalizeWorkspaceEntryPage,
  normalizeWorkspaceEntryRecognitionBatch,
  number,
  record,
  requiredNonNegativeInteger,
  requiredText,
  requiredUnsignedInteger,
  text,
  validateAwsBucketRegionResolutionRequest,
  validateBucketDiscoveryRequest,
  validateParquetPreviewScope,
} from "./decode";
import {
  browserAbsentQuickLookAccount,
  browserAvroQuickLookAccount,
  browserCsvQuickLookAccount,
  browserDeltaQuickLookAccount,
  browserHudiQuickLookAccount,
  browserIcebergQuickLookAccount,
  browserOrcQuickLookAccount,
  browserPaimonQuickLookAccount,
  browserParquetQuickLookAccount,
  mockDeltaQuickLookFixture,
  mockHudiQuickLookFixture,
  mockIcebergQuickLookFixture,
} from "./quickLookBrowserFixtures";
import { normalizeQuickLookAccount } from "./quickLookDecode";
import {
  normalizePaimonAccountPage,
  normalizePaimonCurrentRevisionRoot,
  normalizePaimonLocatedAccountPage,
  normalizePaimonReference,
  validatePaimonAccountItemLocationRequest,
  validatePaimonAccountPageRequest,
} from "./paimonDecode";
import {
  browserPaimonAccountPage,
  browserPaimonCurrentRevisionRoot,
  browserPaimonLocatedAccountItemPage,
  browserPaimonOwnsFileReference,
  browserPaimonRetainedText,
} from "./paimonBrowserFixtures";
import {
  mockAvroBlockDetail,
  mockAvroBlockPage,
  mockAvroFileEvidence,
  mockAvroHeader,
  mockAvroOverview,
  mockAvroSchemaPage,
  mockAvroStructureFixture,
  mockCsvOverview,
  mockFormatPreview,
  mockOrcColumnPage,
  mockOrcOverview,
  mockOrcSchemaPage,
  mockOrcStreamDetail,
  mockOrcStreamPage,
  mockOrcFileEvidence,
  mockOrcStripePage,
  mockOrcStructureFixture,
  mockPaimonOrcFileReference,
} from "./formatBrowserFixtures";
import {
  asCheckingWorkspaceEntry,
  validateMockPreviewScope,
  browserBucketCursors,
  browserConnectionMutation,
  browserConnectionRegistry,
  getBrowserCredentialVault,
  manageBrowserCredentialVault,
  browserMountedWorkspaceRoots,
  browserIcebergSession,
  browserPaimonSession,
  browserParquetFixture,
  browserSession,
  browserSessions,
  cancelBrowserOpen,
  discardBrowserOpenResult,
  mockPick,
  browserWorkspaceCursors,
  browserWorkspacePublishedEntries,
  browserWorkspaceRoots,
  cloneBrowserConnectionRegistry,
  currentBrowserWorkspaceGeneration,
  freshMockOverview,
  nextBrowserBucketCursor,
  nextBrowserRun,
  nextBrowserWorkspaceCursor,
  nextBrowserWorkspaceGeneration,
  replaceBrowserConnectionRegistry,
} from "./browserFixtures";
import { invoke } from "@tauri-apps/api/core";
import {
  makeMockColumnChunks,
  makeMockPaimonEntries,
  makeMockParquetPageDetail,
  makeMockParquetPages,
  makeMockParquetPreview,
  mockDelay,
  mockOverview,
  mockPaimonFileReferences,
  mockPaimonManifests,
  mockPaimonOverview,
  mockPaimonParquetOverview,
  mockQueryResult,
  mockRemoteWorkspaceEntries,
  mockWorkspaceEntriesByParent,
  mockWorkspaceOverviewByEntry,
  mockWorkspaceRoot,
  mockWorkspaceRootEntries,
} from "../mockData";
import type {
  AvroBlock,
  AvroBlockDetail,
  AvroFileEvidence,
  AvroHeaderEvidence,
  AvroSchemaNode,
  ColumnChunk,
  FileOverview,
  IcebergPage,
  IcebergPageRequest,
  IcebergQueryAvailability,
  IcebergRetainedValueRequest,
  IcebergRetainedValueWindow,
  IcebergRevisionRoot,
  DeltaArenaRoot,
  DeltaPage,
  DeltaPageRequest,
  DeltaRetainedRawRequest,
  DeltaRetainedRawWindow,
  HudiArenaRoot,HudiAccountPage,HudiPageRequest,HudiRawRequest,HudiRawWindow,
  HudiQueryAvailability,
  DeltaCapabilityStatus,
  OpenAttemptSnapshot,
  OrcColumn,
  OrcFileEvidence,
  BoundedPage,
  OrcSchemaNode,
  OrcStream,
  OrcStripe,
  PaimonManifestEntryPage,
  PaimonManifestPage,
  PaimonPreviewScope,
  PaimonAccountItemLocationRequest,
  PaimonAccountPage,
  PaimonAccountPageRequest,
  PaimonCurrentRevisionRoot,
  PaimonRetainedValueWindow,
  InspectionDataPreview,
  ParquetPageDetail,
  ParquetPagePage,
  ParquetPreviewScope,
  QueryResult,
  RetainedRun,
  QuickLookAccount,
  QuickLookRequest,
  RowGroup,
  RunTargetBinding,
  WorkspaceActivation,
  WorkspaceEntryPage,
  WorkspaceEntryRecognitionBatch,
  WorkspaceRoot,
} from "../types";
import type {
  AwsBucketRegionResolutionRequest,
  AwsBucketRegionResolutionResponse,
  BucketCandidate,
  BucketDiscoveryRequest,
  BucketDiscoveryResponse,
  ConnectionCheckRequest,
  ConnectionCheckResponse,
  ConnectionMutation,
  ConnectionMutationOutcome,
  ConnectionRegistryRuntime,
  CredentialVaultProjection,
  CredentialVaultAction,
  CredentialVaultOutcome,
  ConnectionRevocationRequest,
  ConnectionRevocationResponse,
  MountedRootCheckRequest,
  MountedRootCheckResponse,
  MountedRootOpenResult,
  OpenRootDisposition,
  Page,
  PickResult,
  PortableSettingsExportResult,
  RegistryReplacementResult,
  WorkspaceRootPickResult,
} from "./types";

export const isTauri = () => (
  typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__)
);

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

async function invokeRemoteSessionCommand<T>(
  command: string,
  args: Record<string, unknown>,
): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    const envelope = normalizeRemoteOperationError(error);
    if (envelope) throw new RemoteSessionCommandError(envelope);
    throw error;
  }
}

function requireBrowserFormatSubject(
  sessionId: string,
  targetKind: "orcFile" | "avroFile" | "csvFile",
  fileReference?: string,
) {
  const { overview } = browserSession(sessionId);
  if (overview.targetKind === targetKind && fileReference === undefined) return;
  if (
    overview.targetKind === "paimonTable"
    && targetKind === "orcFile"
    && fileReference === mockPaimonOrcFileReference
  ) return;
  if (
    BUILD_FORMAT_ICEBERG && overview.targetKind === "icebergTable"
    && fileReference !== undefined
    && browserIcebergOwnsFileReference(fileReference)
    && (
      (targetKind === "orcFile" && fileReference === mockIcebergOrcFileRef)
      || (targetKind === "avroFile" && fileReference === mockIcebergAvroFileRef)
    )
  ) return;
  throw new Error("Browser Mock format subject is not owned by this Session");
}

/**
 * The browser preview's nested ORC and Avro member subjects.
 *
 * They resolve to a Session that owns them, so they are not foreign — a member
 * file's picture is drawn under the table that admitted it — but no Route asks
 * for one: an ORC or Avro member is addressed through `physical`, and the
 * Iceberg adapter draws a picture only for a Parquet `within`. Naming them here
 * keeps that a stated cut rather than a throw a reader would have to interpret.
 */
const browserNonParquetMembers: ReadonlySet<string> = new Set([
  mockPaimonOrcFileReference,
  ...(BUILD_FORMAT_ICEBERG ? [mockIcebergOrcFileRef, mockIcebergAvroFileRef] : []),
]);

type BrowserTableMemberAdapter = {
  owns(fileReference: string): boolean;
  identity(fileReference: string): { relativePath: string; format: string } | null;
};

const browserTableMemberAdapters: Partial<Record<"icebergTable" | "deltaTable" | "hudiTable", BrowserTableMemberAdapter>> = {
  ...(BUILD_FORMAT_ICEBERG ? { icebergTable: {
    owns: browserIcebergOwnsFileReference,
    identity: browserIcebergMemberIdentity,
  } } : {}),
  ...(BUILD_FORMAT_DELTA ? { deltaTable: {
    owns: browserDeltaOwnsFileReference,
    identity: browserDeltaMemberIdentity,
  } } : {}),
  ...(BUILD_FORMAT_HUDI ? { hudiTable: {
    owns: browserHudiOwnsFileReference,
    identity: browserHudiMemberIdentity,
  } } : {}),
};

function browserQuickLookAccount(
  sessionId: string,
  request: QuickLookRequest,
  fileReference?: string,
): QuickLookAccount {
  const { overview } = browserSession(sessionId);
  if (fileReference !== undefined && browserNonParquetMembers.has(fileReference)) {
    return browserAbsentQuickLookAccount(
      request,
      "the Browser Mock draws a member file's picture only for Parquet members",
    );
  }
  if (overview.targetKind === "parquetFile" || fileReference !== undefined) {
    // Rejects a File Reference this Session never minted, which is what keeps
    // a member picture inside the table that admitted the member.
    return browserParquetQuickLookAccount(
      browserParquetFixture(sessionId, fileReference),
      request,
    );
  }
  if (BUILD_FORMAT_PAIMON && overview.targetKind === "paimonTable") {
    return browserPaimonQuickLookAccount(overview, request);
  }
  if (overview.targetKind === "orcFile") {
    return browserOrcQuickLookAccount(mockOrcStructureFixture(), request);
  }
  if (overview.targetKind === "avroFile") {
    return browserAvroQuickLookAccount(mockAvroStructureFixture(), request);
  }
  if (overview.targetKind === "csvFile") {
    // The one absence here that is a property of the format rather than of the
    // Browser Mock, and it stays true after every phase.
    return browserCsvQuickLookAccount(request);
  }
  if (BUILD_FORMAT_ICEBERG && overview.targetKind === "icebergTable") {
    return browserIcebergQuickLookAccount(
      mockIcebergQuickLookFixture(overview),
      request,
    );
  }
  if (BUILD_FORMAT_DELTA && overview.targetKind === "deltaTable") {
    return browserDeltaQuickLookAccount(mockDeltaQuickLookFixture(overview), request);
  }
  if (BUILD_FORMAT_HUDI && overview.targetKind === "hudiTable") {
    return browserHudiQuickLookAccount(mockHudiQuickLookFixture(overview), request);
  }
  return browserAbsentQuickLookAccount(
    request,
    "the Browser Mock draws no picture for this target kind",
  );
}

/**
 * The Worker-backed data layer of a native Window. Its capability facade is
 * bound by the realm's bootstrap; the Browser Mock never reaches it.
 */
const native = createNativeInspectorApi({ capabilities: boundNativeFormatCapabilities });
if (isTauri()) void startNativePluginPerformance();
const browserQueries = new Map<string, { attemptId: string; cancel(): void }>();

const disabledGeneratorApi: GeneratorApi = {
  getGenerationState: async () => null,
  pickGenerationDirectory: async () => null,
  startGeneration: async () => { throw new Error("Generate is not in this application build"); },
  cancelGeneration: async () => { throw new Error("Generate is not in this application build"); },
  openGeneratedTarget: async () => { throw new Error("Generate is not in this application build"); },
  revealGenerationDirectory: async () => { throw new Error("Generate is not in this application build"); },
};

export const inspectorApi = {
  ...(BUILD_GENERATOR ? createGeneratorApi(isTauri, native.generator) : disabledGeneratorApi),
  async pickWorkspaceRoot(): Promise<WorkspaceRootPickResult> {
    if (!isTauri()) {
      browserWorkspaceRoots.add(mockWorkspaceRoot.rootId);
      return mockDelay({ kind: "boundCaller", root: { ...mockWorkspaceRoot } }, 220);
    }
    return native.pickWorkspaceRoot();
  },

  async getWindowWorkspaceRoot(): Promise<WorkspaceRoot | null> {
    if (!isTauri()) return null;
    return native.getWindowWorkspaceRoot();
  },

  async getCredentialVault(): Promise<CredentialVaultProjection> {
    if (!isTauri()) return mockDelay(getBrowserCredentialVault(), 100);
    return normalizeCredentialVault(await invoke<unknown>("get_credential_vault"));
  },

  async manageCredentialVault(action: CredentialVaultAction): Promise<CredentialVaultOutcome> {
    if (!isTauri()) return mockDelay(manageBrowserCredentialVault(action), 120);
    return normalizeCredentialVaultOutcome(
      await invoke<unknown>("manage_credential_vault", { action }),
    );
  },

  async getConnectionRegistry(): Promise<ConnectionRegistryRuntime> {
    if (!isTauri()) {
      return mockDelay({
        status: "ready",
        registry: cloneBrowserConnectionRegistry(),
      }, 120);
    }
    return normalizeConnectionRegistryRuntime(
      await invoke<unknown>("get_connection_registry"),
    );
  },

  async recoverConnectionRegistry(): Promise<ConnectionRegistryRuntime> {
    if (!isTauri()) {
      return mockDelay({
        status: "ready",
        registry: cloneBrowserConnectionRegistry(),
      }, 120);
    }
    return normalizeConnectionRegistryRuntime(
      await invoke<unknown>("recover_connection_registry"),
    );
  },

  async exportConnectionSettings(): Promise<PortableSettingsExportResult> {
    if (!isTauri()) {
      return mockDelay({
        kind: "exported",
        documentRevision: browserConnectionRegistry.documentRevision,
      }, 120);
    }
    return normalizePortableSettingsExportResult(
      await invoke<unknown>("export_connection_settings"),
    );
  },

  async importConnectionSettings(
    expectedDocumentRevision: number,
  ): Promise<RegistryReplacementResult | null> {
    if (!Number.isSafeInteger(expectedDocumentRevision) || expectedDocumentRevision < 0) {
      throw new Error("Settings Document Revision is invalid");
    }
    if (!isTauri()) return mockDelay(null, 120);
    const raw = await invoke<unknown>("import_connection_settings", {
      expectedDocumentRevision,
    });
    return raw === null ? null : normalizeRegistryReplacementResult(raw);
  },

  async resetApplicationSettings(
    expectedDocumentRevision: number,
  ): Promise<RegistryReplacementResult> {
    if (!Number.isSafeInteger(expectedDocumentRevision) || expectedDocumentRevision < 0) {
      throw new Error("Settings Document Revision is invalid");
    }
    if (!isTauri()) {
      const changed = browserConnectionRegistry.connections.length > 0
        || browserConnectionRegistry.mountedRoots.length > 0;
      if (changed) {
        const current = browserConnectionRegistry;
        replaceBrowserConnectionRegistry({
          documentRevision: current.documentRevision + 1,
          connections: [],
          mountedRoots: [],
          connectionDeletionTombstoneCount:
            current.connectionDeletionTombstoneCount + current.connections.length,
          credentialCleanupTombstoneCount:
            current.credentialCleanupTombstoneCount + current.connections.filter(
              (connection) => connection.credentialSource.kind === "vaultStatic",
            ).length,
        });
      }
      return mockDelay({
        changed,
        registry: cloneBrowserConnectionRegistry(),
      }, 180);
    }
    return normalizeRegistryReplacementResult(
      await invoke<unknown>("reset_application_settings", {
        expectedDocumentRevision,
      }),
    );
  },

  async applyConnectionMutation(
    mutation: ConnectionMutation,
  ): Promise<ConnectionMutationOutcome> {
    if (!Number.isSafeInteger(mutation.expectedDocumentRevision)
      || mutation.expectedDocumentRevision < 0) {
      throw new Error("Settings Document Revision is invalid");
    }
    if (!isTauri()) return mockDelay(browserConnectionMutation(mutation), 180);
    return normalizeConnectionMutationOutcome(
      await invoke<unknown>("apply_connection_mutation", { mutation }),
    );
  },

  async checkConnection(
    request: ConnectionCheckRequest,
  ): Promise<ConnectionCheckResponse> {
    if (!request.connectionId || !request.connectionRevision || !request.requestId) {
      throw new Error("Connection Check request is invalid");
    }
    if (!isTauri()) {
      const connection = browserConnectionRegistry.connections.find(
        (candidate) => candidate.connectionId === request.connectionId,
      );
      if (!connection || connection.connectionRevision !== request.connectionRevision) {
        throw new Error("Connection Revision is stale");
      }
      return mockDelay({
        requestId: request.requestId,
        outcome: {
          availability: "ready",
          proof: "localConstructionOnly",
        },
      }, 160);
    }
    const raw = record(await invoke<unknown>("check_connection", {
      connectionId: request.connectionId,
      connectionRevision: request.connectionRevision,
      requestId: request.requestId,
    }));
    const outcome = record(raw.outcome);
    if (raw.requestId !== request.requestId
      || outcome.proof !== "localConstructionOnly") {
      throw new Error("Native Connection Check returned an invalid response");
    }
    return {
      requestId: request.requestId,
      outcome: {
        availability: normalizeConnectionAvailability(outcome.availability),
        proof: "localConstructionOnly",
      },
    };
  },

  async revokePreviousConnectionRevisions(
    request: ConnectionRevocationRequest,
  ): Promise<ConnectionRevocationResponse> {
    if (!request.connectionId
      || !request.currentConnectionRevision
      || !request.requestId) {
      throw new Error("Connection Revocation request is invalid");
    }
    if (!isTauri()) {
      const connection = browserConnectionRegistry.connections.find(
        (candidate) => candidate.connectionId === request.connectionId,
      );
      if (!connection
        || connection.connectionRevision !== request.currentConnectionRevision) {
        throw new Error("Connection Revision is stale");
      }
      return mockDelay({
        requestId: request.requestId,
        outcome: {
          revokedRevisionCount: 0,
          affectedActiveLeaseCount: 0,
        },
      }, 120);
    }
    const raw = record(await invoke<unknown>(
      "revoke_previous_connection_revisions",
      {
        connectionId: request.connectionId,
        currentConnectionRevision: request.currentConnectionRevision,
        requestId: request.requestId,
      },
    ));
    const outcome = record(raw.outcome);
    if (raw.requestId !== request.requestId) {
      throw new Error("Native Connection Revocation returned an invalid response");
    }
    return {
      requestId: request.requestId,
      outcome: {
        revokedRevisionCount: requiredUnsignedInteger(
          outcome.revokedRevisionCount,
          "revokedRevisionCount",
        ),
        affectedActiveLeaseCount: requiredUnsignedInteger(
          outcome.affectedActiveLeaseCount,
          "affectedActiveLeaseCount",
        ),
      },
    };
  },

  async openMountedRoot(
    mountId: string,
    disposition: OpenRootDisposition = "focusOrOpen",
  ): Promise<MountedRootOpenResult> {
    if (mountId.length === 0) {
      throw new Error("Mounted Root identity is required");
    }
    if (!isTauri()) {
      const root: WorkspaceRoot = {
        kind: "objectStore",
        rootId: `mock-object-store-root-${mountId}`,
        displayName: mountId,
        displayPath: `s3://mock/${mountId}`,
      };
      browserWorkspaceRoots.add(root.rootId);
      browserMountedWorkspaceRoots.set(root.rootId, root);
      return mockDelay({ kind: "boundCaller", root }, 220);
    }
    return native.openMountedRoot(mountId, disposition);
  },

  async discoverBuckets(
    request: BucketDiscoveryRequest,
  ): Promise<BucketDiscoveryResponse> {
    validateBucketDiscoveryRequest(request);
    if (!isTauri()) {
      const signature = {
        connectionId: request.connectionId,
        connectionRevision: request.connectionRevision,
        taskId: request.taskId,
        namePrefix: request.namePrefix,
        regionFilter: request.regionFilter,
        pageSize: request.pageSize,
      };
      let buckets: BucketCandidate[];
      let offset: number;
      if (request.cursor) {
        const retained = browserBucketCursors.get(request.cursor);
        browserBucketCursors.delete(request.cursor);
        if (
          !retained
          || JSON.stringify(retained.request) !== JSON.stringify(signature)
        ) {
          throw new Error("Mock Bucket Discovery cursor is invalid or stale");
        }
        buckets = retained.buckets;
        offset = retained.offset;
      } else {
        buckets = [
          { name: "analytics-prod", region: "us-east-1" },
          { name: "archive-cold", region: "us-west-2" },
          { name: "events-raw", region: "us-east-1" },
          { name: "warehouse", region: "eu-west-1" },
        ].filter((bucket) => (
          request.namePrefix === undefined
          || bucket.name.startsWith(request.namePrefix)
        ));
        offset = 0;
      }
      const end = Math.min(offset + request.pageSize, buckets.length);
      const hasMore = end < buckets.length;
      let nextCursor: string | undefined;
      if (hasMore) {
        nextCursor = `mock-bucket-cursor-${nextBrowserBucketCursor()}`;
        browserBucketCursors.set(nextCursor, {
          request: signature,
          buckets,
          offset: end,
        });
      }
      return mockDelay({
        requestId: request.requestId,
        taskId: request.taskId,
        capability: "available",
        page: {
          connectionRevision: request.connectionRevision,
          buckets: buckets.slice(offset, end),
          paging: "boundedSnapshot",
          hasMore,
        },
        remoteReadSummary: {
          policyVersion: 2,
          operation: "bucketDiscovery",
          outcome: "succeeded",
          logicalRequests: 1,
          httpAttempts: 1,
          retries: 0,
          throttlingRetries: 0,
          admittedSourceBytes: 0,
          wireBodyBytes: 0,
          coalescingOverreadBytes: 0,
          discardedLateBodyBytes: 0,
          listPages: 1,
          listItems: buckets.length,
          uniqueObjects: 0,
          cacheHitRequests: 0,
          cacheHitBytes: 0,
          cacheMissRequests: 0,
          cacheJoins: 0,
          cacheInsertions: 0,
          cacheEvictions: 0,
          cacheBypasses: 0,
          byteLimited: false,
          warnings: [],
          omittedWarningCount: 0,
        },
        ...(nextCursor ? { nextCursor } : {}),
      }, 220);
    }
    return normalizeBucketDiscoveryResponse(
      await invoke<unknown>("discover_buckets", {
        connectionId: request.connectionId,
        connectionRevision: request.connectionRevision,
        requestId: request.requestId,
        taskId: request.taskId,
        namePrefix: request.namePrefix ?? null,
        regionFilter: request.regionFilter ?? null,
        pageSize: request.pageSize,
        cursor: request.cursor ?? null,
      }),
      request,
    );
  },

  async resolveAwsBucketRegion(
    request: AwsBucketRegionResolutionRequest,
  ): Promise<AwsBucketRegionResolutionResponse> {
    validateAwsBucketRegionResolutionRequest(request);
    if (!isTauri()) {
      const connection = browserConnectionRegistry.connections.find(
        (candidate) => candidate.connectionId === request.connectionId,
      );
      if (
        !connection
        || connection.connectionRevision !== request.connectionRevision
      ) {
        throw new Error("Connection Revision is stale");
      }
      if (connection.endpoint.kind !== "awsRegional") {
        throw new Error(
          "AWS bucket-region resolution is available only for AWS Regional Connections",
        );
      }
      const knownRegions: Record<string, string> = {
        "analytics-prod": "us-east-1",
        "archive-cold": "us-west-2",
        "events-raw": "us-east-1",
        warehouse: "eu-west-1",
      };
      return mockDelay({
        ...request,
        status: "resolved",
        proof: "awsHeadBucketRegionHeader",
        region: knownRegions[request.bucket] ?? connection.endpoint.region,
        remoteReadSummary: {
          policyVersion: 2,
          operation: "bucketRegionResolution",
          outcome: "succeeded",
          logicalRequests: 1,
          httpAttempts: 1,
          retries: 0,
          throttlingRetries: 0,
          admittedSourceBytes: 0,
          wireBodyBytes: 0,
          coalescingOverreadBytes: 0,
          discardedLateBodyBytes: 0,
          listPages: 0,
          listItems: 0,
          uniqueObjects: 0,
          cacheHitRequests: 0,
          cacheHitBytes: 0,
          cacheMissRequests: 0,
          cacheJoins: 0,
          cacheInsertions: 0,
          cacheEvictions: 0,
          cacheBypasses: 0,
          byteLimited: false,
          warnings: [],
          omittedWarningCount: 0,
        },
      }, 220);
    }
    return normalizeAwsBucketRegionResolutionResponse(
      await invoke<unknown>("resolve_aws_bucket_region", {
        connectionId: request.connectionId,
        connectionRevision: request.connectionRevision,
        bucket: request.bucket,
        requestId: request.requestId,
        taskId: request.taskId,
      }),
      request,
    );
  },

  async checkMountedRoot(
    request: MountedRootCheckRequest,
  ): Promise<MountedRootCheckResponse> {
    if (
      request.mountId.length === 0
      || request.connectionRevision.length === 0
      || request.requestId.length === 0
      || request.taskId.length === 0
      || (request.rootGeneration !== undefined
        && (!Number.isInteger(request.rootGeneration) || request.rootGeneration < 0))
    ) {
      throw new Error("Mounted Root Check request is invalid");
    }
    if (!isTauri()) {
      return mockDelay({
        ...request,
        status: "available",
        proof: "headBucket",
        remoteReadSummary: {
          policyVersion: 2,
          operation: "mountedRootCheck",
          outcome: "succeeded",
          logicalRequests: 1,
          httpAttempts: 1,
          retries: 0,
          throttlingRetries: 0,
          admittedSourceBytes: 0,
          wireBodyBytes: 0,
          coalescingOverreadBytes: 0,
          discardedLateBodyBytes: 0,
          listPages: 0,
          listItems: 0,
          uniqueObjects: 0,
          cacheHitRequests: 0,
          cacheHitBytes: 0,
          cacheMissRequests: 0,
          cacheJoins: 0,
          cacheInsertions: 0,
          cacheEvictions: 0,
          cacheBypasses: 0,
          byteLimited: false,
          warnings: [],
          omittedWarningCount: 0,
        },
      }, 220);
    }
    return normalizeMountedRootCheckResponse(
      await invoke<unknown>("check_mounted_root", {
        mountId: request.mountId,
        connectionRevision: request.connectionRevision,
        requestId: request.requestId,
        taskId: request.taskId,
        rootGeneration: request.rootGeneration ?? null,
      }),
      request,
    );
  },

  async listWorkspaceEntries(
    rootId: string,
    parentEntryId?: string,
    cursor?: string,
  ): Promise<WorkspaceEntryPage> {
    if (!isTauri()) {
      if (!browserWorkspaceRoots.has(rootId)) {
        throw new Error("Mock Workspace Root is not open");
      }
      if (cursor !== undefined) {
        const continuation = browserWorkspaceCursors.get(cursor);
        if (
          !continuation
          || continuation.rootId !== rootId
          || continuation.parentEntryId !== parentEntryId
        ) {
          throw new Error("Mock Workspace entry cursor is no longer valid");
        }
        browserWorkspaceCursors.delete(cursor);
        const published = browserWorkspacePublishedEntries.get(rootId) ?? new Set<string>();
        continuation.items.forEach((entry) => published.add(entry.entryId));
        browserWorkspacePublishedEntries.set(rootId, published);
        return mockDelay({
          rootId,
          parentEntryId,
          generation: continuation.generation,
          items: continuation.items.map(asCheckingWorkspaceEntry),
          truncated: false,
        }, 180);
      }
      if (parentEntryId === undefined) {
        nextBrowserWorkspaceGeneration();
        browserWorkspacePublishedEntries.set(rootId, new Set());
        for (const [key, continuation] of browserWorkspaceCursors) {
          if (continuation.rootId === rootId) browserWorkspaceCursors.delete(key);
        }
      }
      const generation = Math.max(1, currentBrowserWorkspaceGeneration());
      const sourceItems = browserMountedWorkspaceRoots.has(rootId)
        ? mockRemoteWorkspaceEntries
        : parentEntryId === undefined
          ? mockWorkspaceRootEntries
          : mockWorkspaceEntriesByParent[parentEntryId] ?? [];
      const pageItems = sourceItems.slice(0, 3);
      const remainingItems = sourceItems.slice(3);
      const published = browserWorkspacePublishedEntries.get(rootId) ?? new Set<string>();
      pageItems.forEach((entry) => published.add(entry.entryId));
      browserWorkspacePublishedEntries.set(rootId, published);
      let nextCursor: string | undefined;
      if (remainingItems.length > 0) {
        nextCursor = `mock-workspace-cursor-${nextBrowserWorkspaceCursor()}`;
        browserWorkspaceCursors.set(nextCursor, {
          rootId,
          parentEntryId,
          generation,
          items: remainingItems,
        });
      }
      return mockDelay({
        rootId,
        parentEntryId,
        generation,
        items: pageItems.map(asCheckingWorkspaceEntry),
        ...(nextCursor ? { nextCursor } : {}),
        truncated: false,
      }, 180);
    }
    return native.listWorkspaceEntries(rootId, parentEntryId, cursor, evidenceWindowRows());
  },

  async recognizeWorkspaceEntries(
    rootId: string,
    generation: number,
  ): Promise<WorkspaceEntryRecognitionBatch> {
    if (!Number.isSafeInteger(generation) || generation < 0) {
      throw new Error("Workspace recognition generation is invalid");
    }
    if (!isTauri()) {
      if (!browserWorkspaceRoots.has(rootId)) {
        throw new Error("Mock Workspace Root is not open");
      }
      const templates = [
        ...mockWorkspaceRootEntries,
        ...mockRemoteWorkspaceEntries,
        ...Object.values(mockWorkspaceEntriesByParent).flat(),
      ];
      const published = browserWorkspacePublishedEntries.get(rootId) ?? new Set<string>();
      const items = templates.filter((entry) => published.has(entry.entryId)).map((entry) => (
        entry.recognition.status === "candidate" && !isBuiltInspectionFormat(entry.recognition.targetKind)
          ? { ...entry, recognition: { status: "notTarget" as const } }
          : entry
      ));
      return mockDelay({ rootId, generation, items, remaining: 0 }, 90);
    }
    return native.recognizeWorkspaceEntries(rootId, generation);
  },

  async activateWorkspaceEntry(
    rootId: string,
    entryId: string,
    mode: "focusOrOpen" | "fresh",
    openRequestId: string,
  ): Promise<WorkspaceActivation> {
    if (!isTauri()) {
      return browserOpen(openRequestId, async () => {
      if (!browserWorkspaceRoots.has(rootId)) {
        throw new Error("Mock Workspace Root is not open");
      }
      const template = mockWorkspaceOverviewByEntry[entryId];
      if (!template) throw new Error("Mock Workspace entry is not openable");
      const entry = [
        ...mockWorkspaceRootEntries,
        ...mockRemoteWorkspaceEntries,
        ...Object.values(mockWorkspaceEntriesByParent).flat(),
      ].find((candidate) => candidate.entryId === entryId);
      if (entry?.recognition.status !== "candidate" || !isBuiltInspectionFormat(entry.recognition.targetKind)) {
        throw new Error("That format has no standalone Open in this application build");
      }
      if (mode === "focusOrOpen") {
        const sessionIds = [...browserSessions.entries()]
          .filter(([, session]) => (
            session.entryId === entryId
            && session.overview.sourceRevision === template.sourceRevision
          ))
          .map(([sessionId]) => sessionId);
        if (sessionIds.length > 0) {
          return mockDelay({
            kind: "existing",
            sessionIds,
            sourceRevision: template.sourceRevision,
          }, 90);
        }
      }
      const activation = await mockDelay({
        kind: "opened" as const,
        overview: freshMockOverview(template, entryId),
      }, 260);
      return activation;

      }, 0, discardBrowserOpenResult);
    }
    return native.activateWorkspaceEntry(rootId, entryId, mode, openRequestId);
  },

  async removeWorkspaceRoot(rootId: string): Promise<boolean> {
    if (!isTauri()) {
      const removed = browserWorkspaceRoots.delete(rootId);
      browserMountedWorkspaceRoots.delete(rootId);
      return mockDelay(removed, 80);
    }
    return native.removeWorkspaceRoot(rootId);
  },

  async pickParquet(openRequestId: string, presentingWindow?: string): Promise<PickResult> {
    if (!BUILD_FORMAT_PARQUET) throw new Error("Parquet is not in this application build");
    if (!isTauri()) {
      return mockPick(
        openRequestId,
        () => ({ canceled: false, file: freshMockOverview(mockOverview) }),
        340,
      );
    }
    return native.pickSource(openRequestId, "file", ["parquet"], presentingWindow);
  },

  async pickOrc(openRequestId: string, presentingWindow?: string): Promise<PickResult> {
    if (!BUILD_FORMAT_ORC) throw new Error("ORC is not in this application build");
    if (!isTauri()) {
      return mockPick(
        openRequestId,
        () => ({ canceled: false, file: freshMockOverview(mockOrcOverview) }),
        180,
      );
    }
    return native.pickSource(openRequestId, "file", ["orc"], presentingWindow);
  },

  async pickAvro(openRequestId: string, presentingWindow?: string): Promise<PickResult> {
    if (!BUILD_FORMAT_AVRO) throw new Error("Avro is not in this application build");
    if (!isTauri()) {
      return mockPick(
        openRequestId,
        () => ({ canceled: false, file: freshMockOverview(mockAvroOverview) }),
        180,
      );
    }
    return native.pickSource(openRequestId, "file", ["avro"], presentingWindow);
  },

  async pickCsv(openRequestId: string, presentingWindow?: string): Promise<PickResult> {
    if (!BUILD_FORMAT_CSV) throw new Error("CSV is not in this application build");
    if (!isTauri()) {
      return mockPick(
        openRequestId,
        () => ({ canceled: false, file: freshMockOverview(mockCsvOverview) }),
        180,
      );
    }
    return native.pickSource(openRequestId, "file", ["csv"], presentingWindow);
  },

  async getAvroHeader(sessionId: string, fileReference?: string): Promise<AvroHeaderEvidence> {
    if (!isTauri()) {
      requireBrowserFormatSubject(sessionId, "avroFile", fileReference);
      return mockDelay(mockAvroHeader, 80);
    }
    return native.getAvroHeader(sessionId, fileReference);
  },

  async getAvroSchema(sessionId: string, offset = 0, limit = evidenceWindowRows(), fileReference?: string): Promise<BoundedPage<AvroSchemaNode>> {
    if (!isTauri()) {
      requireBrowserFormatSubject(sessionId, "avroFile", fileReference);
      return mockDelay(mockAvroSchemaPage(offset, limit), 80);
    }
    return native.getAvroSchema(sessionId, offset, limit, fileReference);
  },

  /** The Avro half of `getOrcFileEvidence`, on the same terms. */
  async getAvroFileEvidence(
    sessionId: string,
    fileReference?: string,
  ): Promise<AvroFileEvidence> {
    if (!isTauri()) {
      requireBrowserFormatSubject(sessionId, "avroFile", fileReference);
      return mockDelay(mockAvroFileEvidence(), 60);
    }
    return native.getAvroFileEvidence(sessionId, fileReference);
  },

  async getAvroBlocks(sessionId: string, offset = 0, limit = evidenceWindowRows(), fileReference?: string): Promise<BoundedPage<AvroBlock>> {
    if (!isTauri()) {
      requireBrowserFormatSubject(sessionId, "avroFile", fileReference);
      return mockDelay(mockAvroBlockPage(offset, limit), 80);
    }
    return native.getAvroBlocks(sessionId, offset, limit, fileReference);
  },

  async introspectAvroBlock(
    sessionId: string,
    blockOrdinal: number,
    fileReference?: string,
  ): Promise<AvroBlockDetail> {
    if (!isTauri()) {
      requireBrowserFormatSubject(sessionId, "avroFile", fileReference);
      return mockDelay(mockAvroBlockDetail(blockOrdinal), 120);
    }
    return native.introspectAvroBlock(sessionId, blockOrdinal, fileReference);
  },

  async getOrcSchema(
    sessionId: string,
    offset = 0,
    limit = evidenceWindowRows(),
    fileReference?: string,
  ): Promise<BoundedPage<OrcSchemaNode>> {
    if (!isTauri()) {
      requireBrowserFormatSubject(sessionId, "orcFile", fileReference);
      return mockDelay(mockOrcSchemaPage(offset, limit), 80);
    }
    return native.getOrcSchema(sessionId, offset, limit, fileReference);
  },

  /**
   * The decoder's own file-level reading, for a file that is not a Target.
   *
   * A standalone ORC session gets these fields with its Open Attempt, folded
   * into the Target overview. A Paimon-owned child never did, so the level
   * between a data file's Manifest evidence and its Stripe listing had no page
   * to draw. The child is staged whole at table open, so this reads nothing.
   */
  async getOrcFileEvidence(
    sessionId: string,
    fileReference?: string,
  ): Promise<OrcFileEvidence> {
    if (!isTauri()) {
      requireBrowserFormatSubject(sessionId, "orcFile", fileReference);
      return mockDelay(mockOrcFileEvidence(), 60);
    }
    return native.getOrcFileEvidence(sessionId, fileReference);
  },

  async getOrcStripes(
    sessionId: string,
    offset = 0,
    limit = evidenceWindowRows(),
    fileReference?: string,
  ): Promise<BoundedPage<OrcStripe>> {
    if (!isTauri()) {
      requireBrowserFormatSubject(sessionId, "orcFile", fileReference);
      return mockDelay(mockOrcStripePage(offset, limit), 80);
    }
    return native.getOrcStripes(sessionId, offset, limit, fileReference);
  },

  async getOrcStripeColumns(
    sessionId: string,
    stripeOrdinal: number,
    offset = 0,
    limit = evidenceWindowRows(),
    fileReference?: string,
  ): Promise<BoundedPage<OrcColumn>> {
    if (!isTauri()) {
      requireBrowserFormatSubject(sessionId, "orcFile", fileReference);
      if (stripeOrdinal !== 0) throw new Error("Browser Mock ORC Stripe is unknown");
      return mockDelay(mockOrcColumnPage(offset, limit), 80);
    }
    return native.getOrcStripeColumns(sessionId, stripeOrdinal, offset, limit, fileReference);
  },

  async getOrcStreams(
    sessionId: string,
    stripeOrdinal: number,
    columnId: number | undefined,
    offset = 0,
    limit = evidenceWindowRows(),
    fileReference?: string,
  ): Promise<BoundedPage<OrcStream>> {
    if (!isTauri()) {
      requireBrowserFormatSubject(sessionId, "orcFile", fileReference);
      if (stripeOrdinal !== 0) throw new Error("Browser Mock ORC Stripe is unknown");
      return mockDelay(mockOrcStreamPage(columnId, offset, limit), 80);
    }
    return native.getOrcStreams(sessionId, stripeOrdinal, columnId, offset, limit, fileReference);
  },

  async introspectOrcStream(
    sessionId: string,
    stripeOrdinal: number,
    streamOrdinal: number,
    fileReference?: string,
    offset = 0,
    limit = evidenceWindowRows(),
  ) {
    if (!isTauri()) {
      requireBrowserFormatSubject(sessionId, "orcFile", fileReference);
      if (stripeOrdinal !== 0) throw new Error("Browser Mock ORC Stripe is unknown");
      return mockDelay(mockOrcStreamDetail(streamOrdinal, offset, limit), 120);
    }
    return native.introspectOrcStream(sessionId, stripeOrdinal, streamOrdinal, fileReference, offset, limit);
  },

  async previewOrcData(
    sessionId: string,
    offset = 0,
    limit = DEFAULT_INSPECTION_PREVIEW_LIMIT,
    fileReference?: string,
  ): Promise<InspectionDataPreview> {
    if (!isTauri()) {
      requireBrowserFormatSubject(sessionId, "orcFile", fileReference);
      return mockDelay(mockFormatPreview("orcFile", offset, limit), 120);
    }
    return native.previewOrcData(sessionId, offset, limit, fileReference);
  },

  async previewAvroData(
    sessionId: string,
    offset = 0,
    limit = DEFAULT_INSPECTION_PREVIEW_LIMIT,
    fileReference?: string,
  ): Promise<InspectionDataPreview> {
    if (!isTauri()) {
      requireBrowserFormatSubject(sessionId, "avroFile", fileReference);
      return mockDelay(mockFormatPreview("avroFile", offset, limit), 120);
    }
    return native.previewAvroData(sessionId, offset, limit, fileReference);
  },

  async previewCsvData(
    sessionId: string,
    offset = 0,
    limit = DEFAULT_INSPECTION_PREVIEW_LIMIT,
  ): Promise<InspectionDataPreview> {
    if (!isTauri()) {
      requireBrowserFormatSubject(sessionId, "csvFile");
      return mockDelay(mockFormatPreview("csvFile", offset, limit), 120);
    }
    return native.previewCsvData(sessionId, offset, limit);
  },

  /**
   * Explicit picker entry for a Paimon table directory. The browser preview
   * opens an illustrative table instead, labelled the same way every other
   * browser-mock payload is.
   */
  async pickPaimonTable(openRequestId: string, presentingWindow?: string): Promise<PickResult> {
    if (!BUILD_FORMAT_PAIMON) throw new Error("Paimon is not in this application build");
    if (!isTauri()) {
      return mockPick(
        openRequestId,
        () => ({ canceled: false, file: freshMockOverview(mockPaimonOverview, null) }),
        340,
      );
    }
    return native.pickSource(openRequestId, "directory", ["paimon"], presentingWindow);
  },

  async pickIcebergTable(openRequestId: string, presentingWindow?: string): Promise<PickResult> {
    if (!BUILD_FORMAT_ICEBERG) throw new Error("Iceberg is not in this application build");
    if (!isTauri()) {
      const alreadyHasIceberg = [...browserSessions.values()].some(({ overview }) => (
        overview.targetKind === "icebergTable"
      ));
      return mockPick(openRequestId, () => ({
        canceled: false,
        file: freshMockOverview(
          alreadyHasIceberg ? mockQueryableIcebergOverview() : mockIcebergOverview(),
          null,
        ),
      }), 340);
    }
    return native.pickSource(openRequestId, "file", ["iceberg"], presentingWindow);
  },

  async pickDeltaTable(openRequestId: string, presentingWindow?: string): Promise<PickResult> {
    if (!BUILD_FORMAT_DELTA) throw new Error("Delta is not in this application build");
    if (!isTauri()) return mockPick(openRequestId, () => ({ canceled: false, file: freshMockOverview(mockDeltaOverview(), null) }), 340);
    return native.pickSource(openRequestId, "directory", ["delta"], presentingWindow);
  },

  async getDeltaRevisionAccount(sessionId: string): Promise<DeltaArenaRoot> {
    if (!BUILD_FORMAT_DELTA) throw new Error("Delta is not in this application build");
    if (!isTauri()) {
      const overview = browserSession(sessionId).overview;
      if (overview.targetKind !== "deltaTable") throw new Error("Mock Session is not Delta");
      return mockDelay(mockDeltaRoot(), 90);
    }
    return native.getDeltaRevisionAccount(sessionId);
  },

  async getDeltaAccountPage(sessionId: string, request: DeltaPageRequest): Promise<DeltaPage> {
    if (!BUILD_FORMAT_DELTA) throw new Error("Delta is not in this application build");
    validateDeltaPageRequest(request);
    const kind = deltaPageKindFromParentReference(request.parentRef);
    if (!kind) throw new Error("Delta page parent is not a known section reference");
    if (!isTauri()) {
      const overview = browserSession(sessionId).overview;
      if (overview.targetKind !== "deltaTable" || overview.sections[kind] !== request.parentRef) throw new Error("Mock Delta page parent is not owned by this Session");
      return mockDelay(mockDeltaPage(request, kind), 120);
    }
    return native.getDeltaAccountPage(sessionId, request);
  },
  async getDeltaRetainedRaw(sessionId: string, request: DeltaRetainedRawRequest): Promise<DeltaRetainedRawWindow> { if (!BUILD_FORMAT_DELTA) throw new Error("Delta is not in this application build"); validateDeltaRetainedRawRequest(request); if (!isTauri()) { const overview = browserSession(sessionId).overview; if (overview.targetKind !== "deltaTable") throw new Error("Mock Session is not Delta"); return mockDelay(normalizeDeltaRetainedRawWindow(mockDeltaRetainedRawWire(request), request), 120); } return native.getDeltaRetainedRaw(sessionId, request); },
  async pickHudiTable(openRequestId:string,presentingWindow?:string):Promise<PickResult>{if(!BUILD_FORMAT_HUDI)throw Error("Hudi is not in this application build");if(!isTauri()){const count=[...browserSessions.values()].filter(({overview})=>overview.targetKind==="hudiTable").length,template=count===0?mockHudiOverview():count===1?mockHudiMorOverview():mockHudiDisabledOverview();return mockPick(openRequestId,() => ({canceled:false,file:freshMockOverview(template,null)}),340)} return native.pickSource(openRequestId, "directory", ["hudi"], presentingWindow); },
  async getHudiRevisionAccount(sessionId:string):Promise<HudiArenaRoot>{if(!BUILD_FORMAT_HUDI)throw Error("Hudi is not in this application build");if(!isTauri()){const o=browserSession(sessionId).overview;if(o.targetKind!=="hudiTable")throw Error("Mock Session is not Hudi");return mockDelay(mockHudiRoot(),90)} return native.getHudiRevisionAccount(sessionId); },
  async getHudiAccountPage(sessionId:string,request:HudiPageRequest):Promise<HudiAccountPage>{if(!BUILD_FORMAT_HUDI)throw Error("Hudi is not in this application build");validateHudiPageRequest(request);if(!isTauri()){const o=browserSession(sessionId).overview;if(o.targetKind!=="hudiTable")throw Error("Mock Session is not Hudi");return mockDelay(mockHudiPage(request),120)} return native.getHudiAccountPage(sessionId, request); },
  async getHudiRetainedRaw(sessionId:string,request:HudiRawRequest):Promise<HudiRawWindow>{if(!BUILD_FORMAT_HUDI)throw Error("Hudi is not in this application build");validateHudiRawRequest(request);if(!isTauri()){const o=browserSession(sessionId).overview;if(o.targetKind!=="hudiTable")throw Error("Mock Session is not Hudi");return mockDelay(mockHudiRaw(request),120)} return native.getHudiRetainedRaw(sessionId, request); },
  async getIcebergRevisionAccount(sessionId: string): Promise<IcebergRevisionRoot> {
    if (!BUILD_FORMAT_ICEBERG) throw new Error("Iceberg is not in this application build");
    if (!isTauri()) {
      const overview = browserIcebergSession(sessionId);
      return mockDelay(mockIcebergRoot(
        overview.query,
        overview.query.status === "available",
      ), 90);
    }
    return native.getIcebergRevisionAccount(sessionId);
  },

  async getIcebergAccountPage(
    sessionId: string,
    request: IcebergPageRequest,
  ): Promise<IcebergPage> {
    if (!BUILD_FORMAT_ICEBERG) throw new Error("Iceberg is not in this application build");
    validateIcebergPageRequest(request);
    if (!isTauri()) {
      const overview = browserIcebergSession(sessionId);
      return mockDelay(mockIcebergPage(
        request,
        overview.query.status === "available",
      ), 120);
    }
    return native.getIcebergAccountPage(sessionId, request);
  },

  async getIcebergRetainedValue(
    sessionId: string,
    request: IcebergRetainedValueRequest,
  ): Promise<IcebergRetainedValueWindow> {
    if (!BUILD_FORMAT_ICEBERG) throw new Error("Iceberg is not in this application build");
    validateIcebergRetainedValueRequest(request);
    if (!isTauri()) {
      browserIcebergSession(sessionId);
      return mockDelay(mockIcebergRetainedValue(request), 120);
    }
    return native.getIcebergRetainedValue(sessionId, request);
  },

  async getPaimonManifests(
    sessionId: string,
    offset = 0,
    limit = evidenceWindowRows(),
  ): Promise<PaimonManifestPage> {
    if (!BUILD_FORMAT_PAIMON) throw new Error("Paimon is not in this application build");
    requiredNonNegativeInteger(offset, "requested manifest window offset");
    if (!isTauri()) {
      browserPaimonSession(sessionId);
      const start = Math.min(offset, mockPaimonManifests.length);
      return mockDelay({
        status: "available" as const,
        offset: start,
        limit,
        total: mockPaimonManifests.length,
        items: mockPaimonManifests.slice(start, start + limit),
      }, 200);
    }
    return native.getPaimonManifests(sessionId, offset, limit);
  },

  /** Zero-source-I/O root projection of the Session's retained Paimon account. */
  async getPaimonCurrentRevisionAccount(
    sessionId: string,
  ): Promise<PaimonCurrentRevisionRoot> {
    if (!BUILD_FORMAT_PAIMON) throw new Error("Paimon is not in this application build");
    if (!isTauri()) {
      const overview = browserPaimonSession(sessionId);
      return mockDelay(browserPaimonCurrentRevisionRoot(overview), 90);
    }
    return native.getPaimonCurrentRevisionAccount(sessionId);
  },

  /** One closed, bounded Current Revision collection projection. */
  async getPaimonAccountPage(
    sessionId: string,
    request: PaimonAccountPageRequest,
  ): Promise<PaimonAccountPage> {
    if (!BUILD_FORMAT_PAIMON) throw new Error("Paimon is not in this application build");
    validatePaimonAccountPageRequest(request);
    if (!isTauri()) {
      const overview = browserPaimonSession(sessionId);
      return mockDelay(browserPaimonAccountPage(overview, request), 120);
    }
    return native.getPaimonAccountPage(sessionId, request);
  },

  /**
   * The one closed, bounded Current Revision window that holds one reference.
   *
   * A caller holding a lineage member's exact reference has no ordinal to ask
   * `getPaimonAccountPage` for. This answers with the very page that command
   * would have answered at the aligned offset, so one request replaces walking
   * the collection window by window.
   */
  async locatePaimonAccountItem(
    sessionId: string,
    request: PaimonAccountItemLocationRequest,
  ): Promise<PaimonAccountPage> {
    if (!BUILD_FORMAT_PAIMON) throw new Error("Paimon is not in this application build");
    validatePaimonAccountItemLocationRequest(request);
    if (!isTauri()) {
      const overview = browserPaimonSession(sessionId);
      return mockDelay(browserPaimonLocatedAccountItemPage(overview, request), 120);
    }
    return native.locatePaimonAccountItem(sessionId, request);
  },

  /**
   * One bounded, zero-I/O Quick Look Account for one subject (ADR-0087).
   *
   * `fileReference` names a member file inside a table Target, exactly as it
   * does for every other structure command: the picture for a Paimon data
   * file's Row Groups is the Parquet projection, asked of the table's Session.
   *
   * The native command does not exist yet — its projection lands with each
   * format's own phase — so nothing here guards against its absence beyond the
   * decoder, which is the same seam every other command already trusts.
   */
  async getQuickLookAccount(
    sessionId: string,
    request: QuickLookRequest,
    fileReference?: string,
  ): Promise<QuickLookAccount> {
    if (!isTauri()) {
      return mockDelay(browserQuickLookAccount(sessionId, request, fileReference), 120);
    }
    return native.getQuickLookAccount(sessionId, request, fileReference);
  },

  async getPaimonManifestEntries(
    sessionId: string,
    manifest: string,
    offset = 0,
    limit = evidenceWindowRows(),
  ): Promise<PaimonManifestEntryPage> {
    if (!BUILD_FORMAT_PAIMON) throw new Error("Paimon is not in this application build");
    requiredNonNegativeInteger(offset, "requested manifest entry window offset");
    if (!isTauri()) {
      browserPaimonSession(sessionId);
      const summary = mockPaimonManifests.find(
        (item) => item.reference === manifest,
      );
      if (!summary) throw new Error("Mock manifest is not part of the bound snapshot");
      const items = makeMockPaimonEntries(manifest);
      const start = Math.min(offset, items.length);
      return mockDelay({
        status: "available" as const,
        manifest,
        manifestFileName: summary.fileName,
        offset: start,
        limit,
        total: items.length,
        items: items.slice(start, start + limit),
        entries: summary.entries,
      }, 200);
    }
    return native.getPaimonManifestEntries(sessionId, manifest, offset, limit);
  },

  async getPaimonRetainedValue(
    sessionId: string,
    retainedValueReference: string,
    offset = 0,
    limit = 0,
  ): Promise<PaimonRetainedValueWindow> {
    if (!BUILD_FORMAT_PAIMON) throw new Error("Paimon is not in this application build");
    requiredNonNegativeInteger(offset, "requested retained-value offset");
    requiredNonNegativeInteger(limit, "requested retained-value limit");
    normalizePaimonReference(retainedValueReference, "retained-value");
    if (!isTauri()) {
      const overview = browserPaimonSession(sessionId);
      const retainedText = browserPaimonRetainedText(
        overview,
        retainedValueReference,
      );
      if (retainedText) {
        const bytes = new TextEncoder().encode(retainedText.value);
        const start = Math.min(offset, bytes.length);
        const effectiveLimit = limit === 0 ? 64 * 1024 : Math.min(limit, 64 * 1024);
        const end = Math.min(bytes.length, start + effectiveLimit);
        return mockDelay({
          reference: retainedValueReference,
          kind: retainedText.kind,
          offset: start,
          limit: effectiveLimit,
          total: bytes.length,
          bytesBase64: encodeBase64(bytes.slice(start, end)),
        }, 120);
      }
      const known = mockPaimonManifests
        .flatMap((manifest) => makeMockPaimonEntries(manifest.reference))
        .some((entry) => entry.retainedValueReference === retainedValueReference);
      if (!known) {
        throw new Error(
          "That Retained Value Reference was not produced by this Paimon Session",
        );
      }
      return mockDelay({
        reference: retainedValueReference,
        kind: "manifestEntryJson",
        offset: Math.min(offset, 13),
        limit: limit === 0 ? 64 * 1024 : Math.min(limit, 64 * 1024),
        total: 13,
        bytesBase64: offset === 0 ? "eyJtb2NrIjp0cnVlfQ==" : "",
      }, 120);
    }
    return native.getPaimonRetainedValue(sessionId, retainedValueReference, offset, limit);
  },

  /** Logical rows for the bound table or one retained partition/bucket. */
  async previewPaimonRows(
    sessionId: string, scope: PaimonPreviewScope, offset = 0, limit = 50,
  ): Promise<InspectionDataPreview> {
    if (!BUILD_FORMAT_PAIMON) throw new Error("Paimon is not in this application build");
    requiredNonNegativeInteger(offset, "Paimon Preview offset");
    if (offset > MAX_PAIMON_PREVIEW_OFFSET) throw new Error("Paimon Preview offset exceeds 500; use Query");
    const effectiveLimit = effectiveRequestLimit(limit, DEFAULT_INSPECTION_PREVIEW_LIMIT, MAX_INSPECTION_PREVIEW_LIMIT, "Paimon Preview limit");
    if (scope.kind === "partition") normalizePaimonReference(scope.partitionReference, "partition");
    else if (scope.kind === "bucket") normalizePaimonReference(scope.bucketReference, "bucket-coordinate");
    else if (scope.kind !== "table") throw new Error("Invalid Paimon Preview scope");
    if (!isTauri()) {
      const overview = browserPaimonSession(sessionId);
      const partitions = browserPaimonAccountPage(overview, { kind: "partitions", parent: null, offset: 0, limit: 100 });
      const buckets = browserPaimonAccountPage(overview, { kind: "bucketCoordinates", parent: null, offset: 0, limit: 100 });
      if (partitions.kind !== "partitions" || buckets.kind !== "bucketCoordinates") throw new Error("Invalid mock layout");
      const selectedBucket = scope.kind === "bucket"
        ? buckets.items.find((item) => item.bucketCoordinateReference === scope.bucketReference) : undefined;
      const selectedPartition = scope.kind === "partition"
        ? partitions.items.find((item) => item.partitionReference === scope.partitionReference)
        : selectedBucket && partitions.items.find((item) => item.partitionReference === selectedBucket.partitionReference);
      if (scope.kind !== "table" && !selectedPartition) throw new Error("Paimon Preview reference belongs to another Session");
      const sample = partitions.items.flatMap((partition, index) => {
        if (partition.activeFiles === 0) return [];
        if (selectedPartition && selectedPartition !== partition) return [];
        return [
          [index + 1, index * 2 + 1, "2025-01-01 09:00:00", 1, "12.50", "card"],
          [index + 1, index * 2 + 2, "2025-01-01 10:00:00", 2, "18.00", "cash"],
        ];
      });
      const start = Math.min(offset, sample.length);
      return mockDelay({ kind: "rows", evidenceOrigin: "browserMock", semantics: "paimonLogicalRows",
        offset: start, limit: effectiveLimit, total: sample.length, totalIsExact: true,
        columns: overview.fields.map((field) => ({ name: field.name, type: field.dataType, typeFamily: field.typeFamily })),
        rows: sample.slice(start, start + effectiveLimit), positions: { kind: "none" },
        capturedColumns: overview.fields.length, totalColumns: overview.fields.length, byteLimited: false, warnings: [],
      }, 120);
    }
    return native.previewPaimonRows(sessionId, scope, offset, limit);
  },

  /** Physical File Rows for one data file the validated walk authorized. */
  async previewPaimonFileRows(
    sessionId: string,
    fileReference: string,
    offset = 0,
    limit = 50,
  ): Promise<InspectionDataPreview> {
    if (!BUILD_FORMAT_PAIMON) throw new Error("Paimon is not in this application build");
    requiredNonNegativeInteger(offset, "requested preview offset");
    const limitToSend = effectiveRequestLimit(
      limit,
      DEFAULT_INSPECTION_PREVIEW_LIMIT,
      MAX_INSPECTION_PREVIEW_LIMIT,
      "requested preview limit",
    );
    if (!isTauri()) {
      const overview = browserPaimonSession(sessionId);
      // Only a reference the mock walk minted resolves, so a forged one fails
      // here exactly as it does natively.
      if (
        !mockPaimonFileReferences.has(fileReference)
        && !browserPaimonOwnsFileReference(overview, fileReference)
      ) {
        throw new Error(
          "That file reference was not produced by this session's validated walk",
        );
      }
      const fixture = browserParquetFixture(sessionId, fileReference);
      const preview = makeMockParquetPreview(
        { kind: "file" },
        offset,
        limitToSend,
        fixture.overview,
        fixture,
      );
      if (preview.kind === "rows") preview.semantics = "physicalFileRows";
      return mockDelay(preview, 360);
    }
    return native.previewPaimonFileRows(sessionId, fileReference, offset, limit);
  },

  /**
   * Open one of a table's data files as its own standalone format-native Target. The
   * two Targets are independent; nothing is asserted about their relationship.
   */
  async openPaimonDataFileAsTarget(
    sessionId: string,
    fileReference: string,
    openRequestId: string,
  ): Promise<FileOverview> {
    if (!BUILD_FORMAT_PAIMON) throw new Error("Paimon is not in this application build");
    if (!isTauri()) {
      const memberFormat = fileReference === mockPaimonOrcFileReference ? "orc" : "parquet";
      if (!isBuiltInspectionFormat(memberFormat)) {
        throw new Error("That member format has no standalone Open in this application build");
      }
      return browserOpen(openRequestId, async () => {
      const overview = browserPaimonSession(sessionId);
      if (
        !mockPaimonFileReferences.has(fileReference)
        && !browserPaimonOwnsFileReference(overview, fileReference)
      ) {
        throw new Error(
          "That file reference was not produced by this session's validated walk",
        );
      }
      return mockDelay(freshMockOverview(
        fileReference === mockPaimonOrcFileReference
          ? mockOrcOverview
          : mockPaimonParquetOverview,
        null,
      ), 340);

      }, 0, discardBrowserOpenResult);
    }
    return native.openPaimonDataFileAsTarget(sessionId, fileReference, openRequestId);
  },

  async openTableMemberAsTarget(
    sessionId: string,
    fileReference: string,
    openRequestId: string,
  ): Promise<FileOverview> {
    if (!isTauri()) {
      return browserOpen(openRequestId, async () => {
      const source = browserSession(sessionId).overview;
      const adapter = source.targetKind === "icebergTable" || source.targetKind === "deltaTable" || source.targetKind === "hudiTable"
        ? browserTableMemberAdapters[source.targetKind]
        : undefined;
      if (!adapter?.owns(fileReference)) throw new Error("That File Reference is not owned by this table Session");
      const member = adapter.identity(fileReference);
      if (member && !isBuiltInspectionFormat(member.format)) {
        throw new Error("That member format has no standalone Open in this application build");
      }
      const template = member?.format === "orc"
        ? mockOrcOverview
        : member?.format === "avro"
          ? mockAvroOverview
          : mockPaimonParquetOverview;
      const opened = freshMockOverview(template, null);
      // The tab names the member the reader actually opened. Handing back the
      // template's own identity made every Delta and Hudi member open as one
      // unrelated Paimon data file.
      return mockDelay(member
        ? {
            ...opened,
            sourceName: member.relativePath.split("/").pop() ?? member.relativePath,
            // Iceberg's own path is its metadata file, not the table root, so
            // a member resolves against the table location the metadata names.
            sourcePath: `${
              BUILD_FORMAT_ICEBERG && source.targetKind === "icebergTable" ? source.tableLocation : source.sourcePath
            }/${member.relativePath}`,
            sourceRevision: fileReference,
          }
        : opened, 340);

      }, 0, discardBrowserOpenResult);
    }
    return native.openTableMemberAsTarget(sessionId, fileReference, openRequestId);
  },

  async openLatestRevision(
    sessionId: string,
    openRequestId: string,
  ): Promise<FileOverview> {
    if (!isTauri()) {
      return browserOpen(openRequestId, async () => {
      const source = browserSessions.get(sessionId);
      return mockDelay(freshMockOverview(
        source?.overview ?? mockOverview,
        source?.entryId ?? null,
      ), 340);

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

  async getRowGroups(
    sessionId: string,
    offset = 0,
    limit = evidenceWindowRows(),
    fileReference?: string,
  ): Promise<Page<RowGroup>> {
    if (!isTauri()) {
      const fixture = browserParquetFixture(sessionId, fileReference);
      const total = Math.min(
        fixture.overview.rowGroupCount,
        fixture.rowGroups.length,
      );
      return mockDelay({
        status: "available" as const,
        offset,
        limit,
        total,
        items: fixture.rowGroups.slice(offset, Math.min(total, offset + limit)),
      });
    }
    return native.getRowGroups(sessionId, offset, limit, fileReference);
  },

  async getColumnChunks(
    sessionId: string,
    rowGroup: number,
    offset = 0,
    limit = 256,
    fileReference?: string,
  ): Promise<Page<ColumnChunk>> {
    if (!isTauri()) {
      const fixture = browserParquetFixture(sessionId, fileReference);
      const leafColumnCount = fixture.overview.leafColumnCount;
      const allItems = makeMockColumnChunks(rowGroup, fixture);
      const items = leafColumnCount === undefined
        ? allItems
        : allItems.slice(0, leafColumnCount);
      return mockDelay({
        status: "available" as const,
        offset,
        limit,
        total: items.length,
        items: items.slice(offset, offset + limit),
      });
    }
    return native.getColumnChunks(sessionId, rowGroup, offset, limit, fileReference);
  },

  async getParquetPages(
    sessionId: string,
    rowGroup: number,
    column: number,
    offset = 0,
    limit = evidenceWindowRows(),
    fileReference?: string,
  ): Promise<ParquetPagePage> {
    requiredNonNegativeInteger(rowGroup, "requested Page rowGroup");
    requiredNonNegativeInteger(column, "requested Page column");
    requiredNonNegativeInteger(offset, "requested Page window offset");
    const effectiveLimit = effectiveRequestLimit(
      limit,
      DEFAULT_PARQUET_PAGE_LIMIT,
      MAX_PARQUET_PAGE_LIMIT,
      "requested Page window limit",
    );
    if (!isTauri()) {
      const fixture = browserParquetFixture(sessionId, fileReference);
      const overview = fixture.overview;
      if (rowGroup >= overview.rowGroupCount) {
        throw new Error(`Mock row group ${rowGroup} does not exist`);
      }
      if (column >= overview.leafColumnCount) {
        throw new Error(`Mock Column Chunk ${column} does not exist`);
      }
      const pages = makeMockParquetPages(rowGroup, column, fixture);
      const start = Math.min(offset, pages.length);
      return mockDelay({
        status: "available" as const,
        rowGroup,
        column,
        offset: start,
        limit: effectiveLimit,
        total: pages.length,
        items: pages.slice(start, start + effectiveLimit),
        warnings: ["Browser preview uses illustrative Page headers."],
      });
    }
    return native.getParquetPages(sessionId, rowGroup, column, offset, limit, fileReference);
  },

  async getParquetPageDetail(
    sessionId: string,
    rowGroup: number,
    column: number,
    page: number,
    fileReference?: string,
  ): Promise<ParquetPageDetail> {
    requiredNonNegativeInteger(rowGroup, "requested Page Detail rowGroup");
    requiredNonNegativeInteger(column, "requested Page Detail column");
    requiredNonNegativeInteger(page, "requested Page Detail page");
    if (!isTauri()) {
      const target = browserSession(sessionId).overview;
      const validSubject = target.targetKind === "parquetFile"
        ? fileReference === undefined
        : BUILD_FORMAT_PAIMON && target.targetKind === "paimonTable"
          ? fileReference !== undefined && (mockPaimonFileReferences.has(fileReference) || browserPaimonOwnsFileReference(target, fileReference))
          : BUILD_FORMAT_ICEBERG && target.targetKind === "icebergTable"
            ? fileReference !== undefined && browserIcebergOwnsFileReference(fileReference)
            : BUILD_FORMAT_DELTA && target.targetKind === "deltaTable"
              ? fileReference !== undefined && browserDeltaOwnsFileReference(fileReference)
            : BUILD_FORMAT_HUDI && target.targetKind === "hudiTable"
              ? fileReference !== undefined && browserHudiOwnsFileReference(fileReference)
              : false;
      if (!validSubject) {
        throw new Error("Mock Page Detail received an invalid file reference");
      }
      const fixture = browserParquetFixture(sessionId, fileReference);
      const overview = fixture.overview;
      if (rowGroup >= overview.rowGroupCount) {
        throw new Error(`Mock row group ${rowGroup} does not exist`);
      }
      if (column >= overview.leafColumnCount) {
        throw new Error(`Mock Column Chunk ${column} does not exist`);
      }
      const pages = makeMockParquetPages(rowGroup, column, fixture);
      if (!pages.some((candidate) => candidate.ordinal === page)) {
        throw new Error(`Mock physical Page ${page} does not exist`);
      }
      return mockDelay(
        makeMockParquetPageDetail(rowGroup, column, page, fixture),
        280,
      );
    }
    return native.getParquetPageDetail(sessionId, rowGroup, column, page, fileReference);
  },

  async previewParquetData(
    sessionId: string,
    scope: ParquetPreviewScope,
    offset = 0,
    limit = 50,
    fileReference?: string,
    diagnosticAttemptId?: string,
  ): Promise<InspectionDataPreview> {
    validateParquetPreviewScope(scope);
    requiredNonNegativeInteger(offset, "requested preview offset");
    const effectiveLimit = effectiveRequestLimit(
      limit,
      DEFAULT_INSPECTION_PREVIEW_LIMIT,
      MAX_INSPECTION_PREVIEW_LIMIT,
      "requested preview limit",
    );
    if (!isTauri()) {
      const fixture = browserParquetFixture(sessionId, fileReference);
      const overview = fixture.overview;
      validateMockPreviewScope(overview, scope);
      const normalizedScope = scope.kind === "schemaField"
        ? { ...scope, fieldPath: scope.fieldPath.trim() }
        : scope;
      const preview = makeMockParquetPreview(
        normalizedScope,
        offset,
        effectiveLimit,
        overview,
        fixture,
      );
      // A read through a File Reference is a read of one Paimon data file,
      // whatever sub-scope produced it.
      if (fileReference && preview.kind === "rows" && preview.semantics === "logicalRows") {
        preview.semantics = "physicalFileRows";
      }
      return mockDelay(preview, 360);
    }
    return native.previewParquetData(sessionId, scope, offset, limit,
      fileReference, diagnosticAttemptId);
  },

  async runQuery(
    sessionId: string,
    sql: string,
    icebergQuery?: IcebergQueryAvailability,
    deltaQuery?: DeltaCapabilityStatus,
    hudiQuery?: HudiQueryAvailability,
    observer?: QueryOperationObserver,
  ): Promise<RetainedRun> {
    if (icebergQuery?.status === "disabled") {
      throw new Error(icebergQuery.reason);
    }
    if (deltaQuery !== undefined && deltaQuery !== "available") throw new Error(`Delta Query is ${deltaQuery}.`);
    if (hudiQuery?.status === "disabled") throw Error(hudiQuery.reason);
    if (!isTauri()) {
      // Native arbitrates Query start against Open dispatch at one Window gate,
      // so the mock's queue has to know a Query holds this Window; otherwise its
      // queued Tabs blame readers for a wait a Query is causing.
      if (observer && browserQueries.has(sessionId)) throw new Error("A Query is already running for this Session");
      let cancel: (() => void) | null = null;
      const canceled = observer ? new Promise<never>((_resolve, reject) => {
        cancel = () => reject(new QueryCanceledError());
      }) : null;
      if (observer && cancel) {
        browserQueries.set(sessionId, { attemptId: observer.attemptId, cancel });
        observer.onProgress({ state: "running", phase: "execute", completed: null, total: null });
      }
      setBrowserQueryRunning(true);
      try {
        return await (canceled ? Promise.race([browserRunQuery(), canceled]) : browserRunQuery());
      } finally {
        if (observer && browserQueries.get(sessionId)?.attemptId === observer.attemptId) browserQueries.delete(sessionId);
        setBrowserQueryRunning(false);
      }
    }
    async function browserRunQuery(): Promise<RetainedRun> {
      const overview = browserSession(sessionId).overview;
      if (overview.targetKind === "icebergTable" && overview.query.status === "disabled") {
        throw new Error(overview.query.reason);
      }
      let targetBinding: RunTargetBinding;
      if (overview.targetKind === "paimonTable") {
        const snapshotId = overview.snapshotId;
        if (snapshotId === undefined) {
          throw new Error("This Paimon table has no bound Snapshot to query");
        }
        targetBinding = {
          targetKind: "paimonTable",
          sourceName: overview.sourceName,
          sourceRevision: overview.sourceRevision,
          branch: overview.branch,
          snapshotId,
          schemaId: overview.schemaId,
          sourceAccess: overview.sourceAccess,
        };
      } else if (overview.targetKind === "icebergTable") {
        targetBinding = {
          targetKind: "icebergTable",
          sourceName: overview.sourceName,
          sourceRevision: overview.sourceRevision,
          metadataSha256: overview.boundSnapshot.metadataSha256,
          reference: overview.boundSnapshot.reference,
          snapshotId: overview.boundSnapshot.snapshotId,
          sequenceNumber: overview.boundSnapshot.sequenceNumber,
          schemaId: overview.boundSnapshot.schemaId,
          sourceAccess: overview.sourceAccess,
        };
      } else if (overview.targetKind === "deltaTable") {
        if (overview.capabilities.query !== "available") throw new Error(`Delta Query is ${overview.capabilities.query}.`);
        targetBinding = { targetKind: "deltaTable", sourceName: overview.sourceName, sourceRevision: overview.sourceRevision, version: overview.boundVersion.version, logFingerprint: overview.boundVersion.logFingerprint, tableId: overview.boundVersion.tableId, sourceAccess: overview.sourceAccess };
      } else if(overview.targetKind==="hudiTable"){
        if(overview.query.status!=="available")throw Error(overview.query.reason);targetBinding={targetKind:"hudiTable",sourceName:overview.sourceName,sourceRevision:overview.sourceRevision,requestedTime:overview.boundInstant.requestedTime,completionTime:overview.boundInstant.completionTime,action:overview.boundInstant.action,tableType:overview.tableContract.tableType,tableVersion:overview.tableContract.tableVersion,timelineLayoutVersion:overview.tableContract.timelineLayoutVersion,closureSha256:overview.fingerprints.closureSha256,providerRevision:overview.query.providerRevision,sourceAccess:overview.sourceAccess};
      } else {
        targetBinding = {
          targetKind: "parquetFile",
          sourceName: overview.sourceName,
          sourceRevision: overview.sourceRevision,
          sourceAccess: overview.sourceAccess,
        };
      }
      return mockDelay(browserMockRun(overview, {
        ...mockQueryResult,
        runId: `mock-run-${nextBrowserRun()} · ${sessionId}`,
        sql,
        targetBinding,
        queryScanAccountAvailability: overview.targetKind === "paimonTable"
          ? {
              status: "notImplemented" as const,
              reason: "samePassObserverUnavailable" as const,
              dependencyRevision: "403a2b2e9bfc4ea66cd7e633619f1460efd18bc8",
            }
          : { status: "noPaimonScan" as const },
      }), 880);
    }
    return native.runQuery(sessionId, sql, icebergQuery, deltaQuery, hudiQuery, observer);
  },

  async cancelQuery(sessionId: string, attemptId: string): Promise<QueryCancelDisposition> {
    if (isTauri()) return native.cancelQuery(sessionId, attemptId);
    const active = browserQueries.get(sessionId);
    if (!active || active.attemptId !== attemptId) return "notRegistered";
    active.cancel();
    return "accepted";
  },
};

function encodeBase64(bytes: Uint8Array): string {
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary);
}

// The public surface. Consumers import `api`; how it is arranged inside is
// this layer's business, not theirs.
export type * from "./types";
export { RemoteSessionCommandError } from "./decode";
export { createOpenRequestId } from "./browserFixtures";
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
  pollFormatJob,
  projectRetainedFormatEvidence,
  runFormatJob,
  type FormatDispatchResponse,
  type FormatJobReceipt,
  type FormatJobResult,
  type FormatJobSnapshot,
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
