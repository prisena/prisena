import { describe, expect, test } from "bun:test";
import {
  connectNativeSettingsMenu,
  NATIVE_MENU_OPEN_SETTINGS_EVENT,
} from "../src/nativeSettingsMenu";
import { nativeMenuHarness } from "./nativeMenuFixtures";

describe("native Settings menu adapter", () => {
  test("opens Settings only in the focused native Window across Workspace owners", async () => {
    const menu = nativeMenuHarness<null>();
    const opened: string[] = [];
    for (const label of ["workspace-a", "editor-a-1", "workspace-b", "editor-b-1"]) {
      await connectNativeSettingsMenu(() => { opened.push(label); }, menu.listen, label);
    }

    menu.emitTo("editor-b-1", NATIVE_MENU_OPEN_SETTINGS_EVENT, null);

    expect(opened).toEqual(["editor-b-1"]);
    expect(menu.subscriptions[3]?.options).toEqual({
      target: { kind: "WebviewWindow", label: "editor-b-1" },
    });
  });

  test("routes the fixed menu event into the Window's own surface", async () => {
    const menu = nativeMenuHarness<null>();
    let opened = 0;

    const disconnect = await connectNativeSettingsMenu(() => { opened += 1; }, menu.listen);

    expect(menu.subscriptions.map(({ event }) => event)).toEqual([NATIVE_MENU_OPEN_SETTINGS_EVENT]);
    menu.emitTo("main", NATIVE_MENU_OPEN_SETTINGS_EVENT, null);
    expect(opened).toBe(1);

    menu.emitTo("main", NATIVE_MENU_OPEN_SETTINGS_EVENT, null);
    expect(opened).toBe(2);

    disconnect();
    expect(menu.disconnected).toEqual([NATIVE_MENU_OPEN_SETTINGS_EVENT]);
  });

  test("names the event the native shell emits", () => {
    expect(NATIVE_MENU_OPEN_SETTINGS_EVENT).toBe(
      "prisena://native-menu/open-settings",
    );
  });
});
