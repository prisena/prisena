import { useCallback, useEffect, useRef, useState } from "react";
import { connectCredentialVaultChanges, manageCredentialVault, readCredentialVault } from "../../api/credentialVault";
import type { CredentialVaultAction, CredentialVaultProjection } from "../../generated/wire/types";
import { useI18n, type MessageKey } from "../../i18n";
import { errorMessage } from "../../shared/errors";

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

/** The WebView sends intents and rereads the process owner's safe projection. */
export function useCredentialVault() {
  const { t } = useI18n();
  const [vault, setVault] = useState<CredentialVaultProjection | null>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const mounted = useRef(false);
  const managing = useRef(false);
  const sequence = useRef(0);

  const refresh = useCallback(async () => {
    const request = ++sequence.current;
    try {
      const updated = await readCredentialVault();
      if (mounted.current && request === sequence.current) setVault(updated);
    } catch {
      if (mounted.current && request === sequence.current) {
        setVault({ state: "unavailable", mode: null, cleanupRequired: false, keytabCleanupPending: false });
      }
    }
  }, []);

  useEffect(() => {
    mounted.current = true;
    let disposed = false;
    let disconnect: (() => void) | undefined;
    void connectCredentialVaultChanges(() => {
      if (!disposed) void refresh();
    }).then((registered) => {
      if (disposed) registered();
      else {
        // Register before reading so another Window's change cannot fall into a gap.
        disconnect = registered;
        void refresh();
      }
    }).catch(() => {
      if (!disposed) void refresh();
    });
    return () => {
      disposed = true;
      mounted.current = false;
      sequence.current += 1;
      disconnect?.();
    };
  }, [refresh]);

  const manage = async (action: CredentialVaultAction) => {
    if (managing.current) return;
    managing.current = true;
    const request = ++sequence.current;
    setBusy(true);
    setFailure(null);
    setNotice(null);
    try {
      const result = await manageCredentialVault(action);
      if (!mounted.current) return;
      // A change observed during the command starts a newer authoritative read.
      if (sequence.current === request) setVault(result.vault);
      setNotice(t(result.canceled ? "connections.vaultCanceled" : "connections.vaultUpdated"));
    } catch (error) {
      if (!mounted.current) return;
      setFailure(t(credentialVaultFailure(errorMessage(error)) ?? "connections.vaultOperationFailed"));
      await refresh();
    } finally {
      managing.current = false;
      if (mounted.current) setBusy(false);
    }
  };

  return { vault, busy, failure, notice, manage, refresh };
}
