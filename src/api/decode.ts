/**
 * The api layer's boundary decoders: one generated validator per reply, plus
 * the rules its schema cannot state.
 *
 * Every reply type is defined in Rust and generated (`src/generated/wire/`).
 * What remains here is what only the caller knows: that a reply answers the
 * request it was sent for (echoed identities, the Root, parent and generation
 * of a listing), cross-field coherence the Host guarantees (a vault state and
 * its mode, a cursor and `hasMore`, a read summary's operation and outcome)
 * and bounds a JSON Schema cannot express. Nothing here performs I/O, so the
 * layer is tested without a Tauri host.
 */
import type {
  BucketDiscoveryResponse,
  BucketRegionResolutionResponse,
  ConnectionCheckResponse,
  HdfsConnectionCheckResponse,
  HdfsMountedRootCheckRequest,
  HdfsMountedRootCheckResponse,
  HdfsConnectionSettingsV1,
  ConnectionMutationOutcome,
  ConnectionRegistryRuntimeProjection,
  ConnectionRegistrySnapshot,
  ConnectionRevocationResponse,
  CredentialVaultOutcome,
  CredentialVaultProjection,
  FtpsCertificateConfirmationOutcome,
  FtpsMountedRootCheckResponse,
  MountedRootCheckResponse,
  PortableSettingsExportResponse,
  RegistryReplacementResponse,
  RemoteDiscoveryOperation,
  RemoteReadSummary,
  SftpHostKeyConfirmationOutcome,
  SftpMountedRootCheckResponse,
  WorkspaceEntryPage,
  WorkspaceEntryRecognitionBatch,
  WorkspaceRootSummary,
} from "../generated/wire/types";
import {
  validateBucketDiscoveryResponse,
  validateBucketRegionResolutionResponse,
  validateConnectionCheckResponse,
  validateHdfsConnectionCheckResponse,
  validateHdfsMountedRootCheckResponse,
  validateConnectionMutationOutcome,
  validateConnectionRegistryRuntimeProjection,
  validateConnectionRevocationResponse,
  validateCredentialVaultOutcome,
  validateCredentialVaultProjection,
  validateFtpsCertificateConfirmationOutcome,
  validateFtpsMountedRootCheckResponse,
  validateMountedRootCheckResponse,
  validatePortableSettingsExportResponse,
  validateRegistryReplacementResponse,
  validateSftpHostKeyConfirmationOutcome,
  validateSftpMountedRootCheckResponse,
  validateWorkspaceEntryPage,
  validateWorkspaceEntryRecognitionBatch,
  validateWorkspaceRootSummary,
} from "../generated/wire/validators";
import type {
  AwsBucketRegionResolutionRequest,
  BucketDiscoveryRequest,
  ConnectionCheckRequest,
  ConnectionRevocationRequest,
  MountedRootCheckRequest,
} from "./types";
import { validateWire } from "./wire";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

function refuse(subject: string, detail: string): never {
  throw new Error(`${subject} ${detail}`);
}

/** A remote read summary states the operation it answers and how it ended. */
function checkReadSummary(
  summary: RemoteReadSummary,
  operation: RemoteDiscoveryOperation,
  subject: string,
): void {
  if (summary.operation !== operation || summary.outcome !== "succeeded") {
    refuse(subject, "returned a read summary for another operation or outcome");
  }
}

// ---------------------------------------------------------------------------
// Workspace Roots
// ---------------------------------------------------------------------------

export function decodeWorkspaceRoot(value: unknown): WorkspaceRootSummary {
  return validateWire(value, validateWorkspaceRootSummary, "Workspace Root", {
    check: (root) => {
      if ((root.kind === "objectStore" || root.kind === "remoteDirectory") !== (root.remote !== undefined)) {
        refuse("Workspace Root", "carries Connection facts exactly when it is mounted from a Connection");
      }
      // The transport names the protocol (an SSH host key is SFTP, a pinned
      // FTPS certificate is FTPS, both remote directories); an object store
      // is reached over HTTP(S) only.
      const remoteDirectoryTransport = root.remote?.transport === "sshPinnedHostKey"
        || root.remote?.transport === "ftpsPinnedCertificate";
      if (remoteDirectoryTransport && root.kind !== "remoteDirectory") {
        refuse("Workspace Root", "pairs its kind and transport inconsistently");
      }
    },
  });
}

export function decodeWorkspaceEntryPage(
  value: unknown,
  expectedRootId: string,
  expectedParentEntryId: string | undefined,
): WorkspaceEntryPage {
  return validateWire(value, validateWorkspaceEntryPage, "Workspace entry page", {
    check: (page) => {
      if (page.rootId !== expectedRootId || page.parentEntryId !== expectedParentEntryId) {
        refuse("Workspace entry page", "does not match the requested parent");
      }
      if (page.items.some((item) => item.parentEntryId !== expectedParentEntryId)) {
        refuse("Workspace entry page", "contains an entry under another parent");
      }
    },
  });
}

export function decodeWorkspaceEntryRecognitionBatch(
  value: unknown,
  expectedRootId: string,
  expectedGeneration: number,
): WorkspaceEntryRecognitionBatch {
  return validateWire(value, validateWorkspaceEntryRecognitionBatch, "Workspace recognition batch", {
    check: (batch) => {
      if (batch.rootId !== expectedRootId || batch.generation !== expectedGeneration) {
        refuse("Workspace recognition batch", "is stale or belongs to another Root");
      }
    },
  });
}

// ---------------------------------------------------------------------------
// Remote Roots
// ---------------------------------------------------------------------------

export function decodeBucketDiscoveryResponse(
  value: unknown,
  expected: BucketDiscoveryRequest,
): BucketDiscoveryResponse {
  const subject = "Native Bucket Discovery";
  return validateWire(value, validateBucketDiscoveryResponse, subject, {
    check: (response) => {
      if (response.requestId !== expected.requestId || response.taskId !== expected.taskId
        || response.page.connectionRevision !== expected.connectionRevision) {
        refuse(subject, "returned a response for another request");
      }
      if (response.page.hasMore !== (response.nextCursor !== undefined)) {
        refuse(subject, "returned inconsistent pagination");
      }
      checkReadSummary(response.remoteReadSummary, "bucketDiscovery", subject);
    },
  });
}

export function validateBucketDiscoveryRequest(request: BucketDiscoveryRequest): void {
  if (
    !Number.isInteger(request.pageSize)
    || request.pageSize < 1
    || request.pageSize > 500
    || request.connectionId.length === 0
    || request.connectionRevision.length === 0
    || request.requestId.length === 0
    || request.taskId.length === 0
  ) {
    throw new Error("Bucket Discovery request is invalid");
  }
}

export function decodeAwsBucketRegionResolutionResponse(
  value: unknown,
  expected: AwsBucketRegionResolutionRequest,
): BucketRegionResolutionResponse {
  const subject = "Native AWS bucket-region resolution";
  return validateWire(value, validateBucketRegionResolutionResponse, subject, {
    check: (response) => {
      if (response.requestId !== expected.requestId || response.taskId !== expected.taskId
        || response.connectionId !== expected.connectionId
        || response.connectionRevision !== expected.connectionRevision
        || response.bucket !== expected.bucket) {
        refuse(subject, "returned a response for another request");
      }
      checkReadSummary(response.remoteReadSummary, "bucketRegionResolution", subject);
      // Resolving a region reads no object bytes.
      if (response.remoteReadSummary.admittedSourceBytes !== 0) refuse(subject, "returned an invalid read summary");
    },
  });
}

export function validateAwsBucketRegionResolutionRequest(
  request: AwsBucketRegionResolutionRequest,
): void {
  if (
    request.connectionId.length === 0
    || request.connectionRevision.length === 0
    || request.bucket.length === 0
    || request.bucket.length > 255
    || request.bucket.trim() !== request.bucket
    || request.requestId.length === 0
    || request.taskId.length === 0
  ) {
    throw new Error("AWS bucket-region resolution request is invalid");
  }
}

export function decodeMountedRootCheckResponse(
  value: unknown,
  expected: MountedRootCheckRequest,
): MountedRootCheckResponse {
  const subject = "Native Mounted Root Check";
  return validateWire(value, validateMountedRootCheckResponse, subject, {
    check: (response) => {
      if (response.requestId !== expected.requestId || response.taskId !== expected.taskId
        || response.mountId !== expected.mountId
        || response.connectionRevision !== expected.connectionRevision
        || response.rootGeneration !== expected.rootGeneration) {
        refuse(subject, "returned a response for another request");
      }
      checkReadSummary(response.remoteReadSummary, "mountedRootCheck", subject);
    },
  });
}

// ---------------------------------------------------------------------------
// Credential vault
// ---------------------------------------------------------------------------

/** An uninitialized vault has no mode; a locked one is master-password protected. */
function checkVault(vault: CredentialVaultProjection): void {
  const coherent = vault.state === "uninitialized"
    ? vault.mode === null
    : vault.state === "locked"
      ? vault.mode === "masterPassword"
      : vault.state === "unlocked"
        ? vault.mode !== null
        : true;
  if (!coherent) refuse("Native credential vault projection", "is invalid");
}

export function decodeCredentialVault(value: unknown): CredentialVaultProjection {
  return validateWire(value, validateCredentialVaultProjection, "Native credential vault projection", {
    check: checkVault,
  });
}

export function decodeCredentialVaultOutcome(value: unknown): CredentialVaultOutcome {
  return validateWire(value, validateCredentialVaultOutcome, "Native credential vault outcome", {
    check: (outcome) => checkVault(outcome.vault),
  });
}

// ---------------------------------------------------------------------------
// Connections and Settings documents
// ---------------------------------------------------------------------------

/**
 * SFTP host-key facts the schema cannot tie to their Connection (WP10b
 * review): only an SFTP Connection carries them, and a trust record or an
 * observation names that Connection's own current endpoint.
 */
function checkSftpHostKeyFacts(registry: ConnectionRegistrySnapshot, subject: string): void {
  for (const connection of registry.connections) {
    const trust = connection.hostKeyTrust;
    const observation = connection.hostKeyObservation;
    const matched = connection.hostKeyMatchedAtUnixMs;
    if (connection.access.protocol !== "sftp") {
      if (trust !== undefined || observation !== undefined || matched !== undefined) {
        refuse(subject, "carries SFTP host-key facts on another protocol");
      }
      continue;
    }
    const { host, port } = connection.access.config;
    if (trust !== undefined && (trust.host !== host || trust.port !== port)) {
      refuse(subject, "carries a host-key trust record of another endpoint");
    }
    if (observation !== undefined && (observation.host !== host || observation.port !== port)) {
      refuse(subject, "carries a host-key observation of another endpoint");
    }
    if (matched !== undefined && trust === undefined) {
      refuse(subject, "carries a host-key match without a trusted key");
    }
  }
}

/**
 * FTPS certificate facts the schema cannot tie to their Connection (WP11b,
 * the WP10b review rule): only an FTPS Connection carries them, a trust
 * record or an observation names that Connection's own current endpoint, and
 * a match needs a trusted certificate. An observation of another trust epoch
 * is not refused here: the trust panel ignores it as stale.
 */
function checkFtpsCertificateFacts(registry: ConnectionRegistrySnapshot, subject: string): void {
  for (const connection of registry.connections) {
    const trust = connection.certificateTrust;
    const observation = connection.certificateObservation;
    const matched = connection.certificateMatchedAtUnixMs;
    if (connection.access.protocol !== "ftps") {
      if (trust !== undefined || observation !== undefined || matched !== undefined) {
        refuse(subject, "carries FTPS certificate facts on another protocol");
      }
      continue;
    }
    const { host, port } = connection.access.config;
    if (trust !== undefined && (trust.host !== host || trust.port !== port)) {
      refuse(subject, "carries a certificate trust record of another endpoint");
    }
    if (observation !== undefined && (observation.host !== host || observation.port !== port)) {
      refuse(subject, "carries a certificate observation of another endpoint");
    }
    if (matched !== undefined && trust === undefined) {
      refuse(subject, "carries a certificate match without a trusted certificate");
    }
  }
}

/** Both protocols' trust facts, held to their own Connection. */
function checkTrustFacts(registry: ConnectionRegistrySnapshot, subject: string): void {
  checkSftpHostKeyFacts(registry, subject);
  checkFtpsCertificateFacts(registry, subject);
}

export function decodeConnectionRegistryRuntime(value: unknown): ConnectionRegistryRuntimeProjection {
  return validateWire(value, validateConnectionRegistryRuntimeProjection, "Native Connection registry", {
    check: (runtime) => {
      if (runtime.status === "ready") checkTrustFacts(runtime.registry, "Native Connection registry");
    },
  });
}

export function decodePortableSettingsExportResult(value: unknown): PortableSettingsExportResponse {
  return validateWire(value, validatePortableSettingsExportResponse, "Native portable settings export result");
}

export function decodeRegistryReplacementResult(value: unknown): RegistryReplacementResponse {
  return validateWire(value, validateRegistryReplacementResponse, "Native settings replacement result", {
    check: (result) => checkTrustFacts(result.registry, "Native settings replacement result"),
  });
}

export function decodeConnectionMutationOutcome(value: unknown): ConnectionMutationOutcome {
  return validateWire(value, validateConnectionMutationOutcome, "Native Connection mutation outcome");
}

export function decodeSftpHostKeyConfirmationOutcome(
  value: unknown,
  expected: { connectionId: string },
): SftpHostKeyConfirmationOutcome {
  return validateWire(value, validateSftpHostKeyConfirmationOutcome, "Native SFTP host-key confirmation", {
    check: (outcome) => {
      if (outcome.kind === "confirmed"
        && (outcome.target.kind !== "connection" || outcome.target.connectionId !== expected.connectionId)) {
        refuse("Native SFTP host-key confirmation", "does not answer the request");
      }
    },
  });
}

export function decodeSftpMountedRootCheckResponse(
  value: unknown,
  expected: { mountId: string; connectionRevision: string; requestId: string },
): SftpMountedRootCheckResponse {
  return validateWire(value, validateSftpMountedRootCheckResponse, "Native SFTP Mounted Root Check", {
    check: (response) => {
      if (response.requestId !== expected.requestId
        || response.mountId !== expected.mountId
        || response.connectionRevision !== expected.connectionRevision) {
        refuse("Native SFTP Mounted Root Check", "does not answer the request");
      }
    },
  });
}

export function decodeFtpsCertificateConfirmationOutcome(
  value: unknown,
  expected: { connectionId: string },
): FtpsCertificateConfirmationOutcome {
  return validateWire(value, validateFtpsCertificateConfirmationOutcome, "Native FTPS certificate confirmation", {
    check: (outcome) => {
      if (outcome.kind === "confirmed"
        && (outcome.target.kind !== "connection" || outcome.target.connectionId !== expected.connectionId)) {
        refuse("Native FTPS certificate confirmation", "does not answer the request");
      }
    },
  });
}

export function decodeFtpsMountedRootCheckResponse(
  value: unknown,
  expected: { mountId: string; connectionRevision: string; requestId: string },
): FtpsMountedRootCheckResponse {
  return validateWire(value, validateFtpsMountedRootCheckResponse, "Native FTPS Mounted Root Check", {
    check: (response) => {
      if (response.requestId !== expected.requestId
        || response.mountId !== expected.mountId
        || response.connectionRevision !== expected.connectionRevision) {
        refuse("Native FTPS Mounted Root Check", "does not answer the request");
      }
      checkFtpsRootCheckOutcome(response.outcome);
    },
  });
}

/**
 * What the schema cannot state about an FTPS check result (WP11b review):
 * a server report omits nothing and carries no truncation notice, a known
 * truncation names at least one of them, the check's own first-batch limit
 * is never a server notice, and a directory is never "not a directory".
 */
function checkFtpsRootCheckOutcome(outcome: FtpsMountedRootCheckResponse["outcome"]): void {
  const subject = "Native FTPS Mounted Root Check";
  if (outcome.kind === "notDirectory" && outcome.entryKind === "directory") {
    refuse(subject, "names a directory as not a directory");
  }
  if (outcome.kind !== "directory") return;
  const omitted = outcome.omittedNames > 0;
  const incoherent = outcome.completeness === "serverReported"
    ? omitted || outcome.serverTruncated
    : outcome.completeness === "knownTruncated"
      ? !omitted && !outcome.serverTruncated
      : outcome.serverTruncated;
  if (incoherent) refuse(subject, "reports a completeness its omissions contradict");
}

export function decodeConnectionCheckResponse(
  value: unknown,
  expected: ConnectionCheckRequest,
): ConnectionCheckResponse {
  return validateWire(value, validateConnectionCheckResponse, "Native Connection Check", {
    check: (response) => {
      if (response.requestId !== expected.requestId) refuse("Native Connection Check", "returned an invalid response");
    },
  });
}

export function decodeHdfsConnectionCheckResponse(
  value: unknown,
  expected: ConnectionCheckRequest,
  config: HdfsConnectionSettingsV1,
): HdfsConnectionCheckResponse {
  const subject = "Native HDFS Connection Check";
  return validateWire(value, validateHdfsConnectionCheckResponse, subject, {
    check: (response) => {
      if (response.requestId !== expected.requestId
        || response.connectionId !== expected.connectionId
        || response.connectionRevision !== expected.connectionRevision) refuse(subject, "returned a mismatched response");
      const validTime = (time: number) => Number.isSafeInteger(time) && !Number.isNaN(new Date(time).getTime());
      if (!validTime(response.observedAtUnixMs) || !Number.isSafeInteger(response.elapsedMs)
        || (response.nextCheckAtUnixMs !== null && !validTime(response.nextCheckAtUnixMs))) {
        refuse(subject, "returned invalid times");
      }
      const outcome = response.outcome;
      if (outcome.kind === "authPaused" && response.nextCheckAtUnixMs === null) {
        refuse(subject, "omitted the paused Check's next allowed time");
      }
      if (outcome.kind === "succeeded") {
        const facts = outcome.facts;
        if (facts.realm !== config.realm || facts.clientPrincipal !== config.clientPrincipal
          || facts.namenodeServicePrincipal !== config.nameNode.servicePrincipal
          || facts.answeredKdcEndpointOrdinal > config.kdcEndpoints.length
          || new TextEncoder().encode(facts.realm).length > 255
          || new TextEncoder().encode(facts.clientPrincipal).length > 1024
          || new TextEncoder().encode(facts.namenodeServicePrincipal).length > 1024
          || !validTime(facts.ticketExpiresAtUnixMs)
          || facts.ticketExpiresAtUnixMs <= response.observedAtUnixMs
          || response.nextCheckAtUnixMs !== null) refuse(subject, "returned incoherent protection facts");
      }
    },
  });
}

/** Required caller identities; native owns the input schema and full admission. */
export function validateHdfsRootCheckRequest(request: HdfsMountedRootCheckRequest): void {
  if (!request.mountId || !request.connectionRevision || !request.requestId) {
    refuse("HDFS Mounted Root Check request", "is missing an identity");
  }
}

/** The reply describes only the committed Mount path the caller selected. */
export function decodeHdfsMountedRootCheckResponse(
  value: unknown,
  expected: HdfsMountedRootCheckRequest,
  absolutePath: string,
): HdfsMountedRootCheckResponse {
  const subject = "Native HDFS Mounted Root Check";
  return validateWire(value, validateHdfsMountedRootCheckResponse, subject, {
    check: (response) => {
      if (response.requestId !== expected.requestId || response.mountId !== expected.mountId
        || response.connectionRevision !== expected.connectionRevision || response.absolutePath !== absolutePath
        || new TextEncoder().encode(response.absolutePath).length > 4096) {
        refuse(subject, "does not answer the committed Mount request");
      }
      const validTime = (time: number) => Number.isSafeInteger(time) && time >= 0
        && !Number.isNaN(new Date(time).getTime());
      if (!validTime(response.observedAtUnixMs) || !Number.isSafeInteger(response.elapsedMs)
        || response.elapsedMs < 0
        || (response.nextCheckAtUnixMs !== null && (!validTime(response.nextCheckAtUnixMs)
          || response.nextCheckAtUnixMs < response.observedAtUnixMs))) {
        refuse(subject, "returned incoherent times");
      }
    },
  });
}

export function decodeConnectionRevocationResponse(
  value: unknown,
  expected: ConnectionRevocationRequest,
): ConnectionRevocationResponse {
  return validateWire(value, validateConnectionRevocationResponse, "Native Connection Revocation", {
    check: (response) => {
      if (response.requestId !== expected.requestId) {
        refuse("Native Connection Revocation", "returned an invalid response");
      }
    },
  });
}

/** A caller's own non-negative safe integer, refused before any native call. */
export function requiredNonNegativeInteger(value: unknown, field: string): number {
  if (!Number.isSafeInteger(value) || (value as number) < 0) {
    throw new Error(`Native response returned an invalid ${field}`);
  }
  return value as number;
}
