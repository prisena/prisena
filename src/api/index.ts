import { browserOpen, browserOpenSnapshots, cancelBrowserRequest, setBrowserQueryRunning } from "./browserOpenRequests";
import { BUILD_GENERATOR, isBuiltFormatId } from "../buildSelection";
import { formatIdOfTargetKind } from "../formats/frontend/catalog";
import { DEFAULT_INSPECTION_PREVIEW_LIMIT, MAX_INSPECTION_PREVIEW_LIMIT } from "../shared/previewPolicy";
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
import { browserMockPreview, browserMockQueryRun, loadBrowserMockPayloads } from "./browserMockPayloads";
import {
  browserMockDocumentOverview,
  browserMockDocumentPage,
  browserMockDocumentQueryRun,
  browserMockDocumentRows,
} from "./browserMockDocuments";
import { startNativePluginPerformance } from "./pluginPerformanceNative";
import { QueryCanceledError, type QueryCancelDisposition, type QueryOperationObserver } from "./queryOperation";
import {
  DEFAULT_PARQUET_PAGE_LIMIT,
  MAX_PARQUET_PAGE_LIMIT,
  RemoteSessionCommandError,
  effectiveRequestLimit,
  normalizeAwsBucketRegionResolutionResponse,
  normalizeBucketDiscoveryResponse,
  normalizeConnectionAvailability,
  normalizeConnectionMutationOutcome,
  normalizeConnectionRegistryRuntime,
  normalizeCredentialVault,
  normalizeCredentialVaultOutcome,
  normalizeMountedRootCheckResponse,
  normalizePortableSettingsExportResult,
  normalizeRegistryReplacementResult,
  normalizeRemoteOperationError,
  record,
  requiredNonNegativeInteger,
  requiredUnsignedInteger,
  validateAwsBucketRegionResolutionRequest,
  validateBucketDiscoveryRequest,
  validateParquetPreviewScope,
} from "./decode";
import { browserParquetQuickLookAccount } from "./quickLookBrowserFixtures";
import {
  asCheckingWorkspaceEntry,
  validateMockPreviewScope,
  browserBucketCursors,
  browserConnectionMutation,
  browserConnectionRegistry,
  getBrowserCredentialVault,
  manageBrowserCredentialVault,
  browserMountedWorkspaceRoots,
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
  makeMockParquetPageDetail,
  makeMockParquetPages,
  mockDelay,
  mockOverview,
  mockRemoteWorkspaceEntries,
  mockWorkspaceEntriesByParent,
  mockWorkspaceOverviewByEntry,
  mockWorkspaceRoot,
  mockWorkspaceRootEntries,
} from "../mockData";
import type {
  ColumnChunk,
  DocumentOperationRef,
  DocumentRowsWindow,
  FileOverview,
  OpenAttemptSnapshot,
  InspectionDataPreview,
  ParquetPageDetail,
  ParquetPagePage,
  ParquetPreviewScope,
  QueryRun,
  QuickLookAccount,
  QuickLookRequest,
  RowGroup,
  TargetKind,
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
        entry.recognition.status === "candidate" && !isBuiltFormatId(entry.recognition.targetKind)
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
      if (entry?.recognition.status !== "candidate" || !isBuiltFormatId(entry.recognition.targetKind)) {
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

  /**
   * One native picker, recognition and Open for one target kind's format. The
   * format comes from the selected plugin manifests; the native picker shows
   * files or directories as that plugin's manifest declares.
   */
  async pickLocalOpenSource(
    openRequestId: string,
    targetKind: TargetKind,
    picker: "file" | "directory",
    presentingWindow?: string,
  ): Promise<PickResult> {
    const formatId = formatIdOfTargetKind(targetKind);
    if (formatId === undefined) throw new Error(`${targetKind} is not in this application build`);
    if (!isTauri()) {
      // The Browser Mock models one Parquet file, and replays the recorded
      // Open of a target presented by the generic Inspection Document path.
      if (mockOverview.targetKind !== targetKind) {
        return browserOpen(openRequestId, async (): Promise<PickResult> => ({
          canceled: false,
          file: freshMockOverview(await browserMockDocumentOverview(targetKind), null),
        }), 340, discardBrowserOpenResult);
      }
      return mockPick(
        openRequestId,
        () => ({ canceled: false, file: freshMockOverview(mockOverview) }),
        340,
      );
    }
    return native.pickSource(openRequestId, picker, [formatId], presentingWindow);
  },

  /** One deferred page (or table continuation) a Session's Inspection Document names. */
  async projectDocumentPage(sessionId: string, operation: DocumentOperationRef): Promise<unknown> {
    if (!isTauri()) {
      return mockDelay(await browserMockDocumentPage(browserSession(sessionId).overview, operation), 160);
    }
    return native.projectDocumentPage(sessionId, operation);
  },

  /** One window of an Inspection Document `rows` block, read on an explicit action. */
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

  /** One bounded, zero-I/O Quick Look Account for one subject (ADR-0087). */
  async getQuickLookAccount(
    sessionId: string,
    request: QuickLookRequest,
  ): Promise<QuickLookAccount> {
    if (!isTauri()) {
      return mockDelay(
        browserParquetQuickLookAccount(browserParquetFixture(sessionId), request),
        120,
      );
    }
    return native.getQuickLookAccount(sessionId, request);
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
        { keepProducer: true },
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
  ): Promise<Page<RowGroup>> {
    if (!isTauri()) {
      const fixture = browserParquetFixture(sessionId);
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
    return native.getRowGroups(sessionId, offset, limit);
  },

  async getColumnChunks(
    sessionId: string,
    rowGroup: number,
    offset = 0,
    limit = 256,
  ): Promise<Page<ColumnChunk>> {
    if (!isTauri()) {
      const fixture = browserParquetFixture(sessionId);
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
    return native.getColumnChunks(sessionId, rowGroup, offset, limit);
  },

  async getParquetPages(
    sessionId: string,
    rowGroup: number,
    column: number,
    offset = 0,
    limit = evidenceWindowRows(),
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
      const fixture = browserParquetFixture(sessionId);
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
    return native.getParquetPages(sessionId, rowGroup, column, offset, limit);
  },

  async getParquetPageDetail(
    sessionId: string,
    rowGroup: number,
    column: number,
    page: number,
  ): Promise<ParquetPageDetail> {
    requiredNonNegativeInteger(rowGroup, "requested Page Detail rowGroup");
    requiredNonNegativeInteger(column, "requested Page Detail column");
    requiredNonNegativeInteger(page, "requested Page Detail page");
    if (!isTauri()) {
      const fixture = browserParquetFixture(sessionId);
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
    return native.getParquetPageDetail(sessionId, rowGroup, column, page);
  },

  async previewParquetData(
    sessionId: string,
    scope: ParquetPreviewScope,
    offset = 0,
    limit = 50,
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
      const fixture = browserParquetFixture(sessionId);
      const overview = fixture.overview;
      validateMockPreviewScope(overview, scope);
      const pageHasRows = scope.kind !== "page" || makeMockParquetPages(scope.rowGroup, scope.column, fixture)
        .some((page) => page.ordinal === scope.page && page.previewAvailable && page.rowCount !== undefined);
      const payloads = await loadBrowserMockPayloads();
      return mockDelay(browserMockPreview(payloads, scope, offset, effectiveLimit, pageHasRows), 360);
    }
    return native.previewParquetData(sessionId, scope, offset, limit, diagnosticAttemptId);
  },

  async runQuery(
    sessionId: string,
    sql: string,
    observer?: QueryOperationObserver,
  ): Promise<QueryRun> {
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
    async function browserRunQuery(): Promise<QueryRun> {
      const overview = browserSession(sessionId).overview;
      const envelope = { runId: `mock-run-${nextBrowserRun()} · ${sessionId}`, sql, durationMs: 880 };
      // A recorded Inspection Document's producer replays its own recorded
      // Query; the Parquet fixtures replay the recorded Parquet Run.
      if (overview.openEvidence === "document") {
        return mockDelay(await browserMockDocumentQueryRun(overview, envelope), 880);
      }
      const payloads = await loadBrowserMockPayloads();
      return mockDelay(browserMockQueryRun(payloads, overview, envelope), 880);
    }
    return native.runQuery(sessionId, sql, observer);
  },

  async cancelQuery(sessionId: string, attemptId: string): Promise<QueryCancelDisposition> {
    if (isTauri()) return native.cancelQuery(sessionId, attemptId);
    const active = browserQueries.get(sessionId);
    if (!active || active.attemptId !== attemptId) return "notRegistered";
    active.cancel();
    return "accepted";
  },
};

// The public surface. Consumers import `api`; how it is arranged inside is
// this layer's business, not theirs.
export type * from "./types";
export { RemoteSessionCommandError } from "./decode";
export { browserMockSeededOverview, createOpenRequestId } from "./browserFixtures";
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
