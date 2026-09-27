import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { decodeCredentialVault } from "./api/decode";
import { validateWire } from "./api/wire";
import type { CredentialVaultProjection } from "./api/types";
import type { ConnectionRegistryListen } from "./connectionRegistryEvents";
import { validateCredentialVaultChanged } from "./generated/wire/validators";

export const CREDENTIAL_VAULT_CHANGED_EVENT = "prisena://credential-vault/changed";

export type CredentialVaultChanged = CredentialVaultProjection & {
  /** Automatic unlock must not erase the Check that requested that unlock. */
  invalidateChecks: boolean;
};

/** Each Window rereads the authority; only explicit management invalidates Checks. */
export async function connectCredentialVaultChanges(
  onChanged: (change: CredentialVaultChanged) => void,
  listenForEvent: ConnectionRegistryListen = listen,
): Promise<UnlistenFn> {
  return listenForEvent(CREDENTIAL_VAULT_CHANGED_EVENT, (event) => {
    let change: CredentialVaultChanged;
    try {
      const { invalidateChecks, ...projection } = validateWire(
        event.payload,
        validateCredentialVaultChanged,
        "Credential vault change",
      );
      change = { ...decodeCredentialVault(projection), invalidateChecks };
    } catch {
      return;
    }
    onChanged(change);
  });
}
