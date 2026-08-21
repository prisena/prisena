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

export type ConnectionMutationFailureKey =
  | "connections.keychainSigningRequired"
  | "connections.keychainLocked"
  | "connections.keychainBindingConflict"
  | "connections.keychainMisconfigured"
  | "connections.keychainUnavailable"
  | "connections.keychainCredentialInvalid"
  | "connections.keychainSheetUnavailable"
  | "connections.keychainCompensationFailed"
  | "connections.connectionMutationFailed";

export function connectionMutationFailureKey(
  message: string,
): ConnectionMutationFailureKey | null {
  switch (message) {
    case "keychainSigningRequired": return "connections.keychainSigningRequired";
    case "keychainLocked": return "connections.keychainLocked";
    case "keychainBindingConflict": return "connections.keychainBindingConflict";
    case "keychainMisconfigured": return "connections.keychainMisconfigured";
    case "keychainUnavailable": return "connections.keychainUnavailable";
    case "keychainCredentialInvalid": return "connections.keychainCredentialInvalid";
    case "keychainSheetUnavailable": return "connections.keychainSheetUnavailable";
    case "keychainCompensationFailed": return "connections.keychainCompensationFailed";
    case "connectionMutationFailed": return "connections.connectionMutationFailed";
    default: return null;
  }
}
