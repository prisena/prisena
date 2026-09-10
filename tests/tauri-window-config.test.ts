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
// Only a Workspace's fused title surface delegates movement through the DOM.
const chromeMarkup = (nativeTitlebar: boolean) => renderToStaticMarkup(
  createElement(I18nProvider, null, createElement(AppChrome, { nativeTitlebar })),
);

describe("macOS window chrome", () => {
  test("overlays native traffic lights into the WebView title surface", () => {
    const mainWindow = config.app?.windows?.[0];

    expect(mainWindow?.decorations).toBe(true);
    expect(mainWindow?.titleBarStyle).toBe("Overlay");
    expect(mainWindow?.hiddenTitle).toBe(true);
    expect(mainWindow?.trafficLightPosition).toEqual({ x: 14, y: 17 });
  });

  test("keeps the Editor Window toolbar's Command Center in the same centred column", () => {
    // The leading grid cell stays empty rather than collapsing the three-column
    // grid, so the Quick Access widget — which centres on the Window — still
    // opens concentric with the trigger it belongs to (ADR-0121).
    expect(chromeStyles).toContain(
      ".app-chrome.is-native-toolbar { -webkit-app-region: no-drag; }",
    );
    expect(chromeStyles).toContain(
      ".app-chrome.is-native-toolbar .app-chrome__center { grid-column: 2; }",
    );
    expect(chromeStyles).toContain(
      ".app-chrome.is-native-toolbar .app-chrome__actions { grid-column: 3; }",
    );
    expect(chromeStyles).toMatch(
      /\.app-chrome \{[^}]*grid-template-columns: minmax\(0, 1fr\) auto minmax\(0, 1fr\)/,
    );
    expect(chromeStyles).not.toContain("justify-self: start");
    expect(chromeStyles).toMatch(
      /\.app-chrome__center \{[^}]*justify-self: center/,
    );
  });

  test("authorizes every owned native Window without widening to arbitrary labels", () => {
    expect(chromeMarkup(false)).toContain('data-tauri-drag-region="deep"');
    expect(chromeMarkup(true)).not.toContain('data-tauri-drag-region="deep"');
    expect(chromeMarkup(true)).not.toContain('app-chrome__native-controls');
    expect(capability.windows).toEqual(["main", "prisena-window-*"]);
    expect(editorCapability.windows).toEqual(["prisena-editor-*"]);
    expect(editorCapability.permissions).toEqual(["core:default"]);
    expect(capability.windows).not.toContain("*");
    expect(capability.permissions).toContain(
      "core:window:allow-start-dragging",
    );
  });

  test("keeps the macOS delivery on an exact application resource allowlist", () => {
    expect(config.identifier).toBe("app.prisena.desktop");
    expect(config.bundle?.targets).toEqual(["app"]);
    expect(config.bundle?.resources).toEqual({
      "icons/Assets.car": "Assets.car",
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

  test("prepares the offline generator and tracked icon before every native launch/build", () => {
    expect(config.build?.beforeDevCommand).toBe("python3 scripts/prepare-orc-generator.py && python3 scripts/prepare-generator-runtime.py && bun run icon && bun run dev");
    expect(config.build?.beforeBuildCommand).toBe("python3 scripts/prepare-orc-generator.py && python3 scripts/prepare-generator-runtime.py && bun run icon && bun run build");
    expect(config.build?.beforeBundleCommand).toBe("python3 scripts/prepare-orc-generator.py --verify && python3 scripts/prepare-generator-runtime.py --verify");
  });
});
