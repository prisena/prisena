import { describe, expect, test } from "bun:test";

const styles = await Bun.file(new URL("../src/styles.css", import.meta.url)).text();
const main = await Bun.file(new URL("../src/main.tsx", import.meta.url)).text();
const iconAdapter = await Bun.file(
  new URL("../src/components/primitives/WorkbenchIcon.tsx", import.meta.url),
).text();
const dockHost = await Bun.file(
  new URL("../src/components/workbench/WorkbenchDockHost.tsx", import.meta.url),
).text();
const paneNavigation = await Bun.file(
  new URL("../src/components/workbench/PaneNavigation.tsx", import.meta.url),
).text();
const inspectorWorkbench = await Bun.file(
  new URL("../src/components/InspectorWorkbench.tsx", import.meta.url),
).text();
const packageJson = await Bun.file(new URL("../package.json", import.meta.url)).json();

describe("VS Code-shaped Shell visual contract", () => {
  test("pins official Codicons behind one local adapter", () => {
    expect(packageJson.dependencies["@vscode/codicons"]).toBe("0.0.46-28");
    expect(main).toContain('import "@vscode/codicons/dist/codicon.css"');
    expect(iconAdapter).toContain("const codiconByName");
    expect(iconAdapter).toContain('explorer: "files"');
    expect(iconAdapter).toContain('split: "split-horizontal"');
  });

  test("declares distinct semantic roles for both resolved themes", () => {
    expect(styles).toContain("--surface-workbench: #121314;");
    expect(styles).toContain("--surface-tool: #191a1b;");
    expect(styles).toContain("--surface-action: #202122;");
    expect(styles).toContain("--surface-workbench: #ffffff;");
    expect(styles).toContain("--surface-tool: #fafafd;");
    expect(styles).toContain("--border-action: #d8d8d8;");
    expect(styles).toContain(".workbench-dock-region { position: relative;");
    expect(styles).toContain("background: var(--surface-tool)");
    expect(styles).toContain(".workspace-editor-host { min-width: 0;");
    expect(styles).toContain("border: 1px solid var(--border-editor)");
    expect(styles).toContain(".workspace-column { position: relative;");
    expect(styles).toContain("background: var(--surface-workbench)");
  });

  test("keeps active Pane and Tab framing neutral at rest", () => {
    expect(styles).toContain(
      ".workspace-column.is-active { border-color: var(--card-border); box-shadow: none; }",
    );
    const activeTab = styles.match(/\.workbench-tab\.is-active \{[^}]+\}/)?.[0] ?? "";
    expect(activeTab).toContain("background: var(--surface-selection-neutral)");
    expect(activeTab).not.toContain("accent");
  });

  test("flattens only named editor sections and keeps evidence islands explicit", () => {
    expect(styles).toContain(".panel--editor-section { background: transparent; border: 0;");
    expect(styles).toContain(".structure-entrypoints { min-width: 0;");
    expect(styles).toContain("border-bottom: 1px solid var(--border-editor)");
    expect(styles).toContain(".run-sql-evidence {");
    expect(styles).toContain("background: var(--surface-code)");
    expect(styles).toContain(".panel--metadata { border-color: var(--semantic-metadata-border)");
    expect(styles).toContain(".panel--data { border-color: var(--semantic-data-border)");
  });

  test("keeps visible stylesheet text at or above the accepted floor", () => {
    const literalSizes = [
      ...styles.matchAll(/(?:font-size:\s*|font:\s*[^;]*?\s)(\d+(?:\.\d+)?)px/g),
    ].map((match) => Number(match[1]));
    expect(literalSizes.filter((size) => size < 11)).toEqual([]);
  });

  test("keeps Tool View docking isolated from Workspace and native actions", () => {
    expect(dockHost).toContain("data-workbench-tool-region");
    expect(dockHost).toContain("WorkbenchLayoutTransition");
    expect(dockHost).not.toContain("useWorkbenchActions");
    expect(dockHost).not.toContain("workspaceActions");
    expect(dockHost).not.toContain("WorkspaceTabDnd");
    expect(dockHost).not.toContain("inspectorApi");
    expect(dockHost).toContain('t("shell.resetToolLayout")');
    expect(dockHost).toContain('onTransition({ type: "reset" })');
    expect(dockHost).toContain("toolViewInsertionIndex");
    expect(dockHost).toContain("toIndex: destination.index");
  });

  test("pins Modern UI Tab, Tool header, and named Shell slot geometry", () => {
    expect(styles).toContain('grid-template: "activity primary primary-sash center secondary-sash secondary"');
    expect(styles).toContain(".workspace-center-stack { grid-area: center;");
    expect(styles).toMatch(/\.pane-tab-bar \{[^}]*height: 32px[^}]*padding: 4px 0 4px 4px/);
    expect(styles).toMatch(/\.workbench-tab \{[^}]*height: 24px[^}]*margin: 0 4px 0 0/);
    expect(styles).toMatch(/\.workbench-tab__name \{[^}]*font-size: 13px; font-weight: 600/);
    expect(styles).toMatch(/\.workbench-tool-view > header \{[^}]*height: 28px/);
    expect(styles).toMatch(/\.workbench-tool-view > header > strong \{[^}]*font-size: 12px; font-weight: 600/);
    expect(styles).toContain(".workbench-tool-view > header > small { display: none; }");
  });

  test("reports requested Region visibility when responsive layout suppresses it", () => {
    expect(inspectorWorkbench).toContain(
      "aria-pressed={dockProjection.regions[region].requestedVisible}",
    );
    expect(inspectorWorkbench).not.toContain(
      "aria-pressed={dockProjection.regions[region].visible}",
    );
  });

  test("uses the VS Code 1.132 breadcrumb geometry with Prisena tone on icons", () => {
    expect(styles).toContain(
      ".session-navigation { min-width: 0; height: 22px; background: var(--surface-workbench); }",
    );
    expect(styles).toContain(
      ".session-route-bar { min-width: 0; height: 22px;",
    );
    expect(styles).toMatch(/\.structural-breadcrumbs \{[^}]*font-size: 13px/);
    expect(styles).toMatch(/\.structural-breadcrumbs li \{[^}]*max-width: 80%/);
    expect(styles).toContain(
      ".structural-breadcrumbs li:last-child .structural-breadcrumbs__separator { display: none; }",
    );
    expect(styles).toMatch(/\.structural-breadcrumbs__item-icon \{[^}]*width: 16px/);
    expect(styles).not.toContain("max-width: 220px");
    expect(styles).not.toContain(
      '.structural-breadcrumbs [aria-current="page"] { color: var(--breadcrumb-tone); font-weight:',
    );
    expect(styles).toMatch(
      /\.structural-breadcrumbs__item-icon \{[^}]*color: var\(--breadcrumb-tone\)/,
    );
    expect(styles).toContain("text-decoration: underline;");
    expect(styles).not.toContain(
      ".workspace-column[class*=\"is-level-\"] .structural-breadcrumbs [aria-current=\"page\"]",
    );
    expect(paneNavigation).toContain('<WorkbenchIcon name="chevron" />');
    expect(paneNavigation).toContain("structural-breadcrumbs__item-icon");
    expect(paneNavigation).toContain("renderTrigger={(open)");
  });
});
