/**
 * The Storage Browser's one ordered command stream per document (ADR-0235
 * decision 7; complete design §9).
 *
 * Native accepts control requests strictly in request-sequence order and
 * keeps a finite replay window, so the WebView sends one command at a time
 * from a FIFO shared by every controller of a port. A lost reply is replayed
 * once with the identical sequence and payload; native's window answers it
 * without doing the work twice. `SequenceOutOfOrder` realigns once to the
 * sequence native names.
 *
 * The queue is bounded in two classes. Data commands (observe, update,
 * advance) share one bound; delivery control (acknowledge, reset, release)
 * has its own reserved room, so a backlog of data never stops a reset or a
 * release. A full class refuses the command — `enqueue` never settles anything
 * synchronously — after first dropping queued commands their owners no longer
 * need. A refused owner waits for `whenRoom`, which fires on a later turn once
 * a command of that class has left the queue: nothing re-enters the caller,
 * and nothing retries in a loop.
 */
import type {
  BrowserAckRequest,
  BrowserAdvanceRequest,
  BrowserObserveRequest,
  BrowserReleaseRequest,
  BrowserResetRequest,
  BrowserViewRef,
  BrowserCommandRefusal,
} from "../generated/wire/types";
import { decodeBrowserReceipt, type CommandKind, type CommandResult } from "./storageBrowserWire";

/**
 * The transport one document uses for its Storage Browser. Every method
 * resolves with the raw receipt (or rejects on a transport failure); events
 * arrive as raw payloads — text, UTF-8 bytes or an already parsed value — in
 * the order native sent them. One port serves one document generation: the
 * request sequence it carries starts at one with it.
 */
export interface StorageBrowserPort {
  observe(request: BrowserObserveRequest): Promise<unknown>;
  advance(request: BrowserAdvanceRequest): Promise<unknown>;
  release(request: BrowserReleaseRequest): Promise<unknown>;
  acknowledge(request: BrowserAckRequest): Promise<unknown>;
  reset(request: BrowserResetRequest): Promise<unknown>;
  /** Returns the unsubscribe. */
  subscribe(listener: (payload: unknown) => void): () => void;
  /**
   * Where a failing owner callback (a build, settle, wake-up or discard) is
   * reported; the stream itself carries on. Without it the error is
   * re-thrown on its own turn, as an uncaught error the developer sees.
   */
  reportError?(error: unknown): void;
  received?(view: BrowserViewRef): Promise<boolean | void>;
}

export type CommandRequest =
  | { readonly kind: "observe"; readonly request: BrowserObserveRequest }
  | { readonly kind: "advance"; readonly request: BrowserAdvanceRequest }
  | { readonly kind: "release"; readonly request: BrowserReleaseRequest }
  | { readonly kind: "acknowledge"; readonly request: BrowserAckRequest }
  | { readonly kind: "reset"; readonly request: BrowserResetRequest };

/** A request as it left: the sequence it carried and its exact payload. */
export interface SentCommand {
  readonly sequence: number;
  readonly request: CommandRequest;
}

export interface QueuedCommand {
  readonly kind: CommandKind;
  /** Delivery control (acknowledge, reset, release) queues in its own reserved room. */
  readonly control: boolean;
  /**
   * An earlier request re-sent unchanged under its original sequence, so a
   * receipt lost twice can still be recovered from native's replay window.
   */
  readonly replay?: SentCommand;
  /**
   * Builds the request when it is its turn to be sent, from the state at that
   * moment, so a queued update carries the latest pins. `null` means it is no
   * longer needed, and no sequence is spent on it.
   */
  build(requestSequence: number): CommandRequest | null;
  /** `sent` is null only when the stream was exhausted before it could leave. */
  settle(result: CommandResult, sent: SentCommand | null): void;
  confirmationFailed?(view: BrowserViewRef, failure: { kind: "transport" } | { kind: "refused"; refusal: BrowserCommandRefusal }): void;
  /** Its owner no longer needs it: the channel may drop it unsent to make room. */
  stale(): boolean;
  /** It was dropped unsent. Undo what marks it queued; never enqueue from here. */
  discard(): void;
}

export type EnqueueResult = "queued" | "full" | "exhausted";

export interface CommandChannel {
  /** Queue a command, or refuse it without settling it. */
  enqueue(command: QueuedCommand): EnqueueResult;
  /** Call `listener` once, on a later turn, after a command of this class left the queue. */
  whenRoom(control: boolean, listener: () => void): void;
  /** The sequence the next new command will carry (tests and diagnostics). */
  nextSequence(): number;
  /** Commands waiting behind the one in flight (tests and diagnostics). */
  queued(): number;
}

/** Data commands waiting behind the one in flight, across every controller of a port. */
export const MAX_QUEUED_COMMANDS = 256;
/** Delivery-control commands: at most an ACK, a reset and a release per observed lease. */
export const MAX_QUEUED_CONTROL_COMMANDS = 192;

const channels = new WeakMap<StorageBrowserPort, CommandChannel>();

/** The one ordered command stream of a port, shared by every controller over it. */
export function commandChannel(port: StorageBrowserPort): CommandChannel {
  let channel = channels.get(port);
  if (!channel) {
    channel = createCommandChannel(port);
    channels.set(port, channel);
  }
  return channel;
}

function createCommandChannel(port: StorageBrowserPort): CommandChannel {
  let next = 1;
  let exhausted = false;
  let sending = false;
  const queue: QueuedCommand[] = [];
  const counts = { data: 0, control: 0 };
  const waiters = { data: new Set<() => void>(), control: new Set<() => void>() };
  const wakeScheduled = { data: false, control: false };

  const classOf = (control: boolean) => (control ? "control" : "data") as "data" | "control";
  const room = (control: boolean) => (
    control ? counts.control < MAX_QUEUED_CONTROL_COMMANDS : counts.data < MAX_QUEUED_COMMANDS
  );

  const take = (index: number) => {
    const [command] = queue.splice(index, 1);
    counts[classOf(command.control)] -= 1;
    return command;
  };

  const report = (error: unknown) => {
    if (port.reportError) {
      try {
        port.reportError(error);
        return;
      } catch {
        // The port's own reporter failed: fall back to the default below.
      }
    }
    queueMicrotask(() => { throw error; });
  };

  /**
   * Run an owner's callback. Its failure is reported and never stops the
   * stream, a wake-up or a prune that every other owner of the port relies on.
   */
  const guarded = <T>(callback: () => T, fallback: T): T => {
    try {
      return callback();
    } catch (error) {
      report(error);
      return fallback;
    }
  };

  /** Room appeared in one class: its waiters run on a later turn, never inside a caller. */
  const wake = (control: boolean) => {
    const kind = classOf(control);
    if (waiters[kind].size === 0 || wakeScheduled[kind]) return;
    wakeScheduled[kind] = true;
    queueMicrotask(() => {
      wakeScheduled[kind] = false;
      const ready = [...waiters[kind]];
      waiters[kind].clear();
      // One waiter's failure must not leave the others blocked for good.
      for (const waiter of ready) guarded(waiter, undefined);
    });
  };

  /** Drop queued commands of a class whose owners no longer need them. */
  const prune = (control: boolean) => {
    const dropped: QueuedCommand[] = [];
    for (let index = queue.length - 1; index >= 0; index -= 1) {
      const command = queue[index];
      if (command.control === control && guarded(() => command.stale(), false)) dropped.push(take(index));
    }
    for (const command of dropped) guarded(() => command.discard(), undefined);
  };

  const transmit = async (command: CommandRequest, sequence: number): Promise<CommandResult> => {
    try {
      let raw: unknown;
      switch (command.kind) {
        case "observe": raw = await port.observe(command.request); break;
        case "advance": raw = await port.advance(command.request); break;
        case "release": raw = await port.release(command.request); break;
        case "acknowledge": raw = await port.acknowledge(command.request); break;
        case "reset": raw = await port.reset(command.request); break;
      }
      return decodeBrowserReceipt(raw, sequence, command.kind);
    } catch (error) {
      return { kind: "failed", error };
    }
  };

  const settle = (command: QueuedCommand, result: CommandResult, sent: SentCommand | null) => {
    guarded(() => command.settle(result, sent), undefined);
    if (result.kind === "receipt" && result.outcome.kind === "observed") {
      // The controller has installed the lease before native can prepare a
      // source or send its first event. Confirmation is idempotent.
      const view = result.outcome.view;
      void port.received?.(view).then((confirmed) => {
        if (confirmed === false) guarded(() => command.confirmationFailed?.(view, { kind: "refused", refusal: { kind: "expiredLease" } }), undefined);
      }, (error: unknown) => {
        if (command.confirmationFailed) guarded(() => command.confirmationFailed?.(view, { kind: "transport" }), undefined);
        else report(error);
      });
    }
  };

  const sendOne = async (command: QueuedCommand) => {
    if (exhausted || (!command.replay && next > Number.MAX_SAFE_INTEGER)) {
      exhausted = true;
      settle(command, { kind: "exhausted" }, null);
      return;
    }
    let sent: SentCommand;
    if (command.replay) sent = command.replay;
    else {
      let request: CommandRequest | null;
      try {
        request = command.build(next);
      } catch (error) {
        // A build that throws sends nothing and spends no sequence; its owner
        // undoes what marked it queued, as for a command dropped unsent.
        report(error);
        guarded(() => command.discard(), undefined);
        return;
      }
      if (request === null) return;
      sent = { sequence: next, request };
      next += 1;
    }
    let result = await transmit(sent.request, sent.sequence);
    // A lost reply leaves the outcome unknown; the identical sequence and
    // payload ask native's replay window rather than doing the work twice.
    if (result.kind === "failed") result = await transmit(sent.request, sent.sequence);
    if (result.kind === "receipt" && result.outcome.kind === "refused"
      && result.outcome.refusal.kind === "sequenceOutOfOrder") {
      // Native names the sequence it expects (nothing was accepted under
      // ours): realign once and send the same request under that sequence.
      const expected = result.outcome.refusal.expectedSequence;
      if (Number.isSafeInteger(expected) && expected >= 1) {
        next = expected + 1;
        sent = { sequence: expected, request: resequenced(sent.request, expected) };
        result = await transmit(sent.request, sent.sequence);
      }
    }
    if (result.kind === "exhausted") exhausted = true;
    settle(command, result, sent);
  };

  const pump = async () => {
    if (sending) return;
    sending = true;
    try {
      while (queue.length > 0) {
        const command = take(0);
        wake(command.control);
        try {
          await sendOne(command);
        } catch (error) {
          // Nothing one command does may leave the rest of the queue unsent.
          report(error);
        }
      }
    } finally {
      sending = false;
    }
  };

  return {
    enqueue(command) {
      if (exhausted) return "exhausted";
      if (!room(command.control)) prune(command.control);
      if (!room(command.control)) {
        // A full queue must be draining: if the stream ever stopped, restart it.
        void pump();
        return "full";
      }
      queue.push(command);
      counts[classOf(command.control)] += 1;
      void pump();
      return "queued";
    },
    whenRoom(control, listener) {
      waiters[classOf(control)].add(listener);
      // Room may have appeared between the refusal and this registration.
      if (room(control)) wake(control);
    },
    nextSequence: () => next,
    queued: () => queue.length,
  };
}

function resequenced(command: CommandRequest, requestSequence: number): CommandRequest {
  switch (command.kind) {
    case "observe": return { kind: command.kind, request: { ...command.request, requestSequence } };
    case "advance": return { kind: command.kind, request: { ...command.request, requestSequence } };
    case "release": return { kind: command.kind, request: { ...command.request, requestSequence } };
    case "acknowledge": return { kind: command.kind, request: { ...command.request, requestSequence } };
    case "reset": return { kind: command.kind, request: { ...command.request, requestSequence } };
  }
}
