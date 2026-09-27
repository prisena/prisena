import { describe, expect, test } from "bun:test";
import {
  connectConnectionRegistryChanges,
  CONNECTION_REGISTRY_CHANGED_EVENT,
  type ConnectionRegistryListen,
} from "../src/connectionRegistryEvents";

describe("Connection registry event adapter", () => {
  test("admits only a closed, safe document revision and disconnects exactly once", async () => {
    // Held in an object: a `let` written only inside `listen` still reads as
    // its initializer to control-flow analysis, which made every `emitter.send?.(…)`
    // below a call on `never`.
    const emitter: { send: ((payload: unknown) => void) | null } = { send: null };
    let disconnected = 0;
    const listen: ConnectionRegistryListen = async (event, handler) => {
      expect(event).toBe(CONNECTION_REGISTRY_CHANGED_EVENT);
      emitter.send = (payload) => handler({ event, id: 1, payload });
      return () => { disconnected += 1; };
    };
    const changes: number[] = [];
    const disconnect = await connectConnectionRegistryChanges(
      (change) => changes.push(change.documentRevision),
      listen,
    );

    emitter.send?.({ documentRevision: 7 });
    // The event is closed: a field Rust never sends refuses the whole payload.
    emitter.send?.({ documentRevision: 9, connectionId: "must-not-be-forwarded" });
    emitter.send?.({ documentRevision: -1 });
    emitter.send?.({ documentRevision: "8" });
    emitter.send?.(null);

    expect(changes).toEqual([7]);
    disconnect();
    expect(disconnected).toBe(1);
  });
});
