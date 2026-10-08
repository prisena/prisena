import { afterEach, describe, expect, mock, test } from "bun:test";
import { createEditorWindowHost, type EditorWindowHost, type WorkspaceWindowEvent, type WorkspaceWindowPlatform } from "../src/editorWindows";
import type { WorkbenchProps } from "../src/types";
import { editorTabPlacement } from "../src/workbench/editorWindowState";
import { createNavigationController } from "../src/workbench/navigationController";
import { activeWorkspaceNavigationLocation } from "../src/workbench/workspaceNavigation";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer, type InspectorWorkspaceAction } from "../src/workbench/workspaceReducer";
import { reduceWorkspaceAction } from "../src/workbench/useWorkspaceReducer";
import { mockOverview } from "./documentFixtures";
import { deferred, settle } from "./editorWindowFixtures";
import { completeNativeCapabilities } from "./nativeHostFake";

const disposers: Array<() => void> = [];
afterEach(() => { for (const dispose of disposers.splice(0)) dispose(); });

/** Only window delivery is fake: navigation runs through the Host and the real owner reducer/controller. */
async function fixture(targetWindow: "child" | "owner") {
  let state = createInspectorWorkspaceState();
  for (const sessionId of ["A", "B"]) {
    state = inspectorWorkspaceReducer(state, { type: "session/opened", placement: "current", session: {
      overview: { ...mockOverview, sessionId }, openedAt: mockOverview.modifiedAt, queryDraft: "SELECT * FROM data",
    } });
  }
  const dispatch = (action: InspectorWorkspaceAction) => {
    const result = reduceWorkspaceAction(state, action);
    if (result.accepted) state = result.state;
    return result.accepted;
  };
  const focusCallbacks: Array<string | null> = [];
  const focusRequests: Array<{ label: string; focusRequestId?: string; gate: ReturnType<typeof deferred<boolean>> }> = [];
  let receiveNative: (event: WorkspaceWindowEvent) => void = () => {};
  const timers = new Map<number, () => void>();
  let timer = 0;
  const childBacking = {
    closed: false,
    close() { this.closed = true; },
    focus() {}, addEventListener() {}, removeEventListener() {},
  };
  const child = childBacking as unknown as Window;
  const owner = {
    closed: false,
    __prisenaEditorWindows: undefined as EditorWindowHost | undefined,
    location: { href: "http://localhost:1420/" }, screenX: 0, screenY: 0,
    open: () => child,
    focus() {}, addEventListener() {}, removeEventListener() {},
    setTimeout(callback: () => void) { timers.set(++timer, callback); return timer; },
    clearTimeout(id: number) { timers.delete(id); },
    setInterval: () => 0, clearInterval() {},
  };
  const nativeWindows: WorkspaceWindowPlatform = {
    ownerLabel: "main",
    read: async () => ({
      ownerNativeLabel: "main", pointer: { screenX: 1800, screenY: 200, primaryButtonDown: false },
      windows: [{ nativeLabel: "main", screenX: 0, screenY: 0, outerWidth: 1200, outerHeight: 800 }],
    }),
    focus(label, focusRequestId) {
      const gate = deferred<boolean>();
      focusRequests.push({ label, focusRequestId, gate });
      return gate.promise;
    },
    close: async () => {}, present: async () => true,
    listen: async receive => { receiveNative = receive; return () => {}; },
  };
  const host = createEditorWindowHost({
    nativeWindows,
    source: tabId => editorTabPlacement(state, tabId),
    detach: (tabId, windowId) => dispatch({ type: "editor-window/detach", tabId, windowId }),
    restore: windowId => { dispatch({ type: "editor-window/return", windowId }); },
    closeTabs: windowId => { dispatch({ type: "editor-window/return", windowId }); },
    moveTab: (tabId, windowId) => { dispatch({ type: "editor-window/move-tab", tabId, windowId }); },
    // Like App, every callback is ordinary user focus; the Host filters tagged native feedback.
    focus(windowId) {
      focusCallbacks.push(windowId);
      dispatch({ type: "editor-window/focus", windowId });
    },
    reportError() { throw new Error("Unexpected native window error"); },
  }, owner as unknown as Window);
  disposers.push(host.start());
  const detachedTab = targetWindow === "child" ? "A" : "B";
  await host.open(detachedTab);
  const bridge = owner.__prisenaEditorWindows!;
  bridge.connect("editor-1", child, () => {}, { nativeLabel: "native-editor-1" });
  const snapshot = { panes: [{ tabs: [{ tabId: detachedTab }] }] } as unknown as WorkbenchProps;
  host.publish(() => snapshot);
  bridge.didRender("editor-1", child, snapshot);
  await settle();
  const presentingWindowId = targetWindow === "child" ? null : "editor-1";
  const targetLabel = targetWindow === "child" ? "native-editor-1" : "main";
  receiveNative({ kind: "focused", nativeLabel: presentingWindowId === null ? "main" : "native-editor-1" });
  focusCallbacks.length = 0;
  const committed = mock(() => {});
  const ensureRouteData = mock(async () => {});
  const failed = mock(() => {});
  const controller = createNavigationController({
    getState: () => state, getCapabilities: completeNativeCapabilities, dispatch,
    focusWindow: (id, isCurrent) => host.focusWindow(id, isCurrent),
    ensureRouteData, committed, failed,
  });
  return {
    getState: () => state, dispatch, controller, presentingWindowId, targetLabel,
    focusCallbacks, focusRequests, committed, ensureRouteData, failed,
    focused: () => receiveNative({ kind: "focused", nativeLabel: targetLabel }),
    programmaticFocused: () => receiveNative({ kind: "focused", nativeLabel: targetLabel, focusRequestId: focusRequests[0].focusRequestId }),
  };
}

describe("navigation and native focus delivery", () => {
  test("untagged user focus of the pending target supersedes a replay instead of acknowledging it", async () => {
    const f = await fixture("child");
    const history = f.getState().navigation.history;
    const replay = f.controller("back", "keyboard", f.presentingWindowId);
    await settle();
    expect(f.getState().navigation.pendingReplay?.target.tabId).toBe("A");
    expect(f.focusRequests[0].focusRequestId).toBeTruthy();

    f.focused();
    expect(f.focusCallbacks).toEqual(["editor-1"]);
    expect(activeWorkspaceNavigationLocation(f.getState())?.tabId).toBe("A");
    expect(f.getState().navigation.pendingReplay).toBeNull();
    const userHistory = f.getState().navigation.history;
    expect(userHistory.entries).toHaveLength(history.entries.length + 1);
    expect(userHistory.cursor).toBe(history.cursor + 1);

    f.focusRequests[0].gate.resolve(true);
    await replay;
    f.programmaticFocused();
    expect(f.focusCallbacks).toEqual(["editor-1"]);
    expect(activeWorkspaceNavigationLocation(f.getState())?.tabId).toBe("A");
    expect(f.getState().navigation.history).toBe(userHistory);
    expect(f.committed).not.toHaveBeenCalled();
    expect(f.ensureRouteData).not.toHaveBeenCalled();
    expect(f.failed).not.toHaveBeenCalled();
  });

  for (const targetWindow of ["child", "owner"] as const) {
    for (const delivery of ["before acknowledgement", "after acknowledgement"] as const) {
      test(`a stale ${targetWindow} focus ${delivery} cannot replace a newer Query visit`, async () => {
        const f = await fixture(targetWindow);
        expect(activeWorkspaceNavigationLocation(f.getState())?.tabId).toBe("B");
        const replay = f.controller("back", "keyboard", f.presentingWindowId);
        await settle();
        expect(f.focusRequests).toHaveLength(1);
        expect(f.focusRequests[0].label).toBe(f.targetLabel);
        expect(f.focusRequests[0].focusRequestId).toBeTruthy();
        expect(f.getState().navigation.pendingReplay?.target.tabId).toBe("A");

        f.dispatch({ type: "tab/navigate", sourceTabId: "B", route: { root: "query" } });
        const newer = f.getState();
        const newerHistory = newer.navigation.history;
        expect(activeWorkspaceNavigationLocation(newer)).toMatchObject({ tabId: "B", route: { root: "query" } });
        expect(newer.navigation.pendingReplay).toBeNull();

        if (delivery === "before acknowledgement") f.programmaticFocused();
        f.focusRequests[0].gate.resolve(true);
        await replay;
        if (delivery === "after acknowledgement") f.programmaticFocused();

        expect(activeWorkspaceNavigationLocation(f.getState())).toEqual(activeWorkspaceNavigationLocation(newer));
        expect(f.focusCallbacks).toEqual([]);
        expect(f.getState().navigation.history).toBe(newerHistory);
        expect(f.committed).not.toHaveBeenCalled();
        expect(f.ensureRouteData).not.toHaveBeenCalled();
        expect(f.failed).not.toHaveBeenCalled();

        // Untagged user focus remains authoritative after a tagged programmatic notification.
        f.focused();
        expect(f.focusCallbacks).toEqual([targetWindow === "child" ? "editor-1" : null]);
        expect(activeWorkspaceNavigationLocation(f.getState())?.tabId).toBe("A");
        expect(f.getState().navigation.history.entries).toHaveLength(newerHistory.entries.length + 1);
        expect(f.getState().navigation.pendingReplay).toBeNull();
      });
    }

    test(`a current early ${targetWindow} focus waits for the controller to commit navigation`, async () => {
      const f = await fixture(targetWindow);
      const history = f.getState().navigation.history;
      const replay = f.controller("back", "keyboard", f.presentingWindowId);
      await settle();
      const intent = f.getState().navigation.pendingReplay!.intent;
      expect(f.focusRequests[0].focusRequestId).toBeTruthy();
      f.programmaticFocused();
      expect(f.focusCallbacks).toEqual([]);
      expect(activeWorkspaceNavigationLocation(f.getState())?.tabId).toBe("B");
      expect(f.getState().navigation.pendingReplay?.intent).toBe(intent);
      expect(f.getState().navigation.history).toBe(history);
      expect(f.committed).not.toHaveBeenCalled();

      f.focusRequests[0].gate.resolve(true);
      await replay;
      expect(activeWorkspaceNavigationLocation(f.getState())?.tabId).toBe("A");
      expect(f.focusCallbacks).toEqual([]);
      expect(f.getState().navigation.pendingReplay).toBeNull();
      expect(f.getState().navigation.history.cursor).toBe(history.cursor - 1);
      expect(f.getState().navigation.history.entries).toBe(history.entries);
      expect(f.committed).toHaveBeenCalledTimes(1);
      expect(f.ensureRouteData).toHaveBeenCalledTimes(1);
      expect(f.failed).not.toHaveBeenCalled();
    });
  }
});
