import { flattenStorageBrowser } from "../src/components/explorer/storageBrowserRows";
import { describe, expect, test } from "bun:test";
import {
  childDirectoryKey,
  createStorageBrowserController,
  MAX_OBSERVED_DIRECTORIES,
  STORAGE_BROWSER_ROOT,
  type StorageBrowserController,
  type StorageBrowserPort,
} from "../src/workbench/useStorageBrowser";
import { compareRawHex, rangeCovers } from "../src/workbench/storageBrowserRanges";
import { projectionRows } from "../src/workbench/workspaceBrowserReducer";
import { flattenStorageBrowser } from "../src/components/explorer/storageBrowserRows";
import {
  complete,
  directoryEntry,
  entry,
  event,
  hex,
  patch,
  resetRequired,
  segmented,
  status,
  statusEvent,
  withNavigation,
} from "./workspace-browser-fixtures";
import { scriptedPort, settle } from "./workspace-browser-port";

const ROOT_LEASE = "lease-1";

function start(port: StorageBrowserPort, windowRows = 50): StorageBrowserController {
  const controller = createStorageBrowserController({ port, rootId: "root-1", windowRows });
  controller.start();
  return controller;
}

function rows(controller: StorageBrowserController, key = STORAGE_BROWSER_ROOT) {
  const projection = controller.getSnapshot().directories.get(key)?.projection;
  return projection ? projectionRows(projection).map((row) => row.displayId) : [];
}

describe("the Storage Browser controller's delivery (B09, WebView part)", () => {
  test("observes the Root as rendering interest, then acknowledges only applied view boundaries", async () => {
    const native = scriptedPort();
    const controller = start(native.port);
    await settle();
    const [observe] = native.of("observe");
    expect(observe.request).toEqual({
      requestSequence: 1,
      root: "root-1",
      directory: { kind: "root" },
      interest: "visibleDirectory",
      activation: "preserveActivation",
      query: { sort: "sourceOrder" },
      freshness: "cachedAllowed",
      windowRows: 50,
      pins: { selected: [], expanded: [] },
    });
    // Begin and Chunk arrive: nothing is acknowledged until End applies.
    const events = segmented(ROOT_LEASE, 1, 1, "s1", [[entry("a"), entry("b")], [entry("c")]]);
    native.emit(...events.slice(0, -1));
    await settle();
    expect(native.of("acknowledge")).toEqual([]);
    expect(rows(controller)).toEqual([]);
    native.emit(events.at(-1)!);
    await settle();
    expect(rows(controller)).toEqual(["a", "b", "c"]);
    const acks = native.of("acknowledge").map((call) => call.request);
    expect(acks).toEqual([{ requestSequence: 2, view: { lease: ROOT_LEASE, epoch: 1 }, sequence: 4 }]);
    controller.dispose();
  });

  test("an ACK never exceeds the highest sequence received, and one is in flight per lease", async () => {
    const native = scriptedPort();
    const controller = start(native.port);
    await settle();
    let release: (() => void) | null = null;
    native.script("acknowledge", (call) => new Promise((resolve) => {
      release = () => resolve(native.accept(call));
    }));
    native.emit(event(ROOT_LEASE, 1, 1, complete([entry("a")])));
    await settle();
    expect(native.of("acknowledge").map((call) => call.request.sequence)).toEqual([1]);
    native.emit(
      event(ROOT_LEASE, 1, 2, patch(1, { upserts: [entry("b")], order: ["a", "b"] })),
      event(ROOT_LEASE, 1, 3, patch(2, { upserts: [entry("c")], order: ["a", "b", "c"] })),
      event(ROOT_LEASE, 1, 4, statusEvent({ epoch: 1, sequence: 3 })),
    );
    await settle();
    // Still one in flight: the later boundaries coalesce instead of queueing.
    expect(native.of("acknowledge").length).toBe(1);
    release!();
    await settle();
    const sequences = native.of("acknowledge").map((call) => call.request.sequence);
    expect(sequences).toEqual([1, 4]);
    expect(Math.max(...sequences)).toBeLessThanOrEqual(4);
    controller.dispose();
  });

  test("a stale-epoch or duplicate event changes nothing and is never acknowledged again", async () => {
    const native = scriptedPort();
    const controller = start(native.port);
    await settle();
    const first = event(ROOT_LEASE, 1, 1, complete([entry("a")]));
    native.emit(first, first, event(ROOT_LEASE, 1, 1, complete([entry("dup")])));
    await settle();
    expect(rows(controller)).toEqual(["a"]);
    expect(native.of("acknowledge").length).toBe(1);
    controller.dispose();
  });

  test("a base mismatch is not applied: one reset asks for a reprojection, then the new epoch is acknowledged", async () => {
    const native = scriptedPort();
    const controller = start(native.port);
    await settle();
    native.emit(
      event(ROOT_LEASE, 1, 1, complete([entry("a")])),
      event(ROOT_LEASE, 1, 2, patch(7, { upserts: [entry("b")], order: ["a", "b"] })),
      event(ROOT_LEASE, 1, 3, patch(2, { upserts: [entry("c")], order: ["a", "c"] })),
      event(ROOT_LEASE, 1, 4, resetRequired("native-1")),
    );
    await settle();
    expect(rows(controller)).toEqual(["a"]);
    const resets = native.of("reset").map((call) => call.request);
    expect(resets).toHaveLength(1);
    // The refused Patch (2) is not reported as applied: the last applied event is the snapshot.
    expect(resets[0]).toMatchObject({ view: { lease: ROOT_LEASE, epoch: 1 }, reason: "invalidProjection", lastAppliedSequence: 1 });
    expect(resets[0].resetId).toBeUndefined();
    native.emit(event(ROOT_LEASE, 2, 1, complete([entry("a"), entry("b"), entry("c")])));
    await settle();
    expect(rows(controller)).toEqual(["a", "b", "c"]);
    expect(native.of("acknowledge").at(-1)?.request).toMatchObject({ view: { lease: ROOT_LEASE, epoch: 2 }, sequence: 1 });
    expect(controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.projection?.reset).toBeNull();
    controller.dispose();
  });

  test("ResetRequired is answered once with native's latch, however often it repeats", async () => {
    const native = scriptedPort();
    const controller = start(native.port);
    await settle();
    native.emit(
      event(ROOT_LEASE, 1, 1, complete([entry("a")])),
      event(ROOT_LEASE, 1, 2, resetRequired("native-1")),
      event(ROOT_LEASE, 1, 3, resetRequired("native-2")),
      event(ROOT_LEASE, 1, 4, resetRequired("native-3")),
    );
    await settle();
    const resets = native.of("reset");
    expect(resets.map((call) => call.request.resetId)).toEqual(["native-1"]);
    expect(resets[0].request.reason).toBe("slowConsumer");
    controller.dispose();
  });

  test("a refused reset waits for an explicit retry instead of looping", async () => {
    const native = scriptedPort();
    const controller = start(native.port);
    await settle();
    native.script("reset", (call) => native.sequenced(call.request.requestSequence,
      { kind: "refused", refusal: { kind: "invalidReset" } }));
    native.emit(event(ROOT_LEASE, 1, 1, complete([entry("a")])), event(ROOT_LEASE, 1, 2, resetRequired()));
    await settle();
    native.emit(event(ROOT_LEASE, 1, 3, resetRequired("again")));
    await settle();
    expect(native.of("reset")).toHaveLength(1);
    expect(controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.projection?.reset?.phase).toBe("refused");
    controller.dispose();
  });

  test("events that arrive before their observe receipt are kept and applied after it", async () => {
    const native = scriptedPort();
    let answer: (() => void) | null = null;
    native.script("observe", (call) => new Promise((resolve) => { answer = () => resolve(native.accept(call)); }));
    const controller = start(native.port);
    await settle();
    native.emit(event(ROOT_LEASE, 1, 1, complete([entry("early")])));
    await settle();
    expect(rows(controller)).toEqual([]);
    answer!();
    await settle();
    expect(rows(controller)).toEqual(["early"]);
    expect(native.of("acknowledge").map((call) => call.request.sequence)).toEqual([1]);
    controller.dispose();
  });

  test("a 42-event first snapshot can arrive before its receipt without losing Begin", async () => {
    const native = scriptedPort();
    let answer: (() => void) | null = null;
    native.script("observe", (call) => new Promise((resolve) => { answer = () => resolve(native.accept(call)); }));
    const controller = start(native.port, 500);
    const chunks = Array.from({ length: 40 }, (_, i) => [entry(`early-${i}`)]);
    const events = segmented(ROOT_LEASE, 1, 1, "early-snapshot", chunks);
    expect(events).toHaveLength(42);
    native.emit(...events);
    await settle();
    expect(rows(controller)).toEqual([]);
    expect(native.of("acknowledge")).toHaveLength(0);
    answer!();
    await settle();
    expect(rows(controller)).toHaveLength(40);
    expect(native.of("reset")).toHaveLength(0);
    expect(native.of("acknowledge").map((call) => call.request.sequence)).toEqual([42]);
    controller.dispose();
  });

  test("rebinding retains the old display through failed authorization without reusing its Open references", async () => {
    const native = scriptedPort();
    const controller = start(native.port);
    await settle();
    native.emit(event(ROOT_LEASE, 1, 1, complete([entry("old")], status({ root: { kind: "rebinding", phase: "awaitingActivation" } }))));
    await settle();
    native.script("observe", (call) => native.sequenced(call.request.requestSequence, {
      kind: "refused", refusal: { kind: "unavailable", issue: { code: "credentialUnavailable", recovery: "awaitCredentialAvailability", message: "credentialUnavailable" } },
    }));
    controller.refresh(STORAGE_BROWSER_ROOT);
    await settle();
    expect(rows(controller)).toEqual(["old"]);
    expect(controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.phase).toBe("failed");
    expect(flattenStorageBrowser(controller.getSnapshot()).filter((row) => row.kind === "entry").map((row) => row.kind === "entry" && row.entry.displayId)).toEqual(["old"]);
    expect(controller.openSelection(STORAGE_BROWSER_ROOT, "old")).toBeNull();
    controller.refresh(STORAGE_BROWSER_ROOT);
    await settle();
    expect(rows(controller)).toEqual(["old"]);
    native.emit(event("lease-2", 1, 1, complete([entry("new")])));
    await settle();
    expect(rows(controller)).toEqual(["new"]);
    controller.dispose();
  });

  test("deferred authorization failure keeps old rows and exposes the new translated recovery", async () => {
    const native = scriptedPort(); const controller = start(native.port);
    await settle();
    native.emit(event(ROOT_LEASE, 1, 1, complete([entry("old")], status({ root: { kind: "rebinding", phase: "awaitingActivation" } }))));
    await settle(); controller.refresh(STORAGE_BROWSER_ROOT); await settle();
    const initial = status();
    native.emit(event("lease-2", 1, 1, complete([], { ...initial, freshness: { ...initial.freshness, state: {
      kind: "paused", issue: { code: "credentialUnavailable", recovery: "awaitCredentialAvailability", message: "credentialUnavailable" },
    } } })));
    await settle();
    expect(rows(controller)).toEqual(["old"]);
    const shown = controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.projection;
    expect(shown?.status?.root.kind).toBe("rebinding");
    expect(shown?.status?.freshness.state).toMatchObject({ kind: "paused", issue: { code: "credentialUnavailable" } });
    expect(controller.openSelection(STORAGE_BROWSER_ROOT, "old")).toBeNull();
    controller.dispose();
  });

  test("a child's earlier rebinding status makes the next gesture reactivate the Root", async () => {
    const native = scriptedPort();
    const controller = start(native.port);
    await settle();
    native.emit(event(ROOT_LEASE, 1, 1, complete([directoryEntry("folder", "folder", 11)])));
    await settle();
    controller.toggleDirectory(STORAGE_BROWSER_ROOT, "folder");
    await settle();
    native.emit(event("lease-2", 1, 1, complete([], status({ root: { kind: "rebinding", phase: "awaitingActivation" } }))));
    await settle();
    controller.refresh(childDirectoryKey(STORAGE_BROWSER_ROOT, "folder"));
    await settle();
    expect(native.of("observe").at(-1)?.request).toMatchObject({ directory: { kind: "root" }, activation: "activateForBrowsing" });
    expect(controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.projection?.status?.root)
      .toEqual({ kind: "rebinding", phase: "awaitingActivation" });
    controller.dispose();
  });

  test("a released lease's late events are dropped, not buffered", async () => {
    const native = scriptedPort();
    const controller = start(native.port);
    await settle();
    native.emit(event(ROOT_LEASE, 1, 1, complete([entry("a")])));
    await settle();
    controller.dispose();
    await settle();
    expect(native.of("release").map((call) => call.request.view.lease)).toEqual([ROOT_LEASE]);
    expect(native.listeners()).toBe(0);
    // Restarting (a StrictMode remount) observes again under a new lease.
    controller.start();
    await settle();
    native.emit(event(ROOT_LEASE, 1, 2, patch(1, { upserts: [entry("late")], order: ["a", "late"] })));
    native.emit(event("lease-2", 1, 1, complete([entry("again")])));
    await settle();
    expect(rows(controller)).toEqual(["again"]);
    controller.dispose();
  });
});

describe("the Storage Browser controller's control commands (B10, WebView part)", () => {
  test("request sequences are monotonic, and a lost reply is replayed with the identical request", async () => {
    const native = scriptedPort();
    native.script("observe", () => { throw new Error("bridge dropped the reply"); });
    const controller = start(native.port);
    await settle();
    const observes = native.of("observe");
    expect(observes).toHaveLength(2);
    expect(observes[1].request).toEqual(observes[0].request);
    native.emit(event(ROOT_LEASE, 1, 1, complete([entry("a")])));
    await settle();
    // Only one lease exists, and the next command takes the next sequence.
    expect(controller.getSnapshot().directories.size).toBe(1);
    expect(native.of("acknowledge")[0].request.requestSequence).toBe(2);
    controller.dispose();
  });

  test("an out-of-order refusal realigns once to the sequence native expects", async () => {
    const native = scriptedPort();
    native.script("observe", (call) => native.sequenced(call.request.requestSequence,
      { kind: "refused", refusal: { kind: "sequenceOutOfOrder", expectedSequence: 7 } }));
    const controller = start(native.port);
    await settle();
    const observes = native.of("observe").map((call) => call.request);
    expect(observes.map((request) => request.requestSequence)).toEqual([1, 7]);
    expect({ ...observes[1], requestSequence: 1 }).toEqual(observes[0]);
    native.emit(event(ROOT_LEASE, 1, 1, complete([entry("a")])));
    await settle();
    expect(native.of("acknowledge")[0].request.requestSequence).toBe(8);
    controller.dispose();
  });

  test("an expired retry window fails the command; it never creates the lease again on its own", async () => {
    const native = scriptedPort();
    native.script("observe", () => { throw new Error("lost"); });
    native.script("observe", (call) => native.sequenced(call.request.requestSequence,
      { kind: "refused", refusal: { kind: "retryWindowExpired" } }));
    const controller = start(native.port);
    await settle();
    const root = controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT);
    expect(root?.phase).toBe("failed");
    expect(root?.failure).toEqual({ kind: "refused", refusal: { kind: "retryWindowExpired" } });
    await settle();
    expect(native.of("observe")).toHaveLength(2);
    // An explicit retry is a gesture: it may activate the Root.
    controller.retry(STORAGE_BROWSER_ROOT);
    await settle();
    const retried = native.of("observe").at(-1)!.request;
    expect(retried.activation).toBe("activateForBrowsing");
    expect(retried.requestSequence).toBe(2);
    controller.dispose();
  });

  test("a receipt that names a lease already in use never becomes a second projection", async () => {
    const native = scriptedPort();
    const controller = start(native.port);
    await settle();
    native.emit(event(ROOT_LEASE, 1, 1, complete([directoryEntry("d1", "docs", 11)])));
    await settle();
    native.script("observe", (call) => native.sequenced(call.request.requestSequence,
      { kind: "observed", view: { lease: ROOT_LEASE, epoch: 1 } }));
    controller.toggleDirectory(STORAGE_BROWSER_ROOT, "d1");
    await settle();
    const child = controller.getSnapshot().directories.get(childDirectoryKey(STORAGE_BROWSER_ROOT, "d1"));
    expect(child?.phase).toBe("failed");
    expect(child?.projection).toBeNull();
    controller.dispose();
  });

  test("sequence exhaustion resolves through the invoking command and stops the controller", async () => {
    const native = scriptedPort();
    native.script("observe", () => ({ kind: "sequenceExhausted" }));
    const controller = start(native.port);
    await settle();
    expect(controller.getSnapshot().halted).toBe("sequenceExhausted");
    expect(controller.getSnapshot().notice).toEqual({ kind: "halted", reason: "sequenceExhausted" });
    controller.refresh(STORAGE_BROWSER_ROOT);
    await settle();
    expect(native.calls).toHaveLength(1);
    controller.dispose();
  });

  test("a receipt echoing another sequence is a transport failure, replayed once", async () => {
    const native = scriptedPort();
    native.script("observe", (call) => native.sequenced(call.request.requestSequence + 5,
      { kind: "observed", view: { lease: "lease-9", epoch: 1 } }));
    const controller = start(native.port);
    await settle();
    expect(native.of("observe").map((call) => call.request.requestSequence)).toEqual([1, 1]);
    expect(controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.phase).toBe("observed");
    controller.dispose();
  });

  test("Show more sends one advance for the cursor, however often it is asked", async () => {
    const native = scriptedPort();
    const controller = start(native.port);
    await settle();
    native.emit(event(ROOT_LEASE, 1, 1, complete([entry("a")], withNavigation(status(), { next: "cursor-1" }))));
    await settle();
    controller.showMore(STORAGE_BROWSER_ROOT);
    controller.showMore(STORAGE_BROWSER_ROOT);
    await settle();
    expect(native.of("advance").map((call) => call.request)).toEqual([{
      requestSequence: 3,
      view: { lease: ROOT_LEASE, epoch: 1 },
      intent: { kind: "next", cursor: "cursor-1" },
    }]);
    controller.dispose();
  });

  test("Show earlier relocates at the window's anchor in the view's epoch", async () => {
    const native = scriptedPort();
    const controller = start(native.port);
    await settle();
    native.emit(event(ROOT_LEASE, 1, 1, complete([entry("m")], withNavigation(status(), { anchor: "anchor-9" }))));
    await settle();
    controller.showEarlier(STORAGE_BROWSER_ROOT);
    await settle();
    expect(native.of("advance")[0].request.intent).toEqual({ kind: "atAnchor", viewEpoch: 1, anchor: "anchor-9" });
    controller.dispose();
  });

  test("Show more stays busy across its receipt until native moves past the spent cursor (P1-2)", async () => {
    const native = scriptedPort();
    const controller = start(native.port);
    await settle();
    const root = () => controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)!;
    native.emit(event(ROOT_LEASE, 1, 1, complete([entry("a")], withNavigation(status(), { next: "cursor-1" }))));
    await settle();
    controller.showMore(STORAGE_BROWSER_ROOT);
    await settle();
    // The receipt has arrived, but the new window has not: the cursor is spent.
    expect(native.of("advance")).toHaveLength(1);
    expect(root().advancing).toBe(true);
    controller.showMore(STORAGE_BROWSER_ROOT);
    await settle();
    expect(native.of("advance")).toHaveLength(1);
    // A Status repeating the same cursor on the same view does not answer it either.
    native.emit(event(ROOT_LEASE, 1, 2, statusEvent({ epoch: 1, sequence: 1 }, withNavigation(status(), { next: "cursor-1" }))));
    await settle();
    controller.showMore(STORAGE_BROWSER_ROOT);
    await settle();
    expect(native.of("advance")).toHaveLength(1);
    // The new window brings the next cursor: the listing may advance again.
    native.emit(event(ROOT_LEASE, 1, 3, patch(2, { upserts: [entry("b")], order: ["a", "b"] },
      withNavigation(status(), { next: "cursor-2" }))));
    await settle();
    expect(root().advancing).toBe(false);
    controller.showMore(STORAGE_BROWSER_ROOT);
    await settle();
    expect(native.of("advance").map((call) => call.request.intent)).toEqual([
      { kind: "next", cursor: "cursor-1" },
      { kind: "next", cursor: "cursor-2" },
    ]);
    controller.dispose();
  });

  test("a refused advance frees the listing at once and says so", async () => {
    const native = scriptedPort();
    const controller = start(native.port);
    await settle();
    native.emit(event(ROOT_LEASE, 1, 1, complete([entry("a")], withNavigation(status(), { next: "cursor-1" }))));
    await settle();
    native.script("advance", (call) => native.sequenced(call.request.requestSequence,
      { kind: "refused", refusal: { kind: "invalidCursor" } }));
    controller.showMore(STORAGE_BROWSER_ROOT);
    await settle();
    const root = controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)!;
    expect(root.advancing).toBe(false);
    expect(root.navigationFailure).toEqual({ kind: "refused", refusal: { kind: "invalidCursor" } });
    controller.dispose();
  });
});

describe("expansion, focus and selection within the declared stable range (B20, WebView part)", () => {
  async function rootWithFolders(entries = [directoryEntry("d1", "docs", 11), entry("f1", "a.parquet"), entry("f2", "b.parquet")]) {
    const native = scriptedPort();
    const controller = start(native.port);
    await settle();
    native.emit(event(ROOT_LEASE, 1, 1, complete(entries)));
    await settle();
    return { native, controller };
  }

  test("expanding observes the child as a gesture and pins the row in its parent; collapsing releases it", async () => {
    const { native, controller } = await rootWithFolders();
    controller.toggleDirectory(STORAGE_BROWSER_ROOT, "d1");
    await settle();
    const child = native.of("observe").find((call) => call.request.directory.kind === "entry")!.request;
    expect(child).toMatchObject({
      directory: { kind: "entry", view: { lease: ROOT_LEASE, epoch: 1 }, displayId: "d1", directoryBindingEpoch: 11 },
      activation: "activateForBrowsing",
      pins: { selected: [], expanded: [] },
    });
    const update = native.of("observe").find((call) => call.request.existing?.lease === ROOT_LEASE)!.request;
    expect(update).toMatchObject({ directory: { kind: "existingObservation" }, activation: "preserveActivation" });
    expect(update.pins.expanded).toEqual(["d1"]);
    controller.toggleDirectory(STORAGE_BROWSER_ROOT, "d1");
    await settle();
    expect(native.of("release").map((call) => call.request.view.lease)).toEqual(["lease-2"]);
    expect(controller.getSnapshot().expanded.size).toBe(0);
    controller.dispose();
  });

  test("expansion and focus survive patches and a reset while their rows stay resident", async () => {
    const { native, controller } = await rootWithFolders();
    controller.toggleDirectory(STORAGE_BROWSER_ROOT, "d1");
    controller.focusEntry({ directoryKey: STORAGE_BROWSER_ROOT, displayId: "f1" });
    await settle();
    native.emit(
      event(ROOT_LEASE, 1, 2, patch(1, { upserts: [entry("f0", "0.parquet")], order: ["f0", "d1", "f1", "f2"] })),
      event(ROOT_LEASE, 1, 3, resetRequired()),
    );
    await settle();
    native.emit(event(ROOT_LEASE, 2, 1, complete([directoryEntry("d1", "docs", 11), entry("f1", "a.parquet")])));
    await settle();
    const snapshot = controller.getSnapshot();
    expect([...snapshot.expanded.keys()]).toEqual([childDirectoryKey(STORAGE_BROWSER_ROOT, "d1")]);
    expect(snapshot.focus).toEqual({ directoryKey: STORAGE_BROWSER_ROOT, displayId: "f1" });
    expect(native.of("release")).toEqual([]);
    expect(snapshot.notice).toBeNull();
    controller.dispose();
  });

  test("an expanded row native stops retaining closes its listing, and the notice says why", async () => {
    const { native, controller } = await rootWithFolders();
    controller.toggleDirectory(STORAGE_BROWSER_ROOT, "d1");
    controller.focusEntry({ directoryKey: STORAGE_BROWSER_ROOT, displayId: "f2" });
    await settle();
    native.emit(event(ROOT_LEASE, 1, 2, patch(1, {
      removals: [{ displayId: "d1", reason: "windowEvicted" }, { displayId: "f2", reason: "absentInAuthorizedView" }],
      order: ["f1"],
    })));
    await settle();
    const snapshot = controller.getSnapshot();
    expect(snapshot.expanded.size).toBe(0);
    expect(native.of("release").map((call) => call.request.view.lease)).toEqual(["lease-2"]);
    expect(snapshot.focus).toBeNull();
    // Both changes are explained; the later one is the notice on screen.
    expect(snapshot.notice).toEqual({ kind: "folderClosed", name: "docs", reason: "windowEvicted" });
    expect(snapshot.noticeSerial).toBe(2);
    controller.dispose();
  });

  test("a replaced directory is observed anew on its new binding and its open subfolders close", async () => {
    const { native, controller } = await rootWithFolders();
    controller.toggleDirectory(STORAGE_BROWSER_ROOT, "d1");
    await settle();
    const childKey = childDirectoryKey(STORAGE_BROWSER_ROOT, "d1");
    native.emit(event("lease-2", 1, 1, complete([directoryEntry("g1", "2025", 21)])));
    await settle();
    controller.toggleDirectory(childKey, "g1");
    await settle();
    expect(controller.getSnapshot().expanded.size).toBe(2);
    native.emit(event(ROOT_LEASE, 1, 2, patch(1, {
      upserts: [directoryEntry("d1", "docs", 12)],
      order: ["d1", "f1", "f2"],
    })));
    await settle();
    const snapshot = controller.getSnapshot();
    expect([...snapshot.expanded.keys()]).toEqual([childKey]);
    expect(snapshot.notice).toEqual({ kind: "folderReplaced", name: "docs" });
    expect(native.of("release").map((call) => call.request.view.lease).sort()).toEqual(["lease-2", "lease-3"]);
    const reobserved = native.of("observe").at(-1)!.request;
    expect(reobserved.directory).toMatchObject({ kind: "entry", displayId: "d1", directoryBindingEpoch: 12 });
    // Restoring an expansion is rendering interest, not a browsing gesture.
    expect(reobserved.activation).toBe("preserveActivation");
    controller.dispose();
  });

  test("an unresolved directory row is not navigable, and expansion past the bound is refused with a notice", async () => {
    const folders = Array.from({ length: MAX_OBSERVED_DIRECTORIES }, (_, index) => directoryEntry(`d${index}`, `dir ${index}`, 100 + index));
    const { controller } = await rootWithFolders([entry("u", "pending", { kind: "directory" }), ...folders]);
    controller.toggleDirectory(STORAGE_BROWSER_ROOT, "u");
    expect(controller.getSnapshot().expanded.size).toBe(0);
    for (const folder of folders) controller.toggleDirectory(STORAGE_BROWSER_ROOT, folder.displayId);
    await settle();
    const snapshot = controller.getSnapshot();
    expect(snapshot.directories.size).toBeLessThanOrEqual(MAX_OBSERVED_DIRECTORIES);
    expect(snapshot.notice).toEqual({ kind: "tooManyFolders", limit: MAX_OBSERVED_DIRECTORIES });
    controller.dispose();
  });

  test("a lost lease is observed again once; lost again before any view, it waits for a retry", async () => {
    const { native, controller } = await rootWithFolders();
    native.script("observe", (call) => native.sequenced(call.request.requestSequence,
      { kind: "refused", refusal: { kind: "expiredLease" } }));
    controller.focusEntry({ directoryKey: STORAGE_BROWSER_ROOT, displayId: "f1" });
    await settle();
    // The pin update met an expired lease: the Root is observed again, unasked.
    const recovered = native.of("observe").at(-1)!.request;
    expect(recovered.directory).toEqual({ kind: "root" });
    expect(recovered.activation).toBe("preserveActivation");
    // The recovered lease is lost too before delivering anything.
    native.script("observe", (call) => native.sequenced(call.request.requestSequence,
      { kind: "refused", refusal: { kind: "unknownLease" } }));
    controller.refresh(STORAGE_BROWSER_ROOT);
    await settle();
    expect(controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.phase).toBe("failed");
    const observes = native.of("observe").length;
    await settle();
    expect(native.of("observe").length).toBe(observes);
    controller.dispose();
  });

  test("a recovery that delivered a view resets the count, within a lifetime bound", async () => {
    const { native, controller } = await rootWithFolders();
    native.script("observe", (call) => native.sequenced(call.request.requestSequence,
      { kind: "refused", refusal: { kind: "expiredLease" } }));
    controller.focusEntry({ directoryKey: STORAGE_BROWSER_ROOT, displayId: "f1" });
    await settle();
    // Each recovered lease delivers a view, then loses its ACK to an unknown lease.
    let recoveries = 0;
    for (let lease = 2; lease <= 20; lease += 1) {
      const root = controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT);
      if (root?.phase !== "observed") break;
      recoveries += 1;
      native.script("acknowledge", (call) => native.sequenced(call.request.requestSequence,
        { kind: "refused", refusal: { kind: "unknownLease" } }));
      native.emit(event(`lease-${lease}`, 1, 1, complete([entry("f1", "a.parquet")])));
      await settle();
    }
    // Recovered repeatedly (the count resets with each delivered view), never without end.
    expect(recoveries).toBe(8);
    expect(controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.phase).toBe("failed");
    controller.dispose();
  });
});

describe("range selection", () => {
  const ordered = [
    entry("a", "alpha", { projectionAnchor: "ka" }),
    entry("c", "charlie", { projectionAnchor: "kc" }),
    entry("e", "echo", { projectionAnchor: "ke" }),
  ];

  function selected(controller: StorageBrowserController) {
    return flattenStorageBrowser(controller.getSnapshot())
      .filter((row) => row.kind === "entry" && row.selected)
      .map((row) => (row.kind === "entry" ? row.entry.displayId : ""));
  }

  test("an ordered source selects an anchor and a key range that covers rows arriving inside it", async () => {
    const native = scriptedPort();
    const controller = start(native.port);
    await settle();
    native.emit(event(ROOT_LEASE, 1, 1, complete(ordered)));
    await settle();
    controller.select(STORAGE_BROWSER_ROOT, "a", "replace");
    controller.select(STORAGE_BROWSER_ROOT, "e", "extend");
    await settle();
    expect(controller.getSnapshot().selection?.range?.kind).toBe("orderedKeys");
    expect(selected(controller)).toEqual(["a", "c", "e"]);
    const pins = native.of("observe").at(-1)!.request.pins;
    expect(pins.range).toEqual({ kind: "orderedKeys", viewEpoch: 1, anchor: "ka", focus: "ke" });
    // A row native lists later inside the key range is selected too; the range
    // does not pin it.
    native.emit(event(ROOT_LEASE, 1, 2, patch(1, {
      upserts: [entry("d", "delta", { projectionAnchor: "kd" })],
      order: ["a", "c", "d", "e"],
    })));
    await settle();
    expect(selected(controller)).toEqual(["a", "c", "d", "e"]);
    // The range survives its anchor row leaving the window.
    native.emit(event(ROOT_LEASE, 1, 3, patch(2, {
      removals: [{ displayId: "a", reason: "windowEvicted" }],
      order: ["c", "d", "e"],
    })));
    await settle();
    expect(selected(controller)).toEqual(["c", "d", "e"]);
    expect(controller.getSnapshot().notice).toBeNull();
    controller.dispose();
  });

  test("an unordered window selects only the resident rows between its ends", async () => {
    const native = scriptedPort();
    const controller = start(native.port);
    await settle();
    const unordered = withNavigation(status(), { comparator: "noGlobalOrder", relocation: "retainedOnly" });
    native.emit(event(ROOT_LEASE, 1, 1, complete([entry("x"), entry("y"), entry("z"), entry("w")], unordered)));
    await settle();
    controller.select(STORAGE_BROWSER_ROOT, "x", "replace");
    controller.select(STORAGE_BROWSER_ROOT, "z", "extend");
    await settle();
    expect(controller.getSnapshot().selection?.range).toEqual({ kind: "residentRows", anchor: "x", focus: "z" });
    expect(selected(controller)).toEqual(["x", "y", "z"]);
    expect(native.of("observe").at(-1)!.request.pins.range).toEqual({ kind: "residentRows", viewEpoch: 1, first: "x", last: "z" });
    native.emit(event(ROOT_LEASE, 1, 2, patch(1, {
      removals: [{ displayId: "y", reason: "windowEvicted" }],
      order: ["x", "z", "w"],
    }, unordered)));
    await settle();
    expect(selected(controller)).toEqual(["x", "z"]);
    // Without one of its ends there is nothing "between" left: the range goes.
    native.emit(event(ROOT_LEASE, 1, 3, patch(2, {
      removals: [{ displayId: "x", reason: "windowEvicted" }],
      order: ["z", "w"],
    }, unordered)));
    await settle();
    expect(selected(controller)).toEqual([]);
    expect(controller.getSnapshot().notice).toEqual({ kind: "selectionReduced", count: 1 });
    controller.dispose();
  });

  test("Control-toggle refines a range into its resident rows, bounded by the pin limit", async () => {
    const native = scriptedPort();
    const controller = start(native.port);
    await settle();
    native.emit(event(ROOT_LEASE, 1, 1, complete(ordered)));
    await settle();
    controller.select(STORAGE_BROWSER_ROOT, "a", "replace");
    controller.select(STORAGE_BROWSER_ROOT, "e", "extend");
    controller.select(STORAGE_BROWSER_ROOT, "c", "toggle");
    const selection = controller.getSnapshot().selection!;
    expect(selection.range).toBeNull();
    expect([...selection.explicit].sort()).toEqual(["a", "e"]);
    controller.dispose();
  });

  test("source comparators order raw bytes as their sources do", () => {
    // HDFS: Java signed bytes put UTF-8 lead bytes (≥ 0x80) before ASCII.
    expect(compareRawHex("javaSignedBytes", hex("中"), hex("a"))).toBeLessThan(0);
    expect(compareRawHex("utf8UnsignedBytes", hex("中"), hex("a"))).toBeGreaterThan(0);
    expect(compareRawHex("utf8UnsignedBytes", hex("ab"), hex("abc"))).toBeLessThan(0);
    expect(compareRawHex("javaSignedBytes", hex("ab"), hex("abc"))).toBeLessThan(0);
    expect(compareRawHex("javaSignedBytes", "ff", "ff")).toBe(0);
    const range = {
      kind: "orderedKeys" as const,
      comparator: "javaSignedBytes" as const,
      anchor: { displayId: "x", rawHex: hex("中"), facet: "name" as const },
      focus: { displayId: "y", rawHex: hex("b"), facet: "name" as const },
    };
    expect(rangeCovers(range, entry("q", "a"), new Map())).toBe(true);
    expect(rangeCovers(range, entry("r", "c"), new Map())).toBe(false);
    // Another facet of an end's name is not implied.
    expect(rangeCovers(range, entry("s", "b", { facet: "prefix" }), new Map())).toBe(false);
    expect(rangeCovers(range, entry("t", "b"), new Map())).toBe(true);
  });
});

describe("interest and bounds", () => {
  test("visible listings outrank merely expanded ones through one coalesced update", async () => {
    const native = scriptedPort();
    const controller = start(native.port);
    await settle();
    native.emit(event(ROOT_LEASE, 1, 1, complete([directoryEntry("d1", "docs", 11)])));
    await settle();
    controller.toggleDirectory(STORAGE_BROWSER_ROOT, "d1");
    await settle();
    const childKey = childDirectoryKey(STORAGE_BROWSER_ROOT, "d1");
    expect(native.of("observe").find((call) => call.request.directory.kind === "entry")!.request.interest)
      .toBe("expandedDirectory");
    native.emit(event("lease-2", 1, 1, complete([entry("x")])));
    await settle();
    const before = native.of("observe").length;
    controller.setVisibleDirectories([STORAGE_BROWSER_ROOT, childKey]);
    controller.setVisibleDirectories([STORAGE_BROWSER_ROOT, childKey]);
    await settle();
    const updates = native.of("observe").slice(before);
    expect(updates.map((call) => [call.request.existing?.lease, call.request.interest])).toEqual([["lease-2", "visibleDirectory"]]);
    controller.dispose();
  });

  test("a long paged browse keeps every retained structure bounded", async () => {
    const native = scriptedPort();
    const controller = start(native.port);
    await settle();
    const page = (from: number) => Array.from({ length: 10 }, (_, index) => entry(`r${from + index}`));
    native.emit(event(ROOT_LEASE, 1, 1, complete(page(0))));
    for (let sequence = 2, first = 0; sequence <= 300; sequence += 1, first += 10) {
      native.emit(event(ROOT_LEASE, 1, sequence, patch(sequence - 1, {
        upserts: page(first + 10),
        removals: page(first).map((row) => ({ displayId: row.displayId, reason: "windowEvicted" as const })),
        order: page(first + 10).map((row) => row.displayId),
      })));
    }
    await settle();
    const projection = controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)!.projection!;
    expect(projection.view?.entries.size).toBe(10);
    expect(projection.lastRemovals.length).toBe(10);
    expect(projection.acknowledged).toBe(300);
    controller.dispose();
  });
});
