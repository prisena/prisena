import { describe, expect, test } from "bun:test";
import type { EventCallback, Options } from "@tauri-apps/api/event";
import {
  connectNativeSettingsMenu,
  NATIVE_MENU_OPEN_SETTINGS_EVENT,
  type NativeMenuListen,
} from "../src/nativeSettingsMenu";

describe("native Settings menu adapter", () => {
  test("opens Settings only in the focused native Window across Workspace owners", async () => {
    const subscriptions: {
      handler: EventCallback<null>;
      options?: Options;
    }[] = [];
    const listen: NativeMenuListen = async (_event, handler, options) => {
      subscriptions.push({ handler, options });
      return () => {};
    };
    const opened: string[] = [];
    for (const label of ["workspace-a", "editor-a-1", "workspace-b", "editor-b-1"]) {
      await connectNativeSettingsMenu(() => { opened.push(label); }, listen, label);
    }

    for (const subscription of subscriptions) {
      const target = subscription.options?.target;
      const receives = target === undefined
        || target === "editor-b-1"
        || (typeof target === "object" && (
          target.kind === "Any"
          || ("label" in target && target.label === "editor-b-1")
        ));
      if (receives) {
        subscription.handler({ event: NATIVE_MENU_OPEN_SETTINGS_EVENT, id: 1, payload: null });
      }
    }

    expect(opened).toEqual(["editor-b-1"]);
    expect(subscriptions[3]?.options).toEqual({
      target: { kind: "WebviewWindow", label: "editor-b-1" },
    });
  });

  test("routes the fixed menu event into the Window's own surface", async () => {
    const handlers = new Map<string, () => void>();
    const disconnected: string[] = [];
    const listen: NativeMenuListen = async (event, handler) => {
      handlers.set(event, () => handler({ event, id: 1, payload: null }));
      return () => disconnected.push(event);
    };
    let opened = 0;

    const disconnect = await connectNativeSettingsMenu(() => { opened += 1; }, listen);

    expect([...handlers.keys()]).toEqual([NATIVE_MENU_OPEN_SETTINGS_EVENT]);
    handlers.get(NATIVE_MENU_OPEN_SETTINGS_EVENT)?.();
    expect(opened).toBe(1);

    handlers.get(NATIVE_MENU_OPEN_SETTINGS_EVENT)?.();
    expect(opened).toBe(2);

    disconnect();
    expect(disconnected).toEqual([NATIVE_MENU_OPEN_SETTINGS_EVENT]);
  });

  test("names the event the native shell emits", () => {
    expect(NATIVE_MENU_OPEN_SETTINGS_EVENT).toBe(
      "prisena://native-menu/open-settings",
    );
  });
});
