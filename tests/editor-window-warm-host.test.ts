import { afterEach, expect, test } from "bun:test";
import { deferred, disposeHosts, editorWindowHostFixture as fixture, settle } from "./editorWindowFixtures";

afterEach(disposeHosts);

test("preparing a native presentation is bounded and claims no Tab, pointer or focus", async () => {
  const f = fixture();
  f.host.prepare();
  f.host.prepare();
  f.host.prepare();
  await settle();
  expect(f.children).toHaveLength(1);
  expect(new URL(f.children[0].url).hash).toBe("#editor-window=editor-1&warm");
  expect(f.calls("read")).toHaveLength(0);
  expect(f.calls("detach")).toHaveLength(0);
  expect(f.calls("present")).toHaveLength(0);
  expect(f.calls("focus")).toHaveLength(0);
  expect(f.calls("active")).toHaveLength(0);
  expect([...f.sources.values()]).toEqual(["main-pane", "main-pane"]);
});

test("a connected spare stays hidden, unfocused and unowned across owner publication", async () => {
  const f = fixture();
  await f.warm();
  f.native({ kind: "focused", nativeLabel: f.children[0].label });
  f.host.publish(() => null);
  f.host.prepare();
  await settle();
  expect(f.children).toHaveLength(1);
  expect(f.calls("detach")).toHaveLength(0);
  expect(f.calls("restore")).toHaveLength(0);
  expect(f.calls("close")).toHaveLength(0);
  expect(f.calls("present")).toHaveLength(0);
  expect(f.calls("active")).toHaveLength(0);
  expect(f.children[0].received.filter((value) => value !== null)).toHaveLength(0);
});

test("a warm tear-off reuses the connected document and is revealed as soon as its Tab is detached", async () => {
  const f = fixture();
  await f.warm();
  await f.host.moveAtPointer("tab");
  expect(f.children).toHaveLength(1);
  // The reveal is ordered with the release point, before the owner publishes
  // anything and before the child renders the Tab's page (ADR-0125).
  expect(f.events.map((event) => event.kind).filter((kind) => kind === "detach" || kind === "present"))
    .toEqual(["detach", "present"]);
  expect(f.calls("present")).toEqual([{
    kind: "present", id: "native-editor-1", pointer: { screenX: 1900, screenY: 440 },
  }]);
  const value = f.snapshot();
  f.publish(value);
  expect(f.children[0].received.at(-1)).toBe(value);
  f.bridge.didRender("editor-1", {} as Window, value);
  f.rendered({ ...value });
  f.rendered(value);
  f.rendered(value);
  await settle();
  expect(f.calls("present")).toHaveLength(1);
  expect(f.calls("read")).toHaveLength(1);
  expect(f.calls("restore")).toHaveLength(0);
});

test("a revealed window whose exact committed Tab never arrives is taken away and its Tab restored", async () => {
  const stale = fixture();
  await stale.warm();
  await stale.host.open("tab");
  const earlier = stale.snapshot("tab", 1);
  const current = stale.snapshot("tab", 2);
  stale.publish(earlier);
  stale.publish(current);
  // A replaced snapshot invalidates the acknowledgement that quotes it, and a
  // foreign window's acknowledgement was never this window's.
  stale.rendered(earlier);
  stale.bridge.didRender("editor-1", {} as Window, current);
  await settle();
  expect(stale.calls("present")).toHaveLength(1);
  stale.expire();
  await settle();
  expect(stale.calls("restore")).toEqual([{ kind: "restore", id: "editor-1" }]);
  expect(stale.calls("close")).toEqual([{ kind: "close", id: "native-editor-1" }]);
  expect(stale.sources.get("tab")).toBe("main-pane");
  expect(stale.children[0].received.at(-1)).toBeNull();

  const acknowledged = fixture();
  await acknowledged.warm();
  await acknowledged.host.open("tab");
  await acknowledged.deliver(acknowledged.snapshot("tab", 2));
  acknowledged.expire();
  await settle();
  expect(acknowledged.calls("restore")).toHaveLength(0);
  expect(acknowledged.calls("close")).toHaveLength(0);
  expect(acknowledged.sources.get("tab")).toBe("editor-1-pane");
});

test("repeated tear-off requests of one gesture cannot bind that Tab or reveal its window twice", async () => {
  const f = fixture();
  await f.warm();
  await Promise.all([
    f.host.moveAtPointer("tab"), f.host.moveAtPointer("tab"), f.host.moveAtPointer("tab"),
  ]);
  expect(f.children).toHaveLength(1);
  expect(f.calls("detach")).toHaveLength(1);
  expect(f.calls("present")).toHaveLength(1);
});

test("a drop inside the owner leaves the prepared document available for a later tear-off", async () => {
  const f = fixture();
  await f.warm();
  f.geometry({
    ownerNativeLabel: "main", pointer: { screenX: 100, screenY: 100, primaryButtonDown: false },
    windows: [{ nativeLabel: "main", screenX: 0, screenY: 0, outerWidth: 1200, outerHeight: 800 }],
  });
  await f.host.moveAtPointer("tab");
  f.host.prepare();
  await settle();
  expect(f.calls("move")).toEqual([{ kind: "move", tab: "tab", id: "main" }]);
  expect(f.calls("detach")).toHaveLength(0);
  expect(f.calls("present")).toHaveLength(0);
  expect(f.children).toHaveLength(1);
});

test("a cold tear-off retains the source until connection and refuses a source moved while loading", async () => {
  const f = fixture();
  const moving = f.host.open("tab");
  await settle();
  expect(f.children).toHaveLength(1);
  expect(new URL(f.children[0].url).hash).toBe("#editor-window=editor-1&warm");
  expect(f.calls("detach")).toHaveLength(0);
  expect(f.sources.get("tab")).toBe("main-pane");
  f.sources.set("tab", "different-pane");
  f.connect();
  await moving;
  await settle();
  expect(f.calls("detach")).toHaveLength(0);
  expect(f.calls("present")).toHaveLength(0);
  expect(f.calls("close")).toEqual([{ kind: "close", id: "native-editor-1" }]);
  expect(f.sources.get("tab")).toBe("different-pane");
});

test("moving a staged Tab back revokes its old render acknowledgement before another publish", async () => {
  const f = fixture();
  await f.warm();
  await f.host.open("tab");
  const value = f.snapshot();
  f.publish(value);
  f.host.move("tab", null);
  f.rendered(value);
  await settle();
  expect(f.sources.get("tab")).toBe("main-pane");
  // The stale acknowledgement leaves the watchdog in charge of the window it
  // no longer describes.
  f.expire();
  await settle();
  expect(f.calls("restore")).toEqual([{ kind: "restore", id: "editor-1" }]);
  expect(f.children[0].received.at(-1)).toBeNull();
});

test("only one hidden window may exist while native presentation is still in flight", async () => {
  const f = fixture();
  await f.warm();
  const presenting = deferred<boolean>();
  f.presentWith(() => presenting.promise);
  await f.host.open("tab");
  await f.deliver(f.snapshot());
  f.host.prepare();
  f.host.prepare();
  const next = f.host.open("other");
  await settle();
  expect(f.children).toHaveLength(1);
  expect(f.calls("detach")).toHaveLength(1);
  presenting.resolve(true);
  await settle();
  f.host.prepare();
  await settle();
  expect(f.children).toHaveLength(2);
  f.connect(1);
  await next;
  await settle();
  expect(f.calls("detach").filter((event) => event.tab === "other")).toHaveLength(1);
});

test("a refused native presentation returns the original Tab once and retires its document", async () => {
  const f = fixture();
  await f.warm();
  f.presentWith(() => Promise.resolve(false));
  // The refusal now precedes any publication, so the Tab goes home before the
  // child could have been given it.
  await f.host.open("tab");
  expect(f.sources.get("tab")).toBe("main-pane");
  const value = await f.deliver(f.snapshot());
  expect(f.calls("restore")).toEqual([{ kind: "restore", id: "editor-1" }]);
  expect(f.calls("close")).toEqual([{ kind: "close", id: "native-editor-1" }]);
  expect(f.children[0].received.at(-1)).toBeNull();
  f.rendered(value);
  await settle();
  expect(f.calls("present")).toHaveLength(1);
  expect(f.calls("detach")).toHaveLength(1);
});

test("a late present completion cannot reopen or reclaim a returned Tab", async () => {
  const f = fixture();
  await f.warm();
  const presenting = deferred<boolean>();
  f.presentWith(() => presenting.promise);
  await f.host.open("tab");
  const value = await f.deliver(f.snapshot());
  f.host.returnWindow("editor-1");
  await settle();
  const afterReturn = f.events.slice();
  presenting.resolve(true);
  await settle();
  f.rendered(value);
  await settle();
  expect(f.events).toEqual(afterReturn);
  expect(f.sources.get("tab")).toBe("main-pane");
  expect(f.children[0].received.at(-1)).toBeNull();
});

test("a warm slot is not replenished until its native close completes", async () => {
  const f = fixture();
  await f.warm();
  const closing = deferred<void>();
  f.closeWith(() => closing.promise);
  f.bridge.windowClosing("editor-1", f.children[0].window);
  f.host.prepare();
  await settle();
  expect(f.children).toHaveLength(1);
  // A warm window holds no Tab, so closing it neither returns nor closes one.
  expect(f.calls("restore")).toHaveLength(0);
  expect(f.calls("closeTabs")).toHaveLength(0);
  closing.resolve();
  await settle();
  f.host.prepare();
  await settle();
  expect(f.children).toHaveLength(2);
});

test("stopping a Workspace releases an unclaimed warm window without touching Tab lifetimes", async () => {
  const f = fixture();
  await f.warm();
  f.stop();
  await settle();
  expect(f.calls("close")).toEqual([{ kind: "close", id: "native-editor-1" }]);
  expect(f.calls("detach")).toHaveLength(0);
  expect(f.calls("restore")).toHaveLength(0);
  f.host.prepare();
  await f.host.open("tab");
  expect(f.children).toHaveLength(1);
  expect(() => f.connect()).toThrow();
});

test("an expired prewarm does not repeatedly reopen itself or move a Tab", async () => {
  const f = fixture();
  f.host.prepare();
  await settle();
  f.expire();
  await settle();
  f.expire();
  await settle();
  expect(f.children).toHaveLength(1);
  expect(f.calls("dom-close")).toHaveLength(1);
  expect(f.calls("detach")).toHaveLength(0);
  expect(f.calls("restore")).toHaveLength(0);
});

test("a revealed window releases the staging slot at once, and the next Tab gets its own window", async () => {
  const f = fixture();
  await f.warm();
  await f.host.open("tab");
  const first = await f.deliver(f.snapshot());
  // Presentation, not content, is what frees the one hidden slot, so the next
  // Tab no longer queues behind the first window's render.
  expect(f.calls("present")).toEqual([{ kind: "present", id: "native-editor-1", pointer: undefined }]);
  await f.host.open("other");
  expect(f.children).toHaveLength(2);
  f.connect(1);
  const second = f.snapshot("other");
  f.host.publish((id) => id === "editor-1" ? first : second);
  f.rendered(second, 1);
  await settle();
  expect(f.calls("present").at(-1)).toEqual({ kind: "present", id: "native-editor-2", pointer: undefined });
  expect(f.calls("restore")).toHaveLength(0);
});

test("the next warm document is prepared only after the revealed window's Tab has rendered", async () => {
  const f = fixture();
  await f.warm();
  await f.host.moveAtPointer("tab");
  await settle();
  expect(f.calls("present")).toHaveLength(1);
  // The reveal has resolved and its idle timer has run, yet nothing opens: the
  // owner and its children share one WebContent process, so another bundle
  // loading now would compete with the render that fills this window.
  f.expireIdle();
  await settle();
  expect(f.calls("open")).toHaveLength(1);
  const first = f.snapshot();
  f.publish(first);
  f.rendered(first);
  f.expireIdle();
  await settle();
  expect(f.calls("open").map((event) => event.id)).toEqual(["editor-1", "editor-2"]);
  expect(new URL(f.children[1].url).hash).toBe("#editor-window=editor-2&warm");
  expect(f.calls("restore")).toHaveLength(0);
});

test("a tear-off waiting for the staging slot retains the native release point sampled before the wait", async () => {
  const f = fixture();
  await f.warm();
  const presenting = deferred<boolean>();
  f.presentWith(() => presenting.promise);
  await f.host.open("tab");
  const first = await f.deliver(f.snapshot());
  const next = f.host.moveAtPointer("other");
  await settle();
  expect(f.calls("read")).toHaveLength(1);
  expect(f.children).toHaveLength(1);
  f.geometry({
    ownerNativeLabel: "main", pointer: { screenX: -3200, screenY: 50, primaryButtonDown: false }, windows: [],
  });
  presenting.resolve(true);
  await settle();
  expect(f.children).toHaveLength(2);
  f.connect(1);
  await next;
  const second = f.snapshot("other");
  f.host.publish((id) => id === "editor-1" ? first : second);
  f.rendered(second, 1);
  await settle();
  expect(f.calls("read")).toHaveLength(1);
  expect(f.calls("present").at(-1)).toEqual({
    kind: "present", id: "native-editor-2", pointer: { screenX: 1900, screenY: 440 },
  });
});

test("a child learns once that its window is on screen, and only after the shell has shown it", async () => {
  const f = fixture();
  const presenting = deferred<boolean>();
  f.presentWith(() => presenting.promise);
  let announced = 0;
  await f.warm(() => { announced += 1; });
  await f.host.moveAtPointer("tab");
  expect(f.calls("present")).toHaveLength(1);
  expect(announced).toBe(0);
  presenting.resolve(true);
  await settle();
  expect(announced).toBe(1);
  await f.deliver(f.snapshot());
  expect(announced).toBe(1);
});

test("the owner's timeline records the release, the detach, the reveal and the Tab's arrival", async () => {
  const f = fixture();
  await f.warm();
  await f.host.moveAtPointer("tab");
  await f.deliver(f.snapshot());
  expect(f.marks).toEqual([
    "prisena/editorWindow/dragend",
    "prisena/editorWindow/geometry",
    "prisena/editorWindow/detached",
    "prisena/editorWindow/presentRequested",
    "prisena/editorWindow/presented",
    "prisena/editorWindow/rendered",
  ]);
  expect(f.measures).toEqual([
    "prisena/editorWindow/dragend→geometry",
    "prisena/editorWindow/geometry→detached",
    "prisena/editorWindow/detached→presentRequested",
    "prisena/editorWindow/presentRequested→presented",
    "prisena/editorWindow/presented→rendered",
  ]);
  expect(f.calls("error")).toHaveLength(0);
});

test("a nonempty source withdraws its moved Tab before an earlier-created target receives or acknowledges it", async () => {
  const f = fixture();
  await f.warm();
  await f.host.open("other");
  const targetBefore = await f.deliver(f.snapshot("other"));
  f.host.prepare();
  await settle();
  f.connect(1);
  await f.host.open("tab");
  f.sources.set("retained", "editor-2-pane");
  const sourceBefore = f.snapshot(["tab", "retained"]);
  f.host.publish((id) => id === "editor-1" ? targetBefore : sourceBefore);
  f.rendered(sourceBefore, 1);
  await settle();
  const order: string[] = [];
  f.connect(0, (snapshot) => {
    if (!snapshot) return;
    order.push(`target:${snapshot.panes.flatMap((pane) => pane.tabs.map((tab) => tab.tabId)).join(",")}`);
    f.rendered(snapshot);
    order.push("target-ack");
  });
  f.connect(1, (snapshot) => {
    if (snapshot) order.push(`source:${snapshot.panes.flatMap((pane) => pane.tabs.map((tab) => tab.tabId)).join(",")}`);
  });
  order.length = 0;
  f.host.move("tab", "editor-1");
  f.host.publish((id) => id === "editor-1" ? f.snapshot(["other", "tab"]) : f.snapshot("retained"));
  expect(order).toEqual(["source:retained", "target:other,tab", "target-ack"]);
  expect(f.calls("close")).toHaveLength(0);
  expect(f.sources.get("retained")).toBe("editor-2-pane");
  expect(f.sources.get("tab")).toBe("editor-1-pane");
});

test("actual owner publication attaches bounded generated diagnostics without changing first-Tab acknowledgement or withdrawal", async () => {
  const { pluginPerformanceLog } = await import("../src/api/pluginPerformance");
  const f=fixture();
  pluginPerformanceLog.setCaptureScope(1);pluginPerformanceLog.setEnabled(true);
  try {
    await f.warm();await f.host.open("tab");
    const child=f.children[0];
    let token:import("../src/generated/wire/types").PerformanceEditorProjectionV1|undefined;
    const disconnect=f.bridge.connect(child.id,child.window,(_snapshot,value)=>{token=value;},{nativeLabel:child.label});
    const value=f.snapshot("tab",1);f.publish(value);
    expect(token?.captureGeneration).toBe(1);
    expect(pluginPerformanceLog.snapshot().records.some(r=>r.stage==="editorProjectionBuild")).toBe(true);
    expect(pluginPerformanceLog.snapshot().records.some(r=>r.stage==="editorProjectionSend")).toBe(true);
    f.bridge.didCommitProjection(child.id,{} as Window,value,token!);
    f.bridge.didCommitProjection(child.id,child.window,{...value},token!);
    f.bridge.didCommitProjection(child.id,child.window,value,token!);
    f.rendered(value);await settle();
    const closeBefore=f.calls("close").length;
    // All <15s timers include the diagnostic expiry. A real ack removed it;
    // business first-Tab acknowledgement independently removed its watchdog.
    f.expireIdle();await settle();
    expect(f.calls("close").length).toBe(closeBefore);
    expect(pluginPerformanceLog.snapshot().records.some(r=>r.stage==="editorProjectionExpired")).toBe(false);
    f.publish(f.snapshot("tab",2));expect(token?.sequence).toBeGreaterThan(1);
    disconnect();f.bridge.windowClosing(child.id,child.window);await settle();
    expect(f.calls("closeTabs")).toEqual([{ kind: "closeTabs", id: child.id }]);
    expect(f.sources.has("tab")).toBe(false);
  } finally {pluginPerformanceLog.setEnabled(false);f.stop();}
});


test("a cold active Editor receives its authenticated capture state before its first real projection without delaying business delivery", async () => {
  const { PluginPerformanceLog, pluginPerformanceLog } = await import("../src/api/pluginPerformance");
  const { EditorProjectionReceiver } = await import("../src/performance/editorProjectionPerformance");
  const { queryPerformanceContext } = await import("./pluginFixtures");
  const view: import("../src/generated/wire/types").PerformanceCaptureStateView = { stateSequence: 7, captureGeneration: 1, phase: "recording", stderrMode: false, recordedHere: true, extendUntilJobsSettle: false, recordingAvailable: true, watchingAvailable: true, frozenRecords: 0 };
  for (const fault of [false, true]) {
    const childLog = new PluginPerformanceLog(); let at = 0;
    const childContext = queryPerformanceContext(childLog, () => ++at);
    const f = fixture({ performanceState: () => view });
    const receiver = new EditorProjectionReceiver({ context: () => childLog.enabled ? childContext : undefined, generation: () => childLog.captureGeneration, timer: () => 1, cancel() {} });
    pluginPerformanceLog.setCaptureScope(1); pluginPerformanceLog.setEnabled(true);
    try {
      await f.warm(); await f.host.open("tab"); const child = f.children[0]!; const snapshot = f.snapshot(); f.publish(snapshot);
      let deliveries = 0, seeds = 0;
      expect(() => f.bridge.connect(child.id, {} as Window, () => {}, { nativeLabel: child.label, onPerformanceState() { seeds++; } })).toThrow();
      expect(seeds).toBe(0);
      const disconnect = f.bridge.connect(child.id, child.window, (value, token) => {
        if (!value) return; deliveries++; receiver.receive(value, token);
        const completed = receiver.committed(value); if (completed) f.bridge.didCommitProjection(child.id, child.window, value, completed);
        f.bridge.didRender(child.id, child.window, value);
      }, { nativeLabel: child.label, onPerformanceState(state) {
        seeds++; if (fault) throw Error("diagnostic startup failed");
        childLog.setCaptureScope(state.captureGeneration); childLog.setEnabled(state.recordedHere && state.phase !== "off");
      } });
      expect(deliveries).toBe(1); expect(seeds).toBe(1);
      expect(childLog.snapshot().records.filter(r => r.stage === "editorProjectionReceived")).toHaveLength(fault ? 0 : 1);
      expect(childLog.snapshot().records.filter(r => r.stage === "editorProjectionCommit")).toHaveLength(fault ? 0 : 1);
      const closed = f.calls("close").length; f.expireIdle(); await settle();
      expect(f.calls("close").length).toBe(closed); expect(f.sources.get("tab")).toBe("editor-1-pane");
      disconnect(); receiver.cancel();
    } finally { childLog.setEnabled(false); pluginPerformanceLog.setEnabled(false); f.stop(); }
  }
});
