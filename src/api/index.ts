import type { BrowserOpenSelection, BrowserSourceCopy, LocalPickKind } from "../generated/wire/types";
import { browserOpen, browserOpenSnapshots, cancelBrowserRequest, setBrowserQueryRunning } from "./browserOpenRequests";
import { BUILD_GENERATOR, isBuiltFormatId } from "../buildSelection";
import { formatIdOfTargetKind, targetKindOfFormat } from "../formats/frontend/catalog";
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
import {
  decodeAwsBucketRegionResolutionResponse,
  decodeBucketDiscoveryResponse,
  decodeConnectionCheckResponse,
  decodeHdfsConnectionCheckResponse,
  decodeHdfsMountedRootCheckResponse,
  validateHdfsRootCheckRequest,
  decodeConnectionMutationOutcome,
  decodeConnectionRegistryRuntime,
  decodeConnectionRevocationResponse,
  decodeCredentialVault,
  decodeCredentialVaultOutcome,
  decodeFtpsCertificateConfirmationOutcome,
  decodeFtpsMountedRootCheckResponse,
  decodeMountedRootCheckResponse,
  decodePortableSettingsExportResult,
  decodeRegistryReplacementResult,
  decodeSftpHostKeyConfirmationOutcome,
  decodeSftpMountedRootCheckResponse,
  requiredNonNegativeInteger,
  validateAwsBucketRegionResolutionRequest,
  validateBucketDiscoveryRequest,
} from "./decode";
import {
  asCheckingWorkspaceEntry,
  browserBucketCursors,
  browserConnectionMutation,
  browserConnectionRegistry,
  browserOpenStorageCopy,
  browserCopyAgain,
  browserOpenCopyPreviewRoot,
  setBrowserWindowWorkspaceRoot,
  forgetBrowserWindowWorkspaceRoot,
  browserS3Access,
  browserS3MountedScope,
  getBrowserCredentialVault,
  manageBrowserCredentialVault,
  browserMountedWorkspaceRoots,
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
  browserSftpHostKeyClear,
  browserSftpHostKeyConfirmation,
  browserSftpConnectionCheck,
  browserSftpMountedRoot,
  browserSftpMountedRootCheck,
  browserFtpsCertificateClear,
  browserFtpsCertificateConfirmation,
  browserFtpsConnectionCheck,
  browserFtpsMountedRoot,
  browserFtpsMountedRootCheck,
  browserHdfsConnectionCheck,
  browserHdfsMountedRoot,
  browserHdfsMountedRootCheck,
} from "./browserFixtures";
import { invoke } from "@tauri-apps/api/core";
import {
  mockDelay,
  mockRemoteSourceAccess,
  mockRemoteWorkspaceEntries,
  mockWorkspaceEntriesByParent,
  mockWorkspaceRoot,
  mockWorkspaceRootEntries,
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
  HdfsConnectionCheckResponse,
  HdfsMountedRootCheckRequest,
  HdfsMountedRootCheckResponse,
  HdfsConnectionSettingsV1,
  ConnectionMutation,
  ConnectionMutationOutcome,
  ConnectionRegistryRuntime,
  CredentialVaultProjection,
  CredentialVaultAction,
  CredentialVaultOutcome,
  ConnectionRevocationRequest,
  ConnectionRevocationResponse,
  FtpsCertificateClearRequest,
  FtpsCertificateConfirmationOutcome,
  FtpsCertificateConfirmationRequest,
  FtpsMountedRootCheckRequest,
  FtpsMountedRootCheckResponse,
  MountedRootCheckRequest,
  MountedRootCheckResponse,
  MountedRootOpenResult,
  OpenRootDisposition,
  PickResult,
  PortableSettingsExportResult,
  RegistryReplacementResult,
  SftpHostKeyClearRequest,
  SftpHostKeyConfirmationOutcome,
  SftpHostKeyConfirmationRequest,
  SftpMountedRootCheckRequest,
  SftpMountedRootCheckResponse,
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
    if (!isTauri()) return browserOpenCopyPreviewRoot();
    return native.getWindowWorkspaceRoot();
  },

  async getCredentialVault(): Promise<CredentialVaultProjection> {
    if (!isTauri()) return mockDelay(getBrowserCredentialVault(), 100);
    return decodeCredentialVault(await invoke<unknown>("get_credential_vault"));
  },

  async manageCredentialVault(action: CredentialVaultAction): Promise<CredentialVaultOutcome> {
    if (!isTauri()) return mockDelay(manageBrowserCredentialVault(action), 120);
    return decodeCredentialVaultOutcome(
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
    return decodeConnectionRegistryRuntime(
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
    return decodeConnectionRegistryRuntime(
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
    return decodePortableSettingsExportResult(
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
    return raw === null ? null : decodeRegistryReplacementResult(raw);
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
    return decodeRegistryReplacementResult(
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
    return decodeConnectionMutationOutcome(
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
      if (browserSftpConnectionCheck(request.connectionId) || browserFtpsConnectionCheck(request.connectionId)) {
        return mockDelay({
          requestId: request.requestId,
          outcome: { availability: "ready", proof: "localConstructionOnly" },
        }, 160);
      }
      browserS3Access(request.connectionId, request.connectionRevision);
      return mockDelay({
        requestId: request.requestId,
        outcome: {
          availability: "ready",
          proof: "localConstructionOnly",
        },
      }, 160);
    }
    return decodeConnectionCheckResponse(await invoke<unknown>("check_connection", {
      connectionId: request.connectionId,
      connectionRevision: request.connectionRevision,
      requestId: request.requestId,
    }), request);
  },

  async checkHdfsConnection(
    request: ConnectionCheckRequest,
    config: HdfsConnectionSettingsV1,
  ): Promise<HdfsConnectionCheckResponse> {
    if (!request.connectionId || !request.connectionRevision || !request.requestId) {
      throw new Error("Connection Check request is invalid");
    }
    const response = isTauri()
      ? await invoke<unknown>("check_connection", { ...request })
      : await mockDelay(browserHdfsConnectionCheck(request), 160);
    return decodeHdfsConnectionCheckResponse(response, request, config);
  },

  /** One explicit opt-in HDFS directory Check, separate from Connection Check. */
  async checkHdfsMountedRoot(
    request: HdfsMountedRootCheckRequest,
    absolutePath: string,
  ): Promise<HdfsMountedRootCheckResponse> {
    validateHdfsRootCheckRequest(request);
    const response = isTauri()
      ? await invoke<unknown>("check_hdfs_mounted_root", { request })
      : await mockDelay(browserHdfsMountedRootCheck(request), 160);
    return decodeHdfsMountedRootCheckResponse(response, request, absolutePath);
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
    return decodeConnectionRevocationResponse(await invoke<unknown>(
      "revoke_previous_connection_revisions",
      {
        connectionId: request.connectionId,
        currentConnectionRevision: request.currentConnectionRevision,
        requestId: request.requestId,
      },
    ), request);
  },

  async openMountedRoot(
    mountId: string,
    disposition: OpenRootDisposition = "focusOrOpen",
  ): Promise<MountedRootOpenResult> {
    if (mountId.length === 0) {
      throw new Error("Mounted Root identity is required");
    }
    if (!isTauri()) {
      const sftp = browserSftpMountedRoot(mountId);
      if (sftp) {
        browserWorkspaceRoots.add(sftp.rootId);
        browserMountedWorkspaceRoots.set(sftp.rootId, sftp);
        setBrowserWindowWorkspaceRoot(sftp);
        return mockDelay({ kind: "boundCaller", root: sftp }, 220);
      }
      const ftps = browserFtpsMountedRoot(mountId);
      if (ftps) {
        browserWorkspaceRoots.add(ftps.rootId);
        browserMountedWorkspaceRoots.set(ftps.rootId, ftps);
        setBrowserWindowWorkspaceRoot(ftps);
        return mockDelay({ kind: "boundCaller", root: ftps }, 220);
      }
      const hdfs = browserHdfsMountedRoot(mountId);
      if (hdfs) {
        browserWorkspaceRoots.add(hdfs.rootId);
        browserMountedWorkspaceRoots.set(hdfs.rootId, hdfs);
        setBrowserWindowWorkspaceRoot(hdfs);
        return mockDelay({ kind: "boundCaller", root: hdfs }, 220);
      }
      browserS3MountedScope(mountId);
      const root: WorkspaceRoot = {
        kind: "objectStore",
        rootId: `mock-object-store-root-${mountId}`,
        displayName: mountId,
        displayPath: `s3://mock/${mountId}`,
      };
      browserWorkspaceRoots.add(root.rootId);
      browserMountedWorkspaceRoots.set(root.rootId, root);
      setBrowserWindowWorkspaceRoot(root);
      return mockDelay({ kind: "boundCaller", root }, 220);
    }
    return native.openMountedRoot(mountId, disposition);
  },

  async discoverBuckets(
    request: BucketDiscoveryRequest,
  ): Promise<BucketDiscoveryResponse> {
    validateBucketDiscoveryRequest(request);
    if (!isTauri()) {
      browserS3Access(request.connectionId, request.connectionRevision);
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
    return decodeBucketDiscoveryResponse(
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
      const access = browserS3Access(request.connectionId, request.connectionRevision);
      if (access.endpoint.kind !== "awsRegional") {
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
        region: knownRegions[request.bucket] ?? access.endpoint.region,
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
    return decodeAwsBucketRegionResolutionResponse(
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
      browserS3MountedScope(request.mountId, request.connectionRevision);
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
    return decodeMountedRootCheckResponse(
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

  /**
   * Ask the native shell to show one SFTP host-key observation in its own
   * sheet and, on explicit confirmation there, trust that key (WP10b). The
   * Browser Mock only simulates the outcome; it proves no native behavior.
   */
  async confirmSftpHostKey(
    request: SftpHostKeyConfirmationRequest,
  ): Promise<SftpHostKeyConfirmationOutcome> {
    if (!Number.isSafeInteger(request.expectedDocumentRevision)
      || request.expectedDocumentRevision < 0
      || !request.connectionId || !request.observationId) {
      throw new Error("SFTP host-key confirmation request is invalid");
    }
    if (!isTauri()) return mockDelay(browserSftpHostKeyConfirmation(request), 160);
    return decodeSftpHostKeyConfirmationOutcome(await invoke<unknown>("confirm_sftp_host_key", {
      expectedDocumentRevision: request.expectedDocumentRevision,
      connectionId: request.connectionId,
      observationId: request.observationId,
    }), request);
  },

  /** Dismiss an SFTP host-key observation without trusting its key. */
  async clearSftpHostKeyObservation(request: SftpHostKeyClearRequest): Promise<void> {
    if (!request.connectionId || !request.observationId) {
      throw new Error("SFTP host-key observation request is invalid");
    }
    if (!isTauri()) {
      browserSftpHostKeyClear(request);
      return mockDelay(undefined, 120);
    }
    await invoke<unknown>("clear_sftp_host_key_observation", {
      connectionId: request.connectionId,
      observationId: request.observationId,
    });
  },

  /** The SFTP Mounted Root Check (opt-in Storage Browser only). */
  async checkSftpMountedRoot(
    request: SftpMountedRootCheckRequest,
  ): Promise<SftpMountedRootCheckResponse> {
    if (!request.mountId || !request.connectionRevision || !request.requestId) {
      throw new Error("SFTP Mounted Root Check request is invalid");
    }
    if (!isTauri()) return mockDelay(browserSftpMountedRootCheck(request), 200);
    return decodeSftpMountedRootCheckResponse(await invoke<unknown>("check_sftp_mounted_root", {
      mountId: request.mountId,
      connectionRevision: request.connectionRevision,
      requestId: request.requestId,
    }), request);
  },

  /**
   * Ask the native shell to show one FTPS certificate observation in its own
   * sheet and, on explicit confirmation there, trust that exact certificate
   * (WP11b). The Browser Mock only simulates the outcome; it proves no native
   * behavior.
   */
  async confirmFtpsCertificate(
    request: FtpsCertificateConfirmationRequest,
  ): Promise<FtpsCertificateConfirmationOutcome> {
    if (!Number.isSafeInteger(request.expectedDocumentRevision)
      || request.expectedDocumentRevision < 0
      || !request.connectionId || !request.observationId) {
      throw new Error("FTPS certificate confirmation request is invalid");
    }
    if (!isTauri()) return mockDelay(browserFtpsCertificateConfirmation(request), 160);
    return decodeFtpsCertificateConfirmationOutcome(await invoke<unknown>("confirm_ftps_certificate", {
      expectedDocumentRevision: request.expectedDocumentRevision,
      connectionId: request.connectionId,
      observationId: request.observationId,
    }), request);
  },

  /** Dismiss an FTPS certificate observation without trusting the certificate. */
  async clearFtpsCertificateObservation(request: FtpsCertificateClearRequest): Promise<void> {
    if (!request.connectionId || !request.observationId) {
      throw new Error("FTPS certificate observation request is invalid");
    }
    if (!isTauri()) {
      browserFtpsCertificateClear(request);
      return mockDelay(undefined, 120);
    }
    await invoke<unknown>("clear_ftps_certificate_observation", {
      connectionId: request.connectionId,
      observationId: request.observationId,
    });
  },

  /** The FTPS Mounted Root Check (opt-in Storage Browser only). */
  async checkFtpsMountedRoot(
    request: FtpsMountedRootCheckRequest,
  ): Promise<FtpsMountedRootCheckResponse> {
    if (!request.mountId || !request.connectionRevision || !request.requestId) {
      throw new Error("FTPS Mounted Root Check request is invalid");
    }
    if (!isTauri()) return mockDelay(browserFtpsMountedRootCheck(request), 200);
    return decodeFtpsMountedRootCheckResponse(await invoke<unknown>("check_ftps_mounted_root", {
      mountId: request.mountId,
      connectionRevision: request.connectionRevision,
      requestId: request.requestId,
    }), request);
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

  async activateBrowserSelection(selection: BrowserOpenSelection, openRequestId: string, copy?: BrowserSourceCopy): Promise<SourceOpenResult> {
    if (!isTauri()) {
      if (copy) return browserOpenStorageCopy(selection, openRequestId, copy);
      throw new Error("Storage Browser Open requires the native Host");
    }
    return native.activateBrowserSelection(selection, openRequestId, copy);
  },

  async activateWorkspaceEntry(
    rootId: string,
    entryId: string,
    mode: "focusOrOpen" | "fresh",
    openRequestId: string,
  ): Promise<WorkspaceActivation> {
    if (!isTauri()) {
      return browserOpen(openRequestId, async (): Promise<WorkspaceActivation> => {
        if (!browserWorkspaceRoots.has(rootId)) {
          throw new Error("Mock Workspace Root is not open");
        }
        const entry = [
          ...mockWorkspaceRootEntries,
          ...mockRemoteWorkspaceEntries,
          ...Object.values(mockWorkspaceEntriesByParent).flat(),
        ].find((candidate) => candidate.entryId === entryId);
        const targetKind = entry?.recognition.status === "candidate" && isBuiltFormatId(entry.recognition.targetKind)
          ? targetKindOfFormat(entry.recognition.targetKind) : undefined;
        if (targetKind === undefined) {
          throw new Error("That format has no standalone Open in this application build");
        }
        // Every entry of a format opens its producer's one recorded Open.
        const recorded = await browserMockDocumentOverview(targetKind);
        const template: DocumentOverview = browserMountedWorkspaceRoots.has(rootId)
          ? { ...recorded, sourceAccess: mockRemoteSourceAccess }
          : recorded;
        if (mode === "focusOrOpen") {
          const sessionIds = [...browserSessions.entries()]
            .filter(([, session]) => (
              session.entryId === entryId
              && session.overview.sourceRevision === template.sourceRevision
            ))
            .map(([sessionId]) => sessionId);
          if (sessionIds.length > 0) {
            return mockDelay({ kind: "existing", sessionIds, sourceRevision: template.sourceRevision }, 90);
          }
        }
        return mockDelay({ kind: "opened", overview: freshMockOverview(template, entryId) }, 260);
      }, 0, discardBrowserOpenResult);
    }
    return native.activateWorkspaceEntry(rootId, entryId, mode, openRequestId);
  },

  async removeWorkspaceRoot(rootId: string): Promise<boolean> {
    if (!isTauri()) {
      forgetBrowserWindowWorkspaceRoot(rootId);
      const removed = browserWorkspaceRoots.delete(rootId);
      browserMountedWorkspaceRoots.delete(rootId);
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
    return mockPick(openRequestId, async (): Promise<PickResult> => ({
      canceled: false,
      file: freshMockOverview(await browserMockDocumentOverview(manifest.targetKind), null),
    }), 340);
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
    const formatId = formatIdOfTargetKind(targetKind);
    if (formatId === undefined) throw new Error(`${targetKind} is not in this application build`);
    if (!isTauri()) {
      // The Browser Mock replays the recorded Open of the target's producer.
      return mockPick(openRequestId, async (): Promise<PickResult> => ({
        canceled: false,
        file: freshMockOverview(await browserMockDocumentOverview(targetKind), null),
      }), 340);
    }
    return native.pickSource(openRequestId, picker, [formatId], presentingWindow);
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
      if (browserSession(sessionId).overview.sourceAccess?.kind === "capturedCopy") return browserCopyAgain(sessionId, openRequestId);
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
