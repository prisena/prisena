import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { CredentialVaultAction, CredentialVaultProjection } from "../generated/wire/types";
import { validateCredentialVaultOutcome, validateCredentialVaultProjection } from "../generated/wire/validators";
import { isTauri } from "./realm";
import { validateWire, WireValidationError } from "./wire";

const CHANGED_EVENT = "prisena://credential-vault/changed";

function checkProtection({ state, mode }: CredentialVaultProjection): void {
  if ((state === "uninitialized" && mode != null)
    || (state === "locked" && mode !== "masterPassword")
    || (state === "unlocked" && mode == null)) {
    throw new WireValidationError("Credential vault", "has inconsistent protection state");
  }
}

export function decodeCredentialVault(raw: unknown): CredentialVaultProjection {
  return validateWire(raw, validateCredentialVaultProjection, "Credential vault", { check: checkProtection });
}

export async function readCredentialVault(): Promise<CredentialVaultProjection> {
  if (!isTauri()) return { state: "uninitialized", mode: null, cleanupRequired: false, keytabCleanupPending: false };
  return decodeCredentialVault(await invoke<unknown>("get_credential_vault"));
}

export async function manageCredentialVault(action: CredentialVaultAction) {
  if (!isTauri()) throw new Error("vaultSheetUnavailable");
  const raw = await invoke<unknown>("manage_credential_vault", { action });
  return validateWire(raw, validateCredentialVaultOutcome, "Credential vault action", {
    check: ({ vault }) => checkProtection(vault),
  });
}

export function connectCredentialVaultChanges(onChanged: () => void): Promise<() => void> {
  if (!isTauri()) return Promise.resolve(() => {});
  return listen<unknown>(CHANGED_EVENT, ({ payload }) => {
    try {
      decodeCredentialVault(payload);
    } catch {
      return;
    }
    onChanged();
  });
}
