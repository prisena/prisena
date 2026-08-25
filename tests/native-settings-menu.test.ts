import { describe, expect, test } from "bun:test";
import {
  connectNativeSettingsMenu,
  NATIVE_MENU_OPEN_SETTINGS_EVENT,
  type NativeMenuListen,
} from "../src/nativeSettingsMenu";

describe("native Settings menu adapter", () => {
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
