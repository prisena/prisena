/**
 * The shapes the native layer exchanges with this frontend.
 *
 * These are the transport contract — connection registry projections, mutation
 * envelopes, paged windows. They sit apart from `../types`, which describes
 * what the inspector *shows*, and apart from `./decode`, which is the code
 * that proves an unknown value matches one of these.
 */
import type {
  DocumentOverview,
  RemoteReadSummary,
  WorkspaceRoot,
} from "../types";

export interface Page<T> {
  status: "available";
  offset: number;
  limit: number;
  total: number;
  items: T[];
}

export interface PickResult {
  canceled: boolean;
  file: DocumentOverview | null;
}

export type WorkspaceRootPickResult =
  | { kind: "canceled" }
  | { kind: "boundCaller"; root: WorkspaceRoot }
  | { kind: "focusedExisting"; windowId: string }
  | { kind: "openedWindow"; windowId: string };

export type OpenRootDisposition = "focusOrOpen" | "newWindow";
export type MountedRootOpenResult = Exclude<WorkspaceRootPickResult, { kind: "canceled" }>;

export interface BucketCandidate {
  name: string;
  region?: string;
}

export type BucketPagingSemantics = "serviceContinuation" | "boundedSnapshot";

export interface BucketDiscoveryRequest {
  connectionId: string;
  connectionRevision: string;
  requestId: string;
  taskId: string;
  namePrefix?: string;
  regionFilter?: string;
  pageSize: number;
  cursor?: string;
}

export interface BucketDiscoveryResponse {
  requestId: string;
  taskId: string;
  capability: "available";
  page: {
    connectionRevision: string;
    buckets: BucketCandidate[];
    paging: BucketPagingSemantics;
    hasMore: boolean;
  };
  remoteReadSummary: RemoteReadSummary;
  nextCursor?: string;
}

export interface AwsBucketRegionResolutionRequest {
  connectionId: string;
  connectionRevision: string;
  bucket: string;
  requestId: string;
  taskId: string;
}

export interface AwsBucketRegionResolutionResponse
  extends AwsBucketRegionResolutionRequest {
  status: "resolved";
  proof: "awsHeadBucketRegionHeader";
  region: string;
  remoteReadSummary: RemoteReadSummary;
}

export interface MountedRootCheckRequest {
  mountId: string;
  connectionRevision: string;
  requestId: string;
  taskId: string;
  rootGeneration?: number;
}

export interface MountedRootCheckResponse extends MountedRootCheckRequest {
  status: "available";
  proof: "headBucket";
  remoteReadSummary: RemoteReadSummary;
}

export type ConnectionEndpoint =
  | { kind: "awsRegional"; region: string }
  | {
      kind: "custom";
      baseUrl: string;
      signingRegion: string;
      defaultBucketRegion: string;
    };

export type ConnectionAddressing = "pathStyle" | "virtualHostedStyle";
export type ConnectionTransport = "httpsSystemTrust" | "httpCleartext";
export type ConnectionAvailability =
  | "unchecked"
  | "ready"
  | "missing"
  | "locked"
  | "expired"
  | "unavailable"
  | "misconfigured"
  | "revoked";
export type CredentialSource =
  | { kind: "vaultStatic" }
  | { kind: "anonymous" };
/** A non-secret projection only; passwords and credentials stay in the native UI. */
export type CredentialVaultProjection = { cleanupRequired: boolean } & (
  | { state: "uninitialized"; mode: null }
  | { state: "locked"; mode: "masterPassword" }
  | { state: "unlocked"; mode: "masterPassword" | "defaultKey" }
  | { state: "unavailable"; mode: "masterPassword" | "defaultKey" | null }
);

export type CredentialVaultAction =
  | "initialize"
  | "unlock"
  | "lock"
  | "changePassword"
  | "enableMasterPassword"
  | "useDefaultKey"
  | "retryCleanup"
  | "reset";

export interface CredentialVaultOutcome {
  canceled: boolean;
  vault: CredentialVaultProjection;
}

export type MountedRootRegionBinding =
  | { kind: "fixed"; region: string }
  | { kind: "connectionDefault" };

export interface ConnectionProjection {
  connectionId: string;
  displayName: string;
  presentationOrder: number;
  connectionRevision: string;
  endpoint: ConnectionEndpoint;
  addressing: ConnectionAddressing;
  transport: ConnectionTransport;
  credentialBindingId: string;
  credentialSource: CredentialSource;
  availability: ConnectionAvailability;
}

export interface MountedRootProjection {
  mountId: string;
  connectionId: string;
  displayName: string;
  bucket: string;
  prefix: string;
  regionBinding: MountedRootRegionBinding;
}

export interface ConnectionRegistrySnapshot {
  documentRevision: number;
  connections: ConnectionProjection[];
  mountedRoots: MountedRootProjection[];
  connectionDeletionTombstoneCount: number;
  credentialCleanupTombstoneCount: number;
}

export type ConnectionRegistryRuntime =
  | { status: "ready"; registry: ConnectionRegistrySnapshot }
  | { status: "secondProcessLock" }
  | { status: "unsupportedVersion"; schemaVersion: number }
  | { status: "recoveryRequired"; documentRevision: number }
  | { status: "damaged" }
  | { status: "unavailable" };

export type PortableSettingsExportResult =
  | { kind: "canceled" }
  | { kind: "exported"; documentRevision: number };

export interface RegistryReplacementResult {
  changed: boolean;
  registry: ConnectionRegistrySnapshot;
}

export type CredentialChange =
  | { kind: "keepCurrent" }
  | { kind: "replace"; source: CredentialSource };

export type ConnectionMutation =
  | {
      kind: "createConnection";
      expectedDocumentRevision: number;
      displayName: string;
      presentationOrder: number;
      endpoint: ConnectionEndpoint;
      addressing: ConnectionAddressing;
      transport: ConnectionTransport;
      credentialSource: CredentialSource;
    }
  | {
      kind: "updateConnectionPresentation";
      expectedDocumentRevision: number;
      connectionId: string;
      displayName: string;
      presentationOrder: number;
    }
  | {
      kind: "replaceConnectionAccess";
      expectedDocumentRevision: number;
      connectionId: string;
      expectedConnectionRevision: string;
      endpoint: ConnectionEndpoint;
      addressing: ConnectionAddressing;
      transport: ConnectionTransport;
      credential: CredentialChange;
    }
  | {
      kind: "deleteConnection";
      expectedDocumentRevision: number;
      connectionId: string;
      expectedConnectionRevision: string;
    }
  | {
      kind: "createMountedRoot";
      expectedDocumentRevision: number;
      connectionId: string;
      displayName: string;
      bucket: string;
      prefix: string;
      regionBinding: MountedRootRegionBinding;
    }
  | {
      kind: "updateMountedRoot";
      expectedDocumentRevision: number;
      mountId: string;
      displayName: string;
      bucket: string;
      prefix: string;
      regionBinding: MountedRootRegionBinding;
    }
  | {
      kind: "forgetMountedRoot";
      expectedDocumentRevision: number;
      mountId: string;
    };

export type ConnectionMutationTarget =
  | {
      kind: "connection";
      connectionId: string;
      connectionRevision: string;
      credentialBindingId: string;
    }
  | { kind: "mountedRoot"; mountId: string; connectionId: string }
  | { kind: "deletedConnection"; connectionId: string }
  | { kind: "forgottenMountedRoot"; mountId: string };

export type ConnectionMutationOutcome =
  | {
      kind: "applied";
      documentRevision: number;
      changed: boolean;
      target: ConnectionMutationTarget;
    }
  | { kind: "nativeStaticCredentialHandoffRequired" }
  | { kind: "nativeStaticCredentialCanceled" };

export interface ConnectionCheckRequest {
  connectionId: string;
  connectionRevision: string;
  requestId: string;
}

export interface ConnectionCheckResponse {
  requestId: string;
  outcome: {
    availability: ConnectionAvailability;
    proof: "localConstructionOnly";
  };
}

export interface ConnectionRevocationRequest {
  connectionId: string;
  currentConnectionRevision: string;
  requestId: string;
}

export interface ConnectionRevocationResponse {
  requestId: string;
  outcome: {
    revokedRevisionCount: number;
    affectedActiveLeaseCount: number;
  };
}
