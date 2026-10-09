import { afterEach, expect, test } from "bun:test";
import type { WorkspaceWindowGeometry } from "../src/editorWindows";
import type { WorkbenchProps } from "../src/types";
import { deferred, disposeHosts, editorWindowHostFixture, settle } from "./editorWindowFixtures";

afterEach(disposeHosts);

/** A native slot remains occupied until native close or presentation succeeds. */
function fixture() {
  const f = editorWindowHostFixture({ tabs: ["A", "B", "C"], nativeSlot: true });
  const snapshots = new Map<string, WorkbenchProps>();
  const publish = () => f.host.publish((id) => snapshots.get(id) ?? null);
  const shown = async (tab: string, tabIds = [tab]) => {
    await f.host.open(tab);
    const index = f.children.length - 1;
    f.connect(index);
    const child = f.children[index];
    for (const id of tabIds) f.sources.set(id, `${child.id}-pane`);
    const value = f.snapshot(tabIds);
    snapshots.set(child.id, value);
    publish();
    f.rendered(value, index);
    await settle();
    return child;
  };
  return { ...f, snapshots, publish, shown };
}

test("a source withdrawal that publishes again cannot roll the target back to an older snapshot", async () => {
  const f = fixture();
  const source = await f.shown("A", ["A", "B"]);
  const target = await f.shown("C");
  f.host.move("A", target.id);
  const withdrawn = f.snapshot(["B"], 1);
  const older = f.snapshot(["A", "C"], 1);
  const newer = f.snapshot(["A", "C"], 2);
  let reentered = false;
  source.receive = (value) => {
    if (value !== withdrawn || reentered) return;
    reentered = true;
    f.snapshots.set(target.id, newer);
    f.publish();
  };
  f.snapshots.set(source.id, withdrawn);
  f.snapshots.set(target.id, older);
  f.publish();
  expect(reentered).toBe(true);
  expect(target.received.at(-1)).toBe(newer);
  expect(target.received).not.toContain(older);
});

test("closing a former window does not cancel a moved Tab awaiting its own native drop position", async () => {
  const f = fixture();
  const former = await f.shown("A", ["A", "B"]);
  f.host.move("A", null);
  f.snapshots.set(former.id, f.snapshot(["B"], 1));
  f.publish();
  const reply = deferred<WorkspaceWindowGeometry>();
  f.readWith(() => reply.promise);
  const moving = f.host.moveAtPointer("A");
  await settle();
  expect(f.calls("read")).toHaveLength(1);
  f.host.returnWindow(former.id);
  await settle();
  reply.resolve({
    ownerNativeLabel: "main", pointer: { screenX: 1900, screenY: 300, primaryButtonDown: false }, windows: [],
  });
  await moving;
  expect(f.children).toHaveLength(2);
  f.connect(1);
  expect(f.sources.get("A")).toBe(`${f.children[1].id}-pane`);
  expect(f.sources.get("B")).toBe("main-pane");
});

test("a failed native close retains cleanup authority and a later tear-off retries it without another hidden window", async () => {
  const f = fixture();
  await f.host.open("A");
  f.connect(0);
  const first = f.children[0];
  let attempts = 0;
  f.closeWith(async () => {
    if (++attempts === 1) throw new Error("native destroy failed");
  });
  f.host.returnWindow(first.id);
  await settle();
  expect(attempts).toBe(1);
  expect(first.window.closed).toBe(false);
  expect(f.sources.get("A")).toBe("main-pane");
  await f.host.open("B");
  expect(attempts).toBe(2);
  expect(first.window.closed).toBe(true);
  expect(f.children).toHaveLength(2);
  expect(f.calls("native-slot-occupied")).toHaveLength(0);
  f.connect(1);
  expect(f.sources.get("B")).toBe(`${f.children[1].id}-pane`);
});

test("a tear-off already waiting on staging can be retried after that stage fails to close", async () => {
  const f = fixture();
  // A reveal the shell has not answered yet still holds the one hidden slot.
  f.presentWith(() => new Promise<boolean>(() => {}));
  await f.host.open("A");
  f.connect(0);
  const failedClose = deferred<unknown>();
  f.closeWith(() => failedClose.promise);
  let finished = false;
  const waiting = f.host.open("B").then(() => { finished = true; });
  await settle();
  expect(finished).toBe(false);
  f.host.returnWindow(f.children[0].id);
  failedClose.reject(new Error("native destroy failed"));
  await settle();
  expect(finished).toBe(true);
  await waiting;
  expect(f.sources.get("B")).toBe("main-pane");
  f.closeWith(async () => {});
  await f.host.open("B");
  expect(f.children).toHaveLength(2);
  expect(f.calls("native-slot-occupied")).toHaveLength(0);
  f.connect(1);
  expect(f.sources.get("B")).toBe(`${f.children[1].id}-pane`);
});

test("an old Editor effect cleanup cannot disconnect a replacement connection", async () => {
  const f = fixture();
  await f.warm();
  const previousCleanup = f.connect();
  const received: Array<WorkbenchProps | null> = [];
  f.connect(0, value => received.push(value));
  previousCleanup();
  await f.host.open("A");
  const current = f.snapshot("A");
  f.host.publish(() => current);
  expect(received.at(-1)).toBe(current);
  expect(f.calls("error")).toHaveLength(0);
});
