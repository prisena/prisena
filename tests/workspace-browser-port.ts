import type {
  BrowserAckRequest,
  BrowserAdvanceRequest,
  BrowserCommandReceipt,
  BrowserEvent,
  BrowserObserveRequest,
  BrowserReceiptOutcome,
  BrowserReleaseRequest,
  BrowserResetRequest,
} from "../src/generated/wire/types";
import type { StorageBrowserPort } from "../src/workbench/useStorageBrowser";

export type PortCall =
  | { readonly kind: "observe"; readonly request: BrowserObserveRequest }
  | { readonly kind: "advance"; readonly request: BrowserAdvanceRequest }
  | { readonly kind: "release"; readonly request: BrowserReleaseRequest }
  | { readonly kind: "acknowledge"; readonly request: BrowserAckRequest }
  | { readonly kind: "reset"; readonly request: BrowserResetRequest };

/** What a scripted reply does: answer a receipt, throw as a lost transport, or wait. */
export type Reply = (call: PortCall) => unknown | Promise<unknown>;

/**
 * A scripted native: it records every request, answers with sequenced
 * receipts like native's ledger would for a fresh request, and lets a test
 * push raw events as JSON text the way a Channel carries them.
 */
export function scriptedPort() {
  const calls: PortCall[] = [];
  const listeners = new Set<(payload: unknown) => void>();
  const scripted: { kind: PortCall["kind"]; reply: Reply }[] = [];
  let leases = 0;

  const sequenced = (requestSequence: number, outcome: BrowserReceiptOutcome): BrowserCommandReceipt => (
    { kind: "sequenced", requestSequence, outcome }
  );

  const accept = (call: PortCall): BrowserCommandReceipt => {
    const request = call.request;
    switch (call.kind) {
      case "observe":
        return sequenced(request.requestSequence, {
          kind: "observed",
          view: call.request.existing ?? { lease: `lease-${++leases}`, epoch: 1 },
        });
      case "advance":
        return sequenced(request.requestSequence, { kind: "advanced", view: call.request.view });
      case "release":
        return sequenced(request.requestSequence, { kind: "released" });
      case "acknowledge":
        return sequenced(request.requestSequence, {
          kind: "acknowledged", view: call.request.view, sequence: call.request.sequence,
        });
      case "reset":
        return sequenced(request.requestSequence, {
          kind: "resetAccepted", view: { lease: call.request.view.lease, epoch: call.request.view.epoch + 1 },
        });
    }
  };

  const respond = async (call: PortCall) => {
    calls.push(call);
    const index = scripted.findIndex((item) => item.kind === call.kind);
    if (index >= 0) {
      const [{ reply }] = scripted.splice(index, 1);
      return reply(call);
    }
    return accept(call);
  };

  const port: StorageBrowserPort = {
    observe: (request) => respond({ kind: "observe", request }),
    advance: (request) => respond({ kind: "advance", request }),
    release: (request) => respond({ kind: "release", request }),
    acknowledge: (request) => respond({ kind: "acknowledge", request }),
    reset: (request) => respond({ kind: "reset", request }),
    subscribe: (listener) => {
      listeners.add(listener);
      return () => { listeners.delete(listener); };
    },
  };

  return {
    port,
    calls,
    /** The receipt a fresh request would get. */
    accept,
    sequenced,
    /** The next call of `kind` gets this reply instead of acceptance. */
    script(kind: PortCall["kind"], reply: Reply) {
      scripted.push({ kind, reply });
    },
    emit(...events: BrowserEvent[]) {
      for (const item of events) for (const listener of [...listeners]) listener(JSON.stringify(item));
    },
    listeners: () => listeners.size,
    of<K extends PortCall["kind"]>(kind: K) {
      return calls.filter((call): call is Extract<PortCall, { kind: K }> => call.kind === kind);
    },
  };
}

/** Let every queued command, receipt and notification run. */
export function settle() {
  return new Promise<void>((resolve) => { setTimeout(resolve, 0); });
}

/**
 * A transport that can stall: while closed, every call waits (unanswered,
 * like a stuck bridge); opening it lets the waiting calls through in order.
 * Events still flow, as a Channel's would.
 */
export function gatedPort(inner: StorageBrowserPort) {
  let open = true;
  const waiting: (() => void)[] = [];
  const gate = (call: () => Promise<unknown>) => (open
    ? call()
    : new Promise<unknown>((resolve, reject) => { waiting.push(() => { call().then(resolve, reject); }); }));
  const port: StorageBrowserPort = {
    observe: (request) => gate(() => inner.observe(request)),
    advance: (request) => gate(() => inner.advance(request)),
    release: (request) => gate(() => inner.release(request)),
    acknowledge: (request) => gate(() => inner.acknowledge(request)),
    reset: (request) => gate(() => inner.reset(request)),
    subscribe: (listener) => inner.subscribe(listener),
  };
  return {
    port,
    close() { open = false; },
    open() {
      open = true;
      for (const run of waiting.splice(0)) run();
    },
    waiting: () => waiting.length,
  };
}
