import type { MessageKey } from "../i18n";

const FAILURES: ReadonlyMap<string, MessageKey> = new Map([
  ["vaultUnavailable", "connections.vaultUnavailable"],
  ["vaultLocked", "connections.vaultLocked"],
  ["vaultUnlockFailed", "connections.vaultUnlockFailed"],
  ["vaultBusy", "connections.vaultBusy"],
  ["vaultPasswordMismatch", "connections.vaultPasswordMismatch"],
  ["vaultInvalidPassword", "connections.vaultInvalidPassword"],
  ["vaultSheetUnavailable", "connections.vaultSheetUnavailable"],
  ["vaultUnsupportedMode", "connections.vaultUnsupportedMode"],
  ["vaultAlreadyInitialized", "connections.vaultAlreadyInitialized"],
  ["vaultUninitialized", "connections.vaultUninitialized"],
  ["vaultCleanupRequired", "connections.vaultCleanupRequired"],
  ["vaultRecoveryRequired", "connections.vaultRecoveryRequired"],
  ["vaultInvalidData", "connections.vaultInvalidData"],
  ["vaultBindingConflict", "connections.vaultBindingConflict"],
]);

export function credentialVaultFailure(code: string): MessageKey | undefined {
  return FAILURES.get(code);
}
