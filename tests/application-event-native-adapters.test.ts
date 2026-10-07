import { expect, test } from "bun:test";
import { nativeCapabilityDirectoryDependencies } from "../src/formats/frontend/native";
import { connectApplicationSettingsChanges, DEFAULT_SETTINGS_VIEW } from "../src/applicationSettings";

test("directory and Settings bootstrap never install a child callback through inherited Owner IPC", async () => {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
  const requests: string[] = [];
  const handlers = new Map<string, (payload: unknown) => void>();
  let childCallbacks = 0;
  const child = { location: { hash: "#editor-window=editor-1&warm" }, opener: {},
    __TAURI_INTERNALS__: { transformCallback() { childCallbacks++; throw Error("callback belongs to child; IPC belongs to Owner"); } },
  };
  Reflect.set(child.opener, "__prisenaEditorWindows", {
    async listenApplicationEvent(id: string, documentWindow: Window, name: string, receive: (payload: unknown) => void) {
      expect(id).toBe("editor-1"); expect(documentWindow).toBe(child as unknown as Window);
      requests.push(name); handlers.set(name, receive); return () => { handlers.delete(name); };
    },
  });
  Object.defineProperty(globalThis, "window", { configurable: true, value: child });
  try {
    const seen: unknown[] = [];
    const offDirectory = await nativeCapabilityDirectoryDependencies().listen(payload => seen.push(payload));
    const offSettings = await connectApplicationSettingsChanges(view => seen.push(view));
    expect(requests).toEqual(["format-capability-directory-changed", "prisena://application-settings/changed"]);
    handlers.get(requests[0]!)!({ streamId: "stream", revision: "2" });
    handlers.get(requests[1]!)!(DEFAULT_SETTINGS_VIEW);
    expect(seen).toEqual([{ streamId: "stream", revision: "2" }, DEFAULT_SETTINGS_VIEW]);
    expect(childCallbacks).toBe(0);
    offDirectory(); offSettings(); expect(handlers.size).toBe(0);
  } finally {
    if (previous) Object.defineProperty(globalThis, "window", previous); else Reflect.deleteProperty(globalThis, "window");
  }
});
