import { useCallback, useEffect, useRef, useState } from "react";
import { inspectorApi, isTauri, type CredentialVaultAction, type CredentialVaultProjection } from "../../api";
import { connectCredentialVaultChanges } from "../../credentialVaultEvents";
import { useI18n } from "../../i18n";
import { errorMessage } from "../../shared/errors";
import { connectionMutationFailureKey } from "./connectionMutations";

/** Owns no secrets: native dialogs collect all passwords and confirmations. */
export function useCredentialVault() {
  const { t } = useI18n();
  const [vault, setVault] = useState<CredentialVaultProjection | null>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const mounted = useRef(false);
  const operation = useRef(false);
  const sequence = useRef(0);
  const failureMessage = useCallback((error: unknown) => {
    const key = connectionMutationFailureKey(errorMessage(error));
    return t(key ?? "connections.vaultOperationFailed");
  }, [t]);

  const refresh = useCallback(async (preserveFailure = false) => {
    const request = ++sequence.current;
    try {
      const updated = await inspectorApi.getCredentialVault();
      if (mounted.current && request === sequence.current) setVault(updated);
    } catch (error) {
      if (mounted.current && request === sequence.current) {
        setVault({ state: "unavailable", mode: null, cleanupRequired: false });
        if (!preserveFailure) setFailure(failureMessage(error));
      }
    }
  }, [failureMessage]);

  useEffect(() => {
    mounted.current = true;
    let disposed = false;
    let disconnect: (() => void) | null = null;
    // Register before reading so another Window's change cannot fall into a gap.
    if (isTauri()) {
      void connectCredentialVaultChanges(() => { void refresh(); }).then((registered) => {
        if (disposed) registered();
        else { disconnect = registered; void refresh(); }
      }).catch((error) => {
        if (!disposed) { setFailure(failureMessage(error)); void refresh(); }
      });
    } else void refresh();
    return () => {
      disposed = true;
      mounted.current = false;
      sequence.current += 1;
      disconnect?.();
    };
  }, [refresh, failureMessage]);

  const manage = useCallback(async (action: CredentialVaultAction) => {
    if (operation.current) return;
    operation.current = true;
    sequence.current += 1;
    setBusy(true);
    setFailure(null);
    setNotice(null);
    try {
      const result = await inspectorApi.manageCredentialVault(action);
      if (!mounted.current) return;
      sequence.current += 1;
      setVault(result.vault);
      setNotice(t(result.canceled ? "connections.vaultCanceled" : "connections.vaultUpdated"));
    } catch (error) {
      if (!mounted.current) return;
      setFailure(failureMessage(error));
      // Keep the original failure while recovering authoritative mode/state.
      await refresh(true);
    } finally {
      operation.current = false;
      if (mounted.current) setBusy(false);
    }
  }, [failureMessage, refresh, t]);

  return { vault, busy, failure, notice, manage, refresh };
}
