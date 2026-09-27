import {
  listen,
  type EventCallback,
  type EventName,
  type UnlistenFn,
} from "@tauri-apps/api/event";

import { validateConnectionRegistryChanged } from "./generated/wire/validators";

export const CONNECTION_REGISTRY_CHANGED_EVENT =
  "prisena://connection-registry/changed";

export type { ConnectionRegistryChanged } from "./generated/wire/types";
import type { ConnectionRegistryChanged } from "./generated/wire/types";

export type ConnectionRegistryListen = (
  event: EventName,
  handler: EventCallback<unknown>,
) => Promise<UnlistenFn>;

/**
 * Subscribes to the native application-wide registry invalidation signal.
 * The event intentionally carries only a non-secret revision; every Window
 * rereads its own safe registry and Root projections from their authorities.
 */
export async function connectConnectionRegistryChanges(
  onChanged: (change: ConnectionRegistryChanged) => void,
  listenForEvent: ConnectionRegistryListen = listen,
): Promise<UnlistenFn> {
  return listenForEvent(CONNECTION_REGISTRY_CHANGED_EVENT, (event) => {
    if (!validateConnectionRegistryChanged(event.payload)) return;
    onChanged({ documentRevision: event.payload.documentRevision });
  });
}
