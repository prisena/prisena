import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { normalizeCredentialVault } from "./api/decode";
import type { CredentialVaultProjection } from "./api/types";
import type { ConnectionRegistryListen } from "./connectionRegistryEvents";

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
    if (!event.payload || typeof event.payload !== "object" || Array.isArray(event.payload)) return;
    const { invalidateChecks = true, ...projection } = event.payload as Record<string, unknown>;
    if (typeof invalidateChecks !== "boolean") return;
    let vault: CredentialVaultProjection;
    try {
      vault = normalizeCredentialVault(projection);
    } catch {
      return;
    }
    onChanged({ ...vault, invalidateChecks });
  });
}
