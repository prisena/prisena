import { describe, expect, test } from "bun:test";
import {
  applyBrowserEvent,
  createBrowserProjection,
  lastAppliedSequence,
  noteAcknowledged,
  noteResetSent,
  noteResetSettled,
  pendingAcknowledgement,
  projectionRows,
  projectionStaleness,
  type BrowserProjection,
} from "../src/workbench/workspaceBrowserReducer";
import type { BrowserEvent } from "../src/generated/wire/types";
import {
  complete,
  encodedBytes,
  entry,
  event,
  patch,
  resetRequired,
  segmented,
  status,
  statusEvent,
} from "./workspace-browser-fixtures";

const LEASE = "lease-1";

function fresh() {
  return createBrowserProjection({ lease: LEASE, epoch: 1 });
}

/** Apply events in order; each one's encoded size is its own JSON's. */
function apply(state: BrowserProjection, ...events: BrowserEvent[]) {
  let current = state;
  for (const item of events) current = applyBrowserEvent(current, item, encodedBytes(item)).state;
  return current;
}

function ids(state: BrowserProjection) {
  return projectionRows(state).map((row) => row.displayId);
}

const paused = status({
  freshness: {
    state: { kind: "paused", issue: { code: "credentialUnavailable", recovery: "awaitCredentialAvailability", message: "locked" } },
    leaseAcquisition: "freshPerOperation",
    calibrationMode: "budgetedWhileActivated",
  },
});

describe("applying Storage Browser events (B09, WebView part)", () => {
  test("a complete snapshot commits its window and is the one acknowledgeable boundary", () => {
    const state = apply(fresh(), event(LEASE, 1, 1, complete([entry("a"), entry("b")])));
    expect(ids(state)).toEqual(["a", "b"]);
    expect(state.view?.version).toEqual({ epoch: 1, sequence: 1 });
    expect(pendingAcknowledgement(state)).toBe(1);
    // Native's receipt moves the acknowledged watermark; nothing more is owed.
    expect(pendingAcknowledgement(noteAcknowledged(state, 1, 1))).toBeNull();
  });

  test("an acknowledgement is never owed past what was applied, nor for a left epoch", () => {
    const state = apply(fresh(), event(LEASE, 1, 1, complete([entry("a")])));
    // A receipt naming more than the applied boundary, or another epoch, changes nothing.
    expect(noteAcknowledged(state, 1, 7).acknowledged).toBe(0);
    expect(noteAcknowledged(state, 2, 1).acknowledged).toBe(0);
    expect(pendingAcknowledgement(state)).toBe(1);
  });

  test("a duplicate or an older sequence is ignored and leaves the state as it was", () => {
    const first = event(LEASE, 1, 1, complete([entry("a")]));
    const second = event(LEASE, 1, 2, patch(1, { upserts: [entry("b")], order: ["a", "b"] }));
    const state = apply(fresh(), first, second);
    for (const late of [first, second]) {
      const result = applyBrowserEvent(state, late, encodedBytes(late));
      expect(result.outcome).toEqual({ kind: "ignored", reason: "duplicate" });
      expect(result.state).toBe(state);
    }
  });

  test("events of an older epoch and of another lease are ignored", () => {
    const state = apply(fresh(), event(LEASE, 3, 1, complete([entry("a")])));
    expect(state.epoch).toBe(3);
    const old = event(LEASE, 2, 9, complete([entry("old")]));
    expect(applyBrowserEvent(state, old, encodedBytes(old)).outcome).toEqual({ kind: "ignored", reason: "staleEpoch" });
    const foreign = event("lease-2", 3, 2, complete([entry("x")]));
    expect(applyBrowserEvent(state, foreign, encodedBytes(foreign)).outcome)
      .toEqual({ kind: "ignored", reason: "foreignLease" });
    expect(ids(state)).toEqual(["a"]);
  });

  test("a patch on its exact base applies; its order is the complete retained window", () => {
    const state = apply(fresh(),
      event(LEASE, 1, 1, complete([entry("a"), entry("b"), entry("c")])),
      event(LEASE, 1, 2, patch(1, {
        upserts: [entry("d"), entry("b", "b renamed")],
        removals: [{ displayId: "a", reason: "windowEvicted" }],
        order: ["b", "c", "d"],
      })));
    expect(ids(state)).toEqual(["b", "c", "d"]);
    expect(state.view?.entries.get("b")?.name.display).toBe("b renamed");
    // The evicted row left the projection; it is not kept as history.
    expect(state.view?.entries.has("a")).toBe(false);
    expect(state.lastRemovals).toEqual([{ displayId: "a", reason: "windowEvicted" }]);
    expect(pendingAcknowledgement(state)).toBe(2);
  });

  test("a patch whose base does not match is not applied and latches one reprojection", () => {
    const before = apply(fresh(),
      event(LEASE, 1, 1, complete([entry("a")])),
      event(LEASE, 1, 2, statusEvent({ epoch: 1, sequence: 1 })));
    // Base 1, but the last applied event (a Status counts) is 2.
    const wrongBase = event(LEASE, 1, 3, patch(1, { upserts: [entry("b")], order: ["a", "b"] }));
    const result = applyBrowserEvent(before, wrongBase, encodedBytes(wrongBase));
    expect(result.outcome).toEqual({ kind: "refused", reason: "patchBase" });
    expect(ids(result.state)).toEqual(["a"]);
    expect(result.state.desynchronized).toBe(true);
    expect(result.state.reset).toMatchObject({ reason: "invalidProjection", origin: "webview", phase: "pending" });
    expect(projectionStaleness(result.state)).toBe("resetPending");
    // Nothing but a fresh snapshot applies until then, and acknowledgement does not move.
    const next = event(LEASE, 1, 4, patch(3, { order: [] }));
    expect(applyBrowserEvent(result.state, next, encodedBytes(next)).outcome)
      .toEqual({ kind: "ignored", reason: "awaitingSnapshot" });
    expect(pendingAcknowledgement(result.state)).toBe(2);
  });

  test("a sequence gap keeps the view, drops a half-staged snapshot and asks once for a new one", () => {
    const base = apply(fresh(), event(LEASE, 1, 1, complete([entry("a")])));
    const staged = apply(base, ...segmented(LEASE, 1, 2, "snap", [[entry("x")], [entry("y")]]).slice(0, 2));
    expect(staged.staging?.nextOrdinal).toBe(1);
    const gap = event(LEASE, 1, 9, statusEvent({ epoch: 1, sequence: 1 }));
    const result = applyBrowserEvent(staged, gap, encodedBytes(gap));
    expect(result.outcome).toEqual({ kind: "refused", reason: "sequenceGap" });
    expect(result.state.staging).toBeNull();
    expect(ids(result.state)).toEqual(["a"]);
    expect(result.state.reset).toMatchObject({ reason: "sequenceGap", phase: "pending" });
  });

  test("an incoherent patch (unknown removal, duplicate order, missing row) is refused whole", () => {
    const base = apply(fresh(), event(LEASE, 1, 1, complete([entry("a"), entry("b")])));
    const cases = [
      patch(1, { removals: [{ displayId: "zzz", reason: "absentInAuthorizedView" }], order: ["a", "b"] }),
      patch(1, { order: ["a", "a"] }),
      patch(1, { upserts: [entry("c")], order: ["a", "b"] }),
      patch(1, { upserts: [entry("a")], removals: [{ displayId: "a", reason: "filtered" }], order: ["b"] }),
    ];
    for (const body of cases) {
      const item = event(LEASE, 1, 2, body);
      const result = applyBrowserEvent(base, item, encodedBytes(item));
      expect(result.outcome).toEqual({ kind: "refused", reason: "invalidPatch" });
      expect(ids(result.state)).toEqual(["a", "b"]);
      expect(result.state.reset?.reason).toBe("invalidProjection");
    }
  });

  test("ResetRequired latches once; later resets are not queued until the new epoch commits", () => {
    let state = apply(fresh(), event(LEASE, 1, 1, complete([entry("a")])));
    state = apply(state, event(LEASE, 1, 2, resetRequired("reset-1")));
    expect(state.reset).toEqual({ epoch: 1, reason: "slowConsumer", resetId: "reset-1", origin: "native", phase: "pending" });
    state = noteResetSent(state);
    const again = event(LEASE, 1, 3, resetRequired("reset-2"));
    const repeated = applyBrowserEvent(state, again, encodedBytes(again));
    expect(repeated.outcome).toEqual({ kind: "ignored", reason: "resetAlreadyLatched" });
    expect(repeated.state.reset).toMatchObject({ resetId: "reset-1", phase: "sent" });
    state = noteResetSettled(repeated.state, "accepted");
    // The view stays readable until the new epoch's snapshot replaces it.
    expect(ids(state)).toEqual(["a"]);
    state = apply(state, event(LEASE, 2, 1, complete([entry("a"), entry("b")])));
    expect(state.reset).toBeNull();
    expect(state.epoch).toBe(2);
    expect(ids(state)).toEqual(["a", "b"]);
    // The new epoch owes only its own boundary.
    expect(pendingAcknowledgement(state)).toBe(1);
    expect(apply(state, event(LEASE, 2, 2, resetRequired("reset-3"))).reset?.resetId).toBe("reset-3");
  });

  test("a WebView-detected reset not yet sent adopts native's latch instead of queueing a second", () => {
    const base = apply(fresh(), event(LEASE, 1, 1, complete([entry("a")])));
    const [begin] = segmented(LEASE, 1, 2, "snap", [[entry("b")]]);
    const aborted = apply(base, begin,
      event(LEASE, 1, 3, { kind: "snapshot", snapshot: { kind: "aborted", snapshotId: "snap", reason: "slowConsumer" } }));
    expect(aborted.reset).toMatchObject({ origin: "webview", resetId: null, phase: "pending" });
    const adopted = apply(aborted, event(LEASE, 1, 4, resetRequired("native-7")));
    expect(adopted.reset).toEqual({ epoch: 1, reason: "snapshotAborted", resetId: "native-7", origin: "native", phase: "pending" });
  });

  test("a fresh same-epoch snapshot repairs a gap whose reset request has not left", () => {
    const base = apply(fresh(), event(LEASE, 1, 1, complete([entry("a")])));
    const gapped = apply(base, event(LEASE, 1, 5, statusEvent({ epoch: 1, sequence: 1 })));
    expect(gapped.reset).toMatchObject({ origin: "webview", resetId: null, phase: "pending" });
    // While desynchronized, events wait for a snapshot; a fresh same-epoch one repairs it.
    const repaired = apply(gapped, event(LEASE, 1, 6, complete([entry("a"), entry("c")])));
    expect(repaired.desynchronized).toBe(false);
    expect(repaired.reset).toBeNull();
    expect(ids(repaired)).toEqual(["a", "c"]);
  });

  test("a segmented snapshot keeps the old view stale until End, then commits atomically", () => {
    const base = apply(fresh(), event(LEASE, 1, 1, complete([entry("old")])));
    const events = segmented(LEASE, 1, 2, "snap", [[entry("a"), entry("b")], [entry("c")]]);
    let state = base;
    for (const item of events.slice(0, -1)) {
      state = apply(state, item);
      expect(ids(state)).toEqual(["old"]);
      expect(projectionStaleness(state)).toBe("snapshotPending");
      // Begin and Chunk are never acknowledgeable.
      expect(pendingAcknowledgement(state)).toBe(1);
    }
    state = apply(state, events.at(-1)!);
    expect(ids(state)).toEqual(["a", "b", "c"]);
    expect(projectionStaleness(state)).toBeNull();
    expect(pendingAcknowledgement(state)).toBe(events.at(-1)!.sequence);
  });

  test("CR-5 layout hints follow the committed status through snapshot and standalone updates", () => {
    const oldStatus = status({ layoutHint: { formats: [{ formatId: "delta", callability: "unsupported" }] } });
    const newStatus = status({ layoutHint: { formats: [{ formatId: "iceberg", callability: "unsupported" }] } });
    const base = apply(fresh(), event(LEASE, 1, 1, complete([entry("old")], oldStatus)));
    const snapshot = segmented(LEASE, 1, 2, "layout-snapshot", [[entry("new")]], newStatus);
    const staging = apply(base, ...snapshot.slice(0, -1));
    expect(staging.status?.layoutHint).toEqual(oldStatus.layoutHint);
    expect(staging.staging?.status.layoutHint).toEqual(newStatus.layoutHint);
    const committed = apply(staging, snapshot[snapshot.length - 1]);
    expect(committed.status?.layoutHint).toEqual(newStatus.layoutHint);
    const stale = event(LEASE, 1, 5, statusEvent({ epoch: 1, sequence: 1 }, oldStatus));
    const refused = applyBrowserEvent(committed, stale, encodedBytes(stale));
    expect(refused.outcome).toEqual({ kind: "refused", reason: "staleStatus" });
    expect(refused.state.status?.layoutHint).toEqual(newStatus.layoutHint);
    const cleared = apply(refused.state, event(LEASE, 1, 6, statusEvent({ epoch: 1, sequence: 4 }, status())));
    expect(cleared.status?.layoutHint).toBeUndefined();
  });

  test("an aborted segmented snapshot keeps the old view and asks for one reset", () => {
    const base = apply(fresh(), event(LEASE, 1, 1, complete([entry("old")])));
    const [begin, chunk] = segmented(LEASE, 1, 2, "snap", [[entry("a")], [entry("b")]]);
    let state = apply(base, begin, chunk);
    state = apply(state, event(LEASE, 1, 4, { kind: "snapshot", snapshot: { kind: "aborted", snapshotId: "snap", reason: "slowConsumer" } }));
    expect(ids(state)).toEqual(["old"]);
    expect(state.staging).toBeNull();
    expect(state.aborted).toBe(true);
    expect(state.reset).toMatchObject({ reason: "snapshotAborted", phase: "pending" });
    // After an abort a Status updates the old view but is no ACK boundary.
    state = apply(state, event(LEASE, 1, 5, statusEvent({ epoch: 1, sequence: 1 }, paused)));
    expect(state.status?.freshness.state.kind).toBe("paused");
    expect(pendingAcknowledgement(state)).toBe(1);
  });

  test("an End whose rows, chunks or encoded bytes differ from the declaration is not committed", () => {
    const base = apply(fresh(), event(LEASE, 1, 1, complete([entry("old")])));
    const events = segmented(LEASE, 1, 2, "snap", [[entry("a")], [entry("b")]]);
    const begin = events[0];
    if (begin.body.kind !== "snapshot" || begin.body.snapshot.kind !== "begin") throw new Error("not a Begin");
    const lying: BrowserEvent = {
      ...begin,
      body: { kind: "snapshot", snapshot: { ...begin.body.snapshot, totalEncodedBytes: begin.body.snapshot.totalEncodedBytes + 1 } },
    };
    const state = apply(base, lying, ...events.slice(1));
    expect(ids(state)).toEqual(["old"]);
    expect(state.reset?.reason).toBe("invalidProjection");
    // A skipped chunk ordinal is a gap in the snapshot, refused at once.
    const skipped = apply(base, events[0], events[2]);
    expect(skipped.staging).toBeNull();
    expect(ids(skipped)).toEqual(["old"]);
  });

  test("a Status never overwrites newer content, and during a snapshot it describes the old view only", () => {
    let state = apply(fresh(),
      event(LEASE, 1, 1, complete([entry("a")])),
      event(LEASE, 1, 2, patch(1, { upserts: [entry("b")], order: ["a", "b"] })));
    // A Status naming the earlier commit is stale, even arriving in order.
    const stale = event(LEASE, 1, 3, statusEvent({ epoch: 1, sequence: 1 }, paused));
    const refused = applyBrowserEvent(state, stale, encodedBytes(stale));
    expect(refused.outcome).toEqual({ kind: "refused", reason: "staleStatus" });
    expect(refused.state.status?.freshness.state.kind).toBe("observed");
    state = refused.state;
    // Begin stages a new status; a Status naming the committed view changes only the old one.
    const [begin] = segmented(LEASE, 1, 4, "snap", [[entry("c")]], status({ root: { kind: "activating" } }));
    state = apply(state, begin, event(LEASE, 1, 5, statusEvent({ epoch: 1, sequence: 2 }, paused)));
    expect(state.status?.freshness.state.kind).toBe("paused");
    expect(state.staging?.status.root.kind).toBe("activating");
    expect(pendingAcknowledgement(state)).toBe(2);
    // A Status about content never committed here is refused, never shown.
    const ahead = event(LEASE, 1, 6, statusEvent({ epoch: 1, sequence: 99 }));
    expect(applyBrowserEvent(state, ahead, encodedBytes(ahead)).outcome).toEqual({ kind: "refused", reason: "statusAhead" });
  });

  test("a Status before any view is applied but owes no acknowledgement", () => {
    const state = apply(fresh(), event(LEASE, 1, 1, statusEvent(null, status({ root: { kind: "activating" } }))));
    expect(state.status?.root.kind).toBe("activating");
    expect(state.view).toBeNull();
    expect(pendingAcknowledgement(state)).toBeNull();
  });

  test("a reset's new epoch replaces the window; the old epoch's late events change nothing", () => {
    let state = apply(fresh(), event(LEASE, 1, 1, complete([entry("a")])));
    state = apply(state, ...segmented(LEASE, 2, 1, "next", [[entry("b")]]).slice(0, 1));
    // Old content stays shown while the new epoch's segmented snapshot arrives.
    expect(ids(state)).toEqual(["a"]);
    expect(state.epoch).toBe(2);
    const late = event(LEASE, 1, 2, patch(1, { upserts: [entry("late")], order: ["a", "late"] }));
    expect(applyBrowserEvent(state, late, encodedBytes(late)).outcome).toEqual({ kind: "ignored", reason: "staleEpoch" });
    // A later epoch that opens with anything but a snapshot cannot be applied.
    const unopened = event(LEASE, 3, 4, patch(3, { order: [] }));
    expect(applyBrowserEvent(state, unopened, encodedBytes(unopened)).outcome)
      .toEqual({ kind: "ignored", reason: "unopenedEpoch" });
  });

  test("window eviction keeps the projection bounded by the retained window, not by history", () => {
    let state = apply(fresh(), event(LEASE, 1, 1, complete(Array.from({ length: 50 }, (_, index) => entry(`r${index}`)))));
    let first = 0;
    for (let sequence = 2; sequence <= 400; sequence += 1) {
      // Each page brings 10 rows and evicts 10: the window stays 50 rows.
      const upserts = Array.from({ length: 10 }, (_, index) => entry(`r${first + 50 + index}`));
      const removals = Array.from({ length: 10 }, (_, index) => ({ displayId: `r${first + index}`, reason: "windowEvicted" as const }));
      first += 10;
      state = apply(state, event(LEASE, 1, sequence, patch(sequence - 1, {
        upserts,
        removals,
        order: Array.from({ length: 50 }, (_, index) => `r${first + index}`),
      })));
    }
    expect(state.view?.entries.size).toBe(50);
    expect(state.view?.order.length).toBe(50);
    expect(state.lastRemovals.length).toBe(10);
    expect(ids(state)[0]).toBe(`r${first}`);
  });

  test("a native snapshot that names one row twice is refused rather than collapsed", () => {
    const item = event(LEASE, 1, 1, complete([entry("a"), entry("a")]));
    const result = applyBrowserEvent(fresh(), item, encodedBytes(item));
    expect(result.outcome).toEqual({ kind: "refused", reason: "invalidSnapshot" });
    expect(result.state.view).toBeNull();
  });
});

describe("what a reset reports and how a new epoch may open", () => {
  test("a reset reports the last event actually applied, never a refused one (P2-1)", () => {
    expect(lastAppliedSequence(fresh())).toBe(0);
    let state = apply(fresh(),
      event(LEASE, 1, 1, complete([entry("a")])),
      event(LEASE, 1, 2, statusEvent({ epoch: 1, sequence: 1 })));
    expect(lastAppliedSequence(state)).toBe(2);
    // A refused Status, Patch or Chunk is consumed but not applied.
    state = apply(state, event(LEASE, 1, 3, statusEvent(null)));
    expect(state.applied).toBe(3);
    expect(lastAppliedSequence(state)).toBe(2);
    state = apply(state, event(LEASE, 1, 4, patch(1, { order: ["a"] })));
    expect(lastAppliedSequence(state)).toBe(2);
    // A new epoch starts the count again.
    state = apply(state, event(LEASE, 2, 1, complete([entry("a")])));
    expect(lastAppliedSequence(state)).toBe(1);
    state = apply(state, ...segmented(LEASE, 3, 1, "s", [[entry("x")], [entry("y")]]).slice(0, 2));
    expect(lastAppliedSequence(state)).toBe(2);
  });

  test("a Status cannot open a new epoch or acknowledge the retained view", () => {
    const base = noteAcknowledged(apply(fresh(), event(LEASE, 1, 1, complete([entry("a")]))), 1, 1);
    const opening = event(LEASE, 2, 1, statusEvent({ epoch: 1, sequence: 1 }, paused));
    const refused = applyBrowserEvent(base, opening, encodedBytes(opening));
    expect(refused.outcome).toEqual({ kind: "ignored", reason: "unopenedEpoch" });
    expect(refused.state.epoch).toBe(1);
    expect(refused.state.applied).toBe(1);
    expect(refused.state.status).toEqual(base.status);
    expect(ids(refused.state)).toEqual(["a"]);
    expect(pendingAcknowledgement(refused.state)).toBeNull();
    expect(refused.state.reset).toMatchObject({ epoch: 1, reason: "sequenceGap", origin: "webview", phase: "pending" });
    expect(refused.state.desynchronized).toBe(true);
  });

  test("an illegal epoch opening recovers through one reset and a Begin", () => {
    const base = noteAcknowledged(apply(fresh(), event(LEASE, 1, 1, complete([entry("a")]))), 1, 1);
    const illegal = event(LEASE, 2, 1, statusEvent({ epoch: 1, sequence: 1 }));
    const refused = apply(base, illegal);
    expect(refused.epoch).toBe(1);
    expect(refused.reset?.reason).toBe("sequenceGap");
    const sent = noteResetSent(refused);
    const repeated = apply(sent, illegal);
    expect(repeated.reset).toEqual(sent.reset);
    expect(pendingAcknowledgement(repeated)).toBeNull();
    const next = apply(repeated, ...segmented(LEASE, 2, 1, "s", [[entry("b")]]));
    expect(ids(next)).toEqual(["b"]);
    expect(next.view?.version).toEqual({ epoch: 2, sequence: 3 });
    expect(next.reset).toBeNull();
    expect(next.desynchronized).toBe(false);
    expect(pendingAcknowledgement(next)).toBe(3);
  });
});
