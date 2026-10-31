import {
  inspectorApi,
  type ConnectionMutation,
  type ConnectionMutationOutcome,
  type ConnectionRegistryRuntime,
} from "../../api";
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
  unsupportedConnectionProtocol: "connections.unsupportedProtocol",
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
} as const;

export type ConnectionMutationFailureKey = typeof mutationFailures[keyof typeof mutationFailures];

export function connectionMutationFailureKey(message: string): ConnectionMutationFailureKey | null {
  return Object.hasOwn(mutationFailures, message)
    ? mutationFailures[message as keyof typeof mutationFailures]
    : null;
}
