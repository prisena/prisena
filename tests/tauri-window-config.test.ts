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
  build?: {
    beforeDevCommand?: string;
    beforeBuildCommand?: string;
    beforeBundleCommand?: string;
    devUrl?: string;
    frontendDist?: string;
  };
  app?: { windows?: WindowConfig[] };
  bundle?: {
    active?: boolean;
    targets?: string[];
    resources?: Record<string, string>;
    icon?: string[];
    externalBin?: string[];
    macOS?: { minimumSystemVersion?: string; infoPlist?: string };
  };
}

const config = await Bun.file(
  new URL("../src-tauri/tauri.conf.json", import.meta.url),
).json() as TauriConfig;
const bundleOverlay = await Bun.file(
  new URL("../src-tauri/tauri.bundle.conf.json", import.meta.url),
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
const tokenStyles = await Bun.file(
  new URL("../src/styles/tokens.css", import.meta.url),
).text();
const editorWindowsSource = await Bun.file(
  new URL("../src-tauri/src/editor_windows.rs", import.meta.url),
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
    expect(mainWindow?.trafficLightPosition).toEqual({ x: 14, y: 19.5 });
  });

  test("centres the traffic lights on the title row's mid-line", () => {
    // tao makes the title-bar container `14 + y` points tall and AppKit keeps
    // the 14pt buttons 9pt above its bottom edge (macOS 26 and later), so a
    // circle's centre lies `y - 9 + 7` points below the window's top: the
    // line the app name and the Command Center are centred on.
    const titlebarHeight = Number(tokenStyles.match(/--titlebar-height: (\d+)px/)?.[1]);
    const y = config.app?.windows?.[0]?.trafficLightPosition?.y ?? Number.NaN;
    expect(y - 9 + 14 / 2).toBe(titlebarHeight / 2);
    // The builders that create every window state the one position the
    // config mirrors.
    expect(editorWindowsSource).toContain(
      "const TRAFFIC_LIGHT_POSITION: LogicalPosition<f64> = LogicalPosition::new(14.0, 19.5);",
    );
    expect(editorWindowsSource.match(/\.traffic_light_position\([^)]*\)/g)).toEqual([
      ".traffic_light_position(TRAFFIC_LIGHT_POSITION)",
      ".traffic_light_position(TRAFFIC_LIGHT_POSITION)",
    ]);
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

  test("bundles Prisena.app with the Tauri bundler and keeps the sidecar in the build-only overlay", () => {
    // ADR-0155: the Tauri CLI assembles Prisena.app. The Worker sidecar and the
    // Assets.car resource live in src-tauri/tauri.bundle.conf.json, which only
    // `bun run app:build` passes, so `cargo check`/`cargo test` never require a
    // staged sidecar binary.
    expect(config.identifier).toBe("app.prisena.desktop");
    expect(config.bundle?.active).toBe(true);
    expect(config.bundle?.targets).toEqual(["app"]);
    expect(config.bundle?.resources).toBeUndefined();
    expect(config.bundle?.externalBin).toBeUndefined();
    expect(config.bundle?.macOS?.minimumSystemVersion).toBe("26.0");
    expect(config.bundle?.macOS?.infoPlist).toBe("Info.plist");
    expect(bundleOverlay.bundle?.externalBin).toEqual(["binaries/prisena-default-worker"]);
    expect(bundleOverlay.bundle?.resources).toEqual({ "icons/Assets.car": "Assets.car" });
  });
  test("embeds the current app icon without falling back to legacy icon files", () => {
    // Tauri codegen reads this even with bundling disabled: macOS development
    // uses the ICNS, while its default window icon requires a PNG.
    expect(config.bundle?.icon).toEqual(["icons/AppIcon.icns", "icons/AppIcon.png"]);
  });
  test("prepares the icon and Worker before the dev server and before the frontend bundle", () => {
    // Host and Worker come from one Cargo workspace; the hooks only make sure the
    // Worker binary exists beside the host executable (ADR-0155, docs/BUILD.md).
    expect(config.build?.beforeDevCommand).toBe(
      "bun run icon && bun run scripts/build-worker.ts && bun run dev:browser",
    );
    expect(config.build?.beforeBuildCommand).toBe(
      "bun run icon && bun run scripts/build-worker.ts --release --sidecar && bun run build",
    );
    expect(config.build?.beforeBundleCommand).toBeUndefined();
    expect(config.build?.devUrl).toBe("http://localhost:1420");
    expect(config.build?.frontendDist).toBe("../dist");
  });
});
