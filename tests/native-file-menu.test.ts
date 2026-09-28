import { describe, expect, test } from "bun:test";
import {
  connectNativeFileMenu,
  NATIVE_MENU_OPEN_FILE_EVENT,
  NATIVE_MENU_OPEN_FOLDER_EVENT,
  type NativeMenuListen,
} from "../src/nativeFileMenu";
import { nativeMenuHarness } from "./nativeMenuFixtures";

describe("native File menu adapter", () => {
  test("routes the focused Window's picker intent only to its Workspace owner", async () => {
    const menu = nativeMenuHarness();
    const opened: [string, string, string | undefined][] = [];
    for (const owner of ["workspace-a", "workspace-b"]) {
      await connectNativeFileMenu({
        openFile: async (presentingWindow) => {
          opened.push([owner, "file", presentingWindow]);
        },
        openFolder: async (presentingWindow) => {
          opened.push([owner, "folder", presentingWindow]);
        },
      }, menu.listen, owner);
    }

    // A native emit_to reaches Any listeners and the exact labelled target.
    // An unscoped listener therefore reproduces the former multi-owner bug.
    for (const event of [NATIVE_MENU_OPEN_FILE_EVENT, NATIVE_MENU_OPEN_FOLDER_EVENT]) {
      menu.emitTo("workspace-b", event, { presentingWindow: "editor-b-2" });
    }

    expect(opened).toEqual([
      ["workspace-b", "file", "editor-b-2"],
      ["workspace-b", "folder", "editor-b-2"],
    ]);
    expect(menu.subscriptions.map(({ options }) => options)).toEqual([
      { target: { kind: "WebviewWindow", label: "workspace-a" } },
      { target: { kind: "WebviewWindow", label: "workspace-a" } },
      { target: { kind: "WebviewWindow", label: "workspace-b" } },
      { target: { kind: "WebviewWindow", label: "workspace-b" } },
    ]);
  });

  test("ignores malformed picker origins without falling back to a different Window", async () => {
    const menu = nativeMenuHarness();
    const opened: (string | undefined)[] = [];
    await connectNativeFileMenu({
      openFile: async (presentingWindow) => { opened.push(presentingWindow); },
      openFolder: async (presentingWindow) => { opened.push(presentingWindow); },
    }, menu.listen, "workspace-a");

    const invalidPayloads = [
      undefined,
      {},
      [],
      "editor-a-1",
      { presentingWindow: 7 },
      { presentingWindow: "" },
      { presentingWindow: "editor a" },
      { presentingWindow: "editor-a-1", other: true },
    ];
    for (const event of [NATIVE_MENU_OPEN_FILE_EVENT, NATIVE_MENU_OPEN_FOLDER_EVENT]) {
      for (const payload of invalidPayloads) menu.emitTo("workspace-a", event, payload);
    }
    expect(opened).toHaveLength(0);
  });

  test("routes fixed menu events through the existing picker actions", async () => {
    const menu = nativeMenuHarness();
    let openedFiles = 0;
    let openedFolders = 0;

    const disconnect = await connectNativeFileMenu({
      openFile: async () => { openedFiles += 1; },
      openFolder: async () => { openedFolders += 1; },
    }, menu.listen);

    expect(menu.subscriptions.map(({ event }) => event)).toEqual([
      NATIVE_MENU_OPEN_FILE_EVENT,
      NATIVE_MENU_OPEN_FOLDER_EVENT,
    ]);
    menu.emitTo("main", NATIVE_MENU_OPEN_FILE_EVENT, null);
    menu.emitTo("main", NATIVE_MENU_OPEN_FOLDER_EVENT, null);
    await Promise.resolve();
    expect(openedFiles).toBe(1);
    expect(openedFolders).toBe(1);

    disconnect();
    disconnect();
    expect(menu.disconnected).toEqual([
      NATIVE_MENU_OPEN_FILE_EVENT,
      NATIVE_MENU_OPEN_FOLDER_EVENT,
    ]);
  });

  test("cleans up a partially registered adapter when the second listener fails", async () => {
    const disconnected: string[] = [];
    const listen: NativeMenuListen = async (event) => {
      if (event === NATIVE_MENU_OPEN_FOLDER_EVENT) {
        throw new Error("listener unavailable");
      }
      return () => disconnected.push(event);
    };

    await expect(connectNativeFileMenu({
      openFile: async () => {},
      openFolder: async () => {},
    }, listen)).rejects.toThrow("listener unavailable");
    expect(disconnected).toEqual([NATIVE_MENU_OPEN_FILE_EVENT]);
  });
});
