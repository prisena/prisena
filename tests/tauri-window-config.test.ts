import { describe, expect, test } from "bun:test";

interface WindowConfig {
  decorations?: boolean;
  titleBarStyle?: string;
  hiddenTitle?: boolean;
  trafficLightPosition?: { x?: number; y?: number };
}

const config = await Bun.file(
  new URL("../src-tauri/tauri.conf.json", import.meta.url),
).json() as { app?: { windows?: WindowConfig[] } };
const capability = await Bun.file(
  new URL("../src-tauri/capabilities/default.json", import.meta.url),
).json() as { windows?: string[]; permissions?: string[] };
const inspectorViews = await Bun.file(
  new URL("../src/components/InspectorViews.tsx", import.meta.url),
).text();

describe("macOS window chrome", () => {
  test("overlays native traffic lights into the WebView title surface", () => {
    const mainWindow = config.app?.windows?.[0];

    expect(mainWindow?.decorations).toBe(true);
    expect(mainWindow?.titleBarStyle).toBe("Overlay");
    expect(mainWindow?.hiddenTitle).toBe(true);
    expect(mainWindow?.trafficLightPosition).toEqual({ x: 14, y: 17 });
  });

  test("authorizes the full app bar to start native dragging", () => {
    expect(inspectorViews).toContain('data-tauri-drag-region="deep"');
    expect(capability.windows).toEqual(["main"]);
    expect(capability.permissions).toContain(
      "core:window:allow-start-dragging",
    );
  });
});
