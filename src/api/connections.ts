import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  ConnectionMutationRequest,
  ConnectionMutationResponse,
  ConnectionRegistryRuntime,
  ConnectionRegistrySnapshot,
  HdfsCheckCancelRequest,
  HdfsConfigurationImport,
  HdfsConnectionCheckRequest,
  HdfsConnectionCheckResponse,
  HdfsKeytabSaveResponse,
  HdfsRootCheckRequest,
  HdfsRootCheckResponse,
  OpenHdfsMountedRootRequest,
  OpenS3MountedRootRequest,
  PortableSettingsTransferResponse,
  S3ConnectionAccess,
  S3CredentialSaveResponse,
  FtpsCertificateActionResponse,
  FtpsCertificateRequest,
  FtpsConnectionCheck,
  FtpsCredentialSaveResponse,
  FtpsModeV1,
  FtpsMountedRootRequest,
  FtpsPathCheck,
  FtpsTrustView,
  SftpConnectionCheck,
  SftpCredentialSaveResponse,
  SftpHostKeyActionResponse,
  SftpHostKeyRequest,
  SftpMountedRootRequest,
  SftpPathCheck,
  SftpTrustView,
  WorkspaceRootSummary,
} from "../generated/wire/types";
import {
  validateConnectionMutationResponse,
  validateConnectionRegistryChanged,
  validateConnectionRegistryRuntime,
  validateHdfsCheckCancelResponse,
  validateHdfsConfigurationImport,
  validateHdfsConnectionCheckResponse,
  validateHdfsKeytabSaveResponse,
  validateHdfsRootCheckResponse,
  validatePortableSettingsTransferResponse,
  validateS3CredentialSaveResponse,
  validateFtpsCertificateActionResponse,
  validateFtpsConnectionCheck,
  validateFtpsCredentialSaveResponse,
  validateFtpsPathCheck,
  validateFtpsTrustChanged,
  validateFtpsTrustView,
  validateSftpConnectionCheck,
  validateSftpCredentialSaveResponse,
  validateSftpHostKeyActionResponse,
  validateSftpPathCheck,
  validateSftpTrustChanged,
  validateSftpTrustView,
} from "../generated/wire/validators";
import { decodeWorkspaceRoot } from "./decode";
import { isTauri } from "./realm";
import { utf8ByteLength, validateWire, WireValidationError } from "./wire";

const CHANGED_EVENT = "prisena://connection-registry/changed";
const SFTP_TRUST_CHANGED_EVENT = "sftp-trust-changed";

export async function checkSftpConnection(connectionId: string, expectedDocumentRevision: number,
  expectedConnectionRevision: string): Promise<SftpConnectionCheck> {
  const raw = await invoke<unknown>("check_sftp_connection", { connectionId, expectedDocumentRevision });
  return validateWire(raw, validateSftpConnectionCheck, "SFTP Connection Check", {
    check(result) {
      if (result.connectionId !== connectionId || result.connectionRevision !== expectedConnectionRevision) {
        throw new WireValidationError("SFTP Connection Check", "does not echo its Connection");
      }
    },
  });
}

const FTPS_TRUST_CHANGED_EVENT = "ftps-trust-changed";

export async function checkFtpsConnection(connectionId: string, expectedDocumentRevision: number,
  expectedConnectionRevision: string): Promise<FtpsConnectionCheck> {
  const raw = await invoke<unknown>("check_ftps_connection", { connectionId, expectedDocumentRevision });
  return validateWire(raw, validateFtpsConnectionCheck, "FTPS Connection Check", {
    check(result) {
      if (result.connectionId !== connectionId || result.connectionRevision !== expectedConnectionRevision) {
        throw new WireValidationError("FTPS Connection Check", "does not echo its Connection");
      }
    },
  });
}

export async function readConnectionRegistry(): Promise<ConnectionRegistryRuntime> {
  const raw = isTauri()
    ? await invoke<unknown>("get_connection_registry")
    : (await import("./browserConnectionMock")).browserConnectionRegistry;
  return validateWire(raw, validateConnectionRegistryRuntime, "Connection registry", {
    check(value) { if (value.kind === "ready") checkSnapshot(value.registry); },
  });
}

export async function applyConnectionMutation(request: ConnectionMutationRequest): Promise<ConnectionMutationResponse> {
  const raw = await invoke<unknown>("apply_connection_mutation", { request });
  return validateWire(raw, validateConnectionMutationResponse, "Connection mutation result", {
    check(value) { checkMutationResult(value, request, "Connection mutation result"); },
  });
}

export async function pickHdfsConfiguration(): Promise<HdfsConfigurationImport> {
  const raw = await invoke<unknown>("pick_hdfs_configuration");
  return validateWire(raw, validateHdfsConfigurationImport, "Hadoop configuration import", {
    check(value) {
      if (value.kind !== "draft") return;
      const { authentication, nameNodes } = value.draft;
      const kerberos = authentication.kind === "kerberos";
      if ((kerberos && utf8ByteLength(authentication.realm) > 255)
        || nameNodes.some(({ endpoint, servicePrincipal }) => utf8ByteLength(endpoint.host) > 255
          || kerberos !== (servicePrincipal !== undefined)
          || (servicePrincipal !== undefined && utf8ByteLength(servicePrincipal) > 1024))) {
        throw new WireValidationError("Hadoop configuration import", "has inconsistent or out-of-bound connection fields");
      }
    },
  });
}

export async function saveHdfsKeytab(request: ConnectionMutationRequest): Promise<HdfsKeytabSaveResponse> {
  const { mutation } = request;
  if ((mutation.kind !== "createHdfsConnection" && mutation.kind !== "updateHdfsConnection")
    || mutation.config.authentication.kind !== "kerberos") {
    throw new Error("invalidConnectionSettings");
  }
  const expected = mutation.config.authentication;
  const raw = await invoke<unknown>("save_hdfs_keytab", { request });
  return validateWire(raw, validateHdfsKeytabSaveResponse, "HDFS keytab save", {
    check(value) {
      if (value.kind === "canceled") return;
      const current = checkMutationResult(value.response, request, "HDFS keytab save");
      const config = current?.access.protocol === "hdfs" ? current.access.config : undefined;
      const saved = config && "nameNodes" in config ? config : undefined;
      const auth = saved?.authentication;
      const expectedNodes = mutation.config.nameNodes;
      if (!value.response.changed || current?.credentialSource.kind !== "vaultStatic"
        || auth?.kind !== "kerberos" || auth.realm !== expected.realm || auth.clientPrincipal !== expected.clientPrincipal
        || saved?.nameNodes.length !== expectedNodes.length
        || saved.nameNodes.some((node, index) => {
          const expectedNode = expectedNodes[index];
          return node.endpoint.host !== expectedNode.endpoint.host
            || node.endpoint.port !== expectedNode.endpoint.port
            || node.servicePrincipal !== expectedNode.servicePrincipal;
        })
        || (mutation.kind === "updateHdfsConnection" && current.connectionRevision === mutation.expectedConnectionRevision)) {
        throw new WireValidationError("HDFS keytab save", "does not echo the committed keytab action");
      }
    },
  });
}

export async function saveS3Credential(request: ConnectionMutationRequest): Promise<S3CredentialSaveResponse> {
  const { mutation } = request;
  if ((mutation.kind !== "createS3Connection" && mutation.kind !== "updateS3Connection")
    || mutation.credential !== "vaultStatic") {
    throw new Error("invalidConnectionSettings");
  }
  const raw = await invoke<unknown>("save_s3_credential", { request });
  return validateWire(raw, validateS3CredentialSaveResponse, "S3 credential save", {
    check(value) {
      if (value.kind === "canceled") return;
      const current = checkMutationResult(value.response, request, "S3 credential save");
      if (!value.response.changed || current?.credentialSource.kind !== "vaultStatic"
        || current.access.protocol !== "s3" || current.displayName !== mutation.displayName
        || !sameS3Config(current.access.config, mutation.config)
        || (mutation.kind === "updateS3Connection" && current.connectionRevision === mutation.expectedConnectionRevision)) {
        throw new WireValidationError("S3 credential save", "does not echo the committed credential action");
      }
    },
  });
}

function sameS3Config(left: S3ConnectionAccess, right: S3ConnectionAccess): boolean {
  if (left.transport !== right.transport || left.addressing !== right.addressing) return false;
  const a = left.endpoint;
  const b = right.endpoint;
  if (a.kind === "awsRegional") return b.kind === "awsRegional" && a.region === b.region;
  return b.kind === "custom" && a.baseUrl === b.baseUrl
    && a.signingRegion === b.signingRegion && a.defaultBucketRegion === b.defaultBucketRegion;
}

export function connectConnectionRegistryChanges(onChanged: (documentRevision: number) => void): Promise<() => void> {
  if (!isTauri()) return Promise.resolve(() => {});
  return listen<unknown>(CHANGED_EVENT, ({ payload }) => {
    if (validateConnectionRegistryChanged(payload) && Number.isSafeInteger(payload.documentRevision)) {
      onChanged(payload.documentRevision);
    }
  });
}

export function recoverConnectionRegistry(expectedDocumentRevision: number): Promise<void> {
  return invoke("recover_connection_registry", { expectedDocumentRevision });
}

export async function transferConnectionSettings(transfer: "export" | "import", expectedDocumentRevision: number): Promise<PortableSettingsTransferResponse> {
  const raw = transfer === "export" ? await invoke<unknown>("export_connection_settings")
    : await invoke<unknown>("import_connection_settings", { expectedDocumentRevision });
  return validateWire(raw, validatePortableSettingsTransferResponse, "Portable settings transfer", {
    check(value) {
      if (value.kind === "canceled") return;
      if (!Number.isSafeInteger(value.documentRevision)
        || (transfer === "export" ? value.kind !== "exported" : value.kind !== "imported")) {
        throw new WireValidationError("Portable settings transfer", "does not echo the request");
      }
    },
  });
}

export async function openHdfsMountedRoot(mountId: string, expectedDocumentRevision: number): Promise<WorkspaceRootSummary> {
  const request = { mountId, expectedDocumentRevision } satisfies OpenHdfsMountedRootRequest;
  const root = decodeWorkspaceRoot(await invoke<unknown>("open_hdfs_mounted_root", { request }));
  if (root.remote?.mountId !== mountId) {
    throw new WireValidationError("Workspace Root", "does not echo the mounted path");
  }
  return root;
}

export async function openS3MountedRoot(mountId: string, expectedDocumentRevision: number): Promise<WorkspaceRootSummary> {
  const request = { mountId, expectedDocumentRevision } satisfies OpenS3MountedRootRequest;
  const root = decodeWorkspaceRoot(await invoke<unknown>("open_s3_mounted_root", { request }));
  if (root.kind !== "objectStore" || root.remote?.mountId !== mountId) {
    throw new WireValidationError("Workspace Root", "does not echo the S3 mounted path");
  }
  return root;
}

export async function openSftpMountedRoot(mountId: string, expectedDocumentRevision: number): Promise<WorkspaceRootSummary> {
  const request = { mountId, expectedDocumentRevision } satisfies SftpMountedRootRequest;
  const root = decodeWorkspaceRoot(await invoke<unknown>("open_sftp_mounted_root", { request }));
  if (root.kind !== "remoteDirectory" || root.remote?.mountId !== mountId
    || root.remote.transport !== "sshPinnedHostKey") {
    throw new WireValidationError("Workspace Root", "does not echo the SFTP mounted path");
  }
  return root;
}

export async function openFtpsMountedRoot(mountId: string, expectedDocumentRevision: number): Promise<WorkspaceRootSummary> {
  const request = { mountId, expectedDocumentRevision } satisfies FtpsMountedRootRequest;
  const root = decodeWorkspaceRoot(await invoke<unknown>("open_ftps_mounted_root", { request }));
  if (root.kind !== "remoteDirectory" || root.remote?.mountId !== mountId
    || root.remote.transport !== "ftpsPinnedCertificate") {
    throw new WireValidationError("Workspace Root", "does not echo the FTPS mounted path");
  }
  return root;
}

export async function checkSftpRoot(
  request: SftpMountedRootRequest, connectionRevision: string, path: string,
): Promise<SftpPathCheck> {
  const raw = await invoke<unknown>("check_sftp_mounted_root", { request });
  return validateWire(raw, validateSftpPathCheck, "SFTP Path Check", {
    check(value) {
      if (value.mountId !== request.mountId || value.connectionRevision !== connectionRevision || value.path !== path) {
        throw new WireValidationError("SFTP Path Check", "does not echo the mounted path");
      }
    },
  });
}

export async function saveSftpCredential(request: ConnectionMutationRequest): Promise<SftpCredentialSaveResponse> {
  const { mutation } = request;
  if (mutation.kind !== "createSftpConnection" && mutation.kind !== "updateSftpConnection") {
    throw new Error("invalidConnectionSettings");
  }
  const raw = await invoke<unknown>("save_sftp_credential", { request });
  return validateWire(raw, validateSftpCredentialSaveResponse, "SFTP credential save", {
    check(value) {
      if (value.kind === "canceled") return;
      const current = checkMutationResult(value.response, request, "SFTP credential save");
      const config = current?.access.protocol === "sftp" ? current.access.config : undefined;
      const expected = mutation.config;
      if (!value.response.changed || current?.credentialSource.kind !== "vaultStatic"
        || current.displayName !== mutation.displayName || !config || config.host !== expected.host
        || config.port !== expected.port || config.username !== expected.username
        || config.authentication !== expected.authentication
        || (mutation.kind === "updateSftpConnection" && current.connectionRevision === mutation.expectedConnectionRevision)) {
        throw new WireValidationError("SFTP credential save", "does not echo the committed credential action");
      }
    },
  });
}

export async function readSftpTrust(connectionId: string, host: string, port: number): Promise<SftpTrustView> {
  const raw = await invoke<unknown>("read_sftp_trust", { connectionId });
  return validateWire(raw, validateSftpTrustView, "SFTP host key", {
    check(value) {
      if ([value.trusted, value.pending].some((key) => key !== undefined && (key.host !== host || key.port !== port))) {
        throw new WireValidationError("SFTP host key", "does not match the Connection endpoint");
      }
    },
  });
}

export async function changeSftpTrust(action: "confirm" | "dismiss", request: SftpHostKeyRequest): Promise<SftpHostKeyActionResponse> {
  const raw = await invoke<unknown>(action === "confirm" ? "confirm_sftp_host_key" : "dismiss_sftp_host_key", { request });
  return validateWire(raw, validateSftpHostKeyActionResponse, "SFTP host key action", {
    check(value) {
      if (value.kind === "applied" && (value.connectionId !== request.connectionId
        || value.documentRevision !== request.expectedDocumentRevision + Number(action === "confirm"))) {
        throw new WireValidationError("SFTP host key action", "does not echo the Connection");
      }
    },
  });
}

export function connectSftpTrustChanges(onChange: () => void): Promise<() => void> {
  return listen<unknown>(SFTP_TRUST_CHANGED_EVENT, (event) => {
    if (validateSftpTrustChanged(event.payload)) onChange();
  });
}

export async function checkFtpsRoot(
  request: FtpsMountedRootRequest, connectionRevision: string, path: string,
): Promise<FtpsPathCheck> {
  const raw = await invoke<unknown>("check_ftps_mounted_root", { request });
  return validateWire(raw, validateFtpsPathCheck, "FTPS Path Check", {
    check(value) {
      if (value.mountId !== request.mountId || value.connectionRevision !== connectionRevision || value.path !== path) {
        throw new WireValidationError("FTPS Path Check", "does not echo the mounted path");
      }
      if ((value.status === "directory" || value.status === "knownTruncated" || value.status === "firstBatchOnly")
        && value.listing === undefined) {
        throw new WireValidationError("FTPS Path Check", "omits its listing evidence");
      }
    },
  });
}

export async function saveFtpsCredential(request: ConnectionMutationRequest): Promise<FtpsCredentialSaveResponse> {
  const { mutation } = request;
  if (mutation.kind !== "createFtpsConnection" && mutation.kind !== "updateFtpsConnection") {
    throw new Error("invalidConnectionSettings");
  }
  const raw = await invoke<unknown>("save_ftps_credential", { request });
  return validateWire(raw, validateFtpsCredentialSaveResponse, "FTPS credential save", {
    check(value) {
      if (value.kind === "canceled") return;
      const current = checkMutationResult(value.response, request, "FTPS credential save");
      const config = current?.access.protocol === "ftps" ? current.access.config : undefined;
      const expected = mutation.config;
      if (!value.response.changed || current?.credentialSource.kind !== "vaultStatic"
        || current.displayName !== mutation.displayName || !config || config.host !== expected.host
        || config.port !== expected.port || config.username !== expected.username
        || config.mode !== expected.mode
        || (mutation.kind === "updateFtpsConnection" && current.connectionRevision === mutation.expectedConnectionRevision)) {
        throw new WireValidationError("FTPS credential save", "does not echo the committed credential action");
      }
    },
  });
}

export async function readFtpsTrust(connectionId: string, host: string, port: number, mode: FtpsModeV1): Promise<FtpsTrustView> {
  const raw = await invoke<unknown>("read_ftps_trust", { connectionId });
  return validateWire(raw, validateFtpsTrustView, "FTPS certificate", {
    check(value) {
      if ([value.trusted, value.pending].some((certificate) => certificate !== undefined
        && (certificate.host !== host || certificate.port !== port))
        || (value.pending && value.pending.mode !== mode)) {
        throw new WireValidationError("FTPS certificate", "does not match the Connection endpoint");
      }
    },
  });
}

export async function changeFtpsTrust(action: "confirm" | "dismiss", request: FtpsCertificateRequest): Promise<FtpsCertificateActionResponse> {
  const raw = await invoke<unknown>(action === "confirm" ? "confirm_ftps_certificate" : "dismiss_ftps_certificate", { request });
  return validateWire(raw, validateFtpsCertificateActionResponse, "FTPS certificate action", {
    check(value) {
      if (value.kind === "applied" && (value.connectionId !== request.connectionId
        || value.documentRevision !== request.expectedDocumentRevision + Number(action === "confirm"))) {
        throw new WireValidationError("FTPS certificate action", "does not echo the Connection");
      }
    },
  });
}

export function connectFtpsTrustChanges(onChange: () => void): Promise<() => void> {
  return listen<unknown>(FTPS_TRUST_CHANGED_EVENT, (event) => {
    if (validateFtpsTrustChanged(event.payload)) onChange();
  });
}

export async function checkHdfsConnection(request: HdfsConnectionCheckRequest): Promise<HdfsConnectionCheckResponse> {
  const raw = isTauri() ? await invoke<unknown>("check_hdfs_connection", { request })
    : (await import("./browserConnectionMock")).browserHdfsConnectionCheck(request);
  return validateWire(raw, validateHdfsConnectionCheckResponse, "HDFS Connection Check", {
    check(value) {
      if (value.connectionId !== request.connectionId || value.connectionRevision !== request.connectionRevision) {
        throw new WireValidationError("HDFS Connection Check", "does not echo the request");
      }
    },
  });
}

export async function checkHdfsRoot(request: HdfsRootCheckRequest): Promise<HdfsRootCheckResponse> {
  const raw = isTauri() ? await invoke<unknown>("check_hdfs_mounted_root", { request })
    : (await import("./browserConnectionMock")).browserHdfsRootCheck(request);
  return validateWire(raw, validateHdfsRootCheckResponse, "HDFS Path Check", {
    check(value) {
      if (value.mountId !== request.mountId || value.connectionId !== request.connectionId
        || value.connectionRevision !== request.connectionRevision || value.absolutePath !== request.absolutePath
        || value.documentRevision !== request.expectedDocumentRevision) {
        throw new WireValidationError("HDFS Path Check", "does not echo the request");
      }
    },
  });
}

export async function cancelHdfsCheck(checkId: string): Promise<boolean> {
  if (!isTauri()) return false;
  const request = { checkId } satisfies HdfsCheckCancelRequest;
  const raw = await invoke<unknown>("cancel_hdfs_check", { request });
  return validateWire(raw, validateHdfsCheckCancelResponse, "HDFS Check cancellation").canceled;
}

function checkSnapshot(registry: ConnectionRegistrySnapshot): void {
  const connections = new Map(registry.connections.map((connection) => [connection.connectionId, connection]));
  const mountIds = new Set(registry.mountedRoots.map((mount) => mount.mountId));
  if (!Number.isSafeInteger(registry.documentRevision)
    || connections.size !== registry.connections.length
    || mountIds.size !== registry.mountedRoots.length
    || registry.connections.some((connection) => utf8ByteLength(connection.displayName) > 256)
    || registry.mountedRoots.some((mount) => utf8ByteLength(mount.displayName) > 256
      || connections.get(mount.connectionId)?.access.protocol !== mount.root.protocol)) {
    throw new WireValidationError("Connection registry", "has inconsistent identities or out-of-bound values");
  }
}

function checkMutationResult(value: ConnectionMutationResponse, request: ConnectionMutationRequest, label: string) {
  checkSnapshot(value.registry);
  const { expectedDocumentRevision, mutation } = request;
  const current = value.registry.connections.find((connection) => connection.connectionId === value.connectionId);
  if (value.registry.documentRevision !== expectedDocumentRevision + Number(value.changed)
    || ("connectionId" in mutation && value.connectionId !== mutation.connectionId)
    || (mutation.kind === "deleteConnection" ? current !== undefined : current === undefined)) {
    throw new WireValidationError(label, "does not echo the request");
  }
  return current;
}
