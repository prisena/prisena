import { describe, expect, test } from "bun:test";
import {
  connectConnectionRegistryChanges,
  CONNECTION_REGISTRY_CHANGED_EVENT,
  type ConnectionRegistryListen,
} from "../src/connectionRegistryEvents";

describe("Connection registry event adapter", () => {
  test("admits only a safe document revision and disconnects exactly once", async () => {
    let emit: ((payload: unknown) => void) | null = null;
    let disconnected = 0;
    const listen: ConnectionRegistryListen = async (event, handler) => {
      expect(event).toBe(CONNECTION_REGISTRY_CHANGED_EVENT);
      emit = (payload) => handler({ event, id: 1, payload });
      return () => { disconnected += 1; };
    };
    const changes: number[] = [];
    const disconnect = await connectConnectionRegistryChanges(
      (change) => changes.push(change.documentRevision),
      listen,
    );

    emit?.({ documentRevision: 7, connectionId: "must-not-be-forwarded" });
    emit?.({ documentRevision: -1 });
    emit?.({ documentRevision: "8" });
    emit?.(null);

    expect(changes).toEqual([7]);
    disconnect();
    expect(disconnected).toBe(1);
  });
});
