/**
 * The Storage Browser's WebView controller (ADR-0235 decisions 7–8; complete
 * design §§4, 9): one Explorer Root's observations, kept as projections by
 * `workspaceBrowserReducer`, driven through an injected port.
 *
 * The port is the transport and nothing else. It carries the five generated
 * control requests (observe, advance, release, acknowledge, reset) and
 * delivers the lease-tagged event stream as raw payloads; this module decodes
 * every receipt and event with its generated validator, plus the UTF-8 byte
 * bounds a JSON Schema cannot state. WP7 implements the port over Tauri
 * commands and a Channel; until then the Browser Mock drives it
 * (`storageBrowserMock.ts`), which proves presentation only.
 *
 * What it owns, and the bounds it keeps:
 *
 * - **Desired state, reconciled.** The Explorer states intent — the Root is
 *   shown, these directories are expanded, this row has focus, these rows are
 *   selected, these directories are on screen — and one `reconcile` pass turns
 *   the difference into commands: observe a newly wanted directory, release
 *   one no longer wanted, update a lease's pins and interest. Expansion,
 *   focus and selection are keyed by native display IDs, which stay stable
 *   while their rows are resident or pinned; when a row leaves, what depended
 *   on it is closed and a notice says why.
 * - **One ordered command stream per document.** Request sequences are
 *   monotonic per port (one port per document generation), and commands are
 *   sent one at a time so native accepts them in order. A transport failure
 *   is replayed once with the identical sequence and payload; native's
 *   replay window answers it without doing the work twice. Updates, ACKs and
 *   resets are coalesced per lease, so a slow bridge never builds a backlog.
 * - **ACK after application.** An acknowledgement is only ever the
 *   reducer's applied view boundary, sent after the reducer applied it, one
 *   in flight per lease and never beyond what was received.
 * - **Bounded retention.** Projections hold exactly native's retained window;
 *   events for a lease whose receipt has not arrived wait in a small buffer;
 *   released leases' late events are dropped; at most
 *   `MAX_OBSERVED_DIRECTORIES` directories are observed at once.
 *
 * Nothing here interprets a token, cursor or anchor: they are opaque values
 * echoed back to the lease that issued them, and none reaches ordinary UI.
 */
import { useEffect, useMemo, useSyncExternalStore } from "react";
import type {
  BrowserActivationIntent,
  BrowserAckRequest,
  BrowserAdvanceRequest,
  BrowserCommandRefusal,
  BrowserComparator,
  BrowserCoverageScope,
  BrowserDisplayId,
  BrowserEntry,
  BrowserEvent,
  BrowserFacet,
  BrowserFreshnessDemand,
  BrowserInterest,
  BrowserIssue,
  BrowserLeaseId,
  BrowserName,
  BrowserObserveRequest,
  BrowserOpenSelection,
  BrowserPins,
  BrowserQuery,
  BrowserRangeSelection,
  BrowserReceiptOutcome,
  BrowserReleaseRequest,
  BrowserRemovalReason,
  BrowserResetRequest,
  BrowserRootId,
  BrowserViewRef,
  BrowserViewStatus,
  BrowserViewVersion,
} from "../generated/wire/types";
import { validateBrowserCommandReceipt, validateBrowserEvent } from "../generated/wire/validators";
import { freezeWire, parseWire, utf8ByteLength, validateWire, WireValidationError } from "../api/wire";
import { evidenceWindowRows } from "../evidenceWindow";
import {
  applyBrowserEvent,
  compareViewVersions,
  createBrowserProjection,
  lastAppliedSequence,
  MAX_BROWSER_EVENT_ROWS,
  noteAcknowledged,
  noteResetSent,
  noteResetSettled,
  pendingAcknowledgement,
  type BrowserProjection,
} from "./workspaceBrowserReducer";

/** `wire.rs` MAX_BROWSER_EVENT_BYTES: one encoded event envelope. */
export const MAX_BROWSER_EVENT_BYTES = 8 * 1024 * 1024;
/** `wire.rs` MAX_BROWSER_DISPLAY_NAME_BYTES. */
const MAX_BROWSER_DISPLAY_NAME_BYTES = 16_384;
/** `wire.rs` MAX_BROWSER_TEXT_BYTES. */
const MAX_BROWSER_TEXT_BYTES = 4_096;
/** `wire.rs` MAX_BROWSER_PIN_INTENTS: explicit selections or expansions one update names. */
export const MAX_BROWSER_PIN_INTENTS = 500;
/** `wire.rs` references: 1–128 bytes of `[A-Za-z0-9_-]`. */
const BROWSER_REFERENCE = /^[A-Za-z0-9_-]{1,128}$/;

/*
 * WebView-side bounds. They are this controller's own retention limits, not
 * BrowserPolicy values: D8 sets native's window, resident and pin budgets.
 */
/** Directories observed at once; expanding past it is refused, never evicting anything. */
export const MAX_OBSERVED_DIRECTORIES = 64;
/** Events held for a lease whose observe receipt has not arrived yet. */
const MAX_UNCLAIMED_EVENTS = 32;
const MAX_UNCLAIMED_BYTES = MAX_BROWSER_EVENT_BYTES;
/** Released leases whose late events are dropped rather than buffered. */
const MAX_RELEASED_LEASES = 64;
/** Commands queued behind the one in flight, across every controller of a port. */
const MAX_QUEUED_COMMANDS = 256;
/** Automatic re-observations of a directory whose lease native retired. */
const LEASE_RECOVERY_ATTEMPTS = 1;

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
}

/* ------------------------------------------------------------------ decode */

export interface DecodedBrowserEvent {
  readonly event: BrowserEvent;
  /** The UTF-8 length of the encoded envelope, as a segmented snapshot totals it. */
  readonly encodedBytes: number;
}

/**
 * One event from the port, proven by its generated validator and the byte
 * bounds that validator cannot state. A parsed value is measured as its
 * compact JSON encoding, which is the encoding native produced.
 */
export function decodeBrowserEvent(payload: unknown): DecodedBrowserEvent {
  const subject = "Storage Browser event";
  if (typeof payload === "string" || payload instanceof Uint8Array) {
    const encodedBytes = typeof payload === "string" ? utf8ByteLength(payload) : payload.byteLength;
    const event = parseWire(payload, validateBrowserEvent, subject, {
      maxBytes: MAX_BROWSER_EVENT_BYTES,
      check: checkBrowserEventText,
    });
    return { event: freezeWire(event), encodedBytes };
  }
  const encoded = JSON.stringify(payload);
  if (encoded === undefined) throw new WireValidationError(subject, "is not JSON");
  const encodedBytes = utf8ByteLength(encoded);
  if (encodedBytes > MAX_BROWSER_EVENT_BYTES) throw new WireValidationError(subject, "exceeds its encoded byte bound");
  const event = validateWire(payload, validateBrowserEvent, subject, { check: checkBrowserEventText });
  return { event: freezeWire(event), encodedBytes };
}

function checkBrowserEventText(event: BrowserEvent): void {
  const body = event.body;
  switch (body.kind) {
    case "snapshot": {
      const snapshot = body.snapshot;
      if (snapshot.kind === "complete") {
        snapshot.window.entries.forEach(checkEntryText);
        checkStatusText(snapshot.window.status);
      } else if (snapshot.kind === "begin") checkStatusText(snapshot.status);
      else if (snapshot.kind === "chunk") snapshot.entries.forEach(checkEntryText);
      return;
    }
    case "patch":
      body.patch.upserts.forEach(checkEntryText);
      checkStatusText(body.patch.status);
      return;
    case "status":
      checkStatusText(body.status.state);
      return;
    case "resetRequired":
      return;
  }
}

function checkEntryText(entry: BrowserEntry) {
  checkNameText(entry.name);
  if (entry.etag !== undefined) checkText(entry.etag, MAX_BROWSER_TEXT_BYTES, "ETag");
  if (entry.recognition.kind === "unavailable") checkIssueText(entry.recognition.issue);
}

function checkNameText(name: BrowserName) {
  checkText(name.display, MAX_BROWSER_DISPLAY_NAME_BYTES, "display name");
}

function checkIssueText(issue: BrowserIssue) {
  checkText(issue.message, MAX_BROWSER_TEXT_BYTES, "issue message");
}

function checkScopeText(scope: BrowserCoverageScope) {
  if (scope.kind !== "keyRange") return;
  if (scope.after) checkNameText(scope.after.name);
  if (scope.through) checkNameText(scope.through.name);
}

function checkStatusText(status: BrowserViewStatus) {
  if (status.root.kind === "paused") checkIssueText(status.root.issue);
  if (status.freshness.state.kind === "paused") checkIssueText(status.freshness.state.issue);
  if (status.freshness.lastCalibration) checkScopeText(status.freshness.lastCalibration.scope);
  checkScopeText(status.coverage.scope);
  const traversal = status.coverage.traversal;
  if (traversal.kind === "completedTraversal" && traversal.basis.kind === "qualified") {
    checkText(traversal.basis.profile, MAX_BROWSER_TEXT_BYTES, "qualification profile");
    checkScopeText(traversal.basis.scope);
  }
}

function checkText(value: string, maxBytes: number, what: string) {
  if (utf8ByteLength(value) > maxBytes) {
    throw new WireValidationError("Storage Browser event", `has a ${what} beyond ${maxBytes} UTF-8 bytes`);
  }
}

type CommandKind = "observe" | "advance" | "release" | "acknowledge" | "reset";

/** The outcome each command's receipt must carry when it is not a refusal. */
const ANSWER: Record<CommandKind, BrowserReceiptOutcome["kind"]> = {
  observe: "observed",
  advance: "advanced",
  release: "released",
  acknowledge: "acknowledged",
  reset: "resetAccepted",
};

export type CommandResult =
  | { readonly kind: "receipt"; readonly outcome: BrowserReceiptOutcome }
  /** Native's unsequenced exhaustion refusal, resolved by local correlation. */
  | { readonly kind: "exhausted" }
  | { readonly kind: "failed"; readonly error: unknown };

/**
 * One receipt, correlated with the request that produced it: the echoed
 * sequence must be the one sent and the outcome must answer that command.
 * The unsequenced `sequenceExhausted` receipt carries no echo by design and
 * is matched to its invoking call instead.
 */
export function decodeBrowserReceipt(raw: unknown, requestSequence: number, kind: CommandKind): CommandResult {
  const subject = "Storage Browser receipt";
  const receipt = validateWire(raw, validateBrowserCommandReceipt, subject, {
    check: (value) => {
      if (value.kind === "sequenced" && value.outcome.kind === "refused" && value.outcome.refusal.kind === "unavailable") {
        if (utf8ByteLength(value.outcome.refusal.issue.message) > MAX_BROWSER_TEXT_BYTES) {
          throw new WireValidationError(subject, `has an issue message beyond ${MAX_BROWSER_TEXT_BYTES} UTF-8 bytes`);
        }
      }
    },
  });
  if (receipt.kind === "sequenceExhausted") return { kind: "exhausted" };
  if (receipt.requestSequence !== requestSequence) {
    throw new WireValidationError(subject, "echoes another request's sequence");
  }
  if (receipt.outcome.kind !== "refused" && receipt.outcome.kind !== ANSWER[kind]) {
    throw new WireValidationError(subject, `does not answer its ${kind} request`);
  }
  return { kind: "receipt", outcome: freezeWire(receipt.outcome) };
}

/* ---------------------------------------------------------------- commands */

type CommandRequest =
  | { readonly kind: "observe"; readonly request: BrowserObserveRequest }
  | { readonly kind: "advance"; readonly request: BrowserAdvanceRequest }
  | { readonly kind: "release"; readonly request: BrowserReleaseRequest }
  | { readonly kind: "acknowledge"; readonly request: BrowserAckRequest }
  | { readonly kind: "reset"; readonly request: BrowserResetRequest };

interface QueuedCommand {
  readonly kind: CommandKind;
  /**
   * Builds the request when it is its turn to be sent, from the state at
   * that moment, so a queued update carries the latest pins. `null` means it
   * is no longer needed, and no sequence is spent on it.
   */
  build(requestSequence: number): CommandRequest | null;
  settle(result: CommandResult): void;
}

interface CommandChannel {
  enqueue(command: QueuedCommand): void;
  /** The sequence the next sent command will carry (tests and diagnostics). */
  nextSequence(): number;
}

const channels = new WeakMap<StorageBrowserPort, CommandChannel>();

/** The one ordered command stream of a port, shared by every controller over it. */
function commandChannel(port: StorageBrowserPort): CommandChannel {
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

  const sendOne = async (command: QueuedCommand) => {
    if (exhausted || next > Number.MAX_SAFE_INTEGER) {
      exhausted = true;
      command.settle({ kind: "exhausted" });
      return;
    }
    let sequence = next;
    let request = command.build(sequence);
    if (request === null) return;
    next += 1;
    let result = await transmit(request, sequence);
    // A lost reply leaves the outcome unknown; the identical sequence and
    // payload ask native's replay window rather than doing the work twice.
    if (result.kind === "failed") result = await transmit(request, sequence);
    if (result.kind === "receipt" && result.outcome.kind === "refused"
      && result.outcome.refusal.kind === "sequenceOutOfOrder") {
      // Native names the sequence it expects (nothing was accepted under
      // ours): realign once and send the same request under that sequence.
      const expected = result.outcome.refusal.expectedSequence;
      if (Number.isSafeInteger(expected) && expected >= 1) {
        next = expected + 1;
        sequence = expected;
        request = resequenced(request, sequence);
        result = await transmit(request, sequence);
      }
    }
    if (result.kind === "exhausted") exhausted = true;
    command.settle(result);
  };

  const pump = async () => {
    if (sending) return;
    sending = true;
    try {
      while (queue.length > 0) await sendOne(queue.shift()!);
    } finally {
      sending = false;
    }
  };

  const resequenced = (command: CommandRequest, requestSequence: number): CommandRequest => {
    switch (command.kind) {
      case "observe": return { kind: command.kind, request: { ...command.request, requestSequence } };
      case "advance": return { kind: command.kind, request: { ...command.request, requestSequence } };
      case "release": return { kind: command.kind, request: { ...command.request, requestSequence } };
      case "acknowledge": return { kind: command.kind, request: { ...command.request, requestSequence } };
      case "reset": return { kind: command.kind, request: { ...command.request, requestSequence } };
    }
  };

  return {
    enqueue(command) {
      if (exhausted) {
        command.settle({ kind: "exhausted" });
        return;
      }
      if (queue.length >= MAX_QUEUED_COMMANDS) {
        command.settle({ kind: "failed", error: new Error("The Storage Browser command queue is full") });
        return;
      }
      queue.push(command);
      void pump();
    },
    nextSequence: () => next,
  };
}

/* ----------------------------------------------------------- browse state */

/** A directory the Explorer observes: `root`, or a parent key and a display ID. */
export type StorageBrowserDirectoryKey = string;
export const STORAGE_BROWSER_ROOT: StorageBrowserDirectoryKey = "root";

/** The key of `displayId`'s own listing under `parent`. Display IDs never contain `/`. */
export function childDirectoryKey(parent: StorageBrowserDirectoryKey, displayId: BrowserDisplayId) {
  return `${parent}/${displayId}`;
}

export function parentDirectoryKey(key: StorageBrowserDirectoryKey): StorageBrowserDirectoryKey | null {
  const slash = key.lastIndexOf("/");
  return slash < 0 ? null : key.slice(0, slash);
}

function directoryDisplayId(key: StorageBrowserDirectoryKey): BrowserDisplayId | null {
  const slash = key.lastIndexOf("/");
  return slash < 0 ? null : key.slice(slash + 1);
}

function isWithin(key: StorageBrowserDirectoryKey, ancestor: StorageBrowserDirectoryKey) {
  return key === ancestor || key.startsWith(`${ancestor}/`);
}

/** Why a command for a directory did not do what it asked. */
export type StorageBrowserFailure =
  | { readonly kind: "refused"; readonly refusal: BrowserCommandRefusal }
  | { readonly kind: "transport" };

/** A directory as the Explorer reads it. */
export interface StorageBrowserDirectory {
  readonly key: StorageBrowserDirectoryKey;
  readonly parentKey: StorageBrowserDirectoryKey | null;
  readonly phase: "observing" | "observed" | "failed";
  /** Null until the observe receipt names its lease. */
  readonly projection: BrowserProjection | null;
  readonly failure: StorageBrowserFailure | null;
  /** An advance (Show more / Show earlier) is on its way. */
  readonly advancing: boolean;
  readonly navigationFailure: StorageBrowserFailure | null;
  /** The last pins/interest update was refused, for example at the pin limit. */
  readonly updateFailure: StorageBrowserFailure | null;
}

/** One end of a range selection, as the key a comparator orders. */
export interface StorageBrowserRangeEndpoint {
  readonly displayId: BrowserDisplayId;
  readonly rawHex: string;
  readonly facet: BrowserFacet;
}

/**
 * An ordered source selects an anchor and a key interval, covering rows
 * that arrive later inside it and surviving its ends leaving the window;
 * an unordered window selects only rows still resident between two rows.
 */
export type StorageBrowserRange =
  | {
      readonly kind: "orderedKeys";
      readonly comparator: Exclude<BrowserComparator, "noGlobalOrder">;
      readonly anchor: StorageBrowserRangeEndpoint;
      readonly focus: StorageBrowserRangeEndpoint;
    }
  | {
      readonly kind: "residentRows";
      readonly anchor: BrowserDisplayId;
      readonly focus: BrowserDisplayId;
    };

export interface StorageBrowserSelection {
  readonly directoryKey: StorageBrowserDirectoryKey;
  /** Explicit picks, bounded by the wire's pin-intent limit. */
  readonly explicit: ReadonlySet<BrowserDisplayId>;
  /** Where a Shift-extension starts. */
  readonly anchor: BrowserDisplayId | null;
  readonly range: StorageBrowserRange | null;
}

export interface StorageBrowserFocus {
  readonly directoryKey: StorageBrowserDirectoryKey;
  readonly displayId: BrowserDisplayId;
}

/** Why something the reader was using changed without their asking. */
export type StorageBrowserNotice =
  | {
      readonly kind: "folderClosed";
      readonly name: string;
      readonly reason: BrowserRemovalReason | "notListed" | "notNavigable";
    }
  | { readonly kind: "folderReplaced"; readonly name: string }
  | { readonly kind: "focusLeft"; readonly name: string; readonly reason: BrowserRemovalReason | "notListed" }
  | { readonly kind: "selectionReduced"; readonly count: number }
  | { readonly kind: "tooManyFolders"; readonly limit: number }
  | { readonly kind: "selectionLimit"; readonly limit: number }
  | { readonly kind: "halted"; readonly reason: StorageBrowserHalt };

/** The document's whole Storage Browser stopped: nothing further can be sent. */
export type StorageBrowserHalt = "ownerEpochGone" | "sequenceExhausted";

export interface StorageBrowserSnapshot {
  readonly rootId: BrowserRootId;
  readonly directories: ReadonlyMap<StorageBrowserDirectoryKey, StorageBrowserDirectory>;
  /** Expanded directory listings and the name each had when it was opened. */
  readonly expanded: ReadonlyMap<StorageBrowserDirectoryKey, string>;
  readonly focus: StorageBrowserFocus | null;
  readonly selection: StorageBrowserSelection | null;
  readonly notice: StorageBrowserNotice | null;
  /** Increments with every notice, so the same sentence is announced again. */
  readonly noticeSerial: number;
  readonly halted: StorageBrowserHalt | null;
}

export type StorageBrowserSelectMode = "replace" | "toggle" | "extend";

export interface StorageBrowserIntents {
  /** Disclose a directory row as a browsing gesture, or close it again. */
  toggleDirectory(directoryKey: StorageBrowserDirectoryKey, displayId: BrowserDisplayId): void;
  /** Ask for the next window of a listing. */
  showMore(directoryKey: StorageBrowserDirectoryKey): void;
  /** Relocate a listing to its earlier anchor, where its source allows. */
  showEarlier(directoryKey: StorageBrowserDirectoryKey): void;
  /** The diagnostic refresh: an explicit re-observation, never needed for ordinary changes. */
  refresh(directoryKey: StorageBrowserDirectoryKey): void;
  /** Activate a Root that waits for a browsing gesture (D4's AwaitingActivation). */
  reconnect(): void;
  /** Observe a failed directory again, as a gesture. */
  retry(directoryKey: StorageBrowserDirectoryKey): void;
  /** The focused entry row, pinned in its listing; `null` for a non-entry row. */
  focusEntry(focus: StorageBrowserFocus | null): void;
  select(directoryKey: StorageBrowserDirectoryKey, displayId: BrowserDisplayId, mode: StorageBrowserSelectMode): void;
  clearSelection(): void;
  /** The listings with rows on screen; their interest outranks expanded ones. */
  setVisibleDirectories(keys: Iterable<StorageBrowserDirectoryKey>): void;
  /**
   * The intention a row's activation hands the separate source-admission
   * path (WP7/WP-H3). It is an intention, never a grant.
   */
  openSelection(directoryKey: StorageBrowserDirectoryKey, displayId: BrowserDisplayId): BrowserOpenSelection | null;
}

export interface StorageBrowserController extends StorageBrowserIntents {
  start(): void;
  /** Releases every lease and stops listening; `start` may follow (StrictMode remounts). */
  dispose(): void;
  getSnapshot(): StorageBrowserSnapshot;
  subscribe(listener: () => void): () => void;
  /** Feed one raw event, as the port's subscription does. */
  deliver(payload: unknown): void;
}

export interface StorageBrowserControllerOptions {
  readonly port: StorageBrowserPort;
  readonly rootId: BrowserRootId;
  /** UI window demand per observation, 1–500. */
  readonly windowRows: number;
}

interface DirectoryRecord {
  readonly key: StorageBrowserDirectoryKey;
  readonly parentKey: StorageBrowserDirectoryKey | null;
  readonly displayId: BrowserDisplayId | null;
  /** The child binding this observation was opened on; null for the Root. */
  readonly bindingEpoch: number | null;
  /** This observation attempt; a settlement for an earlier one does nothing. */
  readonly token: object;
  phase: StorageBrowserDirectory["phase"];
  lease: BrowserLeaseId | null;
  projection: BrowserProjection | null;
  failure: StorageBrowserFailure | null;
  /** The parent version a stale-view refusal answered; a newer one retries. */
  failedAgainst: BrowserViewVersion | null;
  /** The pins and interest last sent, as a comparable key. */
  requested: string | null;
  /** A view epoch native refused an update for as stale; nothing is resent until it changes. */
  staleUpdateEpoch: number | null;
  updateQueued: boolean;
  /** A gesture the next update carries: a refresh or a reconnect. */
  gesture: { readonly freshness: BrowserFreshnessDemand; readonly activation: BrowserActivationIntent } | null;
  updateFailure: StorageBrowserFailure | null;
  advancing: boolean;
  navigationFailure: StorageBrowserFailure | null;
  acknowledging: boolean;
  /** `${epoch}:${sequence}` of an ACK that failed; it is not sent again. */
  acknowledgementFailed: string | null;
  resetting: boolean;
}

const SOURCE_ORDER: BrowserQuery = { sort: "sourceOrder" };
const NO_PINS: BrowserPins = { selected: [], expanded: [] };

/**
 * The controller for one Root. Pure apart from its port: no timers, no DOM.
 */
export function createStorageBrowserController(options: StorageBrowserControllerOptions): StorageBrowserController {
  const { port, rootId } = options;
  const windowRows = Math.min(MAX_BROWSER_EVENT_ROWS, Math.max(1, Math.floor(options.windowRows)));
  const channel = commandChannel(port);
  const listeners = new Set<() => void>();
  const records = new Map<StorageBrowserDirectoryKey, DirectoryRecord>();
  const leases = new Map<BrowserLeaseId, StorageBrowserDirectoryKey>();
  const released: BrowserLeaseId[] = [];
  const unclaimed: DecodedBrowserEvent[] = [];
  let unclaimedBytes = 0;
  const expanded = new Map<StorageBrowserDirectoryKey, string>();
  /** Directories whose next observation is a browsing gesture. */
  const gestures = new Set<StorageBrowserDirectoryKey>();
  const recoveries = new Map<StorageBrowserDirectoryKey, number>();
  let visible = new Set<StorageBrowserDirectoryKey>();
  let focus: StorageBrowserFocus | null = null;
  let selection: StorageBrowserSelection | null = null;
  let notice: StorageBrowserNotice | null = null;
  let noticeSerial = 0;
  let halted: StorageBrowserHalt | null = null;
  let running = false;
  let unsubscribe: (() => void) | null = null;
  let observesInFlight = 0;
  let snapshot: StorageBrowserSnapshot | null = null;
  let notifyScheduled = false;

  const changed = () => {
    snapshot = null;
    if (notifyScheduled) return;
    notifyScheduled = true;
    queueMicrotask(() => {
      notifyScheduled = false;
      for (const listener of [...listeners]) listener();
    });
  };

  const announce = (next: StorageBrowserNotice) => {
    notice = next;
    noticeSerial += 1;
  };

  const getSnapshot = (): StorageBrowserSnapshot => {
    if (snapshot) return snapshot;
    snapshot = {
      rootId,
      directories: new Map([...records].map(([key, record]) => [key, directoryView(record)])),
      expanded: new Map(expanded),
      focus,
      selection,
      notice,
      noticeSerial,
      halted,
    };
    return snapshot;
  };

  /* ------------------------------------------------------------- desired */

  interface DesiredDirectory {
    readonly key: StorageBrowserDirectoryKey;
    readonly parentKey: StorageBrowserDirectoryKey | null;
    readonly displayId: BrowserDisplayId | null;
    readonly bindingEpoch: number | null;
  }

  const committedEntry = (key: StorageBrowserDirectoryKey, displayId: BrowserDisplayId) => (
    records.get(key)?.projection?.view?.entries.get(displayId) ?? null
  );

  const desiredDirectories = () => {
    const desired = new Map<StorageBrowserDirectoryKey, DesiredDirectory>();
    desired.set(STORAGE_BROWSER_ROOT, { key: STORAGE_BROWSER_ROOT, parentKey: null, displayId: null, bindingEpoch: null });
    // Parents before children: a child is wanted only below a wanted parent.
    const keys = [...expanded.keys()].sort((left, right) => depth(left) - depth(right));
    for (const key of keys) {
      const parentKey = parentDirectoryKey(key)!;
      const displayId = directoryDisplayId(key)!;
      if (!desired.has(parentKey)) continue;
      const entry = committedEntry(parentKey, displayId);
      if (entry?.directoryBindingEpoch === undefined) continue;
      desired.set(key, { key, parentKey, displayId, bindingEpoch: entry.directoryBindingEpoch });
    }
    return desired;
  };

  /**
   * Expansions whose row a parent's committed content no longer holds, or
   * holds as unnavigable, are closed with their descendants, and the notice
   * says which folder and why. A parent still waiting for its first view
   * keeps them, as restored interest.
   */
  const pruneExpansions = () => {
    const keys = [...expanded.keys()].sort((left, right) => depth(left) - depth(right));
    for (const key of keys) {
      if (!expanded.has(key)) continue;
      const parentKey = parentDirectoryKey(key)!;
      const parent = records.get(parentKey)?.projection;
      if (!parent?.view) continue;
      const displayId = directoryDisplayId(key)!;
      const entry = parent.view.entries.get(displayId);
      if (entry && entry.directoryBindingEpoch !== undefined) continue;
      const removal = parent.lastRemovals.find((item) => item.displayId === displayId);
      const name = expanded.get(key) ?? entry?.name.display ?? "";
      collapseSubtree(key);
      announce({ kind: "folderClosed", name, reason: entry ? "notNavigable" : removal?.reason ?? "notListed" });
    }
  };

  /** Close a listing and everything open below it; its focus and selection go with it. */
  const collapseSubtree = (key: StorageBrowserDirectoryKey) => {
    for (const expandedKey of [...expanded.keys()]) if (isWithin(expandedKey, key)) expanded.delete(expandedKey);
    for (const gesture of [...gestures]) if (isWithin(gesture, key)) gestures.delete(gesture);
    if (focus && isWithin(focus.directoryKey, key)) focus = null;
    if (selection && isWithin(selection.directoryKey, key)) selection = null;
  };

  /* ----------------------------------------------------------- reconcile */

  const reconcile = () => {
    if (!running || halted) {
      changed();
      return;
    }
    pruneExpansions();
    const desired = desiredDirectories();
    for (const record of [...records.values()]) {
      const want = desired.get(record.key);
      if (want && want.bindingEpoch === record.bindingEpoch) continue;
      if (want && record.phase !== "failed") {
        // Same row, new child binding: the directory was replaced. Its
        // display IDs belonged to the old binding, so its own open
        // subfolders close with it.
        const name = expanded.get(record.key) ?? "";
        for (const key of [...expanded.keys()]) if (key !== record.key && isWithin(key, record.key)) expanded.delete(key);
        announce({ kind: "folderReplaced", name });
      }
      releaseRecord(record);
    }
    for (const want of desired.values()) {
      const record = records.get(want.key);
      if (record?.phase === "failed" && retriesAfterParentChange(record)) releaseRecord(record);
      if (records.has(want.key)) continue;
      if (records.size >= MAX_OBSERVED_DIRECTORIES) continue;
      if ((recoveries.get(want.key) ?? 0) > LEASE_RECOVERY_ATTEMPTS) continue;
      startObservation(want);
    }
    for (const record of records.values()) {
      ensureUpdate(record);
      ensureAcknowledgement(record);
      ensureReset(record);
    }
    for (const key of [...recoveries.keys()]) if (!desired.has(key)) recoveries.delete(key);
    changed();
  };

  /** A child refused against a stale parent view may try again once the parent moved on. */
  const retriesAfterParentChange = (record: DirectoryRecord) => {
    if (record.failure?.kind !== "refused" || record.failure.refusal.kind !== "staleViewEpoch") return false;
    const parent = record.parentKey ? records.get(record.parentKey)?.projection?.view : null;
    return Boolean(parent && compareViewVersions(parent.version, record.failedAgainst) > 0);
  };

  const newRecord = (want: DesiredDirectory): DirectoryRecord => ({
    key: want.key,
    parentKey: want.parentKey,
    displayId: want.displayId,
    bindingEpoch: want.bindingEpoch,
    token: {},
    phase: "observing",
    lease: null,
    projection: null,
    failure: null,
    failedAgainst: null,
    requested: null,
    staleUpdateEpoch: null,
    updateQueued: false,
    gesture: null,
    updateFailure: null,
    advancing: false,
    navigationFailure: null,
    acknowledging: false,
    acknowledgementFailed: null,
    resetting: false,
  });

  const current = (record: DirectoryRecord) => records.get(record.key) === record && running && !halted;

  const startObservation = (want: DesiredDirectory) => {
    const record = newRecord(want);
    records.set(want.key, record);
    const activation: BrowserActivationIntent = gestures.delete(want.key) ? "activateForBrowsing" : "preserveActivation";
    observesInFlight += 1;
    let settled = false;
    const finish = () => {
      if (settled) return;
      settled = true;
      observesInFlight -= 1;
      if (observesInFlight === 0) dropUnclaimed();
    };
    channel.enqueue({
      kind: "observe",
      build: (requestSequence) => {
        if (!current(record)) {
          finish();
          return null;
        }
        let directory: BrowserObserveRequest["directory"] = { kind: "root" };
        if (want.parentKey !== null) {
          const parent = records.get(want.parentKey);
          const view = parent?.projection?.view;
          if (!parent?.lease || !view || want.displayId === null || want.bindingEpoch === null) {
            // The parent is no longer there to name the row: forget this
            // attempt; the next reconcile observes it when it can.
            records.delete(want.key);
            finish();
            queueMicrotask(reconcile);
            return null;
          }
          directory = {
            kind: "entry",
            view: { lease: parent.lease, epoch: view.version.epoch },
            displayId: want.displayId,
            directoryBindingEpoch: want.bindingEpoch,
          };
        }
        return {
          kind: "observe",
          request: {
            requestSequence,
            root: rootId,
            directory,
            interest: interestOf(record.key),
            activation,
            query: SOURCE_ORDER,
            freshness: "cachedAllowed",
            windowRows,
            // A new observation names no pins; updates carry them.
            pins: NO_PINS,
          },
        };
      },
      settle: (result) => {
        try {
          settleObservation(record, result);
        } finally {
          // After the receipt claimed its buffered events, never before.
          finish();
        }
        reconcile();
      },
    });
  };

  const settleObservation = (record: DirectoryRecord, result: CommandResult) => {
    const outcome = result.kind === "receipt" ? result.outcome : null;
    if (!current(record)) {
      // Native created a lease nobody wants any more.
      if (outcome?.kind === "observed") enqueueRelease(outcome.view);
      return;
    }
    if (result.kind === "exhausted") return halt("sequenceExhausted");
    if (result.kind === "failed") return fail(record, { kind: "transport" });
    if (outcome?.kind === "observed") {
      if (leases.has(outcome.view.lease)) {
        // One lease never backs two directories.
        return fail(record, { kind: "refused", refusal: { kind: "invalidRequest" } });
      }
      record.phase = "observed";
      record.lease = outcome.view.lease;
      record.projection = createBrowserProjection(outcome.view);
      // The observation itself expressed this interest with no pins.
      record.requested = JSON.stringify([interestOf(record.key), NO_PINS]);
      leases.set(outcome.view.lease, record.key);
      claimUnclaimed(record);
    } else if (outcome?.kind === "refused") {
      if (outcome.refusal.kind === "ownerEpochGone") return halt("ownerEpochGone");
      fail(record, { kind: "refused", refusal: outcome.refusal });
      if (outcome.refusal.kind === "staleViewEpoch" && record.parentKey) {
        record.failedAgainst = records.get(record.parentKey)?.projection?.view?.version ?? null;
      }
    }
  };

  const fail = (record: DirectoryRecord, failure: StorageBrowserFailure) => {
    record.phase = "failed";
    record.failure = failure;
  };

  const releaseRecord = (record: DirectoryRecord) => {
    records.delete(record.key);
    if (record.lease === null) return;
    leases.delete(record.lease);
    rememberReleased(record.lease);
    enqueueRelease({ lease: record.lease, epoch: record.projection?.epoch ?? 1 });
  };

  const enqueueRelease = (view: BrowserViewRef) => {
    rememberReleased(view.lease);
    channel.enqueue({
      kind: "release",
      build: (requestSequence) => ({ kind: "release", request: { requestSequence, view } }),
      // Releasing is best effort: a lease native already retired is released.
      settle: (result) => { if (result.kind === "exhausted") halt("sequenceExhausted"); },
    });
  };

  const rememberReleased = (lease: BrowserLeaseId) => {
    if (released.includes(lease)) return;
    released.push(lease);
    if (released.length > MAX_RELEASED_LEASES) released.shift();
  };

  /** Native retired this lease; observe its directory again once, unasked. */
  const loseLease = (record: DirectoryRecord) => {
    if (!current(record)) return;
    records.delete(record.key);
    if (record.lease !== null) {
      leases.delete(record.lease);
      rememberReleased(record.lease);
    }
    const attempts = (recoveries.get(record.key) ?? 0) + 1;
    recoveries.set(record.key, attempts);
    if (attempts > LEASE_RECOVERY_ATTEMPTS) {
      const placeholder = newRecord(record);
      fail(placeholder, { kind: "refused", refusal: { kind: "expiredLease" } });
      records.set(record.key, placeholder);
    }
  };

  const halt = (reason: StorageBrowserHalt) => {
    if (halted) return;
    halted = reason;
    records.clear();
    leases.clear();
    announce({ kind: "halted", reason });
    changed();
  };

  /** A lease-scoped refusal that means the lease itself is gone. */
  const leaseGone = (refusal: BrowserCommandRefusal) => (
    refusal.kind === "unknownLease" || refusal.kind === "expiredLease" || refusal.kind === "wrongOwner"
  );

  /* ------------------------------------------------------------- updates */

  const interestOf = (key: StorageBrowserDirectoryKey): BrowserInterest => (
    key === STORAGE_BROWSER_ROOT || visible.has(key) ? "visibleDirectory" : "expandedDirectory"
  );

  /** The epoch IDs and anchors resolve in: the committed content's. */
  const viewEpoch = (projection: BrowserProjection) => projection.view?.version.epoch ?? projection.epoch;

  const pinsOf = (record: DirectoryRecord, view: NonNullable<BrowserProjection["view"]> | null): BrowserPins => {
    if (!view) return NO_PINS;
    const resident = (id: BrowserDisplayId) => view.entries.has(id);
    const expandedIds = [...expanded.keys()]
      .filter((key) => parentDirectoryKey(key) === record.key)
      .map((key) => directoryDisplayId(key)!)
      .filter(resident)
      .sort()
      .slice(0, MAX_BROWSER_PIN_INTENTS);
    const own = selection?.directoryKey === record.key ? selection : null;
    const selected = own ? [...own.explicit].filter(resident).sort().slice(0, MAX_BROWSER_PIN_INTENTS) : [];
    const pins: BrowserPins = {
      ...(focus?.directoryKey === record.key && resident(focus.displayId) ? { focus: focus.displayId } : {}),
      selected,
      expanded: expandedIds,
    };
    const range = own?.range ? wireRange(own.range, view) : null;
    return range ? { ...pins, range } : pins;
  };

  const ensureUpdate = (record: DirectoryRecord) => {
    const projection = record.projection;
    if (record.phase !== "observed" || record.updateQueued || !projection) return;
    if (record.gesture === null
      && (updateKey(record) === record.requested || record.staleUpdateEpoch === viewEpoch(projection))) return;
    record.updateQueued = true;
    let sentEpoch: number | null = null;
    channel.enqueue({
      kind: "observe",
      build: (requestSequence) => {
        const projection = record.projection;
        if (!current(record) || !projection || record.lease === null) {
          record.updateQueued = false;
          return null;
        }
        const key = updateKey(record);
        const gesture = record.gesture;
        if (gesture === null && key === record.requested) {
          record.updateQueued = false;
          return null;
        }
        record.gesture = null;
        record.requested = key;
        record.staleUpdateEpoch = null;
        const epoch = viewEpoch(projection);
        sentEpoch = epoch;
        return {
          kind: "observe",
          request: {
            requestSequence,
            existing: { lease: record.lease, epoch },
            root: rootId,
            directory: { kind: "existingObservation" },
            interest: interestOf(record.key),
            activation: gesture?.activation ?? "preserveActivation",
            query: SOURCE_ORDER,
            freshness: gesture?.freshness ?? "cachedAllowed",
            windowRows,
            pins: pinsOf(record, projection.view),
          },
        };
      },
      settle: (result) => {
        record.updateQueued = false;
        if (!current(record)) return;
        if (result.kind === "exhausted") return halt("sequenceExhausted");
        if (result.kind === "failed") record.updateFailure = { kind: "transport" };
        else if (result.outcome.kind === "refused") {
          const refusal = result.outcome.refusal;
          if (refusal.kind === "ownerEpochGone") return halt("ownerEpochGone");
          if (leaseGone(refusal)) loseLease(record);
          else if (refusal.kind === "staleViewEpoch") {
            // Native is past the view these pins named. Send them again once
            // a newer view commits, not in a loop against the same one.
            record.requested = null;
            record.staleUpdateEpoch = sentEpoch;
            record.updateFailure = null;
          } else record.updateFailure = { kind: "refused", refusal };
        } else record.updateFailure = null;
        reconcile();
      },
    });
  };

  /** Pins and interest as a comparable key; the IDs it names fix the view they belong to. */
  const updateKey = (record: DirectoryRecord) => {
    const projection = record.projection;
    if (!projection) return "";
    return JSON.stringify([interestOf(record.key), pinsOf(record, projection.view)]);
  };

  /* --------------------------------------------------------- delivery */

  const ensureAcknowledgement = (record: DirectoryRecord) => {
    const projection = record.projection;
    if (!projection || record.acknowledging || record.lease === null) return;
    const sequence = pendingAcknowledgement(projection);
    if (sequence === null || record.acknowledgementFailed === `${projection.epoch}:${sequence}`) return;
    record.acknowledging = true;
    let sent: { epoch: number; sequence: number } | null = null;
    channel.enqueue({
      kind: "acknowledge",
      build: (requestSequence) => {
        const now = record.projection;
        const owed = now ? pendingAcknowledgement(now) : null;
        if (!current(record) || !now || owed === null || record.lease === null) {
          record.acknowledging = false;
          return null;
        }
        // The newest applied boundary when it is this command's turn: ACKs
        // coalesce instead of queueing one per event.
        sent = { epoch: now.epoch, sequence: owed };
        return {
          kind: "acknowledge",
          request: { requestSequence, view: { lease: record.lease, epoch: now.epoch }, sequence: owed },
        };
      },
      settle: (result) => {
        record.acknowledging = false;
        if (!current(record) || sent === null) return;
        if (result.kind === "exhausted") return halt("sequenceExhausted");
        const outcome = result.kind === "receipt" ? result.outcome : null;
        if (outcome?.kind === "acknowledged" && record.projection && outcome.view.lease === record.lease) {
          record.projection = noteAcknowledged(record.projection, outcome.view.epoch, outcome.sequence);
        } else if (outcome?.kind === "refused" && outcome.refusal.kind === "ownerEpochGone") {
          return halt("ownerEpochGone");
        } else if (outcome?.kind === "refused" && leaseGone(outcome.refusal)) {
          loseLease(record);
        } else if (outcome?.kind !== "acknowledged") {
          // Not resent: only a later applied boundary asks again.
          record.acknowledgementFailed = `${sent.epoch}:${sent.sequence}`;
        }
        reconcile();
      },
    });
  };

  const ensureReset = (record: DirectoryRecord) => {
    const projection = record.projection;
    if (!projection || record.resetting || projection.reset?.phase !== "pending" || record.lease === null) return;
    record.resetting = true;
    channel.enqueue({
      kind: "reset",
      build: (requestSequence) => {
        const now = record.projection;
        const latch = now?.reset;
        if (!current(record) || !now || latch?.phase !== "pending" || record.lease === null) {
          record.resetting = false;
          return null;
        }
        record.projection = noteResetSent(now);
        return {
          kind: "reset",
          request: {
            requestSequence,
            view: { lease: record.lease, epoch: now.epoch },
            lastAppliedSequence: lastAppliedSequence(now),
            reason: latch.reason,
            ...(latch.resetId !== null ? { resetId: latch.resetId } : {}),
          },
        };
      },
      settle: (result) => {
        record.resetting = false;
        if (!current(record) || !record.projection) return;
        if (result.kind === "exhausted") return halt("sequenceExhausted");
        if (result.kind === "failed") {
          record.projection = noteResetSettled(record.projection, "failed");
        } else if (result.outcome.kind === "resetAccepted") {
          record.projection = noteResetSettled(record.projection, "accepted");
        } else if (result.outcome.kind === "refused") {
          const refusal = result.outcome.refusal;
          if (refusal.kind === "ownerEpochGone") return halt("ownerEpochGone");
          if (leaseGone(refusal)) loseLease(record);
          // Native is already past this epoch: its new snapshot is on the way.
          else record.projection = noteResetSettled(record.projection,
            refusal.kind === "staleViewEpoch" ? "accepted" : "refused");
        }
        reconcile();
      },
    });
  };

  const claimUnclaimed = (record: DirectoryRecord) => {
    const mine = unclaimed.filter((item) => item.event.lease === record.lease);
    if (mine.length === 0) return;
    for (const item of mine) {
      unclaimed.splice(unclaimed.indexOf(item), 1);
      unclaimedBytes -= item.encodedBytes;
    }
    for (const item of mine) applyTo(record, item);
  };

  const dropUnclaimed = () => {
    unclaimed.length = 0;
    unclaimedBytes = 0;
  };

  const deliver = (payload: unknown) => {
    if (!running || halted) return;
    let decoded: DecodedBrowserEvent;
    try {
      decoded = decodeBrowserEvent(payload);
    } catch {
      // An event that cannot be proven is not applied. The next valid event
      // of its lease then shows a gap, and the reducer asks for a reset.
      return;
    }
    const key = leases.get(decoded.event.lease);
    if (key === undefined) {
      if (released.includes(decoded.event.lease) || observesInFlight === 0) return;
      // The observe receipt may still be on its way; keep a bounded few.
      unclaimed.push(decoded);
      unclaimedBytes += decoded.encodedBytes;
      while (unclaimed.length > MAX_UNCLAIMED_EVENTS || unclaimedBytes > MAX_UNCLAIMED_BYTES) {
        unclaimedBytes -= unclaimed.shift()!.encodedBytes;
      }
      return;
    }
    const record = records.get(key);
    if (!record) return;
    applyTo(record, decoded);
    reconcile();
  };

  const applyTo = (record: DirectoryRecord, decoded: DecodedBrowserEvent) => {
    const before = record.projection;
    if (!before) return;
    const after = applyBrowserEvent(before, decoded.event, decoded.encodedBytes).state;
    record.projection = after;
    if (after.view !== before.view) {
      record.navigationFailure = null;
      settleDependents(record, before, after);
    }
  };

  /**
   * A commit may take away a row the reader was using. Expansions are pruned
   * by `reconcile`; focus and selection are settled here, and each change
   * leaves a notice naming the row and native's reason when it gave one.
   */
  const settleDependents = (record: DirectoryRecord, before: BrowserProjection, after: BrowserProjection) => {
    const view = after.view;
    if (!view) return;
    const reasonOf = (id: BrowserDisplayId) => after.lastRemovals.find((item) => item.displayId === id)?.reason
      ?? "notListed";
    if (focus?.directoryKey === record.key && !view.entries.has(focus.displayId)) {
      const name = before.view?.entries.get(focus.displayId)?.name.display ?? "";
      announce({ kind: "focusLeft", name, reason: reasonOf(focus.displayId) });
      focus = null;
    }
    if (selection?.directoryKey === record.key) {
      const explicit = new Set([...selection.explicit].filter((id) => view.entries.has(id)));
      let dropped = selection.explicit.size - explicit.size;
      let range = selection.range;
      if (range?.kind === "residentRows" && (!view.entries.has(range.anchor) || !view.entries.has(range.focus))) {
        // An unordered window's range covers only resident rows between two
        // resident ends; without an end there is no "between" left.
        dropped += 1;
        range = null;
      }
      if (dropped > 0) {
        selection = { ...selection, explicit, range };
        announce({ kind: "selectionReduced", count: dropped });
      }
    }
  };

  /* -------------------------------------------------------------- intents */

  const gesture = (fn: () => void) => {
    if (!running || halted) return;
    notice = null;
    fn();
    reconcile();
  };

  const intents: StorageBrowserIntents = {
    toggleDirectory: (directoryKey, displayId) => gesture(() => {
      const key = childDirectoryKey(directoryKey, displayId);
      if (expanded.has(key)) {
        collapseSubtree(key);
        return;
      }
      const entry = committedEntry(directoryKey, displayId);
      if (!entry || entry.directoryBindingEpoch === undefined) return;
      if (records.size >= MAX_OBSERVED_DIRECTORIES) {
        announce({ kind: "tooManyFolders", limit: MAX_OBSERVED_DIRECTORIES });
        return;
      }
      expanded.set(key, entry.name.display);
      gestures.add(key);
      recoveries.delete(key);
    }),
    showMore: (directoryKey) => gesture(() => advance(directoryKey, "next")),
    showEarlier: (directoryKey) => gesture(() => advance(directoryKey, "earlier")),
    refresh: (directoryKey) => gesture(() => {
      const record = records.get(directoryKey);
      if (!record) return;
      if (record.phase === "failed") {
        retryDirectory(record);
        return;
      }
      record.gesture = { freshness: "explicitRetry", activation: "activateForBrowsing" };
    }),
    reconnect: () => gesture(() => {
      const record = records.get(STORAGE_BROWSER_ROOT);
      if (!record) return;
      if (record.phase === "failed") retryDirectory(record);
      else record.gesture = { freshness: "reconcile", activation: "activateForBrowsing" };
    }),
    retry: (directoryKey) => gesture(() => {
      const record = records.get(directoryKey);
      if (record?.phase === "failed") retryDirectory(record);
    }),
    focusEntry: (next) => {
      if (!running || halted) return;
      if (next?.directoryKey === focus?.directoryKey && next?.displayId === focus?.displayId) return;
      focus = next;
      reconcile();
    },
    select: (directoryKey, displayId, mode) => gesture(() => select(directoryKey, displayId, mode)),
    clearSelection: () => gesture(() => { selection = null; }),
    setVisibleDirectories: (keys) => {
      const next = new Set(keys);
      if (next.size === visible.size && [...next].every((key) => visible.has(key))) return;
      visible = next;
      if (running && !halted) reconcile();
    },
    openSelection: (directoryKey, displayId) => {
      const record = records.get(directoryKey);
      const projection = record?.projection;
      if (!record?.lease || !projection?.view?.entries.has(displayId)) return null;
      return {
        kind: "currentNameBinding",
        view: { lease: record.lease, epoch: viewEpoch(projection) },
        displayId,
      };
    },
  };

  const retryDirectory = (record: DirectoryRecord) => {
    records.delete(record.key);
    recoveries.delete(record.key);
    gestures.add(record.key);
  };

  const advance = (directoryKey: StorageBrowserDirectoryKey, direction: "next" | "earlier") => {
    const record = records.get(directoryKey);
    const navigation = record?.projection?.status?.navigation;
    if (!record || record.advancing || record.lease === null || !navigation) return;
    if (direction === "next" ? !navigation.next : !navigation.anchor) return;
    record.advancing = true;
    record.navigationFailure = null;
    channel.enqueue({
      kind: "advance",
      build: (requestSequence) => {
        const projection = record.projection;
        const now = projection?.status?.navigation;
        if (!current(record) || !projection || record.lease === null || !now) {
          record.advancing = false;
          return null;
        }
        const epoch = viewEpoch(projection);
        const cursor = now.next;
        const anchor = now.anchor;
        if (direction === "next" ? !cursor : !anchor) {
          record.advancing = false;
          return null;
        }
        return {
          kind: "advance",
          request: {
            requestSequence,
            view: { lease: record.lease, epoch },
            intent: direction === "next"
              ? { kind: "next", cursor: cursor! }
              : { kind: "atAnchor", viewEpoch: epoch, anchor: anchor! },
          },
        };
      },
      settle: (result) => {
        record.advancing = false;
        if (!current(record)) return;
        if (result.kind === "exhausted") return halt("sequenceExhausted");
        if (result.kind === "failed") record.navigationFailure = { kind: "transport" };
        else if (result.outcome.kind === "refused") {
          const refusal = result.outcome.refusal;
          if (refusal.kind === "ownerEpochGone") return halt("ownerEpochGone");
          if (leaseGone(refusal)) loseLease(record);
          else record.navigationFailure = { kind: "refused", refusal };
        }
        reconcile();
      },
    });
  };

  const select = (directoryKey: StorageBrowserDirectoryKey, displayId: BrowserDisplayId, mode: StorageBrowserSelectMode) => {
    const projection = records.get(directoryKey)?.projection;
    const view = projection?.view;
    if (!view?.entries.has(displayId)) return;
    const own = selection?.directoryKey === directoryKey ? selection : null;
    if (mode === "replace" || own === null) {
      selection = { directoryKey, explicit: new Set([displayId]), anchor: displayId, range: null };
      return;
    }
    if (mode === "extend") {
      const anchor = own.anchor !== null && view.entries.has(own.anchor) ? own.anchor : displayId;
      selection = {
        directoryKey,
        explicit: new Set(),
        anchor,
        range: rangeBetween(view, projection!.status?.navigation.comparator ?? "noGlobalOrder", anchor, displayId),
      };
      return;
    }
    // Toggle refines a range into the resident rows it covers, then flips one.
    const explicit = new Set(own.explicit);
    if (own.range) {
      for (const id of view.order) if (rangeCovers(own.range, view.entries.get(id)!, view.order)) explicit.add(id);
    }
    if (explicit.has(displayId)) explicit.delete(displayId);
    else explicit.add(displayId);
    if (explicit.size > MAX_BROWSER_PIN_INTENTS) {
      announce({ kind: "selectionLimit", limit: MAX_BROWSER_PIN_INTENTS });
      return;
    }
    selection = { directoryKey, explicit, anchor: displayId, range: null };
  };

  /* ------------------------------------------------------------ lifecycle */

  return {
    ...intents,
    deliver,
    getSnapshot,
    subscribe: (listener) => {
      listeners.add(listener);
      return () => { listeners.delete(listener); };
    },
    start: () => {
      if (running) return;
      running = true;
      unsubscribe = port.subscribe(deliver);
      reconcile();
    },
    dispose: () => {
      if (!running) return;
      running = false;
      unsubscribe?.();
      unsubscribe = null;
      for (const record of [...records.values()]) {
        records.delete(record.key);
        if (record.lease === null || halted) continue;
        leases.delete(record.lease);
        rememberReleased(record.lease);
        enqueueRelease({ lease: record.lease, epoch: record.projection?.epoch ?? 1 });
      }
      dropUnclaimed();
      changed();
    },
  };
}

function directoryView(record: DirectoryRecord): StorageBrowserDirectory {
  return {
    key: record.key,
    parentKey: record.parentKey,
    phase: record.phase,
    projection: record.projection,
    failure: record.failure,
    advancing: record.advancing,
    navigationFailure: record.navigationFailure,
    updateFailure: record.updateFailure,
  };
}

function depth(key: StorageBrowserDirectoryKey) {
  let count = 0;
  for (const character of key) if (character === "/") count += 1;
  return count;
}

/* ---------------------------------------------------------------- ranges */

/**
 * The range between two resident rows. An ordered source with anchors on
 * both rows selects their key interval; anything else selects the resident
 * rows between them.
 */
function rangeBetween(
  view: NonNullable<BrowserProjection["view"]>,
  comparator: BrowserComparator,
  anchorId: BrowserDisplayId,
  focusId: BrowserDisplayId,
): StorageBrowserRange {
  const anchor = view.entries.get(anchorId)!;
  const focus = view.entries.get(focusId)!;
  if (comparator !== "noGlobalOrder" && anchor.projectionAnchor && focus.projectionAnchor) {
    return { kind: "orderedKeys", comparator, anchor: endpointOf(anchor), focus: endpointOf(focus) };
  }
  return { kind: "residentRows", anchor: anchorId, focus: focusId };
}

function endpointOf(entry: BrowserEntry): StorageBrowserRangeEndpoint {
  return { displayId: entry.displayId, rawHex: entry.name.rawHex, facet: entry.facet };
}

/**
 * Whether a row lies in a range. An ordered range compares raw names with
 * the source's own comparator (HDFS orders bytes as Java signed bytes, S3
 * general buckets as unsigned UTF-8): rows strictly between the two keys, and
 * the two end keys themselves. A row sharing an end's name under another
 * facet is not implied — an object's coverage never covers its same-name
 * prefix. A resident range covers rows between its ends in window order.
 */
export function rangeCovers(
  range: StorageBrowserRange,
  entry: BrowserEntry,
  order: readonly BrowserDisplayId[],
): boolean {
  if (range.kind === "residentRows") {
    const first = order.indexOf(range.anchor);
    const last = order.indexOf(range.focus);
    const index = order.indexOf(entry.displayId);
    if (first < 0 || last < 0 || index < 0) return false;
    return index >= Math.min(first, last) && index <= Math.max(first, last);
  }
  const [low, high] = compareRawHex(range.comparator, range.anchor.rawHex, range.focus.rawHex) <= 0
    ? [range.anchor, range.focus]
    : [range.focus, range.anchor];
  const sameKey = (end: StorageBrowserRangeEndpoint) => end.rawHex === entry.name.rawHex && end.facet === entry.facet;
  if (sameKey(low) || sameKey(high)) return true;
  return compareRawHex(range.comparator, low.rawHex, entry.name.rawHex) < 0
    && compareRawHex(range.comparator, entry.name.rawHex, high.rawHex) < 0;
}

/**
 * Compare two complete raw names, given as lowercase continuous hex, in a
 * source's byte order. Unsigned order is the hex text's own order (two
 * fixed-width digits a byte); Java signed order flips each byte's top bit
 * first, so 0x80–0xff sort before ASCII as Hadoop's comparator has them.
 */
export function compareRawHex(
  comparator: Exclude<BrowserComparator, "noGlobalOrder">,
  left: string,
  right: string,
): number {
  if (comparator === "utf8UnsignedBytes") return left < right ? -1 : left > right ? 1 : 0;
  const length = Math.min(left.length, right.length);
  for (let index = 0; index < length; index += 2) {
    const a = Number.parseInt(left.slice(index, index + 2), 16) ^ 0x80;
    const b = Number.parseInt(right.slice(index, index + 2), 16) ^ 0x80;
    if (a !== b) return a < b ? -1 : 1;
  }
  return left.length === right.length ? 0 : left.length < right.length ? -1 : 1;
}

/**
 * A range in wire form for the lease's current view, or `null` when it
 * cannot be named there: an ordered range needs both end keys resident with
 * native anchors (it stays selected locally either way).
 */
function wireRange(range: StorageBrowserRange, view: NonNullable<BrowserProjection["view"]>): BrowserRangeSelection | null {
  const viewEpoch = view.version.epoch;
  if (range.kind === "residentRows") {
    const first = view.order.indexOf(range.anchor);
    const last = view.order.indexOf(range.focus);
    if (first < 0 || last < 0) return null;
    return {
      kind: "residentRows",
      viewEpoch,
      first: first <= last ? range.anchor : range.focus,
      last: first <= last ? range.focus : range.anchor,
    };
  }
  const anchorOf = (end: StorageBrowserRangeEndpoint) => {
    const byId = view.entries.get(end.displayId);
    const entry = byId && byId.name.rawHex === end.rawHex && byId.facet === end.facet
      ? byId
      : [...view.entries.values()].find((item) => item.name.rawHex === end.rawHex && item.facet === end.facet);
    return entry?.projectionAnchor ?? null;
  };
  const anchor = anchorOf(range.anchor);
  const focus = anchorOf(range.focus);
  return anchor && focus ? { kind: "orderedKeys", viewEpoch, anchor, focus } : null;
}

/* ------------------------------------------------------------------- hook */

const NO_SUBSCRIPTION = () => () => {};
const NO_SNAPSHOT = () => null;

export interface StorageBrowserHandle extends StorageBrowserIntents {
  readonly snapshot: StorageBrowserSnapshot;
}

/**
 * One Root's Storage Browser for the Explorer, or `null` without a port or a
 * Root. The controller outlives re-renders and is released with its Root.
 */
export function useStorageBrowser(
  port: StorageBrowserPort | null,
  rootId: string | null,
): StorageBrowserHandle | null {
  const controller = useMemo(() => (
    port !== null && rootId !== null && BROWSER_REFERENCE.test(rootId)
      ? createStorageBrowserController({ port, rootId, windowRows: evidenceWindowRows() })
      : null
  ), [port, rootId]);
  useEffect(() => {
    if (!controller) return;
    controller.start();
    return () => controller.dispose();
  }, [controller]);
  // The same reading serves server rendering, so a Workbench rendered to
  // markup (the shell's tests do) is unaffected by the projection's presence.
  const read = controller ? controller.getSnapshot : NO_SNAPSHOT;
  const snapshot = useSyncExternalStore(controller ? controller.subscribe : NO_SUBSCRIPTION, read, read);
  return useMemo(() => (
    controller && snapshot ? { ...controller, snapshot } : null
  ), [controller, snapshot]);
}
