import { describe, expect, test } from "bun:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { AppChrome } from "../src/components/workbench/AppChrome";
import { I18nProvider } from "../src/i18n";

interface WindowConfig {
  decorations?: boolean;
  titleBarStyle?: string;
  hiddenTitle?: boolean;
  trafficLightPosition?: { x?: number; y?: number };
}

interface TauriConfig {
  identifier?: string;
  build?: { beforeDevCommand?: string; beforeBuildCommand?: string; beforeBundleCommand?: string };
  app?: { windows?: WindowConfig[] };
  bundle?: {
    targets?: string[];
    resources?: Record<string, string>;
    icon?: string[];
    externalBin?: string[];
  };
}

const config = await Bun.file(
  new URL("../src-tauri/tauri.conf.json", import.meta.url),
).json() as TauriConfig;
const capability = await Bun.file(
  new URL("../src-tauri/capabilities/default.json", import.meta.url),
).json() as { windows?: string[]; permissions?: string[] };
const editorCapability = await Bun.file(
  new URL("../src-tauri/capabilities/editor-window.json", import.meta.url),
).json() as { windows?: string[]; permissions?: string[] };
const chromeStyles = await Bun.file(
  new URL("../src/styles/chrome.css", import.meta.url),
).text();
// One fused title surface, worn by every window, which moves the window it is
// drawn in by naming it (ADR-0126, ADR-0127).
const chromeMarkup = renderToStaticMarkup(
  createElement(I18nProvider, null, createElement(AppChrome, null)),
);

describe("macOS window chrome", () => {
  test("overlays native traffic lights into the WebView title surface", () => {
    const mainWindow = config.app?.windows?.[0];

    expect(mainWindow?.decorations).toBe(true);
    expect(mainWindow?.titleBarStyle).toBe("Overlay");
    expect(mainWindow?.hiddenTitle).toBe(true);
    expect(mainWindow?.trafficLightPosition).toEqual({ x: 14, y: 17 });
  });

  test("keeps every window's Command Center in the same centred column", () => {
    // One three-column grid, stated once. The Quick Access widget centres on
    // the Window, so the Command Center has to as well (ADR-0121), and there is
    // no longer a toolbar variant that moves either column (ADR-0126).
    expect(chromeStyles).not.toContain("is-native-toolbar");
    expect(chromeStyles).not.toContain("grid-column");
    expect(chromeStyles).toMatch(
      /\.app-chrome \{[^}]*grid-template-columns: minmax\(0, 1fr\) auto minmax\(0, 1fr\)/,
    );
    expect(chromeStyles).not.toContain("justify-self: start");
    expect(chromeStyles).toMatch(
      /\.app-chrome__center \{[^}]*justify-self: center/,
    );
  });

  test("authorizes every owned native Window without widening to arbitrary labels", () => {
    // The one chrome carries the traffic-light spacer wherever it is rendered
    // and no drag region at all: an Editor Window's `invoke` arrives as its
    // opener, so the row names its own window instead and only the Workspace
    // capability has to hold the permission that names it (ADR-0127).
    expect(chromeMarkup).not.toContain("data-tauri-drag-region");
    expect(chromeMarkup).toContain("app-chrome__native-controls");
    expect(capability.windows).toEqual(["main", "prisena-window-*"]);
    expect(editorCapability.windows).toEqual(["prisena-editor-*"]);
    expect(editorCapability.permissions).toEqual(["core:default"]);
    expect(capability.windows).not.toContain("*");
    expect(capability.permissions).toEqual([
      "core:default",
      "core:window:allow-start-dragging",
    ]);
    expect(capability.permissions).not.toContain("dialog:allow-open");
    expect(editorCapability.permissions).not.toContain("dialog:allow-open");
  });

  test("keeps the macOS delivery on an exact application resource allowlist", () => {
    expect(config.identifier).toBe("app.prisena.desktop");
    expect(config.bundle?.targets).toEqual(["app"]);
    expect(config.bundle?.resources).toEqual({
      "icons/Assets.car": "Assets.car",
      "resources/format-plugins/": "format-plugins/",
      "resources/generator-runtime/": "generator-runtime/",
      "resources/orc-generator/": "orc-generator/",
    });
    expect(config.bundle?.icon).toEqual(["icons/AppIcon.icns"]);
    expect(config.bundle?.externalBin ?? []).toEqual([]);

    const serializedInputs = JSON.stringify({
      resources: config.bundle?.resources,
      icon: config.bundle?.icon,
      externalBin: config.bundle?.externalBin ?? [],
    });
    for (const forbidden of [
      "tests/",
      "test-data/",
      "scripts/",
      "silo",
      "mcli",
      "docker",
    ]) {
      expect(serializedInputs.toLowerCase()).not.toContain(forbidden);
    }
  });

  test("verifies format plugins and prepares offline helpers before every native launch/build", () => {
    const pluginCheck = "cargo run --locked --quiet -p prisena-format-plugin-host --bin prisena-format-plugin-assets -- check";
    expect(config.build?.beforeDevCommand).toBe(`${pluginCheck} && python3 scripts/prepare-orc-generator.py && python3 scripts/prepare-generator-runtime.py && bun run icon && bun run dev`);
    expect(config.build?.beforeBuildCommand).toBe(`${pluginCheck} && python3 scripts/prepare-orc-generator.py && python3 scripts/prepare-generator-runtime.py && bun run icon && bun run build:native`);
    expect(config.build?.beforeBundleCommand).toBe(`${pluginCheck} && python3 scripts/prepare-orc-generator.py --verify && python3 scripts/prepare-generator-runtime.py --verify`);
  });
});
