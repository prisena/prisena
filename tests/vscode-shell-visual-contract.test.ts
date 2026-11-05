import { describe, expect, test } from "bun:test";
import { SEMANTIC_MARK_BY_ID, WORKBENCH_ICON_BINDINGS } from "../src/generated/semanticMarks";
import { stylesheet as styles } from "./stylesheet";

/** The Codicon a Shell icon name draws, through the registry, or null for an authored mark. */
const codiconFor = (name: keyof typeof WORKBENCH_ICON_BINDINGS) => {
  const rendition = SEMANTIC_MARK_BY_ID[WORKBENCH_ICON_BINDINGS[name]]?.renditions.standard;
  return rendition?.kind === "provider" ? rendition.name : null;
};

const source = (path: string) => Bun.file(new URL(`../src/${path}`, import.meta.url)).text();
const main = await source("main.tsx");
const iconAdapter = await source("components/primitives/WorkbenchIcon.tsx");
const dockHost = await source("components/workbench/WorkbenchDockHost.tsx");
const inspectorWorkbench = await source("components/workbench/InspectorWorkbench.tsx");
const commandCenter = await source("components/workbench/CommandCenter.tsx");
const workspaceExplorer = await source("components/explorer/WorkspaceExplorer.tsx");
const storageBrowserTree = await source("components/explorer/StorageBrowserTree.tsx");
const sqlEditor = await source("components/sql-editor/SessionCodeMirrorEditor.tsx");
const accountCard = await source("components/primitives/AccountCard.tsx");
const accountCollection = await source("components/table/AccountCollection.tsx");
const accountEvidence = await source("components/primitives/accountEvidence.ts");
const packageJson = await Bun.file(new URL("../package.json", import.meta.url)).json();

/** The application's components and the plugins' frontend components. */
const sourceFiles = await Promise.all(["src/**/*.tsx", "plugins/formats/*/frontend/**/*.tsx"].map((pattern) =>
  Array.fromAsync(new Bun.Glob(pattern).scan({ cwd: new URL("..", import.meta.url).pathname })),
)).then((paths) => Promise.all(paths.flat().map(async (path) => ({
  path,
  text: await Bun.file(new URL(`../${path}`, import.meta.url)).text(),
}))));

const sources = sourceFiles.map((file) => file.text).join("\n");

/** Every rule of the sheet, comments dropped, as selector and declarations. */
const rules = [...styles.replace(/\/\*[\s\S]*?\*\//g, "").matchAll(/([^{}]*)\{([^{}]*)\}/g)]
  .map((rule) => ({ selector: rule[1].trim(), declarations: rule[2] }));

/** The selectors of every rule matching `selector` that spends accent. */
const accentRules = (selector: RegExp, accent = /var\(--accent(?:-soft)?[,)]/) => rules
  .filter((rule) => selector.test(rule.selector) && accent.test(rule.declarations))
  .map((rule) => rule.selector);

/*
 * What the stylesheet must keep true whatever the Shell looks like: every token
 * it names resolves, text stays above the type floor, corners stay on the
 * ramp, accent stays reserved for focus, selection, the primary action and drag
 * (AGENTS.md "Frontend conventions"), and focus, forced colours, reduced motion
 * and scroll reachability keep working. Literal geometry, typography and theme
 * values are not pinned here: the Shell's sizes are the Workbench Layout
 * contract's (tests/workbench-layout.test.ts), its structure and states are
 * asserted through roles and labels by the render suites, and contrast is
 * tests/theme-semantic-contrast.test.ts.
 */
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

  test("keeps visible stylesheet text at or above the accepted floor", () => {
    const literalSizes = [
      ...styles.matchAll(/(?:font-size:\s*|font:\s*[^;]*?\s)(\d+(?:\.\d+)?)px/g),
    ].map((match) => Number(match[1]));
    expect(literalSizes.filter((size) => size < 11)).toEqual([]);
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

  test("keeps accent off navigation, evidence and controls at rest", () => {
    // Accent left the Explorer's rows with ADR-0095 and its empty state with
    // ADR-0097; it stays on focus and on drag.
    expect(rules.filter((rule) => rule.selector.includes(".workspace-explorer")).length).toBeGreaterThan(20);
    expect(accentRules(/\.workspace-explorer/)).toEqual([]);
    // The active Pane and Tab carry the neutral selection fill, and the rail's
    // selected item no indicator bar.
    expect(accentRules(/\.workspace-column\.is-active|\.workbench-tab\.is-active/, /accent/)).toEqual([]);
    expect(accentRules(/\.activity-bar/, /accent/)).toEqual([]);
    // No node of the Quick Look picture hovers or pins in accent: the one place
    // ADR-0031 leaves accent on it is the pinned cell's focus ring.
    expect(accentRules(
      /\.quick-look-(?:ring|head|rowhead|cell|chip|columns__line)\b/,
      /var\(--accent-soft\)|inset 2px 0 0 var\(--accent\)/,
    )).toEqual([]);
    expect(styles).toMatch(
      /\.quick-look-cell\.is-pinned \{\s*box-shadow: inset 0 0 0 2px var\(--focus-ring\);/,
    );
    // Only a retry — the primary action on a card whose reading failed — keeps
    // accent on the shared account action; a destination at rest is neutral.
    expect(styles).not.toMatch(/\.account-action \{[^}]*var\(--accent/);
    expect(styles).toMatch(/\.account-action\.is-primary \{[^}]*var\(--accent-soft\)/);
    const ledgerDrill = styles.slice(styles.indexOf(".structure-ledger__value .table-drill-link {"));
    expect(ledgerDrill.slice(0, ledgerDrill.indexOf("}"))).not.toMatch(/var\(--accent[^)]*\)/);
  });

  test("keeps keyboard focus visible where a row or a cell would clip it", () => {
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
    // The value cell clips, so a ring drawn outside the drill control is cut off.
    expect(styles).toMatch(
      /\.structure-ledger__value \.table-drill-link:focus-visible \{[^}]*outline-offset: -1px/,
    );
    // Quick Access's input keeps an inset ring on the `input.*` colours.
    expect(styles).toMatch(
      /\.quick-input__input:focus-visible \{[^}]*outline: 1px solid var\(--focus-ring\); outline-offset: -1px/,
    );
    // A context menu item keeps upstream's inset keyboard ring on the
    // `menu.selectionBorder` colour; a pointer hover draws none.
    expect(styles).toContain(
      ".context-menu__item:focus-visible { outline: 1px solid var(--menu-selection-border); outline-offset: -1px; }",
    );
    // The mark is drawn by a component, so the rules that place it must target
    // a class. An `> i` selector stops matching without failing anything.
    expect(styles).not.toContain(".table-drill-link > i");
  });

  test("states the selected Explorer row in forced colours", () => {
    // Forced colors paints neither the fill nor a bar that is no longer there,
    // so the selected row has to state itself in the system pair or say
    // nothing at all about which row is open.
    expect(styles).toMatch(
      /@media \(forced-colors: active\) \{[\s\S]*?\.workspace-explorer-entry\.is-active-source \{ color: HighlightText; background: Highlight; \}/,
    );
  });

  test("honours reduced motion and announces the Quick Access count", () => {
    expect(styles).toMatch(
      /@media \(prefers-reduced-motion: reduce\) \{\s*\.quick-input\[data-state="open"\],\s*\.quick-input\[data-state="closed"\] \{ animation: none; \}/,
    );
    // No footer and no visible count: the count is an off-screen live region.
    expect(commandCenter).toContain(
      'className="quick-input__visible-count visually-hidden" aria-live="polite"',
    );
  });

  test("offers an Editor Window no Root or Explorer command", () => {
    // ADR-0121: the Workbench reads one window-role descriptor, and the Command
    // Center builds its list from it (tests/workbench-window-role.test.ts).
    expect(commandCenter).toContain("if (capabilities.workspaceRootActions) next.push({");
    expect(commandCenter).toContain("if (capabilities.explorer) next.push({");
  });

  test("keeps long content reachable by scrolling rather than eliding it", () => {
    // A name too long for the sidebar has to be reachable by scrolling, and the
    // width that makes it reachable is measured from the rendered row — a name
    // priced per character is wrong for every script but Latin.
    expect(styles).toMatch(
      /\.workspace-explorer-tree \{[^}]*overflow-x: auto;[^}]*overflow-y: auto;/,
    );
    expect(storageBrowserTree).toContain(
      'width: "100%", minWidth: contentWidth',
    );
    // The text's own geometry, not the element's: a label stretched to fill
    // its row would report back the width this measurement just gave the row.
    expect(storageBrowserTree).toContain("range.selectNodeContents(label)");
    expect(storageBrowserTree).not.toContain("label.scrollWidth");
    expect(storageBrowserTree).not.toMatch(/name\)\.length \* [\d.]+/);
    // The `workbench.tree.indent` default, and no deeper than five levels.
    expect(storageBrowserTree).toContain(
      '"--explorer-indent": `${Math.min(5, Math.max(0, row.depth)) * 8}px`',
    );
    // One scroll owner in a VirtualTable: the body scrolls both axes, so its
    // vertical scrollbar stays on the visible edge however wide the columns
    // run, and the header is sticky inside it, moving with the rows natively.
    expect(styles).toMatch(/\.virtual-table__viewport \{[^}]*overflow: auto/);
    expect(styles).toMatch(/\.virtual-table__header \{[^}]*position: sticky;[^}]*top: 0/);
    expect(styles).not.toMatch(/\.virtual-table__horizontal \{/);
    expect(styles).not.toMatch(/\.virtual-table__header-clip/);
    // The Tab strip scrolls, and its scrollbar is revealed rather than removed.
    expect(styles).toMatch(/\.pane-local-tabs \{[^}]*overflow-x: auto/);
    expect(styles.match(/\.pane-local-tabs \{[^}]+\}/)?.[0] ?? "")
      .not.toContain("scrollbar-width: none");
    // Complete SQL scrolls inside the Run Result context instead of clamping.
    expect(styles).toMatch(/\.data-tool-view__sql-scroll \{[^}]*overflow: auto/);
    expect(styles).not.toContain("-webkit-line-clamp");
    // Neither Quick Look box stops a wheel from carrying on down the page it
    // sits in, and only the un-elided box is height-bounded (Phase 13).
    expect(styles).not.toMatch(/\.quick-look-scroll[^{]*\{[^}]*overscroll-behavior/);
    expect(styles).not.toMatch(/\.quick-look-scroll \{[^}]*max-height/);
    expect(styles).toMatch(/\.quick-look-scroll\[data-detail="all"\] \{[^}]*max-height:/);
  });

  test("keeps the Explorer's hover actions hit-testable", () => {
    // Quiet, but never withdrawn from hit testing: these sit over the Root's
    // own toggle, so a tap that misses them collapses the tree instead.
    expect(styles).not.toMatch(
      /\.workspace-explorer-root__actions \{[^}]*pointer-events: none;/,
    );
    // The empty Explorer's second action issues the heading's own Connection
    // command, deferred one turn so this activation settles before the overlay
    // takes focus — exactly as the Welcome page issues it.
    expect(workspaceExplorer).toContain("window.setTimeout(onOpenConnection, 0)");
    expect(inspectorWorkbench).toContain("onOpenConnection={openFromConnection}");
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

  test("keeps Tool View docking isolated from Workspace and native actions", () => {
    expect(dockHost).toContain("data-workbench-tool-region");
    expect(dockHost).toContain("WorkbenchLayoutTransition");
    expect(dockHost).not.toContain("useWorkbenchActions");
    expect(dockHost).not.toContain("workspaceActions");
    expect(dockHost).not.toContain("WorkspaceTabDnd");
    expect(dockHost).not.toContain("inspectorApi");
    expect(dockHost).toContain('t("shell.resetToolLayout")');
    expect(dockHost).toContain('onTransition({ type: "reset" })');
    expect(dockHost).toContain("dockStackDrop(");
    expect(dockHost).toContain("dockTabInsertionIndex(");
    expect(dockHost).toContain("toIndex: destination.index");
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
    // The two surfaces that DO take the pane say so with a definite height of
    // their own, so removing the stretch above cannot have taken it from them.
    expect(styles).toMatch(
      /\.session-page-content\.is-fill \{[^}]*height: 100%[^}]*grid-template-rows: minmax\(0, 1fr\)/,
    );

    // The page is a spec sheet (ADR-0156): one column, every account the
    // width. ADR-0075's auto-fill card grid is gone with the rules that
    // managed it — a packing quantum, a four-row floor, a stretch — because a
    // line has no neighbour to be measured against.
    expect(grid).toMatch(/\.account-page__grid \{[^}]*grid-template-columns: minmax\(0, 1fr\)/);
    expect(grid).not.toMatch(/grid-template-columns:[^;]*auto-(?:fill|fit)/);
    expect(grid).not.toMatch(/min-height: calc\(var\(--account-row/);
    // A facts account is one line: its head, its facts, then its provenance
    // where a card's footer used to close the card — and it stacks when the
    // page cannot give its facts a line of their own.
    expect(grid).toContain('grid-template-areas: "head body foot"');
    expect(grid).toMatch(/> \.account-card__footer \{[^}]*grid-area: foot/);
    expect(grid).toMatch(/@container account-grid \([^)]*\) \{[\s\S]*?grid-template-areas: "head foot" "body body"/);
    // One rule between sections, bands inside them: a section opens on the
    // section hairline, and a run of lines alternates a faint band. The
    // subtle hairline vanished against the page, so sections read as one.
    expect(grid).toMatch(/\.account-page__grid > \.account-card:not\(:is\(\.is-body-facts, \.is-body-fields\)\),[^{]*\{[^}]*border-top: 1px solid var\(--border-section\)/);
    expect(grid).toMatch(/\.account-boundary \{[^}]*border-top: 1px solid var\(--border-section\)/);
    expect(grid).not.toMatch(/border-top: 1px solid var\(--border-subtle\)/);
    expect(grid).toMatch(/:nth-child\(odd of \.account-card:is\(\.is-body-facts, \.is-body-fields\)\)/);
    // A custom block's account is a section wherever its renderer wraps it:
    // named as a direct child, the Parquet Quick Look (inside its own
    // `.quick-look-block`) missed the rule and kept a card's underlined head,
    // the one section whose line sat under its heading instead of above it.
    const customAccount = String.raw`\.account-page__grid > \.document-custom \.account-card:not\(\.account-card \.account-card\)`;
    expect(grid).toMatch(new RegExp(`${customAccount},[^{]*\\{[^}]*border-top: 1px solid var\\(--border-section\\)`));
    expect(grid).toMatch(new RegExp(`${customAccount}\\):not\\(:is\\(\\.is-body-facts, \\.is-body-fields\\)\\)\\s*> \\.account-card__header \\{\\s*border-bottom: 0;`));
    expect(grid).not.toContain(".document-custom > .account-card");
    // Every section ends in the same room before the next rule.
    expect(grid).toMatch(new RegExp(`${customAccount} \\{[^}]*padding-block: var\\(--space-1\\) var\\(--space-4\\)`));
    expect(grid).toMatch(/:last-child\s*\) \{[^}]*margin-bottom: var\(--space-4\)/);

    // `clip`, never `hidden`. Both keep a flush surface inside the card's
    // edge, but `hidden` makes the card a scroll container, and a Collection's
    // status strip is sticky against the *page* — under `hidden` it pins to a
    // box that never scrolls and stops following the reader down a long
    // window.
    expect(grid).toMatch(/\.account-card \{[^}]*overflow: clip/);
    expect(grid).not.toMatch(/\.account-card \{[^}]*overflow: hidden/);
  });

  test("states readings as figures and a page's reads as actions (ADR-0156)", () => {
    // A figure is its level's edge, not a tile: no fill, no frame, no chevron.
    expect(styles).toMatch(/\.kpi \{[^}]*border-inline-start: 2px solid var\(--kpi-tone\)/);
    expect(styles).not.toMatch(/\.kpi \{[^}]*background:/);
    expect(styles).not.toMatch(/\.kpi-strip \{[^}]*(?:background|border):/);
    expect(styles).toMatch(/\.kpi strong \{[^}]*font-size: var\(--font-size-figure\)/);
    expect(styles).not.toContain("overview-metric__chevron");
    // A row of figures is one height at any width: every figure is three
    // one-line rows, stretched to its row, and a caption never wraps into a
    // fourth line. Every figure reserves a bottom caption row, and a ratio's
    // band stays at its end at every width.
    expect(styles).toMatch(/\.kpi-strip \{[^}]*align-items: stretch/);
    expect(styles).toMatch(/\.kpi small \{[^}]*text-overflow: ellipsis;[^}]*white-space: nowrap/);
    expect(styles).toMatch(/\.kpi \{[^}]*grid-template-rows: auto auto 18px/);
    expect(styles).toMatch(/\.kpi\.has-badge \{[^}]*"detail detail badge"/);
    expect(styles).not.toContain("@container kpi");
    // A page's reads are its actions, one uniform group on the controls'
    // strip. Drawn behind an edge of their own they read as one more row of
    // figures, on edges that never met the figures' below; only the icon
    // keeps the tone of what it reads.
    expect(styles).toMatch(/\.document-page-action > \.workbench-icon \{[^}]*color: var\(--page-action-tone\)/);
    expect(rules.filter((rule) => /\.document-page-action\b/.test(rule.selector)
      && /border(?:-inline-start)?:|text-decoration/.test(rule.declarations))).toEqual([]);
    // A read inside a section stays a link behind its tone's edge.
    expect(styles).toMatch(/\.document-action\.is-read \{[^}]*border: 0;[^}]*border-inline-start: 2px solid var\(--page-action-tone\)/);
  });

  test("keeps every title-bar control on one box and one centre line", () => {
    // The history arrows were 28px boxes beside a 22px Command Center that sat
    // at the top of its row, so the two read as misaligned. One token sizes
    // every title-bar control, and the centre row centres them.
    expect(styles).toMatch(/\.app-chrome__center \{[^}]*align-items: center/);
    expect(styles).toMatch(/\.command-center \{[^}]*height: var\(--titlebar-control-size\)/);
    expect(styles).toMatch(/\.workbench-navigation-controls > button \{[^}]*width: var\(--titlebar-control-size\); height: var\(--titlebar-control-size\)/);
    expect(styles).toMatch(/\.customize-layout-menu > button \{[^}]*width: var\(--titlebar-control-size\); height: var\(--titlebar-control-size\)/);
    // The action toolbar draws its icons in the title bar's own foreground and
    // fills only behind them: `toolbar.hoverBackground` under the pointer,
    // `toolbar.activeBackground` while a menu is open.
    expect(styles).toMatch(/\.app-chrome__actions \.customize-layout-menu > button \{[^}]*color: var\(--titlebar-foreground\)/);
    expect(styles).toMatch(/\.app-chrome__actions \.appearance-menu > button:hover:not\(:disabled\) \{ background: var\(--toolbar-hover-bg\);/);
    expect(styles).toMatch(/\.app-chrome__actions \.appearance-menu > button\[data-state="open"\] \{ background: var\(--toolbar-active-bg\);/);
  });

  test("joins only the Activity rail and the Primary Side Bar into one surface", () => {
    // Code-OSS Modern UI (floatingPanels.css): the rail keeps a border on all
    // four sides and its facing edge is the one seam, which the Primary card
    // gives up together with its two facing corners.
    expect(styles).toMatch(/\.activity-bar \{[^}]*border: 1px solid var\(--card-border\);[^}]*border-radius: var\(--card-radius\) 0 0 var\(--card-radius\)/);
    expect(styles).toMatch(/\.is-rail-joined \.workbench-dock-region\.is-primarySidebar,\s*\.is-rail-joined \.workbench-activity-sidebar\.is-primarySidebar \{ border-left: 0; border-top-left-radius: 0; border-bottom-left-radius: 0; \}/);
    // With no Primary card beside it the rail closes up as a card of its own.
    expect(styles).toMatch(/\.workspace-shell:not\(\.is-rail-joined\) \.activity-bar \{ border-radius: var\(--card-radius\); \}/);
    // Every other card stands apart; a Panel under the Primary card keeps the
    // 4px card gap from the rail's seam rather than joining it.
    expect(styles).toMatch(/\.workspace-shell\.is-rail-joined\.is-panel-bottom\.is-panel-align-justify \.workbench-dock-region\.is-bottomPanel,\s*\.workspace-shell\.is-rail-joined\.is-panel-bottom\.is-panel-align-left \.workbench-dock-region\.is-bottomPanel \{ margin-left: 4px; \}/);
    // The title row belongs to the shell, so nothing separates it from the
    // cards but their own top edges.
    const titleRow = rules.filter((rule) => rule.selector === ".app-chrome").map((rule) => rule.declarations).join(";");
    expect(titleRow).toContain("background: var(--surface-titlebar)");
    expect(titleRow).not.toMatch(/border-bottom|box-shadow/);
    // The selected View is drawn in the colour VS Code renders for it.
    expect(styles).toMatch(/\.activity-bar__item\.is-active::before \{ background: var\(--activity-bar-active-bg\); \}/);
  });

  test("connects only the selected editor Tab to its document", () => {
    // Code-OSS 1.139.1 connectedEditorTabs.css: the strip has its own colour
    // and no rule; the selected Tab is the document surface under a 5px cap
    // with two 5px concave shoulders, outlined by nothing; the first Tab keeps
    // a straight left side.
    const strip = rules.filter((rule) => rule.selector === ".pane-tab-bar").map((rule) => rule.declarations).join(";");
    expect(strip).toContain("background: var(--editor-tabs-strip-bg)");
    expect(strip).not.toMatch(/box-shadow: inset/);
    expect(styles).toMatch(/\.workbench-tab\.is-active,\s*\.workbench-tab\.is-active:hover \{[^}]*background: var\(--surface-workbench\);[^}]*border-radius: 5px 5px 0 0/);
    expect(styles).toMatch(/\.workbench-tab\.is-active > button:first-child::before \{[^}]*right: 100%;[^}]*box-shadow: 2\.5px 2\.5px 0 2\.5px var\(--surface-workbench\)/);
    expect(styles).toMatch(/\.workbench-tab\.is-active > button:first-child::after \{[^}]*left: 100%;[^}]*box-shadow: -2\.5px 2\.5px 0 2\.5px var\(--surface-workbench\)/);
    expect(styles).toMatch(/\.workbench-tab\.is-active:first-child > button:first-child::before \{ content: none; \}/);
    const tab = rules
      .filter((rule) => /^\.workbench-tab(?:\.is-active)?$/.test(rule.selector) || rule.selector.startsWith(".workbench-tab.is-active,"))
      .map((rule) => rule.declarations).join(";");
    expect(tab).not.toMatch(/border(?:-color)?:/);
  });

  test("draws Tool Tabs as pills, apart from the Editor's connected Tabs", () => {
    // Code-OSS 1.139.1 connects only the editor's active tab to its document;
    // every pane tab is a 24px pill in a 32px item, on its card with no strip
    // or rule of its own.
    const strip = rules.filter((rule) => rule.selector === ".workbench-dock-tabs").map((rule) => rule.declarations).join(";");
    expect(strip).toContain("background: transparent");
    expect(strip).not.toMatch(/box-shadow|border-bottom/);
    expect(styles).toMatch(/\.workbench-dock-tab::before \{[^}]*inset: 4px 2px;[^}]*border-radius: var\(--radius-control\)/);
    expect(styles).toMatch(/\.workbench-dock-tab\.is-active::before \{ background: var\(--list-inactive-selection-bg\); \}/);
    expect(styles).toMatch(/\.workbench-dock-tab:hover:not\(\.is-active\)::before \{ background: var\(--list-hover-bg\); \}/);
    // Nothing of the connected Tab is left on a Tool Tab.
    const tab = rules.filter((rule) => /^\.workbench-dock-tab(?:\.is-active)?$/.test(rule.selector)).map((rule) => rule.declarations).join(";");
    expect(tab).not.toMatch(/border|surface-workbench/);
  });

  test("draws choices and lone actions as controls at rest", () => {
    // Words alone on the page did not read as controls until hovered, and the
    // Plan's switches each spent accent their own way. One control language
    // now: a choice's options sit on a raised strip and the chosen one is the
    // page's surface inside a hairline; a group of actions takes the strip
    // with nothing chosen; a lone action is that surface and hairline by
    // itself, and a page's actions are a row of lone actions. None of it
    // spends accent at rest.
    expect(styles).toMatch(/\.segmented-control \{[^}]*background: var\(--surface-raised\)/);
    expect(styles).toMatch(/\.segmented-control > button:is\(\.is-active, \[aria-pressed="true"\], \[aria-selected="true"\]\) \{[^}]*background: var\(--surface-workbench\);[^}]*border-color: var\(--border-strong\)/);
    expect(styles).toMatch(/\.control-button,\s*\.control-row > button \{[^}]*background: var\(--surface-workbench\);[^}]*border: 1px solid var\(--border-strong\)/);
    const controls = /\.segmented-control|\.control-button|\.control-row|\.quick-look-(?:segmented|expand-columns)|\.document-tree-table__controls|\.document-page-actions?\b|\.data-action-button|\.generation-page__actions?\b|\.plan-(?:phase-tabs|view-tabs|map-control-group|phase-pair__view-control|phase-pair__close|phase-pair__toolbar|pane__phase-pair-button)|\.profile-(?:toggle|facet)\b/;
    expect(accentRules(controls, /var\(--accent[a-z-]*\)/)).toEqual([]);
    // Every choice and action group, and every lone action, wears the shared
    // classes rather than a look of its own.
    const markup = (name: string) => sourceFiles.find((file) => file.path.endsWith(`/${name}`))?.text ?? "";
    expect(markup("QuickLookCard.tsx")).toContain('"quick-look-segmented__options segmented-control"');
    expect(markup("QuickLookCard.tsx")).toContain('"quick-look-expand-columns control-button"');
    expect(markup("DocumentTreeTable.tsx")).toContain('"document-tree-table__controls segmented-control"');
    expect(markup("DocumentRenderer.tsx")).toContain('"document-page-actions control-row"');
    expect(markup("QueryViews.tsx")).toContain('"query-editor-actions control-row"');
    expect(markup("GenerationTabPage.tsx")).toContain('"generation-page__actions control-row"');
    expect(markup("PlanPane.tsx")).toContain('"plan-phase-tabs segmented-control"');
    expect(markup("PlanPane.tsx")).toContain('"plan-view-tabs segmented-control"');
    expect(markup("PlanPane.tsx")).toContain('"plan-pane__phase-pair-button control-button"');
    // Profile's two-state toggles and its view choices are shared choices too.
    expect(markup("ProfileOperators.tsx").match(/className="segmented-control"/g)).toHaveLength(2);
    expect(markup("ProfileObservations.tsx")).toContain('className="segmented-control"');
    expect(markup("ProfileObservations.tsx")).toContain('"control-button profile-toggle"');
    expect(markup("PlanMapControls.tsx").match(/plan-map-control-group[^"]* segmented-control"/g)).toHaveLength(2);
    expect(markup("PlanComparePane.tsx")).toContain('"plan-phase-pair__view-control segmented-control"');
    expect(markup("PlanComparePane.tsx").match(/className="(?:plan-phase-pair__close )?control-button"/g)).toHaveLength(4);
  });

  test("draws every page's actions as one row of separate buttons of one width", () => {
    // A document page's reads, the Query page's Run and a generation's
    // controls had three looks: edged links, a tinted data button and framed
    // card buttons with an accent primary. Joined on one strip, no button
    // could be told from the next. They are now a row of lone actions, each a
    // control button of its own, apart from the next and as wide as the widest.
    expect(styles).toMatch(/\.control-row \{[^}]*display: inline-grid;[^}]*grid-auto-flow: column;[^}]*grid-auto-columns: 1fr;[^}]*gap: [1-9]/);
    expect(styles).not.toMatch(/\.control-row \{[^}]*background:/);
    // None of them keeps a look of its own: only an icon's tone is theirs.
    const own = /\.data-action-button|\.generation-page__action\b|\.document-page-action\b/;
    expect(rules.filter((rule) => own.test(rule.selector)
      && /(?:^|;)\s*(?:background|border|height|font-weight)\s*:/.test(rule.declarations))).toEqual([]);
    // Under a 500px Pane each keeps its icon and clips its words, which stay
    // its accessible name, rather than `display: none`, which took the name.
    const narrow = [...styles.matchAll(/@container workspace-pane \(max-width: 500px\) \{([\s\S]*?)\n\}/g)]
      .map((block) => block[1]);
    expect(narrow.filter((block) =>
      /\.control-row > button > span:last-child \{[^}]*position: absolute;[^}]*clip-path: inset\(50%\)/.test(block),
    )).toHaveLength(1);
  });

  test("enforces the card honesty laws in the shell rather than per format", () => {
    // A card that renders no body reports no reading, so it names no origin.
    // Four formats forgot this while it was a convention; it is structural now.
    expect(accountCard).toContain("statedProvenance && children !== undefined");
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
    // None remains: the last entry, `StorageTypePair`'s spelled-out
    // "physical → logical" name, left with the Parquet pages it served.
    const remaining = new Map<string, number>();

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
    ]) {
      expect(styles).toContain(rule);
    }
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
