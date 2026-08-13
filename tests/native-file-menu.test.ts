import { describe, expect, test } from "bun:test";
import {
  connectNativeFileMenu,
  NATIVE_MENU_OPEN_FILE_EVENT,
  NATIVE_MENU_OPEN_FOLDER_EVENT,
  type NativeMenuListen,
} from "../src/nativeFileMenu";

describe("native File menu adapter", () => {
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
