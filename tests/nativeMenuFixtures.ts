import type { EventCallback, EventName, Options, UnlistenFn } from "@tauri-apps/api/event";

/**
 * A recording `listen` for the native menu adapters. `emitTo` delivers an
 * event the way a native `emit_to` does: to unscoped and `Any` listeners and
 * to the listener whose target names that exact Window. Each subscription's
 * unlisten records its event in `disconnected`.
 */
export function nativeMenuHarness<Payload = unknown>() {
  const subscriptions: {
    event: EventName;
    handler: EventCallback<Payload>;
    options?: Options;
  }[] = [];
  const disconnected: EventName[] = [];
  const listen = async (
    event: EventName,
    handler: EventCallback<Payload>,
    options?: Options,
  ): Promise<UnlistenFn> => {
    subscriptions.push({ event, handler, options });
    return () => disconnected.push(event);
  };
  const emitTo = (label: string, event: EventName, payload: Payload) => {
    for (const subscription of subscriptions) {
      const target = subscription.options?.target;
      const receives = target === undefined
        || target === label
        || (typeof target === "object" && (
          target.kind === "Any"
          || ("label" in target && target.label === label)
        ));
      if (subscription.event === event && receives) {
        subscription.handler({ event, id: 1, payload });
      }
    }
  };
  return { listen, emitTo, subscriptions, disconnected };
}
