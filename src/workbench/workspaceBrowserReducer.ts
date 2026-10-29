/**
 * One Storage Browser lease's projection, as the WebView applies it
 * (ADR-0235 decision 8; complete design §9).
 *
 * Native sends a bounded window of one observed directory as `Snapshot`,
 * `Patch`, `Status` and `ResetRequired` events, each stamped with its lease,
 * epoch and sequence. This module is the pure half of receiving them: it
 * decides which event applies, keeps the old view (marked stale) while a
 * segmented snapshot is still arriving, and records what the delivery
 * protocol owes native — an acknowledgement of an applied view boundary, or
 * one latched reset request — as state. It sends nothing itself:
 * `useStorageBrowser` reads that state after each transition, so an ACK can
 * only ever follow the reducer having applied a view, never a message merely
 * reaching the bridge.
 *
 * The rules mirror native's own pure checks in
 * `workspace_browser/contract.rs` (`validate_patch_base`,
 * `validate_status_target`, `validate_ack`):
 *
 * - an older epoch, and a sequence at or below the last one consumed, are
 *   ignored, so a duplicate or late event changes nothing;
 * - a Patch applies only contiguously and on its exact base; anything that
 *   breaks the chain marks the projection desynchronized, keeps the view on
 *   screen, and latches one reset — only a fresh snapshot can be applied
 *   after that;
 * - a Status applies only to the committed content it names, so a delayed
 *   Status about an older view never overwrites a newer one, and a Status
 *   during a segmented snapshot describes the old view, never the staged one;
 * - Begin and Chunk are never acknowledgeable, and neither is a Status while a
 *   snapshot is pending or after one aborted.
 *
 * The committed view holds exactly the rows native retains: a Patch's `order`
 * is the complete window, so a row native evicts or withdraws leaves this
 * state too instead of accumulating as history.
 */
import type {
  BrowserDisplayId,
  BrowserEntry,
  BrowserEvent,
  BrowserLeaseId,
  BrowserPatch,
  BrowserRemoval,
  BrowserResetId,
  BrowserResetReason,
  BrowserSnapshot,
  BrowserSnapshotId,
  BrowserStatus,
  BrowserViewRef,
  BrowserViewStatus,
  BrowserViewVersion,
} from "../generated/wire/types";
import { MAX_BROWSER_EVENT_ROWS } from "./storageBrowserWire";

/** Committed projection content: exactly the rows native retains, in its order. */
export interface BrowserCommittedView {
  /** The epoch and sequence of the event that committed this content. */
  readonly version: BrowserViewVersion;
  readonly order: readonly BrowserDisplayId[];
  readonly entries: ReadonlyMap<BrowserDisplayId, BrowserEntry>;
}

/** A segmented snapshot between Begin and End; never shown until End validates. */
export interface BrowserStagedSnapshot {
  readonly epoch: number;
  readonly snapshotId: BrowserSnapshotId;
  readonly totalRows: number;
  readonly totalEncodedBytes: number;
  readonly chunks: number;
  /**
   * The next Chunk ordinal expected. Ordinals count from zero: the frozen
   * wire types `ordinal` as an unbounded `u32` without naming its first
   * value, so WP2's producer must agree (recorded as an open contract point).
   */
  readonly nextOrdinal: number;
  readonly receivedBytes: number;
  readonly entries: readonly BrowserEntry[];
  readonly status: BrowserViewStatus;
}

/**
 * The one reset this lease is waiting on. It is latched once: further
 * ResetRequired events, gaps or refusals while it is held change nothing, so
 * a slow WebView never queues a stream of resets. A snapshot committed in a
 * later epoch is the end of the handshake and clears it. A fresh snapshot in
 * the same epoch also clears a WebView-detected latch whose request never
 * left, and a refused or failed one: it is the view the reset would bring.
 */
export interface BrowserResetLatch {
  /** The stream epoch the latch was raised in. */
  readonly epoch: number;
  readonly reason: BrowserResetReason;
  /** Native's own latch, echoed in the request; absent for a WebView-detected gap. */
  readonly resetId: BrowserResetId | null;
  readonly origin: "native" | "webview";
  /**
   * `pending` still has to be sent; `sent` and `accepted` wait for the new
   * epoch; `refused` and `failed` wait for an explicit retry, never a resend.
   */
  readonly phase: "pending" | "sent" | "accepted" | "refused" | "failed";
}

export interface BrowserProjection {
  readonly lease: BrowserLeaseId;
  /** The event-stream epoch; a reset starts a fresh one. */
  readonly epoch: number;
  /**
   * The last event of `epoch` consumed in order, refused ones included; a
   * Patch's base is checked against it. 0 before the first.
   */
  readonly applied: number;
  /**
   * The last event of `epoch` this projection actually applied — a commit,
   * an applied Status, a snapshot segment or a latched reset, never a refused
   * one. A reset request reports it; 0 before any.
   */
  readonly lastApplied: number;
  /** Null until the first snapshot commits. */
  readonly view: BrowserCommittedView | null;
  /**
   * The status of the committed content, or of the observation before any
   * content has committed. A pending snapshot's status is staged, not here.
   */
  readonly status: BrowserViewStatus | null;
  readonly staging: BrowserStagedSnapshot | null;
  /** A segmented snapshot aborted and nothing has committed since. */
  readonly aborted: boolean;
  /**
   * The event chain broke (a gap, a base mismatch or incoherent content):
   * the old view stays readable, and only a fresh snapshot can be applied.
   */
  readonly desynchronized: boolean;
  readonly reset: BrowserResetLatch | null;
  /** The highest applied atomic view boundary in `epoch`; 0 for none. */
  readonly acknowledgeable: number;
  /** The highest boundary of `epoch` native has acknowledged receiving; 0 for none. */
  readonly acknowledged: number;
  /**
   * The removals the last applied Patch made, kept only so the Explorer can
   * say why a row it was showing, focusing or expanding went away. Bounded
   * by one event's rows and replaced by every commit.
   */
  readonly lastRemovals: readonly BrowserRemoval[];
}

/** What one event did; tests and diagnostics read it, the Explorer does not. */
export type BrowserEventOutcome =
  | { readonly kind: "applied"; readonly effect: BrowserAppliedEffect }
  | { readonly kind: "ignored"; readonly reason: BrowserIgnoredReason }
  | { readonly kind: "refused"; readonly reason: BrowserRefusedReason };

export type BrowserAppliedEffect =
  | "snapshot"
  | "snapshotBegin"
  | "snapshotChunk"
  | "snapshotEnd"
  | "snapshotAborted"
  | "patch"
  | "status"
  | "resetRequired";

export type BrowserIgnoredReason =
  /** Another lease's event. */
  | "foreignLease"
  /** An epoch this projection has already left. */
  | "staleEpoch"
  /** A sequence already consumed: a duplicate or a late arrival. */
  | "duplicate"
  /** A later epoch whose opening snapshot this projection has not seen. */
  | "unopenedEpoch"
  /** Desynchronized: only a fresh snapshot can be applied. */
  | "awaitingSnapshot"
  /** An abort naming a snapshot that is not being staged. */
  | "unknownSnapshot"
  /** ResetRequired while a reset is already latched. */
  | "resetAlreadyLatched";

export type BrowserRefusedReason =
  | "sequenceGap"
  | "patchBase"
  | "invalidPatch"
  | "invalidSnapshot"
  /** A Status about content older than the committed view: never overwrites it. */
  | "staleStatus"
  /** A Status about content this projection never committed. */
  | "statusAhead";

export interface BrowserEventResult {
  readonly state: BrowserProjection;
  readonly outcome: BrowserEventOutcome;
}

/** A new observation's projection, from its `observed` receipt. */
export function createBrowserProjection(view: BrowserViewRef): BrowserProjection {
  return {
    lease: view.lease,
    epoch: view.epoch,
    applied: 0,
    view: null,
    status: null,
    staging: null,
    aborted: false,
    desynchronized: false,
    reset: null,
    acknowledgeable: 0,
    acknowledged: 0,
    lastApplied: 0,
    lastRemovals: [],
  };
}

/**
 * Apply one decoded event. `encodedBytes` is the UTF-8 length of the event's
 * encoded envelope, which a segmented snapshot declares in total and the
 * receiver checks exactly.
 */
export function applyBrowserEvent(
  state: BrowserProjection,
  event: BrowserEvent,
  encodedBytes: number,
): BrowserEventResult {
  const result = consumeBrowserEvent(state, event, encodedBytes);
  // What was applied is in the epoch the state now has; nothing else counts.
  return result.outcome.kind === "applied"
    ? { state: { ...result.state, lastApplied: event.sequence }, outcome: result.outcome }
    : result;
}

function consumeBrowserEvent(
  state: BrowserProjection,
  event: BrowserEvent,
  encodedBytes: number,
): BrowserEventResult {
  if (event.lease !== state.lease) return ignored(state, "foreignLease");
  if (event.epoch < state.epoch) return ignored(state, "staleEpoch");
  const body = event.body;
  // A complete snapshot, or the Begin of a segmented one, needs no base: it
  // replaces the window, so it is the one event that can follow a gap.
  const opening = body.kind === "snapshot"
    && (body.snapshot.kind === "complete" || body.snapshot.kind === "begin")
    ? body.snapshot
    : null;

  if (event.epoch > state.epoch) {
    // A reset starts a new epoch with a snapshot, or with a Status that still
    // describes the retained old view (`validate_status_target` allows it).
    // The old view stays on screen — for a segmented snapshot until End —
    // while every late event of the old epoch is now ignored.
    const opensWithStatus = body.kind === "status" && event.sequence === 1;
    if (opening === null && !opensWithStatus) {
      return ignored(desynchronize(state, "sequenceGap"), "unopenedEpoch");
    }
    const opened: BrowserProjection = {
      ...state,
      epoch: event.epoch,
      applied: 0,
      lastApplied: 0,
      staging: null,
      desynchronized: false,
      acknowledgeable: 0,
      acknowledged: 0,
    };
    if (opening !== null) return applySnapshot(opened, event, opening, encodedBytes);
    if (body.kind === "status") return applyStatus(opened, event, body.status);
  }

  if (event.sequence <= state.applied) return ignored(state, "duplicate");
  if (opening !== null) return applySnapshot(state, event, opening, encodedBytes);
  if (state.desynchronized) return ignored(state, "awaitingSnapshot");
  if (event.sequence !== state.applied + 1) {
    // Nothing after a gap can be trusted to apply on what this WebView has:
    // keep the view, drop any half-staged snapshot, and ask once for a new one.
    return refused(desynchronize(state, "sequenceGap"), "sequenceGap");
  }

  switch (body.kind) {
    case "snapshot":
      return applySnapshot(state, event, body.snapshot, encodedBytes);
    case "patch":
      return applyPatch(state, event, body.patch);
    case "status":
      return applyStatus(state, event, body.status);
    case "resetRequired": {
      const consumed = { ...state, applied: event.sequence };
      if (state.reset !== null) {
        // A WebView-detected reset not yet sent adopts native's latch so the
        // one request echoes it; anything further is not queued again.
        const adopt = state.reset.phase === "pending" && state.reset.resetId === null;
        return ignored(adopt
          ? { ...consumed, reset: { ...state.reset, resetId: body.reset.resetId, origin: "native" } }
          : consumed, "resetAlreadyLatched");
      }
      return applied(latchReset(consumed, body.reset.reason, body.reset.resetId, "native"), "resetRequired");
    }
  }
}

function applySnapshot(
  state: BrowserProjection,
  event: BrowserEvent,
  snapshot: BrowserSnapshot,
  encodedBytes: number,
): BrowserEventResult {
  const consumed: BrowserProjection = { ...state, applied: event.sequence };
  switch (snapshot.kind) {
    case "complete": {
      const view = committedView(event, snapshot.window.entries.map((entry) => entry.displayId), snapshot.window.entries);
      if (!view) return refused(desynchronize(consumed, "invalidProjection"), "invalidSnapshot");
      return applied(commit(consumed, event, view, snapshot.window.status, []), "snapshot");
    }
    case "begin": {
      // A declaration no ordered set of chunks can satisfy is refused at once.
      if (snapshot.totalRows > snapshot.chunks * MAX_BROWSER_EVENT_ROWS) {
        return refused(desynchronize(consumed, "invalidProjection"), "invalidSnapshot");
      }
      return applied({
        ...consumed,
        desynchronized: false,
        staging: {
          epoch: event.epoch,
          snapshotId: snapshot.snapshotId,
          totalRows: snapshot.totalRows,
          totalEncodedBytes: snapshot.totalEncodedBytes,
          chunks: snapshot.chunks,
          nextOrdinal: 0,
          receivedBytes: 0,
          entries: [],
          status: snapshot.status,
        },
      }, "snapshotBegin");
    }
    case "chunk": {
      const staging = consumed.staging;
      if (staging === null || staging.snapshotId !== snapshot.snapshotId || staging.epoch !== event.epoch) {
        return refused(desynchronize(consumed, "invalidProjection"), "invalidSnapshot");
      }
      if (snapshot.ordinal !== staging.nextOrdinal) {
        return refused(desynchronize(consumed, snapshot.ordinal > staging.nextOrdinal
          ? "sequenceGap" : "invalidProjection"), "invalidSnapshot");
      }
      const rows = staging.entries.length + snapshot.entries.length;
      const bytes = staging.receivedBytes + encodedBytes;
      if (snapshot.ordinal >= staging.chunks || rows > staging.totalRows || bytes > staging.totalEncodedBytes) {
        return refused(desynchronize(consumed, "invalidProjection"), "invalidSnapshot");
      }
      return applied({
        ...consumed,
        staging: {
          ...staging,
          nextOrdinal: staging.nextOrdinal + 1,
          receivedBytes: bytes,
          entries: [...staging.entries, ...snapshot.entries],
        },
      }, "snapshotChunk");
    }
    case "end": {
      const staging = consumed.staging;
      if (staging === null || staging.snapshotId !== snapshot.snapshotId || staging.epoch !== event.epoch) {
        return refused(desynchronize(consumed, "invalidProjection"), "invalidSnapshot");
      }
      const complete = staging.nextOrdinal === staging.chunks
        && staging.entries.length === staging.totalRows
        && staging.receivedBytes === staging.totalEncodedBytes;
      const view = complete
        ? committedView(event, staging.entries.map((entry) => entry.displayId), staging.entries)
        : null;
      if (!view) return refused(desynchronize(consumed, "invalidProjection"), "invalidSnapshot");
      return applied(commit(consumed, event, view, staging.status, []), "snapshotEnd");
    }
    case "aborted": {
      if (consumed.staging?.snapshotId !== snapshot.snapshotId) return ignored(consumed, "unknownSnapshot");
      // The old view is still the newest content this WebView has; it stays,
      // marked stale, and one reset asks native for a view to replace it.
      return applied(latchReset({ ...consumed, staging: null, aborted: true }, "snapshotAborted", null, "webview"),
        "snapshotAborted");
    }
  }
}

function applyPatch(state: BrowserProjection, event: BrowserEvent, patch: BrowserPatch): BrowserEventResult {
  const consumed: BrowserProjection = { ...state, applied: event.sequence };
  // A Patch never targets a staged snapshot, and it needs content to patch.
  if (state.staging !== null || state.view === null) {
    return refused(desynchronize(consumed, "invalidProjection"), "invalidPatch");
  }
  if (patch.baseSequence !== state.applied) {
    return refused(desynchronize(consumed, "invalidProjection"), "patchBase");
  }
  const entries = new Map(state.view.entries);
  const removed = new Set<BrowserDisplayId>();
  for (const removal of patch.removals) {
    if (removed.has(removal.displayId) || !entries.delete(removal.displayId)) {
      return refused(desynchronize(consumed, "invalidProjection"), "invalidPatch");
    }
    removed.add(removal.displayId);
  }
  const upserted = new Set<BrowserDisplayId>();
  for (const entry of patch.upserts) {
    if (upserted.has(entry.displayId) || removed.has(entry.displayId)) {
      return refused(desynchronize(consumed, "invalidProjection"), "invalidPatch");
    }
    upserted.add(entry.displayId);
    entries.set(entry.displayId, entry);
  }
  // `order` is the complete retained window: it names every row exactly once.
  if (!orderMatches(patch.order, entries)) {
    return refused(desynchronize(consumed, "invalidProjection"), "invalidPatch");
  }
  const view: BrowserCommittedView = {
    version: { epoch: event.epoch, sequence: event.sequence },
    order: patch.order,
    entries,
  };
  return applied(commit(consumed, event, view, patch.status, patch.removals), "patch");
}

function applyStatus(state: BrowserProjection, event: BrowserEvent, status: BrowserStatus): BrowserEventResult {
  const consumed: BrowserProjection = { ...state, applied: event.sequence };
  const order = compareViewVersions(status.committedView ?? null, state.view?.version ?? null);
  if (order < 0) return refused(consumed, "staleStatus");
  if (order > 0) return refused(desynchronize(consumed, "invalidProjection"), "statusAhead");
  // A Status describes the committed content only, never a staged snapshot,
  // and is an acknowledgeable boundary only outside a pending or aborted one.
  const boundary = state.view !== null && state.staging === null && !state.aborted;
  return applied({
    ...consumed,
    status: status.state,
    acknowledgeable: boundary ? event.sequence : state.acknowledgeable,
  }, "status");
}

function commit(
  state: BrowserProjection,
  event: BrowserEvent,
  view: BrowserCommittedView,
  status: BrowserViewStatus,
  removals: readonly BrowserRemoval[],
): BrowserProjection {
  const fresh = event.body.kind === "snapshot";
  // A view committed in a later epoch ends the reset handshake. A fresh
  // snapshot in the same epoch is also exactly what a WebView-detected reset
  // would have asked for, so one whose request has not left is dropped.
  // Native's own latch always completes its handshake.
  const reset = state.reset === null
    || state.reset.epoch < event.epoch
    || (fresh && (state.reset.phase === "refused" || state.reset.phase === "failed"
      || (state.reset.origin === "webview" && state.reset.phase === "pending")))
    ? null
    : state.reset;
  return {
    ...state,
    view,
    status,
    staging: null,
    aborted: false,
    desynchronized: false,
    reset,
    acknowledgeable: event.sequence,
    lastRemovals: removals,
  };
}

function committedView(
  event: BrowserEvent,
  order: readonly BrowserDisplayId[],
  rows: readonly BrowserEntry[],
): BrowserCommittedView | null {
  const entries = new Map<BrowserDisplayId, BrowserEntry>();
  for (const entry of rows) {
    if (entries.has(entry.displayId)) return null;
    entries.set(entry.displayId, entry);
  }
  return { version: { epoch: event.epoch, sequence: event.sequence }, order, entries };
}

function orderMatches(order: readonly BrowserDisplayId[], entries: ReadonlyMap<BrowserDisplayId, BrowserEntry>) {
  if (order.length !== entries.size) return false;
  const seen = new Set<BrowserDisplayId>();
  for (const id of order) {
    if (seen.has(id) || !entries.has(id)) return false;
    seen.add(id);
  }
  return true;
}

/**
 * Order two committed-view versions; `null` is "before any view committed".
 * Status targeting compares versions exactly, so equal means the same content.
 */
export function compareViewVersions(left: BrowserViewVersion | null, right: BrowserViewVersion | null): number {
  if (left === null || right === null) return left === right ? 0 : left === null ? -1 : 1;
  if (left.epoch !== right.epoch) return left.epoch < right.epoch ? -1 : 1;
  if (left.sequence !== right.sequence) return left.sequence < right.sequence ? -1 : 1;
  return 0;
}

function desynchronize(state: BrowserProjection, reason: BrowserResetReason): BrowserProjection {
  return latchReset({ ...state, staging: null, desynchronized: true }, reason, null, "webview");
}

function latchReset(
  state: BrowserProjection,
  reason: BrowserResetReason,
  resetId: BrowserResetId | null,
  origin: BrowserResetLatch["origin"],
): BrowserProjection {
  if (state.reset !== null) return state;
  return { ...state, reset: { epoch: state.epoch, reason, resetId, origin, phase: "pending" } };
}

function applied(state: BrowserProjection, effect: BrowserAppliedEffect): BrowserEventResult {
  return { state, outcome: { kind: "applied", effect } };
}

function ignored(state: BrowserProjection, reason: BrowserIgnoredReason): BrowserEventResult {
  return { state, outcome: { kind: "ignored", reason } };
}

function refused(state: BrowserProjection, reason: BrowserRefusedReason): BrowserEventResult {
  return { state, outcome: { kind: "refused", reason } };
}

/**
 * The view boundary still owed an acknowledgement, or `null`. It never
 * exceeds what this WebView applied, so it never exceeds what native sent.
 */
export function pendingAcknowledgement(state: BrowserProjection): number | null {
  return state.acknowledgeable > state.acknowledged ? state.acknowledgeable : null;
}

/** Native acknowledged `sequence` of `epoch`; a receipt from a left epoch changes nothing. */
export function noteAcknowledged(state: BrowserProjection, epoch: number, sequence: number): BrowserProjection {
  if (epoch !== state.epoch || sequence <= state.acknowledged || sequence > state.acknowledgeable) return state;
  return { ...state, acknowledged: sequence };
}

/**
 * Latch a reset the WebView itself needs, such as after its transport
 * reconnected. Like every latch, it does nothing while one is already held.
 */
export function requestReprojection(state: BrowserProjection, reason: BrowserResetReason): BrowserProjection {
  return latchReset(state, reason, null, "webview");
}

/** The latched reset left in a request; it is not sent twice. */
export function noteResetSent(state: BrowserProjection): BrowserProjection {
  return state.reset?.phase === "pending" ? { ...state, reset: { ...state.reset, phase: "sent" } } : state;
}

/**
 * The reset request's settlement. Acceptance waits for the new epoch's
 * snapshot; a refusal or a failed transport waits for an explicit retry, so
 * the latch never turns into a loop of requests.
 */
export function noteResetSettled(
  state: BrowserProjection,
  outcome: "accepted" | "refused" | "failed",
): BrowserProjection {
  if (state.reset === null || state.reset.phase !== "sent") return state;
  return { ...state, reset: { ...state.reset, phase: outcome } };
}

/**
 * What a reset request reports as applied: the last event of the current
 * epoch this projection actually applied, never one it refused; 0 for none.
 */
export function lastAppliedSequence(state: BrowserProjection): number {
  return state.lastApplied;
}

/** The committed rows, in native's window order. */
export function projectionRows(state: BrowserProjection): readonly BrowserEntry[] {
  const view = state.view;
  if (view === null) return [];
  return view.order.map((id) => view.entries.get(id)!);
}

/**
 * Why the rows on screen may be behind native, or `null` when they are the
 * newest committed content. Shown as an "updating" fact, never as protocol.
 */
export function projectionStaleness(state: BrowserProjection): "snapshotPending" | "resetPending" | null {
  if (state.staging !== null) return "snapshotPending";
  if (state.desynchronized || state.aborted || state.reset !== null) return "resetPending";
  return null;
}
