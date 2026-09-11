import { describe, expect, test } from "bun:test";
import type { EventCallback, Options } from "@tauri-apps/api/event";
import {
  connectNativeFileMenu,
  NATIVE_MENU_OPEN_FILE_EVENT,
  NATIVE_MENU_OPEN_FOLDER_EVENT,
  type NativeMenuListen,
} from "../src/nativeFileMenu";

describe("native File menu adapter", () => {
  test("routes the focused Window's picker intent only to its Workspace owner", async () => {
    const subscriptions: {
      event: string;
      handler: EventCallback<unknown>;
      options?: Options;
    }[] = [];
    const listen: NativeMenuListen = async (event, handler, options) => {
      subscriptions.push({ event, handler, options });
      return () => {};
    };
    const opened: [string, string, string | undefined][] = [];
    for (const owner of ["workspace-a", "workspace-b"]) {
      await connectNativeFileMenu({
        openFile: async (presentingWindow) => {
          opened.push([owner, "file", presentingWindow]);
        },
        openFolder: async (presentingWindow) => {
          opened.push([owner, "folder", presentingWindow]);
        },
      }, listen, owner);
    }

    // A native emit_to reaches Any listeners and the exact labelled target.
    // An unscoped listener therefore reproduces the former multi-owner bug.
    for (const event of [NATIVE_MENU_OPEN_FILE_EVENT, NATIVE_MENU_OPEN_FOLDER_EVENT]) {
      for (const subscription of subscriptions) {
        const target = subscription.options?.target;
        const receives = target === undefined
          || target === "workspace-b"
          || (typeof target === "object" && (
            target.kind === "Any"
            || ("label" in target && target.label === "workspace-b")
          ));
        if (subscription.event === event && receives) {
          subscription.handler({
            event,
            id: 1,
            payload: { presentingWindow: "editor-b-2" },
          });
        }
      }
    }

    expect(opened).toEqual([
      ["workspace-b", "file", "editor-b-2"],
      ["workspace-b", "folder", "editor-b-2"],
    ]);
    expect(subscriptions.map(({ options }) => options)).toEqual([
      { target: { kind: "WebviewWindow", label: "workspace-a" } },
      { target: { kind: "WebviewWindow", label: "workspace-a" } },
      { target: { kind: "WebviewWindow", label: "workspace-b" } },
      { target: { kind: "WebviewWindow", label: "workspace-b" } },
    ]);
  });

  test("ignores malformed picker origins without falling back to a different Window", async () => {
    const handlers: EventCallback<unknown>[] = [];
    const listen: NativeMenuListen = async (_event, handler) => {
      handlers.push(handler);
      return () => {};
    };
    const opened: (string | undefined)[] = [];
    await connectNativeFileMenu({
      openFile: async (presentingWindow) => { opened.push(presentingWindow); },
      openFolder: async (presentingWindow) => { opened.push(presentingWindow); },
    }, listen, "workspace-a");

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
    for (const handler of handlers) {
      for (const payload of invalidPayloads) {
        handler({ event: NATIVE_MENU_OPEN_FILE_EVENT, id: 1, payload });
      }
    }
    expect(opened).toHaveLength(0);
  });

  test("routes fixed menu events through the existing picker actions", async () => {
    const handlers = new Map<string, () => void>();
    const disconnected: string[] = [];
    const listen: NativeMenuListen = async (event, handler) => {
      handlers.set(event, () => handler({ event, id: 1, payload: null }));
      return () => disconnected.push(event);
    };
    let openedFiles = 0;
    let openedFolders = 0;

    const disconnect = await connectNativeFileMenu({
      openFile: async () => { openedFiles += 1; },
      openFolder: async () => { openedFolders += 1; },
    }, listen);

    expect([...handlers.keys()]).toEqual([
      NATIVE_MENU_OPEN_FILE_EVENT,
      NATIVE_MENU_OPEN_FOLDER_EVENT,
    ]);
    handlers.get(NATIVE_MENU_OPEN_FILE_EVENT)?.();
    handlers.get(NATIVE_MENU_OPEN_FOLDER_EVENT)?.();
    await Promise.resolve();
    expect(openedFiles).toBe(1);
    expect(openedFolders).toBe(1);

    disconnect();
    disconnect();
    expect(disconnected).toEqual([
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
