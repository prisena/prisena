import {
  createEditorWindowHost,
  type EditorWindowHost,
  type EditorWindowPointer,
  type WorkspaceWindowEvent,
  type WorkspaceWindowGeometry,
  type WorkspaceWindowPlatform,
} from "../src/editorWindows";
import type { WorkbenchProps } from "../src/types";
import type { PerformanceCaptureStateView } from "../src/generated/wire/types";

/**
 * A Workspace owner on a controlled native window platform, as the warm-host
 * and warm-race suites drive the Editor Window host (ADR-0125).
 */

export function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}

/** Let the controlled IPC promises settle without advancing any UI timer. */
export async function settle() {
  for (let turn = 0; turn < 20; turn++) await Promise.resolve();
}

const disposers: Array<() => void> = [];
/** Stops every host a test started; each suite registers it with `afterEach`. */
export function disposeHosts() {
  for (const dispose of disposers.splice(0)) dispose();
}

/**
 * Every Tab starts in the main Pane. With `nativeSlot`, the shell also holds
 * one hidden native window at a time: it refuses to open another until that
 * one is presented or its native close succeeds.
 */
export function editorWindowHostFixture({ tabs = ["tab", "other"], nativeSlot = false, performanceState }: { tabs?: string[]; nativeSlot?: boolean; performanceState?: () => PerformanceCaptureStateView } = {}) {
  const events: Array<{ kind: string; tab?: string; id?: string; pointer?: EditorWindowPointer }> = [];
  const sources = new Map<string, string>(tabs.map((tab) => [tab, "main-pane"]));
  const timeoutCallbacks = new Map<number, { callback: () => void; delay: number }>();
  let timer = 0;
  let receiveNative!: (event: WorkspaceWindowEvent) => void;
  let geometry: WorkspaceWindowGeometry = {
    ownerNativeLabel: "main",
    pointer: { screenX: 1900, screenY: 440, primaryButtonDown: false },
    windows: [{ nativeLabel: "main", screenX: 0, screenY: 0, outerWidth: 1200, outerHeight: 800 }],
  };
  let readResult: (() => Promise<WorkspaceWindowGeometry>) | undefined;
  let presentResult: (() => Promise<boolean>) | undefined;
  let closeResult: (() => Promise<unknown>) | undefined;
  let occupied: string | null = null;
  const free = (label: string) => { if (occupied === label) occupied = null; };
  const children: Array<{
    id: string;
    label: string;
    url: string;
    window: Window;
    received: Array<WorkbenchProps | null>;
    receive?: (snapshot: WorkbenchProps | null) => void;
  }> = [];
  const marks: string[] = [];
  const measures: string[] = [];
  const timeline = {
    mark(name: string) { marks.push(name); },
    measure(name: string) { measures.push(name); },
  } as unknown as Pick<Performance, "mark" | "measure">;
  const owner = {
    __prisenaEditorWindows: undefined as EditorWindowHost | undefined,
    location: { href: "http://localhost:1420/" },
    screenX: 0, screenY: 0, outerWidth: 1200, outerHeight: 800,
    focus() { events.push({ kind: "dom-focus-owner" }); },
    open(url: string) {
      if (occupied !== null) { events.push({ kind: "native-slot-occupied" }); return null; }
      const id = new URL(url).hash.slice("#editor-window=".length).split("&")[0];
      const label = `native-${id}`;
      if (nativeSlot) occupied = label;
      const child = {
        closed: false,
        screenX: 1800, screenY: 100, outerWidth: 1080, outerHeight: 700,
        close() { this.closed = true; free(label); events.push({ kind: "dom-close", id }); },
        focus() { events.push({ kind: "dom-focus", id }); },
        addEventListener() {}, removeEventListener() {},
      };
      children.push({ id, label, url, window: child as unknown as Window, received: [] });
      events.push({ kind: "open", id });
      return child;
    },
    setTimeout(callback: () => void, delay = 0) { timeoutCallbacks.set(++timer, { callback, delay }); return timer; },
    clearTimeout(id: number) { timeoutCallbacks.delete(id); },
    setInterval() { return 0; }, clearInterval() {},
    addEventListener() {}, removeEventListener() {},
  };
  const nativeWindows: WorkspaceWindowPlatform = {
    performanceState,
    ownerLabel: "main",
    read() { events.push({ kind: "read" }); return readResult?.() ?? Promise.resolve(geometry); },
    async focus(id) { events.push({ kind: "focus", id }); return true; },
    present(id, pointer) {
      events.push({ kind: "present", id, pointer: pointer && { screenX: pointer.screenX, screenY: pointer.screenY } });
      const shown = presentResult?.() ?? Promise.resolve(true);
      // A window on screen no longer holds the hidden slot.
      void shown.then((value) => { if (value) free(id); }, () => {});
      return shown;
    },
    close(id) {
      events.push({ kind: "close", id });
      const closing = closeResult?.() ?? Promise.resolve();
      // Only a native close that succeeds closes the child and frees its slot.
      void closing.then(() => {
        free(id);
        const child = children.find((entry) => entry.label === id);
        if (child) Object.assign(child.window, { closed: true });
      }, () => {});
      return closing;
    },
    async listen(receive) { receiveNative = receive; return () => {}; },
  };
  const host = createEditorWindowHost({
    source: (tab) => sources.get(tab) ?? null,
    detach(tab, id) {
      events.push({ kind: "detach", tab, id });
      if (!sources.has(tab)) return false;
      sources.set(tab, `${id}-pane`);
      return true;
    },
    restore(id) {
      events.push({ kind: "restore", id });
      for (const [tab, source] of sources) if (source === `${id}-pane`) sources.set(tab, "main-pane");
    },
    // Closing a window by hand closes the Tabs it holds (ADR-0172).
    closeTabs(id) {
      events.push({ kind: "closeTabs", id });
      for (const [tab, source] of sources) if (source === `${id}-pane`) sources.delete(tab);
    },
    moveTab(tab, id) {
      events.push({ kind: "move", tab, id: id ?? "main" });
      sources.set(tab, id ? `${id}-pane` : "main-pane");
    },
    focus(id) { events.push({ kind: "active", id: id ?? "main" }); },
    reportError() { events.push({ kind: "error" }); },
    nativeWindows,
    performance: timeline,
  }, owner as unknown as Window);
  const stop = host.start();
  disposers.push(stop);
  const bridge = owner.__prisenaEditorWindows!;
  const calls = (kind: string) => events.filter((event) => event.kind === kind);
  const connect = (
    index = 0, receive?: (value: WorkbenchProps | null) => void, onPresented?: () => void,
  ) => {
    const child = children[index];
    child.receive = receive;
    return bridge.connect(child.id, child.window, (snapshot) => {
      child.received.push(snapshot);
      child.receive?.(snapshot);
    }, { nativeLabel: child.label, onPresented });
  };
  const snapshot = (ids: string | readonly string[] = "tab", revision = 0) => {
    const tabIds = typeof ids === "string" ? [ids] : ids;
    return {
      panes: [{ id: "pane", tabs: tabIds.map((tabId) => ({ tabId })), activeTabId: tabIds[0] }],
      activePaneId: "pane",
      // Distinct published projections let stale-render acknowledgements be tested.
      revision,
    } as unknown as WorkbenchProps;
  };
  const publish = (value: WorkbenchProps, index = 0) => {
    const child = children[index];
    host.publish((id) => id === child.id ? value : null);
  };
  const rendered = (value: WorkbenchProps, index = 0) => {
    const child = children[index];
    bridge.didRender(child.id, child.window, value);
  };
  /** Publish the only projection, acknowledge its layout in that child, and settle. */
  const deliver = async (value: WorkbenchProps, index = 0) => {
    publish(value, index);
    rendered(value, index);
    await settle();
    return value;
  };
  const warm = async (onPresented?: () => void) => {
    host.prepare();
    await settle();
    connect(0, undefined, onPresented);
    await settle();
  };
  return {
    host, bridge, owner, children, sources, events, calls, connect, snapshot, publish, rendered, deliver, warm, stop,
    marks, measures,
    native: (event: WorkspaceWindowEvent) => receiveNative(event),
    geometry: (value: WorkspaceWindowGeometry) => { geometry = value; },
    readWith: (reply: () => Promise<WorkspaceWindowGeometry>) => { readResult = reply; },
    presentWith: (reply: () => Promise<boolean>) => { presentResult = reply; },
    closeWith: (reply: () => Promise<unknown>) => { closeResult = reply; },
    expire: () => { for (const { callback } of [...timeoutCallbacks.values()]) callback(); },
    /** Only the 100 ms idle preparation, never the 15 s watchdog. */
    expireIdle: () => {
      for (const { callback, delay } of [...timeoutCallbacks.values()]) if (delay < 15000) callback();
    },
  };
}
