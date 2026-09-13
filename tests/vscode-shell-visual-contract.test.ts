import { describe, expect, test } from "bun:test";
import { SEMANTIC_MARK_BY_ID, WORKBENCH_ICON_BINDINGS } from "../src/generated/semanticMarks";
import { stylesheet as styles } from "./stylesheet";

/** The Codicon a Shell icon name draws, through the registry, or null for an authored mark. */
const codiconFor = (name: keyof typeof WORKBENCH_ICON_BINDINGS) => {
  const rendition = SEMANTIC_MARK_BY_ID[WORKBENCH_ICON_BINDINGS[name]]?.renditions.standard;
  return rendition?.kind === "provider" ? rendition.name : null;
};

const darkTheme = styles.match(/:root\s*\{([^}]*)\}/)?.[1] ?? "";
const lightTheme = styles.match(/\[data-theme="light"\]\s*\{([^}]*)\}/)?.[1] ?? "";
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
  new URL("../src/components/workbench/InspectorWorkbench.tsx", import.meta.url),
).text();
const layoutControls = await Bun.file(
  new URL("../src/components/workbench/WorkbenchLayoutControls.tsx", import.meta.url),
).text();
const commandCenter = await Bun.file(
  new URL("../src/components/workbench/CommandCenter.tsx", import.meta.url),
).text();
const appChrome = await Bun.file(
  new URL("../src/components/workbench/AppChrome.tsx", import.meta.url),
).text();
// `stylesheet` inlines the imports, so the order the cascade depends on is only
// visible in the manifest itself.
const styleManifest = await Bun.file(
  new URL("../src/styles.css", import.meta.url),
).text();
const workspaceExplorer = await Bun.file(
  new URL("../src/components/explorer/WorkspaceExplorer.tsx", import.meta.url),
).text();
const sqlEditor = await Bun.file(
  new URL("../src/components/sql-editor/SessionCodeMirrorEditor.tsx", import.meta.url),
).text();
const packageJson = await Bun.file(new URL("../package.json", import.meta.url)).json();
const sessionRoute = await Bun.file(
  new URL("../src/components/workbench/SessionRoute.tsx", import.meta.url),
).text();
const accountCard = await Bun.file(
  new URL("../src/components/primitives/AccountCard.tsx", import.meta.url),
).text();
const accountCollection = await Bun.file(
  new URL("../src/components/table/AccountCollection.tsx", import.meta.url),
).text();
const accountEvidence = await Bun.file(
  new URL("../src/components/primitives/accountEvidence.ts", import.meta.url),
).text();

const accountPages = await Bun.file(
  new URL("../src/components/parquet/ParquetAccountPages.tsx", import.meta.url),
).text();
const physicalEntriesTool = await Bun.file(
  new URL("../src/components/workbench/PhysicalEntriesToolView.tsx", import.meta.url),
).text();

const sourceFiles = await Array.fromAsync(
  new Bun.Glob("src/**/*.tsx").scan({ cwd: new URL("..", import.meta.url).pathname }),
).then((paths) => Promise.all(paths.map(async (path) => ({
  path,
  text: await Bun.file(new URL(`../${path}`, import.meta.url)).text(),
}))));

const sources = sourceFiles.map((file) => file.text).join("\n");

describe("VS Code-shaped Shell visual contract", () => {
  test("pins official Codicons behind one local adapter", () => {
    expect(packageJson.dependencies["@vscode/codicons"]).toBe("0.0.46-28");
    expect(main).toContain('import "@vscode/codicons/dist/codicon.css"');
    // The adapter holds no table of its own (ADR-0105): a name is a registry
    // binding, and the Codicon it draws is that mark's provider rendition.
    expect(iconAdapter).toContain("WORKBENCH_ICON_BINDINGS");
    expect(iconAdapter).not.toContain("codiconByName");
    expect(iconAdapter).not.toContain("SEMANTIC_MARK_ID");
    expect(codiconFor("explorer")).toBe("files");
    expect(codiconFor("split")).toBe("split-horizontal");
    expect(codiconFor("parquet")).toBeNull();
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
    expect(styles).toMatch(
      /\.workspace-editor-host \{[^}]*border: 1px solid var\(--card-border\)/,
    );
    expect(styles).toMatch(
      /\.workbench-dock-region \{[^}]*border: 1px solid var\(--card-border\)/,
    );
    expect(styles).toContain(".workspace-column { position: relative;");
    expect(styles).toContain("background: var(--surface-workbench)");
  });

  test("keeps outer chrome on the navigation plane and frames Quick Access", () => {
    expect(darkTheme).toContain("--surface-titlebar: #181818;");
    expect(darkTheme).toContain("--border-titlebar: #2b2b2b;");
    expect(darkTheme).toContain("--shadow-titlebar: 0 0 6px rgba(0, 0, 0, .08);");
    expect(darkTheme).toContain("--titlebar-foreground: #cccccc;");
    expect(darkTheme).not.toContain("--shadow-titlebar: none;");
    expect(lightTheme).toContain("--surface-tool: #fafafd;");
    expect(lightTheme).toContain("--surface-titlebar: #fafafd;");
    expect(lightTheme).toContain("--surface-backdrop: #fafafd;");
    expect(lightTheme).toContain("--border-titlebar: transparent;");
    expect(lightTheme).toContain("--shadow-titlebar: none;");
    expect(lightTheme).toContain("--titlebar-foreground: #1e1e1e;");
    expect(styles).toMatch(
      /\.app-chrome \{[^}]*background: var\(--surface-titlebar\)[^}]*border-bottom: 1px solid var\(--border-titlebar\)[^}]*box-shadow: var\(--shadow-titlebar\)/,
    );
    expect(styles).not.toMatch(/\.app-chrome \{[^}]*background: transparent/);
    expect(styles).toMatch(
      /\.command-center \{[^}]*border: 1px solid var\(--command-center-border\)/,
    );
    expect(styles).toMatch(
      /\.status-bar \{[^}]*background: transparent/,
    );
  });

  test("uses the Code-OSS 1.132 regular single-label Command Center typography", () => {
    // Transparent at rest inside a hairline; the fill and the stronger border
    // arrive only on hover or while the widget is open.
    expect(styles).toMatch(
      /\.app-chrome__center \{[^}]*width: min\(38vw, 600px\)/,
    );
    expect(styles).toMatch(
      /\.command-center \{[^}]*height: 22px[^}]*color: var\(--command-center-fg\)[^}]*background: transparent[^}]*font-size: 12px[^}]*font-weight: 400[^}]*line-height: 22px/,
    );
    expect(styles).toMatch(
      /\.command-center:hover,\s*\.command-center\[data-state="open"\] \{[^}]*color: var\(--command-center-active-fg\)[^}]*background: var\(--command-center-active-bg\)[^}]*border-color: var\(--command-center-active-border\)/,
    );
    expect(styles).toMatch(
      /\.command-center > \.workbench-icon \{[^}]*font-size: 14px[^}]*opacity: \.8/,
    );
    expect(styles).toMatch(
      /\.command-center > span \{[^}]*font: inherit/,
    );
    expect(styles).toContain(".command-center.is-hidden { visibility: hidden; }");
    expect(styles).toContain(".app-chrome.is-inactive > * { opacity: .6; }");
    expect(styles).not.toContain(".command-center > small");
    expect(styles).not.toContain(".command-center kbd");
    // The keybinding lives in the tooltip, not in a chip inside the trigger.
    expect(commandCenter).not.toContain("<kbd");
    expect(commandCenter).toContain('t("commandCenter.triggerTitle"');
    expect(commandCenter).toContain('t("commandCenter.triggerTitleWithRoute"');
  });

  test("frames Quick Access as the 1.132 quick input", () => {
    // The widget belongs to the Window: a fixed anchor 6px under the top edge
    // carries it over the title bar, centred, at upstream's 600px cap.
    expect(styles).toMatch(
      /\.quick-input-anchor \{[^}]*position: fixed; top: 6px; left: 50%/,
    );
    expect(commandCenter).toContain('className="quick-input-anchor"');
    expect(commandCenter).toContain("avoidCollisions={false}");
    expect(commandCenter).toContain("sideOffset={0}");
    expect(styles).toMatch(
      /\.quick-input \{[^}]*width: min\(62vw, 600px\)[^}]*border: 1px solid var\(--border-widget\)[^}]*border-radius: var\(--radius-outer\)[^}]*box-shadow: var\(--shadow-widget\)/,
    );
    expect(styles).toMatch(
      /\.quick-input\[data-state="open"\] \{ animation: quick-input-open 250ms/,
    );
    expect(styles).toMatch(
      /\.quick-input\[data-state="closed"\] \{ animation: quick-input-close 150ms/,
    );
    expect(styles).toMatch(
      /@media \(prefers-reduced-motion: reduce\) \{\s*\.quick-input\[data-state="open"\],\s*\.quick-input\[data-state="closed"\] \{ animation: none; \}/,
    );
    // A 26px input box on the `input.*` colours with an inset focus ring.
    expect(styles).toMatch(
      /\.quick-input__header \{[^}]*padding: 6px 6px 4px/,
    );
    expect(styles).toMatch(
      /\.quick-input__input \{[^}]*height: 26px; padding: 4px 6px[^}]*background: var\(--input-background\); border: 1px solid var\(--input-border\)/,
    );
    expect(styles).toMatch(
      /\.quick-input__input:focus-visible \{[^}]*outline: 1px solid var\(--focus-ring\); outline-offset: -1px/,
    );
    // 22px rows, an inline description, and the accent-filled focused row.
    expect(styles).toMatch(
      /\.quick-input__list \{[^}]*max-height: calc\(20 \* 22px\)[^}]*line-height: 22px/,
    );
    expect(styles).toMatch(
      /\.quick-input__row \{[^}]*min-height: 22px[^}]*border-radius: var\(--radius-control\)/,
    );
    expect(styles).toContain(
      ".quick-input__row.has-separator { border-top: 1px solid var(--picker-group-border); }",
    );
    expect(styles).toContain(
      ".quick-input__row.is-focused.has-separator { border-top-color: transparent; }",
    );
    expect(styles).toMatch(
      /\.quick-input__row\.is-focused \{[^}]*color: var\(--quick-input-focus-fg\); background: var\(--quick-input-focus-bg\)/,
    );
    expect(styles).toMatch(
      /\.quick-input__highlight \{[^}]*color: var\(--list-highlight-fg\); font-weight: 700/,
    );
    // Upstream's anchored-picker geometry for the Pane-local host.
    expect(styles).toMatch(/\.quick-input--anchored \{[^}]*width: 380px/);
    expect(styles).toMatch(
      /\.quick-input--anchored \.quick-input__list \{[^}]*max-height: 200px/,
    );
    // The sheet is one file, imported directly after the title bar's own.
    expect(styleManifest).toMatch(
      /@import "\.\/styles\/chrome\.css";\n@import "\.\/styles\/quick-input\.css";/,
    );
    expect(styles).not.toContain(".command-center-popover");
    expect(styles).not.toContain(".structural-quick-navigation");
    // No footer and no visible count: the count is an off-screen live region.
    expect(commandCenter).not.toContain("commandCenter.keyboardHelp");
    expect(commandCenter).toContain(
      'className="quick-input__visible-count visually-hidden" aria-live="polite"',
    );
  });

  test("lays the Welcome out as the 1.132 Getting Started page", () => {
    // Upstream's `.gettingStartedCategoriesContainer`: 90% of the host capped
    // at 1200px, five columns so the two lists sit either side of a gutter,
    // and a 25% top band the header hangs from.
    expect(styles).toMatch(
      /\.workspace-welcome__container \{[^}]*width: 90%; max-width: 1200px[^}]*grid-template-columns: 1fr 6fr 1fr 6fr 1fr[^}]*grid-template-rows: 25% minmax\(min-content, auto\) min-content/,
    );
    expect(styles).toContain(
      'grid-template-areas: ". header header header ." ". left . right ." ". footer footer footer .";',
    );
    // The constrained forms are container queries, not media queries: upstream
    // reads the Editor part's own size, and with both Sidebars and the Bottom
    // Panel open it is the Pane, not the Window, that turns constrained. Width
    // 400px stacks the columns and drops the header; height 600px drops the
    // header alone. The padding sits inside the grid so the query sees the
    // whole Pane.
    expect(styles).toContain(".workspace-welcome { container-type: size; }");
    expect(styles).toMatch(
      /\.workspace-empty-column \{[^}]*overflow: auto;[^}]*\}/,
    );
    expect(styles).not.toMatch(/\.workspace-empty-column \{[^}]*padding:/);
    expect(styles).toMatch(
      /@container \(max-width: 400px\) \{\s*\.workspace-welcome__container \{[^}]*grid-template-areas: "left" "right" "footer"/,
    );
    expect(styles).toMatch(
      /@container \(max-width: 400px\) \{[\s\S]*?\.workspace-welcome__header \{ display: none; \}/,
    );
    expect(styles).toMatch(
      /@container \(max-height: 600px\) \{[\s\S]*?\.workspace-welcome__header \{ display: none; \}/,
    );
    // A row is one flex line, so a link and its hint share a baseline.
    expect(styles).toMatch(
      /\.workspace-welcome__list > li \{[^}]*display: flex; align-items: center/,
    );

    // The `fontRamp.css` steps the plan pinned: Heading 1, Heading 2, Body 1.
    expect(styles).toMatch(
      /\.workspace-welcome__header h1 \{[^}]*font-size: 26px; font-weight: 600/,
    );
    expect(styles).toMatch(
      /\.workspace-welcome__subtitle \{[^}]*font-size: 18px; font-weight: 600/,
    );
    expect(styles).toMatch(
      /\.workspace-welcome__description \{ max-width: 590px;[^}]*font-size: 13px/,
    );

    // 24px rows of link, not cards: one line-height governs the list and the
    // control inside it, so a row never grows a second box.
    expect(styles).toMatch(/\.workspace-welcome__list \{[^}]*line-height: 24px/);
    expect(styles).toMatch(
      /\.workspace-welcome__link \{[^}]*color: var\(--text-link\)[^}]*background: transparent; border: 0; font-size: 13px; line-height: 24px/,
    );
    // Hover recolours the glyph with the label; upstream draws no underline.
    expect(styles).toMatch(
      /\.workspace-welcome__link:hover:not\(:disabled\),\s*\.workspace-welcome__link:hover:not\(:disabled\) > \.workbench-icon \{ color: var\(--text-link-active\); \}/,
    );
    expect(styles).toMatch(
      /\.workspace-welcome__link \{[^}]*text-decoration: none/,
    );
    expect(styles).toMatch(
      /\.workspace-welcome__link > \.workbench-icon \{ padding-right: 8px; font-size: 20px; \}/,
    );
    expect(styles).toContain(
      ".workspace-welcome__path { flex: 1; min-width: 0; padding-left: 1em; overflow: hidden; color: var(--text-muted); text-overflow: ellipsis; }",
    );

    // `keybindingLabel.css`, every colour through a token. The 3px corner is
    // upstream's literal and sits below the ramp rather than inside it, so the
    // stray-radius guard has nothing to catch.
    expect(styles).toMatch(
      /\.workspace-welcome__shortcuts \{[^}]*display: flex; justify-content: space-between/,
    );
    expect(styles).toMatch(
      /\.workspace-welcome__shortcuts kbd \{ min-width: 12px; margin: 0 2px; padding: 3px 5px;[^}]*color: var\(--keybinding-fg\); background: var\(--keybinding-bg\); border: 1px solid var\(--keybinding-border\); border-bottom-color: var\(--keybinding-bottom-border\); border-radius: 3px;[^}]*font-size: 11px/,
    );

    // The split-button cards and their menus are gone from the component, so
    // the popover they opened has no caller left in it either.
    const welcome = sourceFiles
      .find((file) => file.path.endsWith("WorkspaceWelcome.tsx"))?.text ?? "";
    expect(welcome).not.toContain("DropdownMenu");
    expect(welcome).not.toContain("open-source-popover");
    expect(welcome).not.toContain("open-source-menu");
    expect(welcome).not.toContain("MenuChevronGlyph");
    expect(styles).not.toContain(".workspace-welcome-command");
    expect(styles).not.toContain(".workspace-welcome__action-card");
    expect(styles).not.toContain(".open-source-split-button");
  });

  test("keeps Explorer hierarchy free of rasterized background guide lines", () => {
    // `explorerviewlet.css` rows in a 16px twistie box (`tree.css`) with the
    // 6px pad it spends to the right of the chevron, and the row's own inset
    // instead of a left padding: the indent is the whole of the left offset.
    expect(styles).toMatch(
      /\.workspace-explorer-entry \{[^}]*height: 100%[^}]*min-height: 0[^}]*grid-template-columns: 16px 16px minmax\(0, 1fr\) auto;[^}]*gap: 6px; padding: 0 4px 0 var\(--explorer-indent, 0px\)/,
    );
    expect(styles).not.toMatch(
      /\.workspace-explorer-entry \{[^}]*background-image:/,
    );
    // `padding.css`: the row box itself is inset from both pane edges, which is
    // what leaves the fill and its corners clear of the card's own edge.
    expect(styles).toMatch(
      /\.workspace-explorer-tree__row \{[^}]*left: 4px; right: 4px; width: auto;/,
    );
    // The `workbench.tree.indent` default, not a private step.
    expect(workspaceExplorer).toContain(
      '"--explorer-indent": `${Math.min(5, Math.max(0, depth)) * 8}px`',
    );
    // A name too long for the sidebar has to be reachable by scrolling, and the
    // width that makes it reachable is measured from the rendered row — a name
    // priced per character is wrong for every script but Latin.
    expect(styles).toMatch(
      /\.workspace-explorer-tree \{[^}]*overflow-x: auto;[^}]*overflow-y: auto;/,
    );
    expect(workspaceExplorer).toContain(
      'width: contentWidth > 0 ? `max(100%, ${contentWidth}px)` : "100%"',
    );
    // The text's own geometry, not the element's: a label stretched to fill
    // its row would report back the width this measurement just gave the row.
    expect(workspaceExplorer).toContain("range.selectNodeContents(label)");
    expect(workspaceExplorer).not.toContain("label.scrollWidth");
    expect(workspaceExplorer).not.toMatch(/name\)\.length \* [\d.]+/);
    // A table row spends the same 16px twistie box and 6px pad on its
    // disclosure, so a table and a directory at one depth start at one x: the
    // indent, then 16 + 6 to the icon, then 16 + 6 to the label.
    expect(styles).toMatch(
      /\.workspace-explorer-table \{[^}]*height: 100%[^}]*grid-template-columns: calc\(22px \+ var\(--explorer-indent, 0px\)\)[^}]*align-items: stretch[^}]*\}[\s\S]*\.workspace-explorer-table__disclosure \{ width: 16px;[^}]*height: 100%[^}]*margin-left: var\(--explorer-indent, 0px\)[^}]*\}[\s\S]*\.workspace-explorer-table__disclosure > \.workbench-icon \{[^}]*font-size: 14px[^}]*\}[\s\S]*\.workspace-explorer-entry\.is-table \{[^}]*grid-template-columns: 16px minmax\(0, 1fr\); padding-left: 0[^}]*\}[\s\S]*\.workspace-explorer-entry\.is-table > \.workbench-icon \{[^}]*font-size: 16px/,
    );
  });

  test("lets Explorer discovery contents fill the Tool surface", () => {
    expect(workspaceExplorer).not.toContain("workspace-explorer__footer");
    expect(styles).toMatch(
      /\.workspace-explorer \{[^}]*grid-template-rows: 44px minmax\(0, 1fr\)/,
    );
    expect(styles).toMatch(
      /\.workspace-explorer\.is-content-only \{[^}]*height: 100%;[^}]*grid-template-rows: minmax\(0, 1fr\)/,
    );
    expect(styles).not.toContain(".workspace-explorer__footer");
  });

  test("fills the complete active Paimon Explorer row", () => {
    // The highlight belongs to the row's container, not to the activation
    // button inside it, so it reaches the disclosure chevron too.
    expect(workspaceExplorer).toContain(
      'cx("workspace-explorer-table", isActive && "is-active-source")',
    );
    expect(workspaceExplorer).not.toContain(
      'cx("workspace-explorer-entry", "is-table", isActive',
    );
    // One neutral fill, no bar: `listWidget.ts` paints a selected row that owns
    // no focus with `list.inactiveSelectionBackground`, and nothing else.
    expect(styles).toMatch(
      /\.workspace-explorer-table\.is-active-source \{ color: var\(--list-selection-fg\); background: var\(--list-inactive-selection-bg\); box-shadow: none; \}/,
    );
    expect(styles).toMatch(
      /\.workspace-explorer-table\.is-active-source:hover \{ background: var\(--list-inactive-selection-bg\); \}/,
    );
    // The container paints the row once; the controls inside it stay clear so
    // the fill does not double where they overlap.
    expect(styles).toMatch(
      /\.workspace-explorer-table\.is-active-source \.workspace-explorer-entry \{[^}]*background: transparent/,
    );
    expect(styles).toMatch(
      /\.workspace-explorer-table\.is-active-source \.workspace-explorer-entry:hover \{ background: transparent; \}/,
    );
  });

  test("selects and hovers Explorer rows with the list's own fills", () => {
    expect(styles).toMatch(
      /\.workspace-explorer-entry:hover \{ color: var\(--list-hover-fg\); background: var\(--list-hover-bg\); \}/,
    );
    expect(styles).toMatch(
      /\.workspace-explorer-entry\.is-active-source \{ color: var\(--list-selection-fg\); background: var\(--list-inactive-selection-bg\); box-shadow: none; \}/,
    );
    // Upstream's `.selected:hover` keeps the selected fill rather than trading
    // it for the weaker hover one.
    expect(styles).toMatch(
      /\.workspace-explorer-entry\.is-active-source:hover \{ color: var\(--list-selection-fg\); background: var\(--list-inactive-selection-bg\); \}/,
    );
    // The row is a 4px-cornered box now, not a full-bleed strip with a bar.
    expect(styles).toMatch(
      /\.workspace-explorer-entry \{[^}]*border-left: 0; border-radius: var\(--radius-control\)/,
    );
    expect(styles).toMatch(
      /\.workspace-explorer-table \{[^}]*border-radius: var\(--radius-control\)/,
    );
    // Forced colors paints neither the fill nor a bar that is no longer there,
    // so the selected row has to state itself in the system pair or say
    // nothing at all about which row is open.
    expect(styles).toMatch(
      /@media \(forced-colors: active\) \{[\s\S]*?\.workspace-explorer-entry\.is-active-source,\s*\.workspace-explorer-table\.is-active-source \{ color: HighlightText; background: Highlight; \}/,
    );
    expect(styles).toMatch(
      /@media \(forced-colors: active\) \{[\s\S]*?\.workspace-explorer-table\.is-active-source \.workspace-explorer-entry,\s*\.workspace-explorer-table\.is-active-source \.workspace-explorer-table__disclosure \{ color: HighlightText; \}/,
    );
    // Accent left the Explorer's rows with ADR-0095 and its empty state with
    // ADR-0097, whose welcome actions carry the themes' own `button.*` colours.
    // No Explorer rule reaches for accent now; it stays on focus and on drag.
    const explorerRules = [...styles.matchAll(/([^{}]*)\{([^{}]*)\}/g)]
      .map((rule) => ({ selector: rule[1].trim(), declarations: rule[2] }))
      .filter((rule) => rule.selector.includes(".workspace-explorer"));
    expect(explorerRules.length).toBeGreaterThan(20);
    expect(
      explorerRules
        .filter((rule) => /var\(--accent(?:-soft)?[,)]/.test(rule.declarations))
        .map((rule) => rule.selector),
    ).toEqual([]);
  });

  test("makes the Workspace Root a Modern UI pane header", () => {
    // `paneHeaders.css`: 28px, inset onto the rows' own column, filled only on
    // hover, and cornered at the control step.
    expect(styles).toMatch(
      /\.workspace-explorer-root > header \{[^}]*min-height: 28px;[^}]*margin: 0 4px; padding: 0 4px; border-radius: var\(--radius-control\); \}/,
    );
    expect(styles).toMatch(
      /\.workspace-explorer-root > header:hover \{ background: var\(--list-hover-bg\); \}/,
    );
    expect(styles).toMatch(
      /\.workspace-explorer-root__toggle \{[^}]*min-height: 28px;[^}]*grid-template-columns: 16px 16px minmax\(0, 1fr\);[^}]*gap: 6px;/,
    );
    expect(styles).toMatch(
      /\.workspace-explorer-root__toggle strong \{[^}]*font-size: 12px; font-weight: 600; \}/,
    );
    // The header carries the fill; a second one on the toggle would paint the
    // same hover twice over the same pixels.
    expect(styles).not.toMatch(
      /\.workspace-explorer-root__toggle:hover \{[^}]*background:/,
    );
    // The path is the toggle's title, so a 28px header keeps one line of text.
    expect(styles).not.toContain(".workspace-explorer-root__toggle small");
    expect(workspaceExplorer).toContain("title={root.displayPath}");
    expect(workspaceExplorer).not.toContain("<small>{root.displayPath}</small>");
    // Product information the folder name does not carry, kept at the type
    // floor, and actions that stay reachable without hover.
    expect(styles).toMatch(
      /\.workspace-explorer-root__kind \{[^}]*font-size: var\(--font-size-2xs\)/,
    );
    expect(styles).toContain("--font-size-2xs: 11px;");
  });

  test("makes the empty Explorer a Modern UI welcome pane", () => {
    // `emptyView.ts`: the pane is titled, not captioned, and it collapses like
    // a Root — so it reuses the Root header's own 28px grammar rather than
    // restating it. Nothing is left of the centred glyph-and-chip notice.
    expect(styles).not.toContain(".workspace-explorer__empty {");
    expect(workspaceExplorer).not.toContain('className="workspace-explorer__empty"');
    expect(workspaceExplorer).toContain('t("explorer.emptyTitle")');
    expect(workspaceExplorer).toContain("aria-expanded={expanded}");
    expect(workspaceExplorer).toContain(
      'className="workspace-explorer-root workspace-explorer__welcome-pane"',
    );
    // `views.css` `welcome-view-content`: 20px of side padding, one blank line
    // before every child, left-aligned 13px paragraphs at full width.
    expect(styles).toMatch(
      /\.workspace-explorer__welcome \{ display: flex; flex-direction: column; align-items: center; padding: 0 20px 1em; \}/,
    );
    expect(styles).toMatch(
      /\.workspace-explorer__welcome > \* \{ width: 100%; margin-block-start: 1em; margin-block-end: 0; \}/,
    );
    expect(styles).toMatch(
      /\.workspace-explorer__welcome p \{ color: var\(--text-primary\); font-size: 13px; line-height: 1\.4; text-align: left; \}/,
    );
    // `button.css` `monaco-text-button`, in the 2026 themes' `button.*`: full
    // width up to 300px, one 16px line, and the ring held off the fill.
    expect(styles).toMatch(
      /\.workspace-explorer__welcome-actions \{ width: 100%; max-width: 300px; \}/,
    );
    expect(styles).toMatch(
      /\.workspace-explorer__welcome-button \{ width: 100%; max-width: 300px; display: flex;[^}]*padding: 4px 8px; color: var\(--button-primary-foreground\); background: var\(--button-primary-background\); border: 1px solid var\(--button-primary-border\); border-radius: var\(--radius-control\); font-size: 12px; line-height: 16px; \}/,
    );
    expect(styles).toMatch(
      /\.workspace-explorer__welcome-button:hover:not\(:disabled\) \{ background: var\(--button-primary-hover\); \}/,
    );
    expect(styles).toMatch(
      /\.workspace-explorer__welcome-button:disabled \{ opacity: \.4; \}/,
    );
    expect(styles).toMatch(
      /\.workspace-explorer__welcome-button:focus-visible \{ outline-offset: 2px; \}/,
    );
    // The second action issues the Explorer heading's own Connection command,
    // deferred one turn so this activation settles before the overlay takes
    // focus — exactly as the Welcome page issues it.
    expect(workspaceExplorer).toContain("window.setTimeout(onOpenConnection, 0)");
    expect(inspectorWorkbench).toContain("onOpenConnection={openFromConnection}");
  });

  test("carries the 2026 themes' button colours as tokens", () => {
    expect(darkTheme).toContain("--button-primary-background: #297aa0;");
    expect(darkTheme).toContain("--button-primary-hover: #2b7da3;");
    expect(darkTheme).toContain("--button-primary-border: #297aa0;");
    expect(darkTheme).toContain("--button-primary-foreground: #ffffff;");
    expect(darkTheme).toContain("--button-secondary-background: transparent;");
    expect(darkTheme).toContain("--button-secondary-hover: rgba(255, 255, 255, .06);");
    expect(darkTheme).toContain("--button-secondary-foreground: #bfbfbf;");
    expect(darkTheme).toContain("--button-secondary-border: #333536;");
    expect(lightTheme).toContain("--button-primary-background: #0069cc;");
    expect(lightTheme).toContain("--button-primary-hover: #0063c1;");
    expect(lightTheme).toContain("--button-primary-border: #0069cc;");
    expect(lightTheme).toContain("--button-primary-foreground: #ffffff;");
    expect(lightTheme).toContain("--button-secondary-background: #eaeaea;");
    expect(lightTheme).toContain("--button-secondary-hover: #f2f3f4;");
    expect(lightTheme).toContain("--button-secondary-foreground: #202020;");
    expect(lightTheme).toContain("--button-secondary-border: #eaeaea;");
  });

  test("keeps Explorer row paint stable throughout pointer activation", () => {
    expect(styles).not.toMatch(
      /\.workspace-explorer-entry:active(?:[^\{]*)\{[^}]*background(?:-color)?:/,
    );
    expect(styles).not.toMatch(
      /\.workspace-explorer-entry:active(?:[^\{]*)\{[^}]*border-left-color:/,
    );
    expect(styles).toMatch(
      /\.workspace-explorer-entry:disabled \{ opacity: 1; \}/,
    );
    expect(styles).toMatch(
      /\.workspace-explorer__heading > button,\s*\.workspace-explorer-root__actions button \{[^}]*width: 25px;[^}]*height: 25px;/,
    );
    // The scroller is the tree, not this box. Bottom padding here is a dead
    // band that holds the listing short of the surface it should fill.
    expect(styles).toMatch(
      /\.workspace-explorer__roots \{[^}]*padding: 6px 0 0;/,
    );
    // Quiet, but never withdrawn from hit testing: these sit over the Root's
    // own toggle, so a tap that misses them collapses the tree instead.
    expect(styles).toMatch(
      /\.workspace-explorer-root__actions \{[^}]*opacity: \.55;/,
    );
    expect(styles).not.toMatch(
      /\.workspace-explorer-root__actions \{[^}]*pointer-events: none;/,
    );
    // Every row clips its own overflow, so an outline drawn outside a focused
    // control is never painted at all. Anchored to this one selector list so a
    // later rule elsewhere in the sheet cannot satisfy it by accident.
    // `keyboardFocusOnly.css` leaves a pointer press with no ring at all, which
    // `:focus-visible` already gives.
    expect(styles).toMatch(
      /\.workspace-explorer-entry:focus-visible,(?:[^{}]*:focus-visible,)*[^{}]*:focus-visible \{ outline: 1px solid var\(--focus-ring\); outline-offset: -1px; \}/,
    );
    expect(styles).toMatch(
      /\.workspace-explorer__state\[tabindex\]:focus-visible \{ outline: 1px solid var\(--focus-ring\); outline-offset: -1px; \}/,
    );
    // 22px rows, the same height `explorerviewlet.css` gives a tree item, and
    // one constant the page size and the virtual offsets both derive from.
    expect(workspaceExplorer).toContain("const EXPLORER_ENTRY_ROW_HEIGHT = 22;");
    expect(workspaceExplorer).toContain("const EXPLORER_STATE_ROW_HEIGHT = 22;");
    expect(workspaceExplorer).toContain(
      "Math.floor(viewportHeight / EXPLORER_ENTRY_ROW_HEIGHT) - 1,",
    );
    expect(styles).not.toMatch(
      /\.workspace-explorer-entry\.is-active-source \.workspace-explorer-entry__name \{[^}]*font-weight:/,
    );
  });

  test("keeps active Pane and Tab framing neutral at rest", () => {
    expect(styles).toContain(
      ".workspace-column.is-active { border-color: var(--card-border); box-shadow: none; }",
    );
    const activeTab = styles.match(/\.workbench-tab\.is-active \{[^}]+\}/)?.[0] ?? "";
    expect(activeTab).toContain("color: var(--list-selection-fg)");
    expect(activeTab).toContain("background: var(--list-inactive-selection-bg)");
    expect(activeTab).not.toContain("accent");
  });

  test("flattens only named editor sections and keeps evidence islands explicit", () => {
    expect(styles).toContain(".panel--editor-section { background: transparent; border: 0;");
    expect(styles).toContain("border-bottom: 1px solid var(--border-editor)");
    expect(styles).toContain(".run-sql-evidence {");
    expect(styles).toContain("background: var(--surface-code)");
    expect(styles).toContain(".panel--metadata { border-color: var(--semantic-metadata-border)");
    expect(styles).toContain(".panel--data { border-color: var(--semantic-data-border)");
  });

  test("uses one resizable Data Tool frame with two card surfaces", () => {
    expect(styles).toMatch(
      /\.data-tool-frame \{[^}]*grid-template-columns: var\(--data-tool-rail-width, 280px\) 7px minmax\(0, 1fr\)/,
    );
    expect(styles).toMatch(
      /\.data-tool-frame__separator \{[^}]*cursor: col-resize[^}]*touch-action: none/,
    );
    expect(styles).toMatch(
      /\.data-tool-frame__content \{[^}]*border: 1px solid var\(--card-border\)[^}]*border-radius: var\(--radius-inner\)/,
    );
    expect(styles).toMatch(
      /\.data-tool-frame__separator > span \{[^}]*width: 2px; height: 20px/,
    );
    expect(styles).not.toMatch(/\.data-tool-frame__separator > span \{[^}]*height: 100%/);
    expect(styles).toMatch(
      /@container data-tool \(max-width: 460px\) \{[\s\S]*?\.data-tool-frame \{[^}]*grid-template-columns: minmax\(0, 1fr\);[^}]*grid-template-rows: minmax\(104px, \.38fr\) minmax\(0, 1fr\);[^}]*gap: 4px;[^}]*\}[\s\S]*?\.data-tool-frame__separator \{ display: none; \}/,
    );
    expect(styles).toMatch(
      /\.file-data-tool-metadata-rail \{[^}]*grid-template-rows: max-content minmax\(0, 1fr\)[^}]*overflow: hidden/,
    );
    expect(styles).toMatch(
      /\.workbench-tool-view__actions > \.file-data-tool-metadata-toggle\.is-restore \{[^}]*max-width: none; padding: 0 6px;/,
    );
    expect(styles).toMatch(
      /\.file-data-tool-metadata-toggle\.is-tab \{ width: 22px; height: 22px; padding: 0;/,
    );
    expect(styles).toMatch(
      /@container tool-view-header \(max-width: 320px\) \{[\s\S]*?\.workbench-tool-view__actions > \.file-data-tool-metadata-toggle\.is-restore > span \{ display: none; \}/,
    );
    // The structural way in lives on the metric that already carries the count,
    // so there is no separate row of entry cards to style.
    expect(styles).not.toContain("structure-entrypoints");
    expect(styles).toMatch(
      /\.overview-metric__open \{[^}]*position: absolute[^}]*inset: 0/,
    );
  });

  test("keeps Page Detail inline while decoded entries use a conditional peer Tool", () => {
    expect(styles).toContain(".parquet-page-decoded-entries");
    // Decoded entries belong to the Physical entries Tool View. Under the
    // Account Grid the middle page no longer passes a flag to suppress them —
    // it simply never composes them, so the contract is that the one component
    // that renders them has exactly one caller, and it is the Tool.
    const decodedEntryCallers = accountPages.match(/DecodedEntr/g) ?? [];
    expect(decodedEntryCallers).toHaveLength(0);
    expect(physicalEntriesTool).toContain("ParquetPageDecodedEntries");
    expect(inspectorWorkbench).toContain('view === "physicalEntries"');
    expect(inspectorWorkbench).toContain("<PhysicalEntriesToolView />");
    expect(styles).toContain(".workspace-column.is-level-page-stored-payload");

    // The byte viewer is a card's body and nothing else, so it draws no frame.
    // It used to bring a border, a radius and an inset rail into a body already
    // inset from a card that had all three, and a responsive rule to reflow the
    // header block it no longer has. Three edges before the first byte.
    // Anchored at a line start, or this finds the descendant rule in
    // account-grid.css that ends `> .byte-sample-view {` instead.
    const viewer = styles.slice(styles.indexOf("\n.byte-sample-view {") + 1);
    const shell = viewer.slice(0, viewer.indexOf("}"));
    expect(shell).not.toContain("border");
    expect(shell).not.toContain("box-shadow");
    expect(shell).not.toContain("background");
    // Flex, because the legend is conditional: a fixed `auto 1fr auto` template
    // hands the hex table the wrong row the moment a sample has no codec.
    expect(shell).toContain("flex-direction: column");
    expect(styles).not.toContain(".byte-sample-view__header");
    expect(styles).not.toContain(".byte-sample-view__back");
    expect(styles).not.toContain(".byte-sample-view__heading");
    expect(styles).not.toContain(".byte-sample-view__tags");
  });

  test("assigns horizontal and vertical VirtualTable scrolling to one owner each", () => {
    expect(styles).toMatch(
      /\.virtual-table__horizontal \{[^}]*overflow-x: auto;[^}]*overflow-y: hidden/,
    );
    expect(styles).toMatch(
      /\.virtual-table__viewport \{[^}]*overflow-x: hidden;[^}]*overflow-y: auto/,
    );
  });

  test("does not draw a second focus frame inside the SQL editor", () => {
    expect(sqlEditor).toMatch(
      /"&\.cm-focused": \{\s*outline: "none",?\s*\}/,
    );
    expect(sqlEditor).not.toMatch(
      /"&\.cm-focused": \{[^}]*outlineOffset/,
    );
    expect(styles).toContain(
      ".sql-editor--codemirror:has(.cm-content:focus-visible) { box-shadow: inset 2px 0 0 var(--focus-ring); }",
    );
    expect(styles).toMatch(
      /@media \(forced-colors: active\) \{[\s\S]*?\.sql-editor--codemirror:has\(\.cm-content:focus-visible\) \{ outline: 2px solid Highlight; outline-offset: -2px; \}/,
    );
    expect(sqlEditor).toContain("StateEffect.reconfigure.of(");
    expect(sqlEditor).toMatch(
      /useEffect\(\(\) => \{[\s\S]*?new EditorView[\s\S]*?\}, \[documentId\]\);/,
    );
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

  test("pins the surveyed Modern UI Shell part metrics as tokens", () => {
    expect(styles).toContain("--titlebar-height: 35px;");
    expect(styles).toContain("--statusbar-height: 22px;");
    expect(styles).toContain("--activitybar-width: 36px;");
    expect(styles).toContain("--activitybar-item-size: 36px;");
    expect(styles).toContain("--activitybar-lane: 8px;");
    expect(styles).toContain("--activitybar-item-gap: 8px;");
    expect(styles).toMatch(
      /\.app-chrome \{[^}]*position: relative;[^}]*height: var\(--titlebar-height\)/,
    );
    expect(styles).toContain(
      "grid-template-rows: var(--titlebar-height) minmax(0, 1fr) var(--statusbar-height);",
    );
    // The rail is the outermost card of the side bar cluster: a 36px action
    // column inside an 8px lane, rounded on the window side and flat where the
    // Primary card meets it.
    expect(styles).toMatch(
      /\.activity-bar \{[^}]*width: calc\(var\(--activitybar-width\) \+ var\(--activitybar-lane\)\)[^}]*background: var\(--surface-tool\); border: 1px solid var\(--card-border\); border-radius: var\(--card-radius\) 0 0 var\(--card-radius\)/,
    );
    expect(styles).toMatch(
      /\.workspace-shell:not\(\.is-rail-joined\) \.activity-bar \{[^}]*border-radius: var\(--card-radius\)/,
    );
    // The rail keeps all four borders — its facing edge is the one hairline
    // seam — and a bottom Panel spanning the Primary column keeps the 4px
    // inter-card margin instead of joining the rail.
    expect(styles).not.toMatch(/\.activity-bar \{ width:[^}]*border-right: 0/);
    expect(styles).toMatch(
      /\.workspace-shell\.is-rail-joined\.is-panel-bottom\.is-panel-align-justify \.workbench-dock-region\.is-bottomPanel,\s*\.workspace-shell\.is-rail-joined\.is-panel-bottom\.is-panel-align-left \.workbench-dock-region\.is-bottomPanel \{ margin-left: 4px; \}/,
    );
    expect(styles).toMatch(
      /\.is-rail-joined \.workbench-dock-region\.is-primarySidebar,\s*\.is-rail-joined \.workbench-activity-sidebar\.is-primarySidebar \{ border-left: 0; border-top-left-radius: 0; border-bottom-left-radius: 0; \}/,
    );
    expect(dockHost).toContain('"is-rail-joined"');
    // Half the lane, less the card's own stroke, insets the first and the last
    // item from the ends by what the lane insets the column from the sides.
    expect(styles).toMatch(
      /\.activity-bar__views \{[^}]*align-items: center; gap: var\(--activitybar-item-gap\); padding-top: calc\(var\(--activitybar-lane\) \/ 2 - 1px\)/,
    );
    expect(styles).toMatch(
      /\.activity-bar__global \{[^}]*align-items: center; padding-bottom: calc\(var\(--activitybar-lane\) \/ 2 - 1px\)/,
    );
    // The selected Activity item is a centred 32px square inside the 36px
    // action column, not a full-bleed strip, and carries no indicator bar.
    expect(styles).toMatch(
      /\.activity-bar__item::before \{[^}]*inset: 2px[^}]*border-radius: var\(--radius-control\)/,
    );
    expect(styles).toMatch(
      /\.activity-bar__item \.codicon \{[^}]*width: 24px; font-size: 24px/,
    );
    expect(styles).toMatch(
      /\.activity-bar__item:not\(\.is-active\):hover:not\(:disabled\)::before \{[^}]*background: var\(--list-hover-bg\)/,
    );
    expect(styles).toMatch(
      /\.activity-bar__item\.is-active::before \{[^}]*background: var\(--list-inactive-selection-bg\)/,
    );
    const railRules = styles.match(/\.activity-bar[^{]*\{[^}]*\}/g) ?? [];
    expect(railRules.filter((rule) => rule.includes("accent"))).toEqual([]);
  });

  test("maps one navigation selection fill from the themes' list colours", () => {
    // 1.136.1 chains every Modern UI selected state to
    // `list.inactiveSelectionBackground` and every hover to
    // `list.hoverBackground`, so one pair of tokens carries the rail, the
    // Explorer, the editor Tabs and the Tool tabs.
    expect(darkTheme).toContain("--list-inactive-selection-bg: #2c2d2e;");
    expect(darkTheme).toContain("--list-active-selection-bg: rgba(255, 255, 255, .13);");
    expect(darkTheme).toContain("--list-selection-fg: #ededed;");
    expect(darkTheme).toContain("--list-hover-bg: rgba(255, 255, 255, .08);");
    expect(darkTheme).toContain("--list-hover-fg: #bfbfbf;");
    expect(darkTheme).toContain("--activity-bar-fg: #bfbfbf;");
    expect(darkTheme).toContain("--activity-bar-inactive-fg: #8c8c8c;");
    expect(lightTheme).toContain("--list-inactive-selection-bg: rgba(218, 218, 218, .6);");
    expect(lightTheme).toContain("--list-active-selection-bg: rgba(0, 0, 0, .15);");
    expect(lightTheme).toContain("--list-selection-fg: #202020;");
    expect(lightTheme).toContain("--list-hover-bg: rgba(0, 0, 0, .08);");
    expect(lightTheme).toContain("--list-hover-fg: #202020;");
    expect(lightTheme).toContain("--activity-bar-fg: #202020;");
    expect(lightTheme).toContain("--activity-bar-inactive-fg: #606060;");
  });

  test("draws Quick Look columns compact until one expands, and hovers them with the Shell's fill", () => {
    // A column is compact — the cell's 32px floor, below which a fill stops
    // being a mark to aim at — and its head prints the name's trailing segment
    // on one ellipsized line. The head asks for no width of its own until the
    // reader expands it, and the cells carry no tally dots.
    expect(styles).toMatch(/\.quick-look-head \{[^}]*min-width: 0;/);
    expect(styles).not.toMatch(/\.quick-look-head \{[^}]*min-width: max-content/);
    expect(styles).not.toContain(".quick-look-dots");
    expect(styles).toMatch(
      /\.quick-look-head__label \{[^}]*max-width: 100%;[^}]*text-overflow: ellipsis;/,
    );
    // The one expanded head is what widens its own track — `max-content` is
    // what the track's `minmax(auto, 1fr)` reads — up to the cap past which its
    // segments wrap, one nested segment to a line.
    expect(styles).toMatch(
      /\.quick-look-head\.is-expanded \{[^}]*min-width: max-content;\s*max-width: 320px;/,
    );
    expect(styles).toMatch(/\.quick-look-head__segment \{\s*display: block;/);
    expect(styles).toMatch(/\.quick-look-cell \{[^}]*min-width: 32px;/);
    // Two states, two geometries: the folded overview is never height-bounded,
    // only the un-elided box is, and neither box stops a wheel from carrying on
    // down the page it sits in (Phase 13).
    expect(styles).not.toMatch(/\.quick-look-scroll \{[^}]*max-height/);
    expect(styles).toMatch(
      /\.quick-look-scroll\[data-detail="all"\] \{[^}]*max-height: min\(560px, 68vh\);/,
    );
    expect(styles).not.toMatch(/\.quick-look-scroll[^{]*\{[^}]*overscroll-behavior/);
    // A narrowed picture that matched nothing says so where the rows would be,
    // spanning every track of the grid it is inside, so the controls row and
    // the column heads above it stay exactly where they were (Phase 13, F2).
    expect(styles).toMatch(/\.quick-look-no-rows \{[^}]*grid-column: 1 \/ -1;/);

    // The three transform-moved overlays are the live pointer hover, and they
    // paint the Shell's row fill rather than an accent ring: a veil at the
    // cell's radius, a head at the Explorer row's control radius.
    expect(styles).toMatch(
      /\.quick-look-ring \{[^}]*background: var\(--list-hover-bg\);[^}]*box-shadow: none;/,
    );
    expect(styles).toMatch(
      /\.quick-look-ring\.is-head \{\s*border-radius: var\(--radius-control\);\s*\}/,
    );

    // The rested readings say the same thing: the heads fill, the cell takes an
    // inset veil so the heat colour underneath survives, and the Outline row
    // that mirrors the picture's hover takes the identical fill.
    expect(styles).toMatch(
      /\.quick-look-head\.is-hover \{[^}]*background: var\(--list-hover-bg\);\s*border-radius: var\(--radius-control\);/,
    );
    expect(styles).toMatch(
      /\.quick-look-rowhead\.is-hover \{[^}]*background: var\(--list-hover-bg\);/,
    );
    expect(styles).toMatch(
      /\.quick-look-cell\.is-hover \{\s*box-shadow: inset 0 0 0 100vmax var\(--list-hover-bg\);/,
    );
    expect(styles).toMatch(
      /\.inspection-session-outline__row\.is-quick-look-hover \{[^}]*background: var\(--list-hover-bg\);/,
    );

    // Selection keeps its own two answers: the row head takes the navigation
    // selection fill, and a pinned cell keeps the focus ring, which is the one
    // place ADR-0031 leaves accent on the picture's nodes.
    expect(styles).toMatch(
      /\.quick-look-rowhead\.is-pinned \{[^}]*background: var\(--list-inactive-selection-bg\);/,
    );
    expect(styles).toMatch(
      /\.quick-look-cell\.is-pinned \{\s*box-shadow: inset 0 0 0 2px var\(--focus-ring\);/,
    );

    // No node of the picture hovers in accent any more — the matrix, the ribbon
    // chip and the column-total lines all take the one hover fill, and a pinned
    // line takes the selection fill like the pinned row head. The drill chevron
    // may still tint on its own `:hover`.
    const rules = [...styles.replace(/\/\*[\s\S]*?\*\//g, "").matchAll(/([^{}]*)\{([^{}]*)\}/g)]
      .map((rule) => ({ selector: rule[1].trim(), declarations: rule[2] }))
      .filter((rule) => /\.quick-look-(?:ring|head|rowhead|cell|chip|columns__line)\b/.test(rule.selector));
    const hovers = rules.filter((rule) => rule.selector.includes("is-hover"));
    expect(hovers.length).toBe(5);
    expect(styles).toMatch(
      /\.quick-look-columns__line\.is-pinned \{[^}]*background: var\(--list-inactive-selection-bg\);/,
    );
    expect(
      rules
        .filter((rule) =>
          /var\(--accent-soft\)|inset 2px 0 0 var\(--accent\)/.test(rule.declarations))
        .map((rule) => rule.selector),
    ).toEqual([]);
  });

  test("collapses the corner ramp to the three Modern UI steps", () => {
    expect(styles).toContain("--radius-control: 4px;");
    expect(styles).toContain("--radius-inner: 6px;");
    expect(styles).toContain("--radius-outer: 8px;");
    expect(styles).toContain("--card-radius: var(--radius-outer);");
    // Nothing between the control and overlay steps may stay a literal. Pill
    // and circle radii sit outside the ramp and are left alone.
    const strayRadii = [...styles.matchAll(/border-radius: (\d+)px;/g)]
      .map((match) => Number(match[1]))
      .filter((size) => size >= 4 && size <= 12);
    expect(strayRadii).toEqual([]);
  });

  test("resolves every referenced custom property to a declaration", () => {
    const declared = new Set([
      ...[...styles.matchAll(/(--[a-z0-9-]+):/g)].map((match) => match[1]),
      // Layout-driven properties are declared as inline styles by the Shell
      // and evidence components rather than in the stylesheet.
      ...[...sources.matchAll(/"(--[a-z0-9-]+)"\s*:/g)].map((match) => match[1]),
    ]);
    const referenced = [...styles.matchAll(/var\((--[a-z0-9-]+)([,)])/g)]
      // A var() with a fallback is a deliberate optional hook, not a typo.
      .filter((match) => match[2] === ")")
      .map((match) => match[1]);
    expect([...new Set(referenced)].filter((name) => !declared.has(name)))
      .toEqual([]);
  });

  test("gives Panel position and Bottom Panel Alignment one named Grid topology each", () => {
    expect(styles).toContain('.workspace-shell.is-panel-bottom.is-panel-align-justify { grid-template: "activity primary primary-sash center secondary-sash secondary"');
    expect(styles).toContain('"activity panel-sash panel-sash panel-sash panel-sash panel-sash"');
    expect(styles).toContain('"activity panel panel panel panel panel"');
    expect(styles).toContain('.workspace-shell.is-panel-bottom.is-panel-align-center');
    expect(styles).toContain('"activity primary primary-sash panel secondary-sash secondary"');
    expect(styles).toContain('.workspace-shell.is-panel-bottom.is-panel-align-left');
    expect(styles).toContain('"activity panel panel panel secondary-sash secondary"');
    expect(styles).toContain('.workspace-shell.is-panel-bottom.is-panel-align-right');
    expect(styles).toContain('"activity primary primary-sash panel panel panel"');
    expect(styles).toContain('.workspace-shell.is-panel-left { grid-template: "activity primary primary-sash panel panel-sash center secondary-sash secondary"');
    expect(styles).toContain('.workspace-shell.is-panel-right { grid-template: "activity primary primary-sash center panel-sash panel secondary-sash secondary"');
    // Every template that names an `activity` area reserves the same 44px
    // track — the rail's action column plus the lane inside its card.
    const shellTemplates = [
      ...styles.matchAll(/\.workspace-shell\.is-panel-[^{]*\{ grid-template: "activity[^}]*\}/g),
    ].map((match) => match[0]);
    expect(shellTemplates).toHaveLength(6);
    expect(shellTemplates.filter((rule) => (
      !rule.includes("/ calc(var(--activitybar-width) + var(--activitybar-lane) + var(--activitybar-gap))")
    ))).toEqual([]);
    expect(styles).not.toContain("var(--activitybar-width) + var(--activitybar-gap)");
    // A closed-up rail leaves the 4px inter-card gap before the next card; the
    // joined rail meets the Primary card at the 0px inner margin.
    expect(styles).toContain(".workspace-shell:not(.is-rail-joined) { --activitybar-gap: 4px; }");
    expect(styles).toMatch(/\.activity-bar \{[^}]*margin-right: var\(--activitybar-gap\)/);
    expect(dockHost).toContain('type: "panel.move"');
    expect(dockHost).toContain("is-panel-align-${projection.panelAlignment}");
    expect(dockHost).toContain("panelPositionAt");
  });

  test("lets a maximized bottom Panel replace the full workspace surface", () => {
    expect(styles).toMatch(
      /\.workspace-shell\.is-panel-bottom\.is-panel-maximized \{[^}]*grid-template: "panel" minmax\(0, 1fr\) \/ minmax\(0, 1fr\)/,
    );
    expect(styles).toMatch(
      /\.workspace-shell\.is-panel-bottom\.is-panel-maximized > :not\(\.workbench-dock-region\.is-bottomPanel\) \{[^}]*display: none/,
    );
    expect(dockHost).toContain('aria-pressed={projection.panelMaximized}');
  });

  test("pins Modern UI Tab, Tool header, and named Shell slot geometry", () => {
    expect(styles).toContain(".workspace-center-stack { grid-area: center;");
    // The strip, not the bar, carries the 4px gutters, so its scrollbar has a
    // place to sit without moving the pills.
    expect(styles).toMatch(/\.pane-tab-bar \{[^}]*height: 32px[^}]*padding: 0 0 0 4px/);
    expect(styles).toMatch(
      /\.pane-local-tabs \{[^}]*height: 32px[^}]*padding: 4px 0[^}]*overflow-x: auto/,
    );
    // Upstream `tabSizing: shrink`: label width while the strip has room, then
    // every Tab gives up width evenly to 80px before the strip scrolls.
    expect(styles).toMatch(/\.workbench-tab \{[^}]*height: 24px[^}]*margin: 0 4px 0 0/);
    expect(styles).toMatch(
      /\.workbench-tab \{[^}]*min-width: 80px; max-width: fit-content[^}]*flex: 1 1 0/,
    );
    const tabRule = styles.match(/\.workbench-tab \{[^}]+\}/)?.[0] ?? "";
    expect(tabRule).not.toContain("200px");
    expect(tabRule).not.toContain("240px");
    // The reserved 28px trailing column, and the 24px close overlay inside it.
    expect(styles).toMatch(
      /\.workbench-tab > button:first-child \{[^}]*padding: 0 28px 0 6px/,
    );
    expect(styles).toMatch(
      /\.workbench-tab__close \{ position: absolute; top: 0; right: 0; bottom: 0; width: 24px; height: auto; margin: 0 2px/,
    );
    // A 3px scrollbar in the strip's bottom gutter, revealed on hover the way
    // upstream's `ScrollbarVisibility.Auto` does.
    expect(styles).toContain(".pane-local-tabs::-webkit-scrollbar { height: 3px; }");
    expect(styles).toContain(
      ".pane-local-tabs::-webkit-scrollbar-thumb { background: transparent;",
    );
    expect(styles).toContain(
      ".pane-tab-bar:hover .pane-local-tabs::-webkit-scrollbar-thumb { background: var(--surface-selection-neutral); }",
    );
    expect(styles.match(/\.pane-local-tabs \{[^}]+\}/)?.[0] ?? "")
      .not.toContain("scrollbar-width: none");
    // Regular-weight labels: the Tab carries its identity in the fill, not in
    // a heavier face, so no weight changes when a Tab becomes active.
    expect(styles).toMatch(
      /\.workbench-tab__name \{[^}]*font-family: -apple-system, BlinkMacSystemFont, sans-serif;[^}]*font-size: 13px; font-weight: 400/,
    );
    expect(styles).not.toMatch(
      /\.workbench-tab\.is-active \.workbench-tab__name \{[^}]*font-weight:/,
    );
    expect(styles).toMatch(
      /\.workbench-tab:hover:not\(\.is-active\) \{ color: var\(--list-hover-fg\); background: var\(--list-hover-bg\); \}/,
    );
    expect(styles).toMatch(
      /\.workbench-tab\.is-active:hover \{ background: var\(--list-hover-bg\); \}/,
    );
    expect(styles).toMatch(/\.pane-tab-bar__actions \{[^}]*padding: 0 5px;\s*\}/);
    expect(styles).not.toMatch(/\.pane-tab-bar__actions \{[^}]*border-left/);
    expect(styles).toMatch(/\.workbench-tool-view > header \{[^}]*height: 28px/);
    // The Status Bar format mark is a bare 16px glyph, never a 13px lettered
    // box the glyph would overflow.
    expect(styles).toMatch(/\.status-bar__kind \{ display: inline-grid; place-items: center; width: 16px; height: 16px; \}/);
    expect(styles).not.toMatch(/\.status-bar__kind \{[^}]*border: 1px solid currentColor/);
    expect(styles).toMatch(/\.workbench-tool-view > header > strong \{[^}]*font-size: 12px; font-weight: 600/);
    expect(styles).toContain(".workbench-tool-view > header > small { display: none; }");
    expect(styles).toContain('.workbench-dock-tab > button[role="tab"] {');
    expect(styles).not.toContain(".workbench-dock-tabs button { min-width: 72px");
    expect(styles).toMatch(
      /\.workbench-dock-tabs__actions > button,[^}]*min-width: 22px; max-width: 22px/,
    );
    // Tool tabs are the same pill: a 24px chip on the 32px strip, a regular
    // 13px label, and the one selection fill the rail and the Tabs use.
    expect(styles).toMatch(/\.workbench-dock-tabs \{[^}]*height: 32px[^}]*padding: 4px;/);
    expect(styles).toMatch(
      /\.workbench-dock-tab > button\[role="tab"\] \{[^}]*height: 24px[^}]*padding: 0 10px[^}]*color: inherit/,
    );
    expect(styles).toMatch(
      /\.workbench-dock-tab:hover \{ color: var\(--list-hover-fg\); background: var\(--list-hover-bg\); \}/,
    );
    expect(styles).toMatch(
      /\.workbench-dock-tab\.is-active \{ color: var\(--list-selection-fg\); background: var\(--list-inactive-selection-bg\); \}/,
    );
    expect(styles).toMatch(
      /\.workbench-dock-tab > button\[role="tab"\] > span:not\(\.workbench-icon\) \{[^}]*font-size: 13px; font-weight: 400/,
    );
  });

  test("reports requested Region visibility when responsive layout suppresses it", () => {
    expect(inspectorWorkbench).toContain("<WorkbenchLayoutControls");
    expect(layoutControls).toContain(
      "aria-pressed={region.requestedVisible}",
    );
    expect(layoutControls).not.toContain(
      "aria-pressed={region.visible}",
    );
  });

  test("reveals Physical entries only through contextual Tool availability", () => {
    expect(inspectorWorkbench).toContain('view: "physicalEntries"');
    expect(inspectorWorkbench).toContain('view === "physicalEntries"');
    expect(inspectorWorkbench).toContain("activeTabTools.availableViews");
  });

  test("reads one window-role descriptor rather than branching on the window flag", () => {
    // ADR-0121: `auxiliaryWindow` stays the public input, and becomes described
    // capabilities once. Nothing below that may ask about the flag again.
    expect(inspectorWorkbench).toContain(
      'windowCapabilities(auxiliaryWindow ? "editor" : "workspace")',
    );
    expect(inspectorWorkbench).toContain("role={capabilities.role}");
    // The prop, the comment that names it, the one read, and its dependency.
    expect(inspectorWorkbench.match(/auxiliaryWindow/g) ?? []).toHaveLength(4);
    // The Shell class follows the stated role, not the absence of a rail.
    expect(dockHost).toContain('role === "editor" && "is-editor-window"');
    expect(dockHost).not.toContain('!activity && "is-editor-window"');
    // Neither Root nor Explorer commands are offered where they mean nothing.
    expect(commandCenter).toContain("if (capabilities.workspaceRootActions) next.push({");
    expect(commandCenter).toContain("if (capabilities.explorer) next.push({");
  });

  test("gives both windows the one fused chrome, with no title-bar branch left", () => {
    // ADR-0126: the chrome stopped being a capability. The Workbench renders one
    // unconditioned `AppChrome`, and that row itself always carries the leading
    // traffic-light spacer, in either window. ADR-0127: it carries no drag
    // region at all, because Tauri's injected script invokes on the window the
    // transport belongs to, which in a child is the opener. The row presses
    // instead, and names the window it is drawn in.
    expect(inspectorWorkbench.match(/<AppChrome/g) ?? []).toHaveLength(1);
    expect(appChrome).not.toContain("data-tauri-drag-region");
    expect(appChrome).toContain("onMouseDown={startChromeWindowDrag}");
    expect(appChrome).toContain("const label = nativeWindowLabel();");
    expect(appChrome).toContain("void startNativeWindowDrag(label)");
    expect(appChrome).toContain(
      '<div className="app-chrome__native-controls" aria-hidden="true" />',
    );
    for (const source of [appChrome, inspectorWorkbench, styles]) {
      expect(source).not.toContain("nativeTitlebar");
      expect(source).not.toContain("is-native-toolbar");
    }
  });

  test("uses the VS Code 1.132 breadcrumb geometry with Prisena tone on icons", () => {
    expect(styles).toContain(
      ".session-navigation { min-width: 0; height: 22px; background: var(--surface-workbench); }",
    );
    expect(styles).toContain(
      ".session-route-bar { min-width: 0; height: 22px;",
    );
    expect(styles).toMatch(/\.structural-breadcrumbs \{[^}]*font-size: 13px/);
    expect(styles).toMatch(
      /\.structural-breadcrumbs ol \{[^}]*width: max-content; max-width: 100%/,
    );
    expect(styles).toMatch(
      /\.structural-breadcrumbs li \{[^}]*max-width: 100%; flex: 0 4 auto/,
    );
    expect(styles).toMatch(
      /\.structural-breadcrumbs li:last-child \{[^}]*flex-shrink: 1/,
    );
    expect(styles).not.toContain(
      ".structural-breadcrumbs li { min-width: 0; max-width: 80%",
    );
    expect(styles).toContain(
      ".structural-breadcrumbs li:last-child .structural-breadcrumbs__separator { display: none; }",
    );
    expect(styles).toMatch(/\.structural-breadcrumbs__item-icon \{[^}]*width: 16px/);
    expect(styles).not.toMatch(
      /\.structural-breadcrumbs[^}]*max-width: 220px/,
    );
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
    expect(paneNavigation).toContain("title={item.label}");
    expect(paneNavigation).toContain("renderTrigger={(open)");
  });

  test("normalizes Overview metric glyphs into one centered 16px visual box", () => {
    expect(styles).toMatch(
      /\.kpi \{[^}]*grid-template-columns: 28px minmax\(0, 1fr\)/,
    );
    expect(styles).toMatch(
      /\.kpi__icon \{[^}]*box-sizing: border-box; width: 28px; height: 28px;[^}]*align-self: center/,
    );
    expect(styles).toMatch(
      /\.kpi__icon > \.workbench-icon \{[^}]*width: 16px; height: 16px;[^}]*line-height: 16px/,
    );
    // The strip holds four metrics for every format, so no format's stylesheet
    // may re-cut its columns to fit a longer list.
    expect(styles).not.toMatch(/\.[a-z-]+-overview-metric-strip/);
  });

  test("keeps Paimon-specific styling confined to the selected picture", () => {
    // Paimon was the last one. Its entry cards, capability grid and account
    // ledger each re-cut a shared primitive; they now reach for the ledger, the
    // virtual table and the notice band that every other format uses, so no
    // format-specific ledger or shell rule is left to fall out of step.
    // ADR-0128 admits only the owner-selected matrix and LSM diagram; their
    // Account card, collection, file routes and Tool Views remain shared.
    const paimonRules = [...styles.matchAll(/\.(paimon-[a-z-]+)\s*[,{:]/g)].map((match) => match[1]);
    expect(paimonRules.filter((name) => !/^paimon-(picture|matrix|lsm)(-|$)/.test(name))).toEqual([]);
    // What survived the deletion is vocabulary no format owns: an icon inside
    // the shared low-weight action, and a payload shown exactly as retained
    // because guessing its format is the thing being refused.
    // The untyped `.ghost-button` this replaced spent accent at rest on all
    // eleven of its call sites. Only a retry — the primary action on a card
    // whose reading failed — keeps it; a way back, a reveal and an open-in-Tab
    // are ordinary controls and read as ordinary ones.
    expect(styles).not.toMatch(/\.ghost-button[a-z_-]*\s*(?:[.:[][^{]*)?\{/);
    expect(styles).toMatch(/\.account-action \{[^}]*background: none/);
    expect(styles).not.toMatch(/\.account-action \{[^}]*var\(--accent/);
    expect(styles).toMatch(/\.account-action\.is-primary \{[^}]*var\(--accent-soft\)/);
    expect(styles).toMatch(/\.account-action__icon \{[^}]*width: 13px/);
    expect(styles).toMatch(
      /\.retained-payload \{[^}]*white-space: pre-wrap; word-break: break-all/,
    );
  });

  test("keeps complete SQL and honest Preview structure inside the shared data frame primitive", () => {
    expect(styles).toMatch(
      /\.data-tool-view__sql-scroll \{[^}]*max-height: 168px[^}]*overflow: auto/,
    );
    expect(styles).toMatch(
      /\.data-tool-view__grid--preview > \.data-inline-preview--tool \{[^}]*height: 100%/,
    );
    // Two tracks by default, three only when the bands notice is actually
    // rendered. Declaring the leading track unconditionally put the table in it
    // and left the flexible track to the warnings, which is how a one-line
    // caveat came to stretch a tinted void under a shrink-wrapped table.
    expect(styles).toMatch(
      /\.data-inline-preview--tool \{[^}]*display: grid[^}]*grid-template-rows: minmax\(0, 1fr\) auto/,
    );
    expect(styles).toMatch(
      /\.data-inline-preview--tool:has\(> \.data-inline-preview__bands\) \{[^}]*grid-template-rows: auto minmax\(0, 1fr\) auto/,
    );
    expect(styles).not.toContain(".data-inline-preview--tool.is-state");
    expect(styles).toMatch(
      /\.data-tool-view__context-navigation \{[^}]*display: grid[^}]*grid-template-columns: auto minmax\(0, 1fr\)/,
    );
    expect(styles).toMatch(
      /\.data-tool-view__context-dismiss \{[^}]*width: 24px[^}]*place-items: center/,
    );
    expect(styles).toMatch(
      /\.preview-scope-trail__list \{[^}]*display: flex[^}]*flex-wrap: wrap/,
    );
    expect(styles).not.toContain(".data-tool-view__sql > code");
    expect(styles).not.toContain("-webkit-line-clamp");
  });

  test("uses one ledger grammar for every Parquet structure level", () => {
    expect(styles).toContain(".overview-detail-card.is-row-group");
    expect(styles).toContain(".overview-detail-card.is-page");
    expect(styles).toMatch(
      /\.parquet-detail-header \{[^}]*grid-template-columns: 28px minmax\(0, 1fr\) auto/,
    );
    // Every level's evidence lands in one aligned grid rather than a per-level
    // card count, so the responsive rules that fanned cards out are gone.
    expect(styles).not.toContain("parquet-detail-cards");
    expect(styles).toContain(".structure-ledger tbody.is-row-group");
    expect(styles).toContain(".structure-ledger tbody.is-page");
    expect(styles).toMatch(
      /\.structure-ledger thead th:nth-child\(1\) \{ width: 196px; \}/,
    );
    expect(styles).toMatch(
      /\.storage-type-pair\.is-scrollable \{[^}]*overflow-x: auto[^}]*scrollbar-width: thin/,
    );
  });

  test("draws a ledger's scale in the same stroke as the reading it measures", () => {
    const readingAt = styles.indexOf(".structure-ledger__mark {");
    const basisAt = styles.indexOf(".structure-ledger__mark.is-basis {");
    expect(readingAt).toBeGreaterThan(-1);
    expect(basisAt).toBeGreaterThan(-1);
    const reading = styles.slice(readingAt, styles.indexOf("}", readingAt));
    const basis = styles.slice(basisAt, styles.indexOf("}", basisAt));

    // A reading and its basis are the two halves of one proportion, and the eye
    // can only read 31%-of-100% off them if the two are the same kind of object.
    // So the basis says "scale, not reading" in tone, and only in tone. It used
    // to say it in stroke as well, at 1px — which put it under the weight of
    // every hairline rule around it and stopped it reading as a mark at all.
    expect(reading).toContain("height: 2px");
    expect(basis).not.toContain("height");

    const alpha = (rule: string) => Number(rule.match(/opacity: (\.\d+)/)?.[1]);
    // Clearly subordinate, but above the floor where a mark becomes an artifact.
    expect(alpha(basis)).toBeLessThan(alpha(reading) / 2);
    expect(alpha(basis)).toBeGreaterThan(0.2);
  });

  test("keeps the Account Grid inside the frame's own budgets", () => {
    const accountGrid = styles.slice(styles.indexOf(".account-page {"));
    const grid = accountGrid.slice(0, accountGrid.indexOf("/* ---- read-state"));

    // Accent is reserved for focus, selection, the primary action, and drag
    // feedback. A card's structure tone, its coverage state and its status all
    // carry their own palettes, so none of them may reach for it at rest.
    expect(grid).not.toMatch(/var\(--accent[^)]*\)/);
    // Elevation belongs to the Action plane. An in-flow evidence card gets
    // fill, a hairline and a tone edge — never a shadow.
    expect(grid).not.toContain("box-shadow");
    // The radius ramp: 4/6/8 by token, or a pill. A literal in between is what
    // the ramp exists to stop.
    expect(grid).not.toMatch(/border-radius:\s*(?:[5-9]|1[01])px/);
    // The 11px floor, via the token rather than a literal.
    expect(grid).not.toMatch(/font-size:\s*\d+px/);

    // The identity bar's alignment law: the copy stack lays two rails — the
    // eyebrow's cap and the path's line — and every piece of chrome centres
    // between them on one axis: the emblem, the status row (tags, then the
    // revision hash) and the action buttons. The status column used to stretch
    // rail to rail instead, which put its tag twelve pixels above the button
    // beside it. These are the declarations that hold the law up; losing any
    // one of them silently restores the panel form's three-anchor float.
    expect(grid).toMatch(
      /\.account-page__identity \.source-heading \{[^}]*align-items: stretch/,
    );
    expect(grid).toMatch(
      /\.account-page__identity \.source-heading h1 \{[^}]*margin: 0/,
    );
    expect(grid).toMatch(
      /\.account-page__identity \.source-address \{[^}]*margin-block-start: auto/,
    );
    expect(grid).toMatch(
      /\.account-page__identity \.source-heading__status \{[^}]*align-self: center/,
    );
    expect(grid).toMatch(
      /\.account-page__identity \.source-heading__status \{[^}]*flex-direction: row/,
    );
    expect(grid).not.toMatch(
      /\.account-page__identity \.source-heading__status > span:last-child/,
    );
    // The subject bar's address sits on its h1's baseline — the two-row form of
    // the same address rail.
    expect(grid).toMatch(
      /\.account-subject__address \{[^}]*align-self: last baseline/,
    );

    // The card's two declarations are structural, not decorative: a coverage
    // chip in the header and a tone edge that names the structure level.
    expect(grid).toContain(".account-chip--coverage");
    expect(grid).toMatch(/\.account-card \{[^}]*border-top: 2px solid var\(--account-tone/);
    // Deliberate omission is the system working, so it reads neutral. Only a
    // refusal or a failed read may warn.
    expect(grid).toMatch(
      /\.account-chip--coverage\.is-declared \{[^}]*color: var\(--text-muted\)/,
    );
    expect(grid).toMatch(
      /\.account-chip--coverage\.is-warning \{[^}]*color: var\(--status-warning\)/,
    );

    // Width and height are separate decisions. A wide card takes the row; a
    // wide card that is its page's whole evidence also takes the pane, which is
    // the one place a collection can measure a definite height against.
    expect(grid).toMatch(/\.account-card\.is-wide \{[^}]*grid-column: 1 \/ -1/);
    expect(grid).toMatch(
      /\.account-page__grid > \.account-card\.is-wide:only-child \{[^}]*min-height: 0/,
    );

    // One height rhythm: every body is measured in the same row a collection
    // uses, with a floor so a one-fact account is not a sliver, and rows
    // stretch so a row shares a bottom edge.
    expect(grid).toMatch(/\.account-page__grid \{[^}]*--account-row: 32px/);
    expect(grid).toMatch(/\.account-page__grid \{[^}]*align-items: stretch/);
    expect(grid).toMatch(
      /\.account-card__body \{[^}]*min-height: calc\(var\(--account-row[^)]*\) \* 4\)/,
    );

    // Extra height goes only to a body that measures against it, and only the
    // byte viewer still does. A collection renders its window whole and lets
    // the page scroll (ADR-0079); a ledger of facts given a track stretches its
    // rows into a ladder.
    expect(grid).toMatch(
      /is-wide:only-child\s*> \.account-card__body:has\(> \.byte-sample-view\)/,
    );
    expect(grid).not.toContain(".account-collection, > .byte-sample-view");
    // A byte viewer that IS its page has no peers to clip, so it may take the
    // pane. A collection may not: the page it would freeze is the only way to
    // reach the rows below the fold.
    expect(grid).toMatch(
      /\.session-page-scroll:has\([\s\S]*?is-wide:only-child[\s\S]*?\{[^}]*overflow: hidden/,
    );
    expect(grid).not.toMatch(
      /\.session-page-scroll:has\([^)]*\.account-collection/,
    );

    // A flowing page is exactly as tall as what it says. The row must not be
    // `1fr`: a fractional track stretches the page to the pane whenever the
    // pane is taller, and the shell's `align-content: start` turns that surplus
    // into trailing void the reader can scroll into. It was reachable in the
    // WKWebView app and not in Chromium, because the old `min-content` floor
    // measures a `repeat(auto-fill, …)` grid at one column — a far taller page
    // than the two or three columns actually drawn.
    expect(styles).toMatch(
      /\.session-page-content \{[^}]*grid-template-rows: auto;[^}]*align-content: start/,
    );
    expect(styles).not.toMatch(
      /\.session-page-content \{[^}]*grid-template-rows: minmax\(min-content, 1fr\)/,
    );
    // `.data-route-page` sits between the two `:has()` rules and must carry no
    // percentage height of its own. A percentage height on a grid item is the
    // one place engines disagree — Chromium calls it indefinite against an
    // auto row and resolves it to `auto`; WebKit resolves it against the grid
    // area — so a page that leans on it stretches in the app and not in the
    // browser, which is a bug no measurement here can see.
    expect(styles).not.toMatch(
      /\.data-route-page \{[^}]*height: 100%/,
    );
    // It gets one back only where a byte sample genuinely measures against the
    // pane, and only through the same `:has()` the rest of that chain uses.
    expect(styles).toMatch(
      /\.data-route-page:has\([^)]*byte-sample-view\) \{[^}]*height: 100%/,
    );

    // The two surfaces that DO take the pane say so with a definite height of
    // their own, so removing the stretch above cannot have taken it from them.
    expect(styles).toMatch(
      /\.session-page-content\.is-fill \{[^}]*height: 100%[^}]*grid-template-rows: minmax\(0, 1fr\)/,
    );

    // Card focus is gone: a card's height is a property of what it declares
    // and of whether it is its page's only account, never of what the reader
    // last clicked. Nothing may reintroduce a per-card viewport state.
    expect(grid).not.toContain("is-focused");
    expect(grid).not.toContain("focus-mark");

    // Column count is auto-fill's, so the page adapts to its pane rather than
    // to the window — a Side Bar opening narrows it by hundreds of pixels, and
    // no breakpoint may pin the track count.
    //
    // The floor is pinned whole, because all three of its parts are load
    // bearing. 356px is the packing quantum, and a quantum is not a minimum the
    // layout drifts up from — auto-fill lays every track at the floor, so it is
    // the width every card is BORN at, at every column break. It is derived by
    // addition: a two-column `table-layout: fixed` ledger halves the table, and
    // the halves owe 176px (the widest ledger term plus its insets) and 161px
    // (the widest rendered value row, `ZSTD · RLE_DICTIONARY`, whose tags are
    // wider than their text). Below 339px of card no division of the table
    // satisfies both. 260px is the older, still-true promise that a pane a
    // split has already taken hundreds of pixels from keeps two columns. The
    // `calc(50% - ...)` is one track of a two-column grid, which is what
    // carries the floor between the two without a query. The `min(100%, ...)`
    // stops a floor wider than its grid from overflowing sideways in a page
    // whose scroll is vertical.
    expect(grid).toContain(
      "minmax(min(100%, clamp(260px, calc(50% - var(--space-2) / 2), 356px)), 1fr)",
    );
    expect(grid).toMatch(
      /\.account-page__grid \{[^}]*grid-template-columns: repeat\(\s*auto-fill,/,
    );
    // `auto-fit` collapses the empty tracks and hands the survivors everything,
    // which makes a card's width a function of how many accounts a format
    // happened to declare. A two-card page would render two 811px cards where a
    // ten-card page renders ten 324px ones.
    //
    // Matched against the declaration rather than the sheet, so a comment that
    // records why this grid does not use `auto-fit` is not itself a violation.
    expect(grid).not.toMatch(/grid-template-columns:[^;]*auto-fit/);

    // The one case a rhythm cannot be kept is the one with nothing to keep it
    // with. `facts` and `fields` are the only kinds that sit in a track, so a
    // page holding exactly one of them draws a card in the first track and
    // leaves the rest of the row empty — usually right above a refusal or a
    // listing that does span. That card takes the row on the same grounds
    // `is-wide` does: it has nothing to sit beside. Any page with a second one
    // keeps its columns, which is the whole difference from `auto-fit`.
    expect(grid).toMatch(
      /\.account-page__grid:not\(:has\([\s\S]*?~ \.account-card:is\(\.is-body-facts, \.is-body-fields\)[\s\S]*?\)\)\s*> \.account-card:is\(\.is-body-facts, \.is-body-fields\) \{[^}]*grid-column: 1 \/ -1/,
    );
    expect(grid).not.toMatch(
      /@container[^{]*\{[\s\S]*?\.account-page__grid \{[^}]*grid-template-columns/,
    );

    // A table body meets the card's edge; a prose body is inset from it. A
    // table brings its own header band, banding, column rules and status strip,
    // and inset by the body those stop short of the border the card's own
    // header and footer rules reach — the table then reads as a second card
    // floating in a white moat inside the first. A byte sample is that table by
    // another name: a sticky column header, a banded offset gutter, a selection
    // strip along the foot.
    expect(grid).toMatch(
      /\.account-card:is\(\.is-body-facts, \.is-body-collection, \.is-body-bytes\)\s*> \.account-card__body \{[^}]*padding: 0/,
    );

    // The four-row floor belongs to the two kinds that share a row. It exists
    // so a one-fact card is not a sliver beside a five-fact one, and only
    // `facts` and `fields` are ever in that comparison — every deeper kind
    // takes the row alone (ADR-0076), so it has no neighbour to be measured
    // against. Charged to all of them the floor became the thing manufacturing
    // height: a listing of one row drew 69px of table inside a 120px body,
    // which stranded the table's own horizontal scrollbar halfway up the card.
    expect(grid).toMatch(
      /\.account-card:is\(\.is-body-facts, \.is-body-fields\) > \.account-card__body \{[^}]*min-height: calc\(var\(--account-row, 32px\) \* 4\)/,
    );
    const bodyAt = grid.indexOf("\n.account-card__body {");
    expect(bodyAt).toBeGreaterThan(-1);
    expect(grid.slice(bodyAt, grid.indexOf("}", bodyAt))).not.toContain("min-height");

    // One inset, so the card has one left edge and one right edge. Four rules
    // that happen to agree on a number is not the same thing, and the two the
    // table used to disagree by were small enough to read as an accident.
    expect(grid).toMatch(/\.account-card \{[^}]*--card-inset: 11px/);
    for (const rule of ["__disclose", "__body", "__footer"]) {
      expect(grid).toMatch(
        new RegExp(`\\.account-card${rule} \\{[^}]*padding:[^;]*var\\(--card-inset\\)`),
      );
    }

    // `clip`, never `hidden`. Both keep a flush surface's square corners inside
    // the card's rounded ones, but `hidden` makes the card a scroll container,
    // and a Collection's status strip is sticky against the *page* — under
    // `hidden` it pins to a box that never scrolls and stops following the
    // reader down a long window.
    expect(grid).toMatch(/\.account-card \{[^}]*overflow: clip/);
    expect(grid).not.toMatch(/\.account-card \{[^}]*overflow: hidden/);
  });

  test("keeps the four pre-migration page containers deleted", () => {
    // One .account-page shell replaced all of them. A rule surviving here is
    // how a route quietly grows a second grammar again.
    // Matched as selectors, not as names: the comment recording why they went
    // is worth keeping, and a reader who greps for one should find that.
    for (const container of [
      "file-overview-page",
      "native-detail-page",
      "run-overview-page",
      "run-result-tool-bridge",
      "column-chunk-grid",
      "column-chunk-card",
      "notice-row",
      "page-detail-state",
      "unavailable-panel",
    ]) {
      expect(styles).not.toMatch(
        new RegExp(`\\.${container}[a-z_-]*\\s*(?:[.:[][^{]*)?\\{`),
      );
    }
    // The height oracle these containers fed is gone with them.
    expect(sessionRoute).not.toContain("stack-fill");
  });

  test("enforces the card honesty laws in the shell rather than per format", () => {
    // A card that renders no body reports no reading, so it names no origin.
    // Four formats forgot this while it was a convention; it is structural now.
    expect(accountCard).toContain("provenance && children !== undefined");
    // A bound that was hit is not a collection of size zero: an empty sequence
    // must state what it means, which the required argument forces.
    expect(accountCollection).toMatch(
      /export function pageCoverage\([\s\S]*?empty: AccountCoverage,\s*\)/,
    );
    // Complete is settled only when the retention IS the whole.
    expect(accountEvidence).toMatch(
      /case "complete":[\s\S]*?coverage\.of !== undefined && coverage\.of > coverage\.retained/,
    );
  });

  test("shapes the drill control for the surface it is on", () => {
    // The base rules belong to a table cell: the control takes the column's
    // whole width and puts its chevron on the column edge the eye is tracking.
    // These have to survive, because the fix for the ledger was very nearly
    // "make the base one narrower", which would have broken every table.
    expect(styles).toMatch(
      /\.table-drill-link \{[^}]*width: 100%/,
    );
    expect(styles).toMatch(
      /\.table-drill-link > \.workbench-icon \{[^}]*margin-left: auto/,
    );

    // A ledger value cell aligns right so readings stay comparable straight
    // down the column. A full-width left-aligned control broke that alignment
    // for exactly the rows that had somewhere to go, so inside a ledger the
    // control hugs its content instead.
    const ledgerDrill = styles.slice(
      styles.indexOf(".structure-ledger__value .table-drill-link {"),
    );
    const rule = ledgerDrill.slice(0, ledgerDrill.indexOf("}"));
    expect(rule).toContain("width: auto");
    expect(rule).toContain("display: inline-flex");
    // Neutral, never accent: accent is reserved for focus, selection, the
    // primary action and drag feedback, and a destination at rest is none of
    // them. It still has to read as a control, which the border is for.
    expect(rule).toContain("border: 1px solid var(--border-subtle)");
    expect(rule).not.toMatch(/var\(--accent[^)]*\)/);

    // The chevron is the mark that says "somewhere to go". At --text-faint it
    // was the least visible thing on the row it was the whole point of.
    expect(styles).toMatch(
      /\.structure-ledger__value \.table-drill-link > \.workbench-icon \{[^}]*color: currentColor/,
    );
    expect(styles).toMatch(
      /\.structure-ledger__value \.table-drill-link > \.workbench-icon \{[^}]*margin-left: 0/,
    );
    // The mark is drawn by a component, so the rules that place it must target
    // a class. An `> i` selector stops matching without failing anything.
    expect(styles).not.toContain(".table-drill-link > i");

    // The value cell clips, so a ring drawn outside the control is cut off.
    expect(styles).toMatch(
      /\.structure-ledger__value \.table-drill-link:focus-visible \{[^}]*outline-offset: -1px/,
    );
  });

  test("draws a mark with the icon adapter, not with a character", () => {
    // A literal character is an icon nobody can restyle, resize or find. The
    // adapter is the seam; this rule is what stops the seam being optional.
    //
    // The ledger is every site left, from a full non-ASCII census of src/. It
    // exists so the set can only shrink: a new character used as a mark fails
    // here, and a migrated one has to be struck off. It once held 23 marks
    // across 11 files. The chevron family went first, because its replacements
    // already existed; the rest needed names `WorkbenchIcon` did not have and
    // got them on 2026-09-05 — `add`, `zoomIn`/`zoomOut`, `arrowUp`/`arrowDown`/
    // `arrowLeft`, `sortable`, `compare`, `tabGroup`, `unavailable` and `flow` — each
    // with a companion sizing rule, because a codicon is a `<span>` sized by
    // `font-size` and the rule it replaced almost always sized text.
    //
    // One entry remains and is not a mark: `StorageTypePair` spells
    // "physical → logical" into its accessible name and tooltip, which is text a
    // reader is meant to read, and the same arrow drawn between the two tags is
    // now `flow`.
    const remaining = new Map([
      ["src/components/primitives/StorageSemantics.tsx", 1],
    ]);

    // Only characters that stand for something. A middot inside a sentence, an
    // ellipsis in "reading\u2026", the "\u22ef" elision between page marks, a keycap
    // in "\u2318P" and the "\u2192" inside an accessible name are all text a reader is
    // meant to read, and swapping them would be the opposite of this rule.
    const marks = /[\u2039\u203a\u2304\u2191\u2193\u2195\u2190\u2192\u21c4\u2194\u2205\uff0b\u25a4\u2212]/gu;
    // Comments are not rendered, and several explain a data flow with arrows.
    const rendered = (text: string) => text
      .replace(/\/\*[\s\S]*?\*\//g, "")
      .split("\n")
      .filter((line) => !/^\s*(\/\/|\*)/.test(line))
      .join("\n");

    const unexpected = sourceFiles
      .map((file) => [file.path, rendered(file.text).match(marks)?.length ?? 0] as const)
      .filter(([path, count]) => count > (remaining.get(path) ?? 0))
      .map(([path, count]) => `${path}: ${count} (ledger allows ${remaining.get(path) ?? 0})`);
    expect(unexpected).toEqual([]);

    // The seam itself, in the two places a destination and a step are promised.
    const drillLink = sourceFiles
      .find((file) => file.path.endsWith("DrillLink.tsx"))?.text ?? "";
    expect(drillLink).toContain('<WorkbenchIcon name="chevron" />');
    expect(drillLink).not.toMatch(marks);
    const pager = sourceFiles.find((file) => file.path.endsWith("Pager.tsx"))?.text ?? "";
    expect(pager).toContain('<WorkbenchIcon name="chevronLeft" />');
    expect(pager).toContain('<WorkbenchIcon name="chevron" />');

    // The names the last migration added, each pinned to its codicon so a
    // rebinding in the registry cannot quietly redraw a control.
    for (const [name, codicon] of [
      ["add", "add"],
      ["arrowDown", "arrow-down"],
      ["arrowLeft", "arrow-left"],
      ["arrowUp", "arrow-up"],
      ["compare", "arrow-swap"],
      ["flow", "arrow-right"],
      ["sortable", "unfold"],
      ["tabGroup", "multiple-windows"],
      ["unavailable", "circle-slash"],
      ["zoomIn", "zoom-in"],
      ["zoomOut", "zoom-out"],
    ] as const) {
      expect(codiconFor(name)).toBe(codicon);
    }

    // And their companion sizing rules. Without one, `.workbench-icon.codicon`
    // draws the glyph at 16px inside controls that were laid out for 11px text.
    for (const rule of [
      ".plan-map-control-group button > .workbench-icon { width: 13px; height: 13px; font-size: 13px; }",
      ".plan-map-overview__return > .workbench-icon { width: 12px; height: 12px; font-size: 12px; }",
      ".plan-pane__unavailable > .workbench-icon { width: 24px; height: 24px; font-size: 24px; }",
      ".plan-phase-overview__pair > .workbench-icon { width: 14px; height: 14px; font-size: 14px; }",
      ".plan-phase-pair__toolbar > button > .workbench-icon { width: 13px; height: 13px; font-size: 13px; }",
      ".query-source-binding__arrow > .workbench-icon { width: 11px; height: 11px; font-size: 11px; }",
      ".workspace-tab-drag-overlay > .workbench-icon { width: 14px; height: 14px; color: var(--accent-fg); font-size: 14px; }",
      ".connections-sidebar__header-actions .workbench-icon,\n.connections-sidebar__route-header > button > .workbench-icon { width: 15px; height: 15px; font-size: 15px; }",
      ".virtual-table__sort-indicator > .workbench-icon { width: 12px; height: 12px; font-size: 12px; }",
      ".storage-type-pair__arrow > .workbench-icon { width: 11px; height: 11px; font-size: 11px; }",
      ".parquet-page-detail__value-flow > i > .workbench-icon { width: 12px; height: 12px; font-size: 12px; }",
    ]) {
      expect(styles).toContain(rule);
    }
    expect(styles).toMatch(/\.data-inline-preview__state\.is-unavailable > \.workbench-icon \{[^}]*font-size: 16px/);
  });

  test("chooses a storage mark from a typed fact, never from the label beside it", () => {
    // ADR-0098: adapters classify typed native facts; the mark module never
    // regex-classifies evidence strings. The type tags used to run
    // `/TIMESTAMP|DATE|TIME|INTERVAL/` over whatever label was on screen, so a
    // column called `interval_notes` wore the temporal mark. The family now
    // arrives from the Format Adapter as `DataTypeFamily`, and the footer's
    // mixed codec summary is placed by the registry's bindings, so neither
    // module has a reason to test a string against a pattern.
    const storageSemantics = sourceFiles
      .find((file) => file.path.endsWith("primitives/StorageSemantics.tsx"))?.text ?? "";
    expect(storageSemantics.length).toBeGreaterThan(0);
    expect(storageSemantics).not.toMatch(/\.test\(|toUpperCase\(|new RegExp/);
    expect(storageSemantics).toContain('storageMarkFor("data-type", family)');
    expect(storageSemantics).toContain('storageTokenIsNamed("value-encoding", value)');
  });

  test("draws a hand-drawn mark from one module, and only where a font cannot", () => {
    // Two modules of hand-drawn marks is how a product ends up with two
    // magnifiers that differ by a stroke width — which is exactly what the
    // Plan Map's private `PlanMapGlyphs` and a third inline `<svg>` in the
    // Metric Profile search field had already produced.
    const glyphModules = sourceFiles.filter((file) => /Glyphs\.tsx$/.test(file.path));
    expect(glyphModules.map((file) => file.path))
      .toEqual(["src/components/primitives/Glyphs.tsx"]);

    // A mark nobody renders is a mark nobody maintains. These two were drawn
    // for an empty state that stopped using them.
    const glyphs = glyphModules[0]?.text ?? "";
    for (const dead of ["FileGlyph", "FolderGlyph"]) {
      expect(glyphs).not.toContain(`function ${dead}`);
    }

    // The module's own law: a hand-drawn mark exists because a Codicon could
    // not do the job. Adding `.workbench-icon` here would be the opposite
    // mistake — at (0,1,1) it outranks the single-class rules that resize
    // these, and every one would snap back to 16px.
    expect(glyphs).not.toMatch(/className="[^"]*workbench-icon/);

    // And since ADR-0105 it holds no geometry either: every path lives under
    // design/icon-system/marks/workbench and arrives through the compiled
    // catalog, so a redraw there is the only redraw.
    expect(glyphs).not.toMatch(/<path|<circle|<rect/);
    for (const id of [
      "workbench.warning",
      "workbench.disclosure",
      "workbench.find",
      "workbench.collapse-all",
      "workbench.expand-all",
      "workbench.fit-width",
      "workbench.plan-operator",
      "workbench.sort-direction",
      "workbench.null-placement",
      "workbench.appearance",
    ]) {
      expect(glyphs).toContain(`id="${id}"`);
      expect(SEMANTIC_MARK_BY_ID[id]?.renditions.standard.kind).toBe("authored");
    }

    // An inline `<svg>` outside that module is a mark with no home. Element
    // count, not a class, because the drift arrived as raw markup — five files
    // each kept a private `…Glyph` function, which is how one product came to
    // hold two magnifiers and two check marks.
    //
    // `PlanMapConnectors` is exempt and is not a mark: it is a sized drawing
    // surface spanning the whole tree, whose paths are computed from node
    // positions. Nothing about it could live in a shared module.
    const strays = sourceFiles
      .filter((file) => !/(Glyphs|WorkbenchIcon|PlanMapConnectors)\.tsx$/.test(file.path))
      .map((file) => [file.path, (file.text.match(/<svg\b/g) ?? []).length] as const)
      .filter(([, count]) => count > 0);
    expect(strays).toEqual([]);
  });
});
