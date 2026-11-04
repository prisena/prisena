/**
 * The shapes the native layer exchanges with this frontend.
 *
 * Every reply and mutation type is defined in Rust and generated into
 * `src/generated/wire/types.ts`; this module re-exports them under the names
 * the Settings, Connections and Explorer surfaces use. The request types
 * below are the frontend's own arguments of commands whose parameters are
 * scalar Tauri arguments rather than one Rust request type.
 */
import type {
  PickWorkspaceRootResponse,
  WorkspaceRootSummary,
} from "../generated/wire/types";
import type { DocumentOverview } from "../types";

export type {
  BucketCandidate,
  BucketDiscoveryResponse,
  BucketPagingSemantics,
  BucketRegionResolutionResponse as AwsBucketRegionResolutionResponse,
  ConnectionAvailability,
  ConnectionCheckResponse,
  HdfsConnectionCheckResponse,
  HdfsConnectionCheckOutcome,
  HdfsMountedRootCheckRequest,
  HdfsMountedRootCheckResponse,
  HdfsMountedRootCheckOutcome,
  HdfsConnectionSettingsV1,
  ConnectionEndpoint,
  ConnectionMutationOutcome,
  ConnectionMutationRequest as ConnectionMutation,
  ConnectionMutationTarget,
  ConnectionProjection,
  ConnectionRegistryRuntimeProjection as ConnectionRegistryRuntime,
  ConnectionRegistrySnapshot,
  ConnectionRevocationResponse,
  CredentialChangeRequest as CredentialChange,
  CredentialSource,
  CredentialVaultAction,
  CredentialVaultOutcome,
  CredentialVaultProjection,
  MountedRootCheckResponse,
  MountedRootProjection,
  OpenRootDisposition,
  PortableSettingsExportResponse as PortableSettingsExportResult,
  RegionBinding as MountedRootRegionBinding,
  RegistryReplacementResponse as RegistryReplacementResult,
  Addressing as ConnectionAddressing,
  TransportSecurity as ConnectionTransport,
  SftpHostKeyConfirmationOutcome,
  SftpMountedRootCheckOutcome,
  SftpMountedRootCheckResponse,
  FtpsCertificateConfirmationOutcome,
  FtpsMountedRootCheckOutcome,
  FtpsMountedRootCheckResponse,
} from "../generated/wire/types";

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

/** A Root picker's outcome, as this Window acts on it. */
export type WorkspaceRootPickResult =
  | { kind: "canceled" }
  | { kind: "boundCaller"; root: WorkspaceRootSummary }
  | { kind: "focusedExisting"; windowId: string }
  | { kind: "openedWindow"; windowId: string };

export type MountedRootOpenResult = Exclude<WorkspaceRootPickResult, { kind: "canceled" }>;

/** The native reply the Root pickers decode into a `WorkspaceRootPickResult`. */
export type { PickWorkspaceRootResponse };

/** `discover_buckets` arguments. */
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

/** `resolve_aws_bucket_region` arguments. */
export interface AwsBucketRegionResolutionRequest {
  connectionId: string;
  connectionRevision: string;
  bucket: string;
  requestId: string;
  taskId: string;
}

/** `check_mounted_root` arguments. */
export interface MountedRootCheckRequest {
  mountId: string;
  connectionRevision: string;
  requestId: string;
  taskId: string;
  rootGeneration?: number;
}

/** `check_connection` arguments. */
export interface ConnectionCheckRequest {
  connectionId: string;
  connectionRevision: string;
  requestId: string;
}

/** `revoke_previous_connection_revisions` arguments. */
export interface ConnectionRevocationRequest {
  connectionId: string;
  currentConnectionRevision: string;
  requestId: string;
}

/**
 * `confirm_sftp_host_key` arguments: only the opaque native observation
 * reference and the revision it was read at. The key, fingerprint and
 * endpoint come from the native observation, never from this request.
 */
export interface SftpHostKeyConfirmationRequest {
  expectedDocumentRevision: number;
  connectionId: string;
  observationId: string;
}

/** `clear_sftp_host_key_observation` arguments. */
export interface SftpHostKeyClearRequest {
  connectionId: string;
  observationId: string;
}

/** `check_sftp_mounted_root` arguments. */
export interface SftpMountedRootCheckRequest {
  mountId: string;
  connectionRevision: string;
  requestId: string;
}

/**
 * `confirm_ftps_certificate` arguments (WP11b): only the opaque native
 * observation reference and the revision it was read at. The certificate,
 * fingerprint and endpoint come from the native observation, never from
 * this request.
 */
export interface FtpsCertificateConfirmationRequest {
  expectedDocumentRevision: number;
  connectionId: string;
  observationId: string;
}

/** `clear_ftps_certificate_observation` arguments. */
export interface FtpsCertificateClearRequest {
  connectionId: string;
  observationId: string;
}

/** `check_ftps_mounted_root` arguments. */
export interface FtpsMountedRootCheckRequest {
  mountId: string;
  connectionRevision: string;
  requestId: string;
}
