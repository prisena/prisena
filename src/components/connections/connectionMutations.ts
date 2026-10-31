import {
  inspectorApi,
  type ConnectionMutation,
  type ConnectionMutationOutcome,
  type ConnectionRegistryRuntime,
} from "../../api";
import type { MessageKey } from "../../i18n";
import { errorMessage } from "../../shared/errors";

/**
 * Applying a connection mutation, and reading back what it left behind.
 *
 * Split from the sidebar because it is the one piece of this feature with no
 * React in it at all: given a mutation it returns an outcome, and it is tested
 * that way. The `api` parameter exists for those tests.
 */
type ConnectionMutationApi = Pick<
  typeof inspectorApi,
  "applyConnectionMutation" | "getConnectionRegistry"
>;

export type ConnectionMutationRefreshResult =
  | {
      kind: "completed";
      outcome: ConnectionMutationOutcome;
      runtime: ConnectionRegistryRuntime | null;
    }
  | {
      kind: "failed";
      message: string;
      runtime: ConnectionRegistryRuntime | null;
    };

export async function applyConnectionMutationAndRefresh(
  mutation: ConnectionMutation,
  api: ConnectionMutationApi = inspectorApi,
): Promise<ConnectionMutationRefreshResult> {
  try {
    const outcome = await api.applyConnectionMutation(mutation);
    const runtime = outcome.kind === "applied"
      ? await api.getConnectionRegistry()
      : null;
    return { kind: "completed", outcome, runtime };
  } catch (error) {
    let runtime: ConnectionRegistryRuntime | null = null;
    try {
      runtime = await api.getConnectionRegistry();
    } catch {
      // The original mutation failure remains authoritative and visible.
    }
    return { kind: "failed", message: errorMessage(error), runtime };
  }
}

const mutationFailures = {
  vaultLocked: "connections.vaultLocked",
  vaultUnavailable: "connections.vaultUnavailable",
  vaultUnlockFailed: "connections.vaultUnlockFailed",
  vaultPasswordMismatch: "connections.vaultPasswordMismatch",
  vaultInvalidPassword: "connections.vaultInvalidPassword",
  vaultBindingConflict: "connections.vaultBindingConflict",
  vaultCredentialInvalid: "connections.vaultCredentialInvalid",
  hdfsKeytabUnreadable: "connections.hdfsKeytabUnreadable",
  hdfsKeytabUnsupportedFile: "connections.hdfsKeytabUnsupportedFile",
  hdfsKeytabChanged: "connections.hdfsKeytabChanged",
  hdfsKeytabInvalid: "connections.hdfsKeytabInvalid",
  sftpKeyUnreadable: "connections.sftp.error.keyUnreadable",
  sftpKeyUnsupportedFile: "connections.sftp.error.keyUnsupportedFile",
  sftpKeyChanged: "connections.sftp.error.keyChanged",
  sftpKeyUnsupported: "connections.sftp.error.keyUnsupported",
  sftpPassphraseRequired: "connections.sftp.error.passphraseRequired",
  sftpPassphraseIncorrect: "connections.sftp.error.passphraseIncorrect",
  sftpHostKeyObservationStale: "connections.sftp.error.observationStale",
  sftpHostKeyNotConfirmable: "connections.sftp.error.notConfirmable",
  sftpHostKeySheetUnavailable: "connections.sftp.error.sheetUnavailable",
  sftpMountedRootCheckUnavailable: "connections.sftp.error.checkUnavailable",
  ftpsPasswordUnrepresentable: "connections.ftp.error.passwordUnrepresentable",
  ftpsCertificateObservationStale: "connections.ftp.error.observationStale",
  ftpsCertificateSheetUnavailable: "connections.ftp.error.sheetUnavailable",
  ftpsMountedRootCheckUnavailable: "connections.ftp.error.checkUnavailable",
  unsupportedConnectionProtocol: "connections.unsupportedProtocol",
  vaultCanceled: "connections.vaultCanceled",
  staleConnectionRevision: "connections.staleConnectionRevision",
  unknownMountedRoot: "connections.unknownMountedRoot",
  unknownConnection: "connections.unknownConnection",
  invalidRequest: "connections.invalidRequest",
  vaultSheetUnavailable: "connections.vaultSheetUnavailable",
  vaultCompensationFailed: "connections.vaultCompensationFailed",
  vaultBusy: "connections.vaultBusy",
  vaultUnsupportedMode: "connections.vaultUnsupportedMode",
  vaultAlreadyInitialized: "connections.vaultAlreadyInitialized",
  vaultUninitialized: "connections.vaultUninitialized",
  vaultCleanupRequired: "connections.vaultCleanupRequired",
  vaultRecoveryRequired: "connections.vaultRecoveryRequired",
  vaultInvalidData: "connections.vaultInvalidData",
  connectionMutationFailed: "connections.connectionMutationFailed",
  // Settings document, portable file and registry codes these paths can
  // return (WP11b review F10, `safe_registry_mutation_error` and friends).
  staleSettingsDocumentRevision: "connections.staleSettingsDocument",
  portableSettingsInvalid: "connections.portableSettingsInvalid",
  portableSettingsTooLarge: "connections.portableSettingsTooLarge",
  portableSettingsNotRegularFile: "connections.portableSettingsNotRegularFile",
  portableSettingsPathInvalid: "connections.portableSettingsPathInvalid",
  portableSettingsPickerFailed: "connections.portableSettingsPickerFailed",
  portableSettingsReadFailed: "connections.portableSettingsReadFailed",
  portableSettingsWriteFailed: "connections.portableSettingsWriteFailed",
  settingsIdentityGenerationFailed: "connections.settingsIdentityFailed",
  "Connection registry is unavailable": "connections.registryUnavailable",
  connectionCheckFailed: "connections.connectionCheckFailed",
  connectionRevocationFailed: "connections.connectionRevocationFailed",
  credentialCleanupFailed: "connections.credentialCleanupFailed",
  localSettingsUnavailable: "connections.localSettingsUnavailable",
  settingsRecoveryFailed: "connections.settingsRecoveryFailed",
  settingsRecoveryNotRequired: "connections.settingsRecoveryNotRequired",
  settingsRecoveryPrimaryChanged: "connections.settingsRecoveryPrimaryChanged",
  settingsRecoveryCommitIndeterminate: "connections.settingsRecoveryCommitIndeterminate",
  "invalid request ID": "connections.invalidRequest",
} as const;

export type ConnectionMutationFailureKey = typeof mutationFailures[keyof typeof mutationFailures];

/** The protocol a failure is about, when the caller knows it. */
export type ConnectionFailureSubject = "s3" | "hdfs" | "sftp" | "ftps";

/** `unsupportedConnectionProtocol` names what is true for the Connection it refused. */
const UNSUPPORTED_PROTOCOL_KEYS = {
  sftp: "connections.unsupportedProtocolSftp",
  ftps: "connections.unsupportedProtocolFtps",
  hdfs: "connections.unsupportedProtocolHdfs",
  s3: "connections.unsupportedProtocol",
} as const satisfies Record<ConnectionFailureSubject, MessageKey>;

/** The copy of a known native code, or `null` for a code this table does not know. */
export function connectionMutationFailureKey(
  message: string,
  subject?: ConnectionFailureSubject,
): MessageKey | null {
  if (message === "unsupportedConnectionProtocol") {
    return subject ? UNSUPPORTED_PROTOCOL_KEYS[subject] : "connections.unsupportedProtocol";
  }
  return Object.hasOwn(mutationFailures, message)
    ? mutationFailures[message as keyof typeof mutationFailures]
    : null;
}

/**
 * A failed Connections action in words: the shared table, else one generic
 * sentence; no path shows a raw native code (WP11b review F10).
 */
export function connectionFailureMessageKey(message: string, subject?: ConnectionFailureSubject): MessageKey {
  return connectionMutationFailureKey(message, subject) ?? "connections.actionFailed";
}

/**
 * A failed SFTP Check Path in words (WP10b review): every code the command
 * returns has copy, and anything else reads as a generic failure rather than
 * a raw wire code.
 */
export function sftpCheckFailureKey(message: string): MessageKey {
  // The explicit check's own unlock sheet was canceled: nothing was checked.
  if (message === "vaultCanceled") return "connections.sftp.check.unlockCanceled";
  return connectionMutationFailureKey(message, "sftp") ?? "connections.sftp.error.checkUnavailable";
}

/**
 * A failed FTPS Check Path in words (WP11b, the WP10b review rule): every
 * code the command returns has copy, and anything else reads as a generic
 * failure rather than a raw wire code.
 */
export function ftpsCheckFailureKey(message: string): MessageKey {
  // The explicit check's own unlock sheet was canceled: nothing was checked.
  if (message === "vaultCanceled") return "connections.ftp.check.unlockCanceled";
  return connectionMutationFailureKey(message, "ftps") ?? "connections.ftp.error.checkUnavailable";
}

/**
 * A failed FTPS certificate confirmation or dismissal in words: the shared
 * table (a changed settings document trusted nothing), else a fallback that
 * points at the refreshed panel, because an unknown failure can follow a
 * committed trust record (for example when publishing the change fails).
 */
export function ftpsTrustFailureKey(message: string): MessageKey {
  return connectionMutationFailureKey(message, "ftps") ?? "connections.ftp.error.trustActionFailed";
}
