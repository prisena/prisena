import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  ConnectionMutationRequest,
  ConnectionMutationResponse,
  ConnectionRegistryRuntime,
  ConnectionRegistrySnapshot,
  PortableSettingsTransferResponse,
} from "../generated/wire/types";
import {
  validateConnectionMutationResponse,
  validateConnectionRegistryChanged,
  validateConnectionRegistryRuntime,
  validatePortableSettingsTransferResponse,
} from "../generated/wire/validators";
import { isTauri } from "./realm";
import { utf8ByteLength, validateWire, WireValidationError } from "./wire";

const CHANGED_EVENT = "prisena://connection-registry/changed";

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
    check(value) {
      checkSnapshot(value.registry);
      const { expectedDocumentRevision, mutation } = request;
      const current = value.registry.connections.find((connection) => connection.connectionId === value.connectionId);
      if (value.registry.documentRevision !== expectedDocumentRevision + Number(value.changed)
        || ("connectionId" in mutation && value.connectionId !== mutation.connectionId)
        || (mutation.kind === "deleteConnection" ? current !== undefined : current === undefined)) {
        throw new WireValidationError("Connection mutation result", "does not echo the request");
      }
    },
  });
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
