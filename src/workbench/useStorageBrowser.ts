/**
 * The Storage Browser's WebView controller (ADR-0235 decisions 7–8; complete
 * design §§4, 9): one Explorer Root's observations, kept as projections by
 * `workspaceBrowserReducer`, driven through an injected port.
 *
 * The port is the transport and nothing else (`storageBrowserCommands.ts`);
 * every receipt and event it returns is proven by `storageBrowserWire.ts`.
 * WP7 implements the port over Tauri commands and a Channel; until then the
 * Browser Mock drives it (`storageBrowserMock.ts`), which proves presentation
 * only.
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
 * - **Coalesced commands under backpressure.** Each lease has at most one
 *   update, one ACK, one reset and one advance waiting. A command class the
 *   channel refuses as full blocks this controller's further commands of that
 *   class until the channel reports room; nothing is retried inside the pass
 *   that was refused.
 * - **ACK after application.** An acknowledgement is only ever the
 *   reducer's applied view boundary, sent after the reducer applied it, one
 *   in flight per lease and never beyond what was received.
 * - **A cursor leaves once.** An advance stays busy from the moment it is
 *   asked for — waiting for room in the channel if it must — until native has
 *   moved past the cursor or anchor it spent (a new cursor, a new committed
 *   view) or refused it.
 * - **Bounded retention.** Projections hold exactly native's retained window;
 *   events for a lease whose receipt has not arrived wait in a small buffer;
 *   released leases' late events are dropped; at most
 *   `MAX_OBSERVED_DIRECTORIES` directories are observed at once.
 *
 * Nothing here interprets a token, cursor or anchor: they are opaque values
 * echoed back to the lease that issued them, and none reaches ordinary UI.
 */
import { useEffect, useMemo, useSyncExternalStore } from "react";
import { storageBrowserFirstWindowPerformance, type StorageBrowserFirstWindowDiagnostics, type StorageBrowserFirstWindowToken } from "../performance/storageBrowserPerformance";
import type {
  BrowserActivationIntent,
  BrowserCommandRefusal,
  BrowserDisplayId,
  BrowserFreshnessDemand,
  BrowserInterest,
  BrowserLeaseId,
  BrowserObserveRequest,
  BrowserOpenSelection,
  BrowserPins,
  BrowserQuery,
  BrowserRemovalReason,
  BrowserRootId,
  BrowserViewRef,
  BrowserViewVersion,
} from "../generated/wire/types";
import { evidenceWindowRows } from "../evidenceWindow";
import { MAX_BROWSER_SNAPSHOT_BYTES, MAX_BROWSER_SNAPSHOT_ROWS } from "../generated/wire/constants";
import {
  commandChannel,
  type QueuedCommand,
  type SentCommand,
  type StorageBrowserPort,
} from "./storageBrowserCommands";
import {
  rangeBetween,
  rangeCovers,
  windowPositions,
  wireRange,
  type StorageBrowserRange,
} from "./storageBrowserRanges";
import {
  BROWSER_REFERENCE,
  decodeBrowserEvent,
  MAX_BROWSER_EVENT_BYTES,
  MAX_BROWSER_EVENT_ROWS,
  MAX_BROWSER_PIN_INTENTS,
  type CommandResult,
  type DecodedBrowserEvent,
} from "./storageBrowserWire";
import {
  applyBrowserEvent,
  compareViewVersions,
  createBrowserProjection,
  lastAppliedSequence,
  noteAcknowledged,
  noteResetSent,
  noteResetSettled,
  pendingAcknowledgement,
  type BrowserCommittedView,
  type BrowserProjection,
} from "./workspaceBrowserReducer";

export type { StorageBrowserPort } from "./storageBrowserCommands";
export type { StorageBrowserRange, StorageBrowserRangeEndpoint } from "./storageBrowserRanges";

/*
 * WebView-side bounds. They are this controller's own retention limits, not
 * BrowserPolicy values: D8 sets native's window, resident and pin budgets.
 */
/** Directories observed at once; expanding past it is refused, never evicting anything. */
export const MAX_OBSERVED_DIRECTORIES = 64;
/** Events held for a lease whose observe receipt has not arrived yet. */
// The wire also bounds the number of chunks by MAX_BROWSER_SNAPSHOT_ROWS.
// Retain a complete first transaction and its control envelopes before receipt.
const MAX_UNCLAIMED_EVENTS = MAX_BROWSER_SNAPSHOT_ROWS + 4;
const MAX_UNCLAIMED_BYTES = MAX_BROWSER_SNAPSHOT_BYTES + 4 * MAX_BROWSER_EVENT_BYTES;
/** Released leases whose late events are dropped rather than buffered. */
const MAX_RELEASED_LEASES = 64;
/**
 * Releases waiting for room in a full control class. Past it the oldest is
 * given up: native retires that lease with its owner or document (WP7).
 */
const MAX_PENDING_RELEASES = 64;
/** Unasked re-observations of a directory whose lease native retired, in a row. */
const LEASE_RECOVERY_ATTEMPTS = 1;
/** And in all, until the reader asks again: a lease lost after each recovery cannot loop. */
const MAX_LEASE_RECOVERIES = 8;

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
  /** An advance (Show more / Show earlier) is on its way or awaits its window. */
  readonly advancing: boolean;
  readonly navigationFailure: StorageBrowserFailure | null;
  /** The last pins/interest update was refused, for example at the pin limit. */
  readonly updateFailure: StorageBrowserFailure | null;
}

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
  /** Optional diagnostics only: never consulted for a command or projection decision. */
  readonly firstWindowPerformance?: StorageBrowserFirstWindowDiagnostics;
}

interface DirectoryRecord {
  readonly key: StorageBrowserDirectoryKey;
  readonly parentKey: StorageBrowserDirectoryKey | null;
  readonly displayId: BrowserDisplayId | null;
  /** The child binding this observation was opened on; null for the Root. */
  readonly bindingEpoch: number | null;
  phase: StorageBrowserDirectory["phase"];
  lease: BrowserLeaseId | null;
  projection: BrowserProjection | null;
  /** Presentation only while a replacement Root is authorizing; never ACKed or opened. */
  retainedProjection: BrowserProjection | null;
  failure: StorageBrowserFailure | null;
  /** The parent version a stale-view refusal answered; a newer one retries. */
  failedAgainst: BrowserViewVersion | null;
  /**
   * An observe whose receipt was lost twice. The next retry re-sends it
   * unchanged under its original sequence, so a lease native did create is
   * adopted rather than orphaned by a second observation. Any answer but
   * another lost reply ends it: RetryWindowExpired or PayloadConflict means
   * the receipt is gone or the request never arrived, and observing anew
   * follows; every other answer is that request's own outcome.
   */
  lostObserve: SentCommand | null;
  /** The pins and interest last sent, as a comparable key. */
  requested: string | null;
  /** A view epoch native refused an update for as stale; nothing is resent until it changes. */
  staleUpdateEpoch: number | null;
  updateQueued: boolean;
  /** A gesture the next update carries: a refresh or a reconnect. */
  gesture: { readonly freshness: BrowserFreshnessDemand; readonly activation: BrowserActivationIntent } | null;
  updateFailure: StorageBrowserFailure | null;
  advancing: boolean;
  /** What a sent advance spent, and the view it was read from: busy until native moves past it. */
  advanceSent: { readonly direction: "next" | "earlier"; readonly token: string; readonly version: BrowserViewVersion | null } | null;
  /** An advance the channel had no room for: kept, shown busy, sent with the next room. */
  advanceWaiting: "next" | "earlier" | null;
  navigationFailure: StorageBrowserFailure | null;
  acknowledging: boolean;
  /** `${epoch}:${sequence}` of an ACK that failed; it is not sent again. */
  acknowledgementFailed: string | null;
  resetting: boolean;
}

interface DesiredDirectory {
  readonly key: StorageBrowserDirectoryKey;
  readonly parentKey: StorageBrowserDirectoryKey | null;
  readonly displayId: BrowserDisplayId | null;
  readonly bindingEpoch: number | null;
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
  const pendingReleases: BrowserViewRef[] = [];
  const unclaimed: DecodedBrowserEvent[] = [];
  let unclaimedBytes = 0;
  const expanded = new Map<StorageBrowserDirectoryKey, string>();
  /** Directories whose next observation is a browsing gesture. */
  const gestures = new Set<StorageBrowserDirectoryKey>();
  const recoveries = new Map<StorageBrowserDirectoryKey, number>();
  const recoveryTotals = new Map<StorageBrowserDirectoryKey, number>();
  /** Command classes the channel refused as full; they wait for its room. */
  const blocked = { data: false, control: false };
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
  let rebindingProjection: BrowserProjection | null = null;
  let notifyScheduled = false;
  let firstWindowStarted = false;
  let firstWindowInitialSent = false;
  let firstWindowTentative = false;
  let firstWindowObserved = false;
  let firstWindowAccepted = false;
  let firstWindowToken: StorageBrowserFirstWindowToken | undefined;
  const cancelFirstWindow = (code: "requestCanceled" | "requestFailed" | "publicationRejected" | "admissionRejected" = "requestCanceled", outcome: "failed" | "canceled" = "canceled") => {
    const token = firstWindowToken;
    firstWindowToken = undefined;
    try { if (token) options.firstWindowPerformance?.cancel(token, code, outcome); } catch { /* Diagnostic only. */ }
  };
  const beginFirstWindow = (record: DirectoryRecord, activation: BrowserActivationIntent, initialObserve = false) => {
    if (record.key !== STORAGE_BROWSER_ROOT) return;
    const firstObserve = initialObserve && !firstWindowInitialSent;
    if (initialObserve) firstWindowInitialSent = true;
    if (firstWindowStarted || firstWindowObserved || (!firstObserve && activation !== "activateForBrowsing")
      || (record.projection?.view?.entries.size ?? 0) > 0 || record.retainedProjection !== null || rebindingProjection !== null) return;
    // Native Open/continuation may already activate a fresh Root while its
    // frontend Observe correctly preserves activation. This grants no access.
    firstWindowStarted = true;
    firstWindowTentative = activation === "preserveActivation";
    try { firstWindowToken = options.firstWindowPerformance?.begin(); } catch { /* Diagnostic only. */ }
  };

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

  /* ------------------------------------------------------------- channel */

  /**
   * Queue a command, or report that it was not queued. A full class blocks
   * this controller's further commands of that class until the channel has
   * room again, and nothing settles inside this call: a refused update or
   * reset cannot re-enter the pass that refused it.
   */
  const enqueue = (command: QueuedCommand): boolean => {
    const kind = command.control ? "control" : "data";
    if (blocked[kind]) return false;
    const result = channel.enqueue({ ...command, confirmationFailed(view, failure) {
      const key = leases.get(view.lease);
      const record = key === undefined ? undefined : records.get(key);
      if (!record || !current(record) || record.projection?.epoch !== view.epoch) return;
      fail(record, failure);
      changed();
    } });
    if (result === "queued") return true;
    if (result === "exhausted") {
      halt("sequenceExhausted");
      return false;
    }
    blocked[kind] = true;
    channel.whenRoom(command.control, () => {
      blocked[kind] = false;
      if (command.control) flushReleases();
      if (running && !halted) reconcile();
      else changed();
    });
    return false;
  };

  /* ------------------------------------------------------------- desired */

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
    flushReleases();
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
      ensureWaitingAdvance(record);
    }
    for (const key of [...recoveries.keys()]) if (!desired.has(key)) recoveries.delete(key);
    for (const key of [...recoveryTotals.keys()]) if (!desired.has(key)) recoveryTotals.delete(key);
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
    phase: "observing",
    lease: null,
    projection: null,
    retainedProjection: want.key === STORAGE_BROWSER_ROOT ? rebindingProjection : null,
    failure: null,
    failedAgainst: null,
    lostObserve: null,
    requested: null,
    staleUpdateEpoch: null,
    updateQueued: false,
    gesture: null,
    updateFailure: null,
    advancing: false,
    advanceSent: null,
    advanceWaiting: null,
    navigationFailure: null,
    acknowledging: false,
    acknowledgementFailed: null,
    resetting: false,
  });

  const current = (record: DirectoryRecord) => records.get(record.key) === record && running && !halted;

  const startObservation = (want: DesiredDirectory) => {
    const record = newRecord(want);
    records.set(want.key, record);
    const activation: BrowserActivationIntent = gestures.has(want.key) ? "activateForBrowsing" : "preserveActivation";
    if (enqueueObservation(record, want, activation, null)) gestures.delete(want.key);
    // Refused for room: the next reconcile after the channel has room tries again.
    else if (records.get(want.key) === record) records.delete(want.key);
  };

  /**
   * Queue a new observation, or `replay` one whose receipt was lost twice.
   * Events for its lease may overtake the receipt; while any observation is
   * on its way they wait in a small buffer.
   */
  const enqueueObservation = (
    record: DirectoryRecord,
    want: DesiredDirectory,
    activation: BrowserActivationIntent,
    replay: SentCommand | null,
  ): boolean => {
    let settled = false;
    const finish = () => {
      if (settled) return;
      settled = true;
      observesInFlight -= 1;
      if (observesInFlight === 0) dropUnclaimed();
    };
    observesInFlight += 1;
    const queued = enqueue({
      kind: "observe",
      control: false,
      ...(replay ? { replay } : {}),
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
        beginFirstWindow(record, activation, true);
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
      settle: (result, sent) => {
        try {
          settleObservation(record, result, sent, replay !== null);
        } finally {
          // After the receipt claimed its buffered events, never before.
          finish();
        }
        reconcile();
      },
      stale: () => !current(record),
      discard: finish,
    });
    if (!queued && !settled) {
      settled = true;
      observesInFlight -= 1;
    }
    return queued;
  };

  const settleObservation = (
    record: DirectoryRecord,
    result: CommandResult,
    sent: SentCommand | null,
    replayed: boolean,
  ) => {
    const outcome = result.kind === "receipt" ? result.outcome : null;
    if (!current(record)) {
      // Native created a lease nobody wants any more.
      if (outcome?.kind === "observed") enqueueRelease(outcome.view);
      return;
    }
    if (result.kind === "exhausted") return halt("sequenceExhausted");
    if (result.kind === "failed") {
      // Twice lost: native may hold a lease under this sequence. A retry asks
      // its replay window with the same request first.
      if (sent) record.lostObserve = sent;
      return fail(record, { kind: "transport" });
    }
    // Any answer but another lost reply settles the replay: the original
    // request's fate is now known, so it is never re-sent again.
    record.lostObserve = null;
    if (outcome?.kind === "observed") {
      if (leases.has(outcome.view.lease)) {
        // One lease never backs two directories.
        return fail(record, { kind: "refused", refusal: { kind: "invalidRequest" } });
      }
      record.phase = "observed";
      record.failure = null;
      record.lease = outcome.view.lease;
      record.projection = createBrowserProjection(outcome.view);
      // The observation itself expressed this interest with no pins.
      record.requested = JSON.stringify([interestOf(record.key), NO_PINS]);
      leases.set(outcome.view.lease, record.key);
      claimUnclaimed(record);
    } else if (outcome?.kind === "refused") {
      if (outcome.refusal.kind === "ownerEpochGone") return halt("ownerEpochGone");
      if (replayed && (outcome.refusal.kind === "retryWindowExpired" || outcome.refusal.kind === "payloadConflict")) {
        // Native no longer keeps that receipt, or the sequence carried another
        // request (the lost one never arrived, and a later command was aligned
        // onto its number): observe anew, as the gesture that asked for the
        // retry. A lease the lost request may still have created is native's
        // to retire with its owner (WP7).
        records.delete(record.key);
        gestures.add(record.key);
        return;
      }
      fail(record, { kind: "refused", refusal: outcome.refusal });
      if (outcome.refusal.kind === "staleViewEpoch" && record.parentKey) {
        record.failedAgainst = records.get(record.parentKey)?.projection?.view?.version ?? null;
      }
    }
  };

  const fail = (record: DirectoryRecord, failure: StorageBrowserFailure) => {
    if (record.key === STORAGE_BROWSER_ROOT) cancelFirstWindow("requestFailed", "failed");
    record.phase = "failed";
    record.failure = failure;
  };

  const releaseRecord = (record: DirectoryRecord) => {
    if (record.key === STORAGE_BROWSER_ROOT) cancelFirstWindow();
    records.delete(record.key);
    if (record.lease === null) return;
    leases.delete(record.lease);
    enqueueRelease({ lease: record.lease, epoch: record.projection?.epoch ?? 1 });
  };

  const releaseCommand = (view: BrowserViewRef): QueuedCommand => ({
    kind: "release",
    control: true,
    build: (requestSequence) => ({ kind: "release", request: { requestSequence, view } }),
    // Releasing is best effort: a lease native already retired is released.
    settle: (result) => { if (result.kind === "exhausted") halt("sequenceExhausted"); },
    stale: () => false,
    discard: () => {},
  });

  const enqueueRelease = (view: BrowserViewRef) => {
    rememberReleased(view.lease);
    if (pendingReleases.length > 0 || !enqueue(releaseCommand(view))) {
      if (halted === "sequenceExhausted") return;
      pendingReleases.push(view);
      if (pendingReleases.length > MAX_PENDING_RELEASES) pendingReleases.shift();
    }
  };

  /** Releases that met a full control class leave, in order, as room appears. */
  const flushReleases = () => {
    while (pendingReleases.length > 0 && halted !== "sequenceExhausted") {
      if (!enqueue(releaseCommand(pendingReleases[0]))) return;
      pendingReleases.shift();
    }
  };

  const rememberReleased = (lease: BrowserLeaseId) => {
    if (released.includes(lease)) return;
    released.push(lease);
    if (released.length > MAX_RELEASED_LEASES) released.shift();
  };

  /** Native retired this lease; observe its directory again, unasked, within bounds. */
  const loseLease = (record: DirectoryRecord) => {
    if (!current(record)) return;
    if (record.key === STORAGE_BROWSER_ROOT) cancelFirstWindow();
    records.delete(record.key);
    if (record.lease !== null) {
      leases.delete(record.lease);
      rememberReleased(record.lease);
    }
    const attempts = (recoveries.get(record.key) ?? 0) + 1;
    const total = (recoveryTotals.get(record.key) ?? 0) + 1;
    recoveries.set(record.key, attempts);
    recoveryTotals.set(record.key, total);
    if (attempts > LEASE_RECOVERY_ATTEMPTS || total > MAX_LEASE_RECOVERIES) {
      const placeholder = newRecord(record);
      fail(placeholder, { kind: "refused", refusal: { kind: "expiredLease" } });
      records.set(record.key, placeholder);
    }
  };

  const halt = (reason: StorageBrowserHalt) => {
    if (halted) return;
    halted = reason;
    cancelFirstWindow();
    records.clear();
    rebindingProjection = null;
    leases.clear();
    pendingReleases.length = 0;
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

  const pinsOf = (record: DirectoryRecord, view: BrowserCommittedView | null): BrowserPins => {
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

  /** Pins and interest as a comparable key; the IDs it names fix the view they belong to. */
  const updateKey = (record: DirectoryRecord) => {
    const projection = record.projection;
    if (!projection) return "";
    return JSON.stringify([interestOf(record.key), pinsOf(record, projection.view)]);
  };

  const ensureUpdate = (record: DirectoryRecord) => {
    const projection = record.projection;
    if (record.phase !== "observed" || record.updateQueued || !projection) return;
    if (record.gesture === null
      && (updateKey(record) === record.requested || record.staleUpdateEpoch === viewEpoch(projection))) return;
    let sentEpoch: number | null = null;
    // Marked before queueing (its build may run at once) and undone if refused.
    record.updateQueued = true;
    const queued = enqueue({
      kind: "observe",
      control: false,
      build: (requestSequence) => {
        const now = record.projection;
        if (!current(record) || !now || record.lease === null) {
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
        const epoch = viewEpoch(now);
        sentEpoch = epoch;
        if (gesture) beginFirstWindow(record, gesture.activation);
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
            pins: pinsOf(record, now.view),
          },
        };
      },
      settle: (result) => {
        record.updateQueued = false;
        if (!current(record)) return;
        if (result.kind === "exhausted") return halt("sequenceExhausted");
        if (result.kind === "failed") {
          if (record.key === STORAGE_BROWSER_ROOT) cancelFirstWindow("requestFailed", "failed");
          record.updateFailure = { kind: "transport" };
        } else if (result.outcome.kind === "refused") {
          if (record.key === STORAGE_BROWSER_ROOT) cancelFirstWindow("requestFailed", "failed");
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
      stale: () => !current(record),
      discard: () => { record.updateQueued = false; },
    });
    if (!queued) record.updateQueued = false;
  };

  /* --------------------------------------------------------- delivery */

  const ensureAcknowledgement = (record: DirectoryRecord) => {
    const projection = record.projection;
    if (!projection || record.acknowledging || record.lease === null) return;
    const sequence = pendingAcknowledgement(projection);
    if (sequence === null || record.acknowledgementFailed === `${projection.epoch}:${sequence}`) return;
    let sent: { epoch: number; sequence: number } | null = null;
    record.acknowledging = true;
    const queued = enqueue({
      kind: "acknowledge",
      control: true,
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
      stale: () => !current(record),
      discard: () => { record.acknowledging = false; },
    });
    if (!queued) record.acknowledging = false;
  };

  const ensureReset = (record: DirectoryRecord) => {
    const projection = record.projection;
    if (!projection || record.resetting || projection.reset?.phase !== "pending" || record.lease === null) return;
    record.resetting = true;
    const queued = enqueue({
      kind: "reset",
      control: true,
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
      stale: () => !current(record),
      discard: () => { record.resetting = false; },
    });
    if (!queued) record.resetting = false;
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
    const result = applyBrowserEvent(before, decoded.event, decoded.encodedBytes);
    const after = result.state;
    record.projection = after;
    if (record.key === STORAGE_BROWSER_ROOT && result.outcome.kind === "applied"
      && after.status?.root.kind === "notActivated" && firstWindowTentative && !firstWindowObserved) {
      cancelFirstWindow("admissionRejected");
      firstWindowStarted = false;
      firstWindowTentative = false;
      // Only a later explicit activation can start another bounded attempt.
      // Passive lease replacement cannot re-arm the initial Observe candidate.
    }
    // Even a successful empty listing is already observed: a later ordinary
    // Refresh cannot become a first-window sample merely by gaining rows.
    if (record.key === STORAGE_BROWSER_ROOT && result.outcome.kind === "applied"
      && after.status?.root.kind === "active" && after.status.freshness.state.kind === "observed") firstWindowObserved = true;
    // A complete committed data window, not the initial empty activation shell.
    // Patch and segmented End are equally valid reducer commit boundaries.
    if (firstWindowToken && record.key === STORAGE_BROWSER_ROOT && result.outcome.kind === "applied") {
      if (after.view !== null && after.view.entries.size > 0
        && after.status?.root.kind === "active" && after.status.freshness.state.kind === "observed"
        && record.retainedProjection === null && rebindingProjection === null) {
        firstWindowAccepted = true;
        try { options.firstWindowPerformance?.accepted(firstWindowToken, after.view); } catch { /* Diagnostic only. */ }
      } else if (firstWindowAccepted || firstWindowObserved) cancelFirstWindow("publicationRejected");
    }
    if (after.view !== null && (after.view.entries.size > 0 || after.status?.freshness.state.kind === "observed") && record.retainedProjection !== null) {
      record.retainedProjection = null;
      if (record.key === STORAGE_BROWSER_ROOT) rebindingProjection = null;
    }
    // A recovered lease that delivered a view is a recovery that worked.
    if (before.view === null && after.view !== null) recoveries.delete(record.key);
    if (record.advanceSent && advanceAnswered(record)) endAdvance(record);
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
    const rootRecord = records.get(STORAGE_BROWSER_ROOT);
    if (rootRecord?.phase === "observing" && rootRecord.retainedProjection !== null) return;
    // Different lease Channels can deliver Root status in different orders.
    // A child carries the same native Root state and can reveal rebinding first.
    const root = [...records.values()].map((record) => (record.projection ?? record.retainedProjection)?.status?.root)
      .find((state) => state?.kind === "rebinding" && state.phase === "awaitingActivation")
      ?? (rootRecord?.projection ?? rootRecord?.retainedProjection)?.status?.root;
    if (!rootRecord?.lostObserve && root?.kind === "rebinding" && root.phase === "awaitingActivation") {
      // Old child references belong to the retired binding. The next gesture
      // activates only this Root, then new parent evidence can name children.
      rebindingProjection = rootRecord?.retainedProjection ?? rootRecord?.projection ?? null;
      if (rebindingProjection?.status) {
        // Presentation only: this shared Root fact never becomes an ACK base.
        rebindingProjection = { ...rebindingProjection, status: { ...rebindingProjection.status, root } };
      }
      for (const record of [...records.values()]) releaseRecord(record);
      expanded.clear();
      focus = null;
      selection = null;
      gestures.add(STORAGE_BROWSER_ROOT);
    } else fn();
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
      recoveryTotals.delete(key);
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
    recoveries.delete(record.key);
    recoveryTotals.delete(record.key);
    const lost = record.lostObserve;
    if (lost) {
      // Ask native's replay window for the twice-lost receipt first.
      record.phase = "observing";
      record.failure = null;
      if (!enqueueObservation(record, record, "preserveActivation", lost)) {
        fail(record, { kind: "transport" });
      }
      return;
    }
    releaseRecord(record);
    gestures.add(record.key);
  };

  /** Native has moved past what the advance spent: a new cursor or anchor, or a new view. */
  const advanceAnswered = (record: DirectoryRecord) => {
    const sent = record.advanceSent;
    const projection = record.projection;
    if (!sent || !projection) return true;
    const navigation = projection.view ? projection.status?.navigation : undefined;
    const token = sent.direction === "next" ? navigation?.next : navigation?.anchor;
    return token !== sent.token || compareViewVersions(projection.view?.version ?? null, sent.version) !== 0;
  };

  const endAdvance = (record: DirectoryRecord) => {
    record.advancing = false;
    record.advanceSent = null;
    record.advanceWaiting = null;
  };

  /** The cursor or anchor a listing would advance with now, if its committed content offers one. */
  const advanceToken = (record: DirectoryRecord, direction: "next" | "earlier") => {
    const projection = record.projection;
    const navigation = projection?.view ? projection.status?.navigation : undefined;
    return (direction === "next" ? navigation?.next : navigation?.anchor) ?? null;
  };

  const advance = (directoryKey: StorageBrowserDirectoryKey, direction: "next" | "earlier") => {
    const record = records.get(directoryKey);
    if (!record || record.advancing || record.lease === null || advanceToken(record, direction) === null) return;
    record.advancing = true;
    record.navigationFailure = null;
    // Refused for room, the request is kept and shown busy, and it leaves
    // once the channel has room — never silently dropped.
    if (!enqueueAdvance(record, direction)) record.advanceWaiting = direction;
  };

  /** An advance kept for room: sent when it can be, given up if its cursor went away. */
  const ensureWaitingAdvance = (record: DirectoryRecord) => {
    const direction = record.advanceWaiting;
    if (direction === null) return;
    if (advanceToken(record, direction) === null) {
      endAdvance(record);
      return;
    }
    if (enqueueAdvance(record, direction)) record.advanceWaiting = null;
  };

  const enqueueAdvance = (record: DirectoryRecord, direction: "next" | "earlier"): boolean => {
    return enqueue({
      kind: "advance",
      control: false,
      build: (requestSequence) => {
        const now = record.projection;
        const token = advanceToken(record, direction);
        if (!current(record) || !now || record.lease === null || token === null) {
          endAdvance(record);
          changed();
          return null;
        }
        const epoch = viewEpoch(now);
        record.advanceSent = { direction, token, version: now.view?.version ?? null };
        return {
          kind: "advance",
          request: {
            requestSequence,
            view: { lease: record.lease, epoch },
            intent: direction === "next"
              ? { kind: "next", cursor: token }
              : { kind: "atAnchor", viewEpoch: epoch, anchor: token },
          },
        };
      },
      settle: (result) => {
        if (!current(record)) return;
        if (result.kind === "exhausted") return halt("sequenceExhausted");
        if (result.kind === "receipt" && result.outcome.kind === "advanced") {
          // Accepted is not answered: the spent cursor stays spent until
          // native's next window or cursor arrives (unless it already has).
          if (advanceAnswered(record)) endAdvance(record);
        } else {
          endAdvance(record);
          if (result.kind === "failed") record.navigationFailure = { kind: "transport" };
          else if (result.outcome.kind === "refused") {
            const refusal = result.outcome.refusal;
            if (refusal.kind === "ownerEpochGone") return halt("ownerEpochGone");
            if (leaseGone(refusal)) loseLease(record);
            else record.navigationFailure = { kind: "refused", refusal };
          }
        }
        reconcile();
      },
      stale: () => !current(record),
      discard: () => endAdvance(record),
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
      const positions = windowPositions(view.order);
      for (const id of view.order) if (rangeCovers(own.range, view.entries.get(id)!, positions)) explicit.add(id);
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
      cancelFirstWindow();
      unsubscribe?.();
      unsubscribe = null;
      for (const record of [...records.values()]) {
        records.delete(record.key);
        if (record.lease === null || halted) continue;
        leases.delete(record.lease);
        enqueueRelease({ lease: record.lease, epoch: record.projection?.epoch ?? 1 });
      }
      dropUnclaimed();
      rebindingProjection = null;
      changed();
    },
  };
}

function directoryView(record: DirectoryRecord): StorageBrowserDirectory {
  const retained = record.retainedProjection;
  const latest = record.projection?.status;
  // Presentation keeps old rows explicitly marked Rebinding, while reporting
  // the new generation's failed authorization. ACK/Open still use the separate
  // live projection in the controller, never this retained presentation.
  const projection = retained?.status && latest?.freshness.state.kind === "paused"
    ? { ...retained, status: { ...retained.status, freshness: latest.freshness } }
    : retained ?? record.projection;
  return {
    key: record.key,
    parentKey: record.parentKey,
    phase: record.phase,
    projection,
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
  sourceIdentity?: string,
): StorageBrowserHandle | null {
  const controller = useMemo(() => (
    port !== null && rootId !== null && BROWSER_REFERENCE.test(rootId)
      ? createStorageBrowserController({ port, rootId, windowRows: evidenceWindowRows(), firstWindowPerformance: storageBrowserFirstWindowPerformance })
      : null
  ), [port, rootId, sourceIdentity]);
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
