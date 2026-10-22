import { beforeAll, describe, expect, test } from "bun:test";
import { preloadDeferredPresentations } from "../src/components/workbench/deferredPresentations";
import { nextWorkbenchTabIndex } from "../src/components/workbench/PaneNavigation";
import { lostSessionAllowsRoute } from "../src/components/workbench/SessionRoute";
import { createReducedFormatFrontendsForTest } from "../src/formats/frontend";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import { offeredRunAddresses } from "../src/workbench/runPages";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import { PlanComparePane } from "../src/components/plan/PlanComparePane";
import type {
  DocumentBreadcrumb,
  DocumentOperationRef,
  DocumentPreviewSlot,
  InspectionRoute,
  InspectionSessionBinding,
  InspectionTabBinding,
  OpeningTabBinding,
  QueryRun,
  RunRoute,
  WorkspaceEntryBinding,
  WorkspaceRootBinding,
} from "../src/types";
import { PARQUET_PAGES, mockOverview, parquetDocument, recordedListing, recordedPage, recordedRows } from "./documentFixtures";
import { buttonsNamed, elementWith, elements, elementsWith, escapeAttribute, labelled, openingTag, textOf } from "./markupQueries";
import { completeNativeCapabilities } from "./nativeHostFake";
import { mockParquetPluginRun, twoParquetPluginStore } from "./pluginRunFixtures";
import { runEvidenceFor } from "./planEvidenceFixtures";
import { mockRemoteSourceAccess } from "../src/mockData";
import { documentView, fileTabBinding, noopSessionActions, parquetPageRoute, runExecution, sessionQuery, sessionUi } from "./sessionFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { mountReactDom } from "./reactDomFixture";
import {
  emptyPane,
  installWindowStub,
  paneOf,
  renderWorkbench,
  workbenchElement,
  twoColumns,
  type ShellOptions,
} from "./workbenchFixtures";

// Deferred views load after the first paint in the app; these Shell renders
// assert the loaded pages, so their modules are fetched first.
beforeAll(() => preloadDeferredPresentations());

installWindowStub();

const page = parquetPageRoute;
const REDUCED_OPEN_ONLY = ["parquet.recognize", "parquet.open"];

describe("Inspector Workbench shell", () => {
  test("File and Run Tab hover facts omit absent table size/time while known zero remains visible", () => {
    for (const route of [{ root: "query" }, { root: "run", view: "results", part: "rows" }] as const) {
      const current = session("summary-source", route);
      current.tab = { ...current.tab, fileSize: undefined, modifiedAt: undefined };
      const absent = openingTag(renderOne(current), "id", "inspection-tab-summary-source");
      expect(absent).not.toContain("File size:");
      expect(absent).not.toContain("Modified:");
      expect(absent).toContain("Opened:");
      current.tab = { ...current.tab, fileSize: 0 };
      const known = openingTag(renderOne(current), "id", "inspection-tab-summary-source");
      expect(known).toContain("File size: 0 B");
      expect(known).not.toContain("Modified:");
    }
  });

  test("a running Run shows its own page with Cancel while the editor page keeps its SQL in view", () => {
    const running = session("query-source", { root: "run", view: "results", part: "rows" });
    if (running.tab.kind !== "run") throw Error("Expected Run Tab");
    const execution = runExecution({ runId: "run-test", state: "running", durationMs: null,
      reading: { state: "running", phase: "execute", completed: null, total: null } });
    running.tab = { ...running.tab, execution };
    running.runExecution = execution;
    const runPage = editorOf(renderOne(running, { runningSessionId: "query-source" }));
    expect(runPage).toContain('data-run-state="running"');
    expect(runPage).toContain("The Worker is executing the read-only query.");
    expect(runPage).toContain("Cancel query");
    // The editor page is never covered: it shows the SQL and the Run line.
    const source = session("query-source", { root: "query" });
    source.query = { ...source.query, runs: [{ runId: "run-test", displayOrdinal: 1, state: "running",
      durationMs: null, tabId: "run-tab", closedSequence: null, input: execution.input }] };
    source.query = { ...source.query, currentRun: source.query.runs[0] };
    const editor = editorOf(renderOne(source, { runningSessionId: "query-source" }));
    expect(editor).toContain("query-editor-panel");
    expect(editor).not.toContain(' hidden=""');
    expect(editor).toContain("Go to Run 1");
  });

  test("keeps another Session's Query action available while one Query runs", () => {
    const first = session("session-first", { root: "query" });
    const second = session("session-second", { root: "query" });
    const markup = renderWorkbench(
      [paneOf(first, "pane-1"), paneOf(second, "pane-2")],
      twoColumns("pane-1", "pane-2", "split-query"),
      { activePaneId: "pane-2", runningSessionId: "session-first" },
    );
    const run = buttonsNamed(elementWith(markup, "id", "inspection-panel-session-second"), "Run & Observe");
    expect(run).toHaveLength(1);
    expect(run[0]!.match(/^<[^>]*>/)![0]).not.toContain('disabled=""');
  });

  test("renders a true Welcome workspace with every Tool Region closed", () => {
    // The Welcome's own Start, target and shortcut rows are
    // tests/workspace-welcome.test.tsx; this is what the Shell puts around it.
    const markup = renderWorkbench([emptyPane()]);

    expect(markup).toContain("Your data engineering workbench");
    // No drag region anywhere: the row moves its own window by name (ADR-0127).
    expect(markup).not.toContain("data-tauri-drag-region");
    const trigger = elementWith(markup, "aria-keyshortcuts", "Meta+P");
    expect(trigger).toStartWith("<button");
    expect(trigger).toContain('aria-expanded="false"');
    expect(trigger).toContain('aria-haspopup="dialog"');
    // The keybinding moved out of the trigger and into its tooltip. The scope
    // is the trigger itself, not the page: the Welcome's own Quick Access row
    // draws the same shortcut as two `kbd` chips on purpose.
    expect(trigger).toContain('title="Search Open a Workspace Root or target… (⌘P)"');
    expect(trigger).not.toContain("<kbd");
    expect(markup).toContain("Open a Workspace Root or target…");
    expect(markup).not.toContain('data-workspace-tab=');
    expect(markup.match(/role="tabpanel"/g) ?? []).toHaveLength(0);
    expect(markup).toContain('aria-label="Activity Bar"');
    expect(markup).toContain('aria-label="Explorer"');
    expect(markup).toContain('aria-label="Connections"');
    expect(markup).not.toContain('aria-label="Primary Side Bar"');
    expect(markup).not.toContain('aria-label="Secondary Side Bar"');
    expect(markup).not.toContain('aria-label="Bottom Panel"');
    expect(markup).not.toContain('aria-label="Bottom Panel · Tool Views"');
    expect(markup).toContain('aria-label="Status Bar"');
    // Nothing is opening or running, and the strip says nothing of it (ADR-0175).
    expect(markup).not.toContain("No source selected");
    expect(markup).not.toContain("Running query…");
  });

  test("keeps Welcome Open commands available while another Session runs Query", () => {
    const start = labelled(renderWorkbench([emptyPane()], undefined, { runningSessionId: "session-running" }), "Start");

    expect(start).toContain("Open File…");
    expect(start).not.toContain('aria-busy="true"');
    expect(start).not.toContain(' disabled=""');
  });

  test("shows one central busy status while a Workspace Root is being chosen", () => {
    const markup = renderWorkbench([emptyPane()], undefined, { rootSelectionInFlight: true });

    expect(markup.match(/role="status"/g) ?? []).toHaveLength(1);
    expect(markup).toContain('aria-busy="true"');
    // This state is the Root pick, and says so: a source Open has had its own
    // Tab and its own page since ADR-0116.
    expect(markup).toContain("Opening folder…");
    expect(markup).toContain(
      "Waiting for a folder to be chosen, then reading its top level.",
    );
    // The busy status replaces the Welcome rather than sitting beside it.
    expect(markup).not.toContain("Your data engineering workbench");
  });

  test("shows source-scoped progress inside its named Tab without budget denominators", () => {
    const markup = renderOpening(openingTab(), { rootSelectionInFlight: true });
    expect(markup).toContain('role="tabpanel"');
    expect(markup).toContain('aria-labelledby="inspection-tab-opening-test"');
    expect(markup).toContain("orders.parquet");
    expect(markup).toContain("Capturing child structure");
    expect(markup).toContain("3 / 8");
    expect(markup).toContain("48.0 KiB");
    expect(markup).toContain("Average download");
    expect(markup).toContain("68.6 KiB/s");
    expect(markup).toContain("Cancel Open");
    expect(markup).not.toContain("8,192");
    expect(markup).not.toContain("512 MiB");
    expect(markup).not.toContain("retained ·");
    expect(markup).not.toContain("%");
    expect(markup).not.toContain("ETA");
  });

  test("every Shell surface calls an Opening Tab the same file it is about to become", () => {
    // Each of these was invisible to this suite while the page itself was
    // covered, which is how the Tab strip, breadcrumb, Status Bar and Command
    // Center each ended up with their own idea of what an Open looks like.
    const markup = renderOpening(openingTab(), { rootSelectionInFlight: true });
    // The Tab itself: busy, and named to a screen reader.
    const tab = elementWith(markup, "id", "inspection-tab-opening-test");
    expect(markup).toContain('aria-busy="true"');
    expect(textOf(tab)).toContain("Opening…");
    // The breadcrumb wears the file tone every other surface already gives it,
    // so the crumb does not change colour when the Session lands in this slot.
    expect(breadcrumbsOf(markup)).toContain("is-tone-file");
    // Every Tab kind's Route strip is marked as taking no text selection
    // (ADR-0118), including one that has not published a Session yet.
    expect(elements(markup, (tag) => tag.includes("data-no-text-selection"))
      .some((strip) => strip.includes('aria-label="Structural path"'))).toBe(true);
    // The Status Bar draws the format mark its Session branch always draws.
    expect(labelled(markup, "Status Bar")).toContain("workbench-icon--parquet");
    // The Outline says why it is empty rather than "no active tab".
    expect(markup).toContain("The outline will appear when this source is ready.");
    // The Command Center row says which column the Open went to.
    expect(markup).toContain("Quick Access: orders.parquet Opening…");
    // Nothing announces a failure, because nothing failed.
    expect(markup).not.toContain("Could not open");
  });

  test("a failed Open is stated on its Tab and announced by the Shell exactly once", () => {
    const markup = renderOpening(openingTab({
      failure: "The source changed.", hasError: true, attempt: null, cancellable: false,
    }));
    // Stated on the page…
    expect(markup).toContain("Could not open this source");
    expect(markup).toContain("The source changed.");
    expect(markup).toContain("Close Tab");
    expect(markup).toContain('data-account-action="retry"');
    // …and announced once, from the Shell, because the page renders only while
    // its Tab is active and its own copy invites the reader to switch away.
    const alerts = elements(markup, (tag) => tag.includes('role="alert"'));
    expect(alerts).toHaveLength(1);
    expect(textOf(alerts[0]!)).toBe("Could not open orders.parquet: The source changed.");
    // The Tab and its panel are no longer busy, and the readings are gone with
    // the attempt that produced them rather than shown as dashes.
    expect(markup).not.toContain('aria-busy="true"');
    expect(markup).not.toContain("Metadata requested");
    expect(markup).toContain("This source could not be opened.");
  });

  test("switching to an existing file hides the other Tab's loading page", () => {
    const current = session("session-existing-with-progress", page());
    const currentPane = paneOf(current);
    currentPane.tabs.push(openingTab());
    const markup = renderWorkbench([currentPane], undefined, { rootSelectionInFlight: true, browserPreview: false });
    expect(markup).toContain("orders.parquet");
    expect(markup).not.toContain('aria-labelledby="inspection-tab-opening-test"');
    expect(markup).not.toContain("Cancel Open");
    expect(editorOf(markup)).toContain('id="inspection-panel-session-existing-with-progress"');
    // The landing page is drawn: its figures and its Structure overview.
    expect(editorOf(markup)).toContain('class="account-page__claims"');
    expect(editorOf(markup)).toContain('data-custom-kind="parquet.quick-look"');
    expect(markup).not.toContain('role="dialog"');
  });

  test("keeps an existing Editor mounted while another local item is opening", () => {
    // A source Open is an Opening Tab, not a Workspace-wide flag. This modelled
    // it with the flag that used to mean "a source Open is running" and now
    // means "a Root is being picked" — two domains, and only the second one has
    // any business greying out the Open Folder button.
    const current = session("session-existing-while-opening", page());
    const currentPane = paneOf(current);
    currentPane.tabs.push(openingTab());
    const markup = renderWorkbench([currentPane]);

    expect(markup).not.toContain("Opening folder…");
    expect(editorOf(markup)).toContain('data-custom-kind="parquet.quick-look"');
    for (const control of [
      openingTag(markup, "id", "workspace-open-folder-button"),
      openingTag(markup, "aria-label", `Close ${mockOverview.sourceName}`),
      openingTag(markup, "aria-label", "Open Latest"),
    ]) {
      expect(control).not.toContain("disabled");
    }
  });

  test("keeps both split Editors mounted while another source is opening", () => {
    const left = session("session-left-while-opening", page());
    const right = session("session-right-while-opening", page("schema"));
    const markup = renderWorkbench(
      [paneOf(left, "pane-1"), paneOf(right, "pane-2")],
      twoColumns("pane-1", "pane-2", "split-opening"),
      { activePaneId: "pane-2", rootSelectionInFlight: true },
    );

    // No status region that SAYS anything. A bare `role="status"` count stopped
    // meaning "a loader is showing" once every table began carrying an empty,
    // always-mounted region for its sort announcement — a live region has to be
    // in the DOM before its first text, or the first sort is never announced.
    expect(markup).not.toMatch(/role="status"[^>]*>[^<]/);
    expect(markup).not.toContain("Opening folder…");
    expect(elements(markup, (tag) => /\sid="inspection-panel-/.test(tag))).toHaveLength(2);
  });

  // ADR-0075: the identity bar and boundary never vanish during hydration, and
  // an in-flight section renders as a pending-coverage card. The whole-page
  // loader these cases used to assert predates the Account Grid — it was the
  // right answer while a waiting arena could only render an empty table, and
  // it became the thing hiding the page's settled evidence the moment cards
  // began declaring coverage of their own.
  test("keeps the page and declares the waiting account pending during a page read", () => {
    const rowGroup = recordedPage(parquetDocument, PARQUET_PAGES.rowGroup0, "row-group:0");
    const pageOne = recordedPage(parquetDocument, PARQUET_PAGES.page001, "page:0:0:1");
    const question = "Projecting this page from the Session&#x27;s retained evidence…";
    const cases = [
      // A page the document lists, projected on arrival.
      {
        current: withLoadingPage(session("session-loading-row-groups", page("row-groups")), "row-groups", null),
        subject: "Row Groups",
      },
      // A page a link opened, known only by its descriptor while it is read.
      {
        current: withLoadingPage(session("session-loading-row-group", page("row-group:0")), "row-group:0", {
          title: rowGroup.title, breadcrumbs: rowGroup.breadcrumbs, load: PARQUET_PAGES.rowGroup0,
        }),
        subject: "Row Group #0",
      },
      {
        current: withLoadingPage(session("session-loading-page", page("page:0:0:1")), "page:0:0:1", {
          title: pageOne.title, breadcrumbs: pageOne.breadcrumbs, load: PARQUET_PAGES.page001,
        }),
        subject: "Page #1",
      },
    ];

    for (const { current, subject } of cases) {
      current.ui.busy = "page";
      // The Worker's directory states each Function's class, which is what
      // the waiting page says about its read.
      const editor = editorOf(renderOne(current, { formats: completeNativeCapabilities() }));

      expect(editor).toContain(subject);
      expect(editor).toContain(">reading…<");
      expect(editor).toContain(question);
      // A read still in flight has settled nothing, so no card may title itself
      // with the outcome its own chip is still waiting for.
      expect(editor).not.toContain("unavailable</span>");
      // A pending card states no rows at all.
      expect(editor).not.toContain('role="table"');
    }
  });

  test("keeps the ready Editor visible during an Outline-only listing", () => {
    const current = session("session-outline-loading", page());
    current.ui.busy = "outline";
    expect(editorOf(renderOne(current))).toContain('data-custom-kind="parquet.quick-look"');
  });

  test("renders the Shell rails around an active Session", () => {
    const current = session("session-shell", page());
    const markup = renderOne(current, { runningSessionId: current.tab.sessionId, browserPreview: true });

    expect(markup).toContain('aria-pressed="true"');
    expect(markup).toContain('role="separator"');
    expect(markup).toContain('aria-label="Resize Primary Side Bar"');
    expect(markup).toContain('aria-label="Resize Secondary Side Bar"');
    expect(markup).toContain('aria-label="Resize Bottom Panel"');
    expect(markup).toContain("Running query…");
    // The open file is its Tab's, breadcrumb's and Properties Tool's to name;
    // the status bar no longer restates it (ADR-0175).
    expect(markup).not.toContain(">guarded<");
    expect(labelled(markup, "Status Bar")).not.toContain(mockOverview.sourceName);
    expect(markup).toContain("Browser mock");
    // With a route to name, the trigger's tooltip still carries the keybinding.
    expect(openingTag(markup, "aria-keyshortcuts", "Meta+P"))
      .toContain(`title="Search ${mockOverview.sourceName} (⌘P) — Overview"`);
    // The landing page is the file's own: a subject bar naming the file, its
    // figures, and the Structure overview its custom block draws. The file's
    // facts are the Properties Tool's (ADR-0156, ADR-0158) — and the demo
    // file's footer leaves no caveat to state with them (ADR-0175) — and its
    // rows are the subject bar's Preview data, so no other account and no
    // boundary is drawn here.
    const editor = editorOf(markup);
    const blocks = mockOverview.document.pages[0]!.blocks;
    expect(blocks.filter((block) => block.tool === "properties").map((block) => block.type))
      .toEqual(["keyValues", "keyValues", "keyValues", "keyValues", "keyValues"]);
    expect(editor).toContain(`<h1 title="${mockOverview.sourceName}">${mockOverview.sourceName}</h1>`);
    expect(editor).toContain('<span class="eyebrow">Parquet file</span>');
    expect(editor).not.toContain('<footer class="account-boundary"');
    expect(editor.match(/<article [^>]*aria-label="/g)).toEqual(['<article class="account-card is-data is-body-none is-wide" aria-label="']);
    expect(editor).toContain('class="account-page__claims"');
    expect(editor.match(/class="kpi overview-metric/g)).toHaveLength(4);
    expect(editor).toContain('aria-label="Structure overview"');
    expect(editor).not.toContain('aria-label="Logical rows of the file"');
    expect(editor).not.toContain('aria-label="Open account"');
  });

  test("renders bounded Workspace discovery separately from open Tabs", () => {
    const markup = renderWorkbench([emptyPane()], undefined, { workspaceRoot: eventsRoot() });
    const explorer = labelled(markup, "Workspace Explorer");

    // The path is the Root toggle's title, so a 28px header keeps one line.
    expect(explorer).toContain('title="/Users/test/Data"');
    expect(markup).toContain(
      "Open another folder in a new Window, or focus it if already open",
    );
    expect(markup).toContain('aria-label="Open from Connection"');
    expect(markup).toContain('id="workspace-open-connection-button"');
    expect(explorer).toContain("events.parquet");
    expect(markup).not.toContain("opaque-entry");
    expect(markup).not.toContain('data-workspace-tab=');
  });

  test("renders the Explorer without a Root as an upstream welcome pane", () => {
    const markup = renderOne(session("session-welcome-pane", page()));
    const explorer = labelled(markup, "Workspace Explorer");

    // A pane, not a notice: titled with `EmptyView.NAME` on a Root header's own
    // collapsible toggle.
    expect(elements(explorer, (tag) => tag.startsWith("<button") && tag.includes('aria-expanded="true"'))
      .some((toggle) => textOf(toggle) === "No Folder Opened")).toBe(true);
    // The welcome column, in upstream's order: the lead, then its actions,
    // which say what they open without a sentence explaining them (ADR-0175).
    const welcome = explorer.slice(explorer.indexOf("<p>You have not yet opened a folder.</p>"));
    expect(welcome.match(/<p>/g)).toHaveLength(1);
    expect(elements(welcome, (tag) => tag.startsWith("<button")).map(textOf))
      .toEqual(["Open Folder", "Open from Connection"]);
    expect(welcome.indexOf("You have not yet opened a folder."))
      .toBeLessThan(welcome.indexOf("Open Folder"));
    // The heading keeps its own open-folder control and its focus target.
    expect(markup).toContain('id="workspace-open-folder-button"');
  });

  test("keeps File Tab titles stable while routes change inside them", () => {
    const first = session("session-a", page("row-groups"));
    const second = session("session-b", { root: "query" }, null, 2);
    const markup = renderWorkbench([{
      id: "pane-1",
      tabs: [first.tab, second.tab],
      activeTabId: second.tab.tabId,
      activeSession: second,
      activeGeneration: null,
    }]);

    expect(markup.match(/data-workspace-tab=/g)).toHaveLength(2);
    expect(markup.match(/role="tablist"/g)).toHaveLength(3);
    // The Editor's panel and the Panel's Preview: Properties reads in the
    // Secondary Side Bar, as a stacked section rather than a tab.
    expect(markup.match(/role="tabpanel"/g)).toHaveLength(2);
    expect(markup).toContain('aria-label="File and Run tabs in workspace column 1"');
    expect(markup).toContain('aria-label="More Editor actions"');
    expect(markup).toContain('aria-haspopup="menu"');
    expect(markup.match(/aria-keyshortcuts="[^"]*Alt\+Shift\+ArrowLeft[^"]*"/g)).toHaveLength(2);
    expect(markup).toContain("File size");
    expect(markup).toContain("#2");
    expect(markup).toContain(">File</button>");
    expect(markup).toContain(">Query</button>");
    // Scoped to the Outline, which is where a Run destination would appear. The
    // Evidence Tool names the same words in its boundary scope — it restates
    // the Latest Run as a fact, which is exactly what it is allowed to do.
    const outline = outlineOf(markup);
    expect(outline).not.toContain("Latest Run");
    expect(outline).toContain('role="tree"');
    expect(markup).not.toContain(">Summary</button>");
    expect(markup).toContain('aria-haspopup="dialog"');
    expect(markup).toContain('aria-label="Structural path"');
  });

  test("renders one Run Tab whose Plan stays in the Editor and quick look follows it in the Tool Dock", async () => {
    const markup = await renderMountedOne(session("run-tab-a", { root: "run", view: "plan", phase: "physical.executed" }, mockQueryRun));

    expect(markup.match(/data-workspace-tab=/g)).toHaveLength(1);
    expect(markup).toContain(">Run 1 · ");
    expect(markup).toMatch(/aria-label="Run 1 · [^"]* tab outline"/);
    // The trail names the Run, its view and the phase in the engine's name.
    const crumbs = breadcrumbsOf(markup);
    expect(crumbs).toContain(">Plan</span>");
    expect(crumbs).toContain(">Physical executed</span>");
    // Plan/Profile choose the Editor; Results independently shows the Panel.
    const editor = editorOf(markup);
    expect(editor).toContain('role="group" aria-label="Run evidence"');
    expect(openingTag(editor, "data-run-view", "plan")).toContain('aria-pressed="true"');
    expect(toolOf(markup, "runResults")).toContain('aria-label="Run result rows"');
    expect(markup).not.toContain("Latest successful Run");
    expect(markup).not.toContain(">File</button>");
    expect(markup).not.toContain(">Query</button>");
    // The selected operator's quick look is drawn once in the right Tool;
    // the Map keeps the whole Editor, and the Outline lists only addresses.
    expect(editor).toContain('class="plan-structured-view"');
    expect(editor).not.toContain('class="plan-node-inspector"');
    expect(toolOf(markup, "planOperator")).toContain('class="plan-node-inspector"');
    expect(elementWith(markup, "data-workbench-tool-region", "secondarySidebar")).toContain('data-workbench-tool-view="planOperator"');
    expect(toolOf(markup, "activeTabOutline")).not.toContain("plan-node-inspector");
    expect(markup.match(/class="plan-node-inspector"/g)).toHaveLength(1);
  });

  test("renders two independent columns with their own tablists and one layout separator", () => {
    const leftSession = withPage(session("session-left", page("schema")), "schema", PARQUET_PAGES.schema);
    const rightSession = session("session-right", { root: "run", view: "results", part: "rows" }, mockQueryRun);
    const markup = renderWorkbench(
      [paneOf(leftSession, "pane-1"), paneOf(rightSession, "pane-2")],
      twoColumns(),
      { activePaneId: "pane-2" },
    );

    expect(elements(markup, tag => tag.includes('role="tablist"') && tag.includes('aria-label="File and Run tabs in workspace column '))).toHaveLength(2);
    expect(markup.match(/data-workspace-tab=/g)).toHaveLength(2);
    // Each column owns its Editor panel; the shared Panel offers the active
    // Run's Results, and the Run keeps its Plan in its own Editor.
    expect(elements(markup, tag => /\sid="inspection-panel-/.test(tag))).toHaveLength(2);
    expect(toolOf(markup, "runResults")).toContain('id="run-tool-runResults"');
    expect(labelled(markup, "Run evidence")).toContain('data-run-view="plan"');
    expect(markup.match(/role="region" aria-label="Workspace column \d"/g)).toHaveLength(2);
    expect(elementsWith(markup, "aria-label", "Resize panes")).toHaveLength(1);
    // One shared Outline, not one per column.
    expect(elements(markup, (tag) => tag.startsWith("<nav") && / tab outline"/.test(tag))).toHaveLength(1);
    expect(markup).toContain('id="shared-active-tab-outline"');
    expect(markup).toContain('aria-controls="workbench-tool-view-activeTabOutline"');
    expect(markup).toContain('aria-label="Workspace column 1"');
    expect(markup).toContain('aria-label="Workspace column 2"');
    expect(markup).toContain('aria-label="Run evidence"');
    // The left column's Schema page is account cards, its Columns
    // tree-table one of them.
    expect(labelled(markup, "Columns")).toStartWith("<article");
    expect(markup).toContain('role="treegrid" aria-label="Columns"');
    expect(markup).not.toContain(">Compare<");
  });

  test("assigns one scroll owner for flowed and filled inspection routes", () => {
    const overviewMarkup = renderOne(session("session-overview", page()));
    const resultsMarkup = renderOne(session("session-results", { root: "run", view: "results", part: "rows" }, mockQueryRun));
    const waitingMarkup = renderOne(session("session-waiting", { root: "run", view: "results", part: "rows" }));
    const rowGroupMarkup = renderOne(withPage(session("session-row-group", page("row-group:0")),
      "row-group:0", PARQUET_PAGES.rowGroup0));
    const plansMarkup = renderOne(session("session-plans", { root: "run", view: "plan", phase: "physical.executed" }, mockQueryRun));

    expect(overviewMarkup).toContain('class="session-page-scroll is-flow"');
    // Every Account Grid page flows: its cards own their heights, so the route
    // reserves no track for any one of them to stretch into. Only the two
    // surfaces ADR-0075 exempts still fill.
    expect(rowGroupMarkup).toContain('class="session-page-scroll is-flow"');
    // A Run page with evidence reads every view in the whole Pane; one with no
    // evidence to read flows, so its own actions stay reachable.
    expect(resultsMarkup).toContain('class="session-page-scroll is-fill"');
    expect(plansMarkup).toContain('class="session-page-scroll is-fill"');
    expect(waitingMarkup).toContain('class="session-page-scroll is-flow"');
  });

  test("reads a Run's bounded rows in its Results Tool while its Plan stays in the Editor", async () => {
    const fullSql = [
      "SELECT vendor_id, pickup_at, passenger_count, trip_distance, fare_amount, payment_type",
      "FROM data",
      "WHERE pickup_at >= timestamp '2025-01-01'",
      "ORDER BY pickup_at DESC",
    ].join("\n");
    const markup = await renderMountedOne(session("session-results", { root: "run", view: "results", part: "rows" }, { ...mockQueryRun, sql: fullSql }));
    const editor = editorOf(markup);
    const results = toolOf(markup, "runResults");
    // One bounded grid fills the bottom Results Tool.
    expect(results).toContain('class="virtual-table is-fill"');
    expect(results).toContain('aria-label="Run result rows"');
    expect(markup.replace(results, "")).not.toContain('aria-label="Run result rows"');
    expect(editor).toContain('aria-label="Plan evidence"');
    // The page names the Run and keeps its exact handle in the title's hover.
    expect(editor).toContain(`<h2 class="run-page__title" title="${mockQueryRun.runId}">Run 1</h2>`);
    // The frozen SQL folds to its first line; its whole text is the hover.
    expect(labelled(editor, "Statement")).toContain(`title="${fullSql}"`);
    // Its coverage line states what the view holds of the whole result.
    expect(results).toContain(`${mockQueryRun.totalRows.toLocaleString("en")} rows · ${mockQueryRun.columns.length} columns`);
    expect(openingTag(editor, "data-run-view", "results")).toContain('aria-pressed="true"');
    expect(elementWith(markup, "data-workbench-tool-region", "bottomPanel")).toContain('data-workbench-tool-view="runResults"');
    expect(markup).not.toContain('data-workbench-dock-tab-view="preview"');
  });

  test("offers a Run's three view controls and its addresses in the Outline, whatever plugin produced it", () => {
    // Every plugin's Run uses the same page; the views follow from its evidence.
    const providerId = BUNDLED_PLUGINS[0]!.declaration.providerId;
    const current = session("run-views", { root: "run", view: "results", part: "rows" }, { ...mockQueryRun, providerId });
    if (current.tab.kind !== "run") throw new Error("Expected Run Tab");
    current.tab = { ...current.tab, producer: { workerGroupId: providerId,
      entryReference: "entry-views", epochReference: "entry-views:1" } };
    const markup = renderOne(current);
    const tabs = labelled(editorOf(markup), "Run evidence");
    // Each control states the count it reads.
    expect(elements(tabs, (tag) => tag.includes('data-run-view=')).map((tag) => tag.match(/aria-label="([^"]+)"/)?.[1]))
      .toEqual([
        `Results, ${mockQueryRun.totalRows.toLocaleString("en")} rows`,
        `Plan, ${mockQueryRun.evidence.plan.artifacts.length} plan phases`,
        expect.stringMatching(/^Profile, [\d,]+ metric observations$/),
      ]);
    // The Outline lists the Run, its views (expanded on the current one) and
    // its current address; nothing under it is an operator. Every view and
    // address is a row that shows its view.
    const outline = outlineOf(markup);
    expect(outline).toContain(">Results</button>");
    expect(outline).toContain(">Rows</button>");
    expect(outline).toContain(">Batches</button>");
    expect(outline).toContain(">Plan</button>");
    expect(outline).toContain(">Profile</button>");
    expect(openingTag(outline, "aria-current", "location")).toContain('aria-level="3"');
  });

  test("renders a Run Tab's Plan, operator Tool and Properties from its own snapshot without a Session QueryRun", async () => {
    const providerId = BUNDLED_PLUGINS[0]!.declaration.providerId;
    const current = session("run-private", { root: "run", view: "plan", phase: "physical.executed" }, { ...mockQueryRun, providerId });
    if (current.tab.kind !== "run") throw new Error("Expected Run Tab");
    current.tab = { ...current.tab, producer: { workerGroupId: providerId,
      entryReference: "entry-private", epochReference: "entry-private:1" } };
    const markup = await renderMountedOne(current);
    expect(editorOf(markup)).toContain('aria-label="Plan evidence"');
    expect(toolOf(markup, "planOperator")).toContain('class="plan-node-inspector"');
    expect(toolOf(markup, "activeTabOutline")).not.toContain('class="plan-node-inspector"');
    expect(toolOf(markup, "properties")).toContain("Results bounds");
  });

  test("keeps Run navigation out of a File Tab, whose Properties Tool states the file on every route", () => {
    const markup = renderOne(session("session-with-prior-run", { root: "query" }, mockQueryRun));
    const outline = outlineOf(markup);
    const file = toolOf(markup, "properties");

    expect(outline).not.toContain("Latest Run");
    expect(outline).not.toContain(">Run</span>");
    expect(outline).not.toContain("Summary");
    expect(outline).not.toContain("Plans");
    expect(toolOf(markup, "preview")).toContain("No preview open");
    // Properties reads beside the page, under the Outline; the Panel keeps Preview.
    expect(elementWith(markup, "data-workbench-tool-region", "secondarySidebar"))
      .toContain('data-workbench-tool-view="properties"');
    expect(markup).not.toContain('data-workbench-dock-tab-view="properties"');
    expect(markup).toContain('data-workbench-dock-tab-view="preview"');
    expect(markup).not.toContain('data-workbench-dock-tab-view="runResult"');

    // The Properties Tool states the landing page's `file` blocks on the Query
    // route too (ADR-0156), as one balanced list (ADR-0158): one subject line
    // about the file, then one group per facts block, each a listing in its
    // level's colour, and the caveats as notes under the list.
    const groups = ["Source", "Format", "Storage", "Encoding and indexes", "Open account"];
    expect(file.match(/<section [^>]*aria-label="([^"]+)"/g)?.map((section) => section.replace(/^.*aria-label="|"$/g, "")))
      .toEqual(groups);
    expect(elementWith(file, "aria-label", "Source")).toContain('class="properties-tool__group is-data"');
    expect(elementWith(file, "aria-label", "Format")).toContain('class="properties-tool__group is-file"');
    expect(elementWith(file, "aria-label", "Storage")).toContain('class="properties-tool__group is-data"');
    expect(elementWith(file, "aria-label", "Encoding and indexes")).toContain('class="properties-tool__group is-level-2"');
    // Before the Tool measures its width the list is one column, so no group
    // breaks and every group's facts follow its head in reading order.
    expect(file).toContain("--properties-columns:1");
    expect(file).not.toContain("is-continued");
    // Every group rests on the decoder's own account, the default reading,
    // which is said nowhere: not on the subject line and not on a head
    // (ADR-0175).
    expect(file).not.toContain("account-chip--provenance");
    // The demo file's footer leaves nothing unsettled, so no caveat is stated.
    expect(file).not.toContain('aria-label="Caveats"');
    // A share of a declared whole is a gauge in the group's colour before its
    // reading, with the share in words for assistive technology.
    const [compressed] = elements(labelled(file, "Storage"), (tag) => tag.includes(' title="Compressed: '));
    expect(compressed).toContain('class="properties-tool__gauge"');
    expect(compressed).toMatch(/class="visually-hidden">[0-9.]+% of the declared total</);
    // Its values keep the page's grammar: a codec is a tag after its
    // Compression Codec mark, its label whole.
    expect(labelled(file, "Encoding and indexes")).toContain('data-color-owner="storage.compression-codec"');
    expect(labelled(file, "Encoding and indexes")).toContain(">ZSTD<");
    // It is the file's, not the Session's or a Run's.
    expect(file).not.toContain(mockQueryRun.runId);
    expect(file).not.toContain("Latest successful Run");
    // A Panel is not a page: no account card frames it, and the file's
    // magnitudes stay on the page that owns them.
    expect(file.slice(1)).not.toContain("<article");
    expect(file).not.toContain("overview-metric");
  });

  test("names the file on the Properties Tool's identity line, and leaves its path and Revision to its facts", () => {
    const file = toolOf(renderOne(session("session-without-run", { root: "query" })), "properties");
    const identity = elementWith(file, "class", "properties-tool__identity is-file");
    expect(identity).toContain('<span class="eyebrow">Parquet file</span>');
    expect(identity).toContain(`<h2 class="properties-tool__name" title="${mockOverview.sourceName}">${mockOverview.sourceName}</h2>`);
    // The Query root states no properties of its own, so the file's stand in,
    // under the file's own name rather than a sentence saying so (ADR-0175).
    expect(identity).not.toContain("properties of its own");
    // The path and the Revision are the file's Source facts, stated once
    // there; the Outline's Revision leaf is the way to the Revision page.
    expect(identity).not.toContain(mockOverview.sourcePath);
    expect(identity).not.toContain(mockOverview.sourceRevision);
    expect(identity).not.toContain('aria-label="Open Revision"');
    const source = labelled(file, "Source");
    expect(source).toContain(`title="${mockOverview.sourcePath}"`);
    expect(source).toContain('class="path-text"');
    expect(source).toContain(mockOverview.sourceRevision);
    expect(source).not.toContain(">Name<");
    // A ready Session is the rest state and says nothing.
    expect(identity).not.toContain(">Ready<");
  });

  test("labels Query as single-file and maps data to the active file Revision", () => {
    const markup = renderOne(session("session-single-file-query", { root: "query" }));
    const tables = (mockOverview.queryTables ?? []).map((table) => table.name);
    expect(tables).toEqual(["row_groups", "column_chunks", "pages"]);
    const description = `Table data represents the current file ${mockOverview.sourceName}. `
      + `Tables ${tables.join(", ")} hold the metadata this Session retained; reading them reads nothing from the file`;
    const query = elements(markup, (tag) => tag.startsWith("<section") && tag.includes("query-editor-panel"))[0]!;
    const binding = elementWith(query, "class", "query-editor-binding__summary");

    // A plain heading over the query box: the editor is the whole page, so
    // there is nothing to fold it into and no disclosure beside its title.
    const header = elementWith(query, "class", "panel__header");
    expect(header).toContain("<h2>Query</h2>");
    expect(header).not.toContain("data-panel-disclosure");
    expect(binding).toContain("<code>data</code>");
    expect(binding).toContain(mockOverview.sourceName);
    // The binding states what `data` is; it does not explain it (ADR-0175).
    expect(binding).not.toContain("Current file Revision");
    expect(header).not.toContain("fully drained");
    // The compact header's help keeps the complete binding and retained
    // metadata names available even when its explanatory row gives way.
    const help = labelled(header, "Query table bindings");
    expect(help).toContain(`aria-description="${description}"`);
    expect(help).toContain(`title="${description}"`);
  });

  test("lists the document's own pages in the Outline and marks the current one", () => {
    const outline = outlineOf(renderOne(withPage(session("session-schema", page("schema")), "schema", PARQUET_PAGES.schema)));

    // The document's outline, not a format's: its File node opens on the
    // current page, whose row is the location.
    expect(outline).toContain('aria-label="Collapse File"');
    expect(outline).toMatch(/aria-current="location"[^>]*>[\s\S]*?>Schema · 13<\/button>/);
    expect(outline).toContain(">Row Groups · 12</button>");
    expect(outline).toContain(">Revision</button>");
    expect(outline).toContain(">Query</button>");
    // Children a node has not listed yet are not invented.
    expect(outline).not.toContain("Row Group #0");
  });

  test("shows an outline node's children only as far as the reader listed them", () => {
    const listing = recordedListing(parquetDocument, PARQUET_PAGES.rowGroupsOutline);
    const current = withPage(session("session-row-group-outline", page("row-group:0")), "row-group:0",
      PARQUET_PAGES.rowGroup0);
    current.document = {
      ...current.document,
      outline: { "row-groups": {
        status: "loaded", requestId: null, nodes: listing.nodes, more: listing.more ?? null,
        truncated: false, error: null,
      } },
    };
    const outline = outlineOf(renderOne(current));

    // The listed page opens its ancestry, and is the location.
    expect(outline).toContain('aria-label="Collapse File"');
    expect(outline).toContain('aria-label="Collapse Row Groups · 12"');
    expect(outline).toMatch(/aria-current="location"[^>]*>[\s\S]*?>Row Group #0/);
    expect(outline).toContain(">Row Group #11");
    // The Schema node was not listed, so it shows no children.
    expect(outline).toContain('aria-label="Expand Schema · 13"');
  });

  test("derives breadcrumbs from the page's own trail", () => {
    const breadcrumbs = breadcrumbsOf(renderOne(withPage(session("session-rg", page("row-group:0")), "row-group:0",
      PARQUET_PAGES.rowGroup0)));

    expect(breadcrumbs).toContain(mockOverview.sourceName);
    expect(breadcrumbs).toContain("Row Groups");
    expect(breadcrumbs).toContain("Row Group #0");
    expect(breadcrumbs).toContain("is-tone-file");
    // Each crumb draws the icon its page names, in that level's tone.
    expect(breadcrumbs).toContain("is-tone-level-1");
    expect(breadcrumbs).toContain("workbench-icon--rowGroup");
    expect(breadcrumbs).not.toContain("is-tone-page");
    expect(breadcrumbs).toMatch(/aria-current="page"[\s\S]*?Row Group #0/);
    // A crumb too long for its share of the strip still names itself.
    expect(breadcrumbs).toContain('title="Row Group #0"');
  });

  test("keeps trail entries that name no page this Session knows as text", () => {
    const pageOne = withPage(session("session-page-trail", page("page:0:0:1")), "page:0:0:1", PARQUET_PAGES.page001);
    const buttons = (current: InspectionSessionBinding) => elements(
      breadcrumbsOf(renderOne(current)),
      (tag) => tag.startsWith("<button"),
    );
    // Opened straight from a link: only the listed Row Groups page and the
    // file are known, so the Row Group and Column Chunk are plain text.
    const direct = buttons(pageOne);
    expect(direct.some((button) => button.includes(">Row Groups<"))).toBe(true);
    expect(direct.some((button) => button.includes(">Row Group #0<"))).toBe(false);
    expect(direct.some((button) => button.includes(">vendor_id<"))).toBe(false);
    // Walked there, the Session recorded each page's descriptor, and the
    // same trail leads back through them.
    withPage(pageOne, "row-group:0", PARQUET_PAGES.rowGroup0);
    withPage(pageOne, "column-chunk:0:0", PARQUET_PAGES.columnChunk00);
    const walked = buttons(pageOne);
    expect(walked.some((button) => button.includes(">Row Group #0<"))).toBe(true);
    expect(walked.some((button) => button.includes(">vendor_id<"))).toBe(true);
  });

  test("returns through a projected column's trail when its opening descriptor used a placeholder title", () => {
    const current = withPage(session("session-projected-trail", page("page:0:0:1")),
      "page:0:0:1", PARQUET_PAGES.page001);
    withPage(current, "column-chunk:0:0", PARQUET_PAGES.columnChunk00);
    const descriptor = current.document.descriptors["column-chunk:0:0"]!;
    current.document = {
      ...current.document,
      descriptors: {
        ...current.document.descriptors,
        [descriptor.id]: {
          ...descriptor,
          title: "Column Chunk #0",
          breadcrumbs: [...descriptor.breadcrumbs.slice(0, -1), { label: "Column Chunk #0", icon: "columnChunk" }],
        },
      },
    };
    const breadcrumbs = breadcrumbsOf(renderOne(current));
    expect(elements(breadcrumbs, (tag) => tag.startsWith("<button"))
      .some((button) => button.includes(">vendor_id<"))).toBe(true);
  });

  test("leaves Workbench-owned Revision and Run breadcrumbs interactive", () => {
    const formats = createReducedFormatFrontendsForTest({ declared: REDUCED_OPEN_ONLY });
    for (const current of [
      session("reduced-revision-breadcrumb", { root: "revision" }),
      session("reduced-run-breadcrumb", { root: "run", view: "results", part: "rows" }, mockQueryRun),
    ]) {
      const breadcrumbs = breadcrumbsOf(renderOne(current, { formats }));

      expect(breadcrumbs).toContain('<button type="button"');
      expect(breadcrumbs).toContain('aria-current="page"');
    }
  });

  test("presents a projected table block as one bounded, sortable table in its account", () => {
    const markup = renderOne(withPage(session("session-column-chunks", page("row-group:0")), "row-group:0",
      PARQUET_PAGES.rowGroup0));

    // The collection is its page's widest account and takes the row.
    expect(openingTag(markup, "aria-label", "Column Chunks")).toMatch(/^<article [^>]*\bis-wide\b/);
    expect(markup).toContain('role="table" aria-label="Column Chunks"');
    // All fifteen are on screen: a complete account draws no coverage chip.
    expect(labelled(markup, "Column Chunks")).not.toContain("account-chip--coverage");
    // Each reading is its own one-line cell under its own head (ADR-0175),
    // and every head sorts the window by its column.
    for (const head of ["Column", "#", "Compressed", "Uncompressed", "Ratio", "Codec", "Minimum", "Maximum", "Data offset"]) {
      expect(markup).toContain(`aria-label="Sort current window by ${head}"`);
    }
    expect(markup).not.toContain("document-compound");
    // The Column Chunk's name leads and stays in view while the table scrolls sideways.
    expect(labelled(markup, "Column Chunks")).toContain("virtual-table has-frozen-columns");
    // Each Column Chunk is a link to its own deferred page.
    expect(markup).toContain('aria-label="Open vendor_id"');
  });

  test("gives every standard panel header the shared disclosure contract", () => {
    // The Plan Phase Pair is where a standard Panel header still lives: every
    // evidence page is an Account Grid, whose cards declare coverage instead,
    // and a Run page's views sit under its evidence Tabs (ADR-0182).
    const markup = renderToStaticMarkup(<I18nProvider><PlanComparePane runId={mockQueryRun.runId}
      evidence={mockQueryRun.evidence} height="fill" onClose={() => {}} /></I18nProvider>);
    const headerCount = markup.match(/class="panel__header(?: |")/g)?.length ?? 0;
    const disclosureCount = markup.match(/data-panel-disclosure="true"/g)?.length ?? 0;

    expect(headerCount).toBeGreaterThan(0);
    expect(disclosureCount).toBe(headerCount);
    expect(markup.match(/aria-expanded="true"/g)?.length ?? 0).toBeGreaterThanOrEqual(headerCount);
    for (const bodyId of [...markup.matchAll(/data-panel-disclosure="true"[^>]*aria-controls="([^"]+)"/g)].map((match) => match[1])) {
      expect(markup).toContain(`id="${bodyId}"`);
    }
  });

  test("hands a page's rows to the Preview Tool, which reads them as it shows on a local source, on request on a remote one", () => {
    const routes: Array<[string, DocumentOperationRef | null]> = [
      ["overview", null],
      ["row-group:0", PARQUET_PAGES.rowGroup0],
      ["column-chunk:0:0", PARQUET_PAGES.columnChunk00],
      ["page:0:0:1", PARQUET_PAGES.page001],
    ];
    for (const [pageId, load] of routes) for (const remote of [false, true]) {
      const current = session(`session-rows-${pageId}`, page(pageId));
      if (remote) withRemoteSource(current);
      if (load !== null) withPage(current, pageId, load);
      const markup = renderOne(current);
      const editor = editorOf(markup);
      const previewTool = toolOf(markup, "preview");
      // The subject bar offers Preview; its rows and empty state belong only
      // to the Tool, with no duplicate pointer section on any page.
      expect(editor).not.toContain("read into the Preview Tool on request");
      expect(editor).not.toContain('role="grid"');
      // The read says what it reads; nothing explains it (ADR-0175).
      expect(previewTool).not.toContain("Preview this page");
      if (remote) {
        expect(readButtons(previewTool)).toHaveLength(1);
        expect(readButtons(previewTool)[0]).not.toContain("disabled");
        expect(previewTool).not.toContain("Reading a bounded rows window");
      } else {
        // A local source's rows are read as the Tool shows them (ADR-0179).
        expect(readButtons(previewTool)).toHaveLength(0);
        expect(previewTool).toContain("Reading a bounded rows window");
      }
      expect(previewTool).not.toContain('role="grid"');
    }

    const reading = withRemoteSource(session("session-rows-reading", page()));
    reading.ui.busy = "preview";
    const busyRead = readButtons(toolOf(renderOne(reading), "preview"));
    expect(busyRead[0]).toContain('disabled=""');
  });

  test("replaces a route whose Open cannot be requested while explaining why", () => {
    const markup = renderOne(session("no-open", page("schema")), {
      formats: createReducedFormatFrontendsForTest({ declared: [] }),
    });

    expect(markup).toContain('data-format-function-id="parquet.open"');
    expect(markup).toContain("No installed Worker declares this format function.");
    expect(markup).toContain('data-callability="notDeclared"');
    // No page is drawn in its place: no account of it at all.
    expect(editorOf(markup)).not.toContain("<article");
  });

  test("keeps a page whose read the producer cannot serve, explaining it instead of offering it", () => {
    const formats = createReducedFormatFrontendsForTest({ declared: REDUCED_OPEN_ONLY });
    // A listed page the Open-only Worker cannot project.
    const schema = renderOne(session("reduced-schema", page("schema")), { formats });
    expect(schema).not.toContain("data-callability=");
    expect(editorOf(schema)).toContain("<article");
    expect(schema).toContain("not served now");
    expect(schema).toContain("The plugin that opened this Session cannot serve this read now.");
    expect(buttonsNamed(schema, "Read")).toHaveLength(0);

    // The landing page still reads nothing, and offers no Preview read.
    const overview = renderOne(session("reduced-overview", page()), { formats });
    const editor = editorOf(overview);
    expect(editor).toContain('data-custom-kind="parquet.quick-look"');
    // Its subject bar's Preview data is explained rather than offered.
    const previewData = buttonsNamed(editor, "Preview data")[0] ?? "";
    expect(previewData).toContain('disabled=""');
    expect(previewData).toContain("The plugin that opened this Session cannot serve this read now.");
    const previewTool = toolOf(overview, "preview");
    expect(previewTool).toContain("The plugin that opened this Session cannot serve this read now.");
    expect(readButtons(previewTool)).toHaveLength(0);

    // An already projected page keeps its evidence; its detail read, which
    // the producer cannot serve now, is explained rather than offered.
    const pageMarkup = renderOne(withPage(session("reduced-page", page("page:0:0:1")), "page:0:0:1",
      PARQUET_PAGES.page001), { formats });
    expect(pageMarkup).toContain("Page identity");
    const pageEditor = editorOf(pageMarkup);
    expect(pageEditor).toContain("Detail from the source");
    expect(pageEditor).toContain("The plugin that opened this Session cannot serve this read now.");
    expect(buttonsNamed(pageEditor, "Read detail")).toHaveLength(0);
  });

  test("offers the Workbench's Query and Properties from a page's subject bar", () => {
    const reads = (markup: string) => {
      const editor = editorOf(markup);
      const group = elementWith(editor, "class", "document-page-actions control-row");
      return [...group.matchAll(/class="document-page-action__label">([^<]+)</g)].map((match) => match[1]);
    };
    // The route hands the page its Query, as the navigation offers it, and
    // Properties, which asks the Dock to show the Properties Tool (ADR-0156,
    // ADR-0158).
    expect(reads(renderOne(session("session-reads", page())))).toEqual(["Preview data", "Query", "Properties"]);
    // A producer that cannot serve Query leaves only the Properties Tool's way in.
    const formats = createReducedFormatFrontendsForTest({ declared: REDUCED_OPEN_ONLY });
    expect(reads(renderOne(session("session-reads-reduced", page()), { formats }))).toEqual(["Preview data", "Properties"]);
  });

  test("keeps a custom block's own renderer on the landing page", () => {
    const markup = renderOne(session("session-quick-look", page()));
    const editor = editorOf(markup);
    // The Quick Look block is drawn by the producer's renderer, inside the
    // one Document page; the file's facts beside it are the Properties Tool's.
    expect(editor).toContain('data-custom-kind="parquet.quick-look" data-page-id="overview"');
    expect(editor).not.toContain('aria-label="Source"');
    expect(toolOf(markup, "properties")).toContain('aria-label="Source"');
  });

  test("gates managed Query without changing Run", async () => {
    const formats = createReducedFormatFrontendsForTest({ declared: REDUCED_OPEN_ONLY });
    const queryMarkup = renderOne(session("reduced-query", { root: "query" }), { formats });
    expect(queryMarkup).toContain('data-format-function-id="parquet.query"');
    expect(queryMarkup).not.toContain('aria-label="SQL query"');
    expect(queryMarkup).not.toContain('data-data-action="run"');

    const runMarkup = await renderMountedOne(session("reduced-run", { root: "run", view: "results", part: "rows" }, mockQueryRun), { formats });
    expect(runMarkup).not.toContain("data-callability=");
    expect(toolOf(runMarkup, "runResults")).toContain('aria-label="Run result rows"');
  });

  test("drills from a Column Chunk into its physical Pages", () => {
    const markup = renderOne(withPage(session("session-pages", page("column-chunk:0:0")), "column-chunk:0:0",
      PARQUET_PAGES.columnChunk00));

    expect(markup).toContain('aria-label="Physical Pages"');
    expect(markup).toContain("Dictionary Page");
    expect(markup).toContain("Data Page V2");
    expect(markup).toContain('aria-label="Open Page #0"');
    expect(markup).toContain('aria-label="Open Page #1"');
  });

  test("shows a Page's ancestry, facts and the rows window read into the Preview Tool", () => {
    const current = withPage(session("session-page-preview", page("page:0:0:1")), "page:0:0:1", PARQUET_PAGES.page001);
    const pageRows = { functionId: "parquet.preview",
      request: { scope: { column: 0, kind: "page", page: 1, rowGroup: 0 } } };
    current.document = { ...current.document, preview: previewSlot("page:0:0:1", "Logical rows of this Page", pageRows) };
    const markup = renderOne(current);
    const breadcrumbs = breadcrumbsOf(markup);
    const previewTool = toolOf(markup, "preview");
    const previewRail = labelled(previewTool, "Preview context");

    expect(breadcrumbs).toContain("Row Group #0");
    expect(breadcrumbs).toContain("vendor_id");
    expect(breadcrumbs).toContain("Page #1");
    expect(markup).toContain("Page identity");
    expect(markup).toContain("Parquet Offset Index");
    // The window is the Tool's: its scope, bounds, notes and provenance
    // columns are the plugin's own words, and positions are not rows.
    expect(labelled(previewTool, "Data preview")).toContain("Data preview");
    // The subject is the page whose window this is, whichever read opened it;
    // the window's own title is its scope in the rail, and where that page
    // sits is the breadcrumb's, its Revision the Properties Tool's (ADR-0175).
    const subject = elementWith(previewTool, "class", "tool-page__subject is-data");
    expect(subject).toContain('<span class="eyebrow">Data preview</span>');
    expect(subject).toContain("Page #1");
    expect(subject).not.toContain("Logical rows of this Page");
    expect(previewRail).toContain('<dd title="Logical rows of this Page">Logical rows of this Page</dd>');
    expect(previewRail).toContain("Page-to-row mapping from the Parquet Offset Index.");
    expect(previewRail).not.toContain("preview-scope-trail");
    expect(previewRail).not.toContain(mockOverview.sourceRevision);
    expect(previewTool).toContain('aria-label="Sort current window by Page row"');
    expect(previewTool).toContain('aria-label="Sort current window by vendor_id"');
    // The Tool shows its page's rows while it is shown (ADR-0179): there is
    // no window of its own to close.
    expect(previewTool).not.toContain('aria-label="Close preview"');
    expect(editorOf(markup)).not.toContain("shown in the Preview Tool");
  });

  test("completes a Page's own page with its detail, with physical entries in their Tool", () => {
    const markup = renderOne(withPage(session("session-page-detail", page("page:0:0:1")), "page:0:0:1",
      PARQUET_PAGES.page001Detail, PARQUET_PAGES.page001));
    const editor = editorOf(markup);
    const physicalTool = toolOf(markup, "physicalEntries");
    const properties = toolOf(markup, "properties");

    // The Page's facts and its Page Detail's, each stated once, are the
    // Properties Tool's (ADR-0158, ADR-0160), under the Page's own subject
    // line; where it sits is the breadcrumb's (ADR-0175). The page keeps its
    // bytes, flow and layout.
    expect(editor).not.toContain('aria-label="Page header"');
    const subject = elementWith(properties, "class", "properties-tool__identity is-level-3");
    expect(subject).toContain('<span class="eyebrow">Physical Page</span>');
    expect(subject).toContain(">Page #1</h2>");
    expect(subject).not.toContain("Where it sits");
    expect(subject).not.toContain("Row Group #0");
    expect(subject).not.toContain(mockOverview.sourcePath);
    expect(properties.match(/<section [^>]*aria-label="([^"]+)"/g)?.map((section) => section.replace(/^.*aria-label="|"$/g, "")))
      .toEqual(["Page identity", "Physical layout", "Stored payload", "Levels", "Row evidence", "Inline data preview"]);
    // Its bytes are previewed on it, and opened whole from the preview's
    // chevron or the subject bar's Bytes read (ADR-0178).
    expect(editor).toContain('<section class="document-bytes-preview" aria-label="Bytes">');
    expect(buttonsNamed(editor, "Open these bytes whole")).toHaveLength(1);
    expect(buttonsNamed(editor, "Bytes")).toHaveLength(1);
    expect(editor).toContain("Codec-decoded Page payload layout");
    // Nothing is left to read, and nothing is called Introspect.
    expect(editor).not.toContain("Detail from the source");
    expect(buttonsNamed(editor, "Introspect")).toHaveLength(0);
    // The subject bar opens the Tool without duplicating its blocks.
    expect(editor).not.toContain("shown in the Physical entries Tool");
    expect(buttonsNamed(editor, "Physical entries")).toHaveLength(1);
    expect(markup).toContain('data-workbench-dock-tab-view="physicalEntries"');
    expect(physicalTool).toContain("Decoded physical entries");
    expect(physicalTool).toContain("Page #1");
    expect(breadcrumbsOf(markup)).not.toContain("Detail");
  });

  test("implements local roving keyboard navigation for Workbench Tabs", () => {
    expect(nextWorkbenchTabIndex("ArrowLeft", 0, 3)).toBe(2);
    expect(nextWorkbenchTabIndex("ArrowRight", 2, 3)).toBe(0);
    expect(nextWorkbenchTabIndex("Home", 2, 3)).toBe(0);
    expect(nextWorkbenchTabIndex("End", 0, 3)).toBe(2);
    expect(nextWorkbenchTabIndex("Enter", 1, 3)).toBeNull();
  });

  test("disables closing a Session's last Tab while its query settles, but not a running Run's Tab", () => {
    const current = session("session-running", { root: "query" });
    if (current.tab.kind !== "file") throw new Error("Expected File Tab");
    current.tab = { ...current.tab, closeHeld: true };
    const closeButton = labelled(renderOne(current, { runningSessionId: current.tab.sessionId }),
      `Close ${mockOverview.sourceName}`);

    expect(closeButton).toContain("disabled");
    expect(closeButton).toContain("Wait for the current read or query");

    // Closing a running Run's Tab cancels it after asking, so it stays offered.
    const running = session("session-running", { root: "run", view: "results", part: "rows" });
    if (running.tab.kind !== "run") throw new Error("Expected Run Tab");
    running.tab = { ...running.tab, execution: runExecution({ runId: "run-test", state: "running", durationMs: null }) };
    const markup = renderOne(running, { runningSessionId: running.tab.sessionId });
    const runClose = elements(markup, (tag) => tag.includes('class="workbench-tab__close"'))[0]!;
    expect(runClose.match(/^<[^>]*>/)![0]).not.toContain("disabled");
  });

  test("accepts source-opening entry points while a query is running so native can queue them", () => {
    const current = session("session-running", { root: "query" });
    const markup = renderOne(current, { runningSessionId: current.tab.sessionId, workspaceRoot: eventsRoot() });
    const explorerFile = explorerRowButton(markup, "events.parquet");

    expect(openingTag(markup, "aria-keyshortcuts", "Meta+P")).not.toContain("disabled");
    expect(openingTag(markup, "id", "workspace-open-folder-button")).not.toContain("disabled");
    expect(explorerFile).not.toContain("disabled");
    expect(explorerFile).toContain('draggable="true"');
  });

  test("keeps categorized Session failures visible on their owning Tab", () => {
    const current = session("session-error", { root: "query" });
    current.ui.error = "SQL planning failed";
    current.ui.errorCategory = "query";
    current.tab.hasError = true;
    const markup = renderOne(current);

    expect(markup).toContain('data-error-category="query"');
    expect(markup).toContain("SQL planning failed");
    expect(markup).toContain("Dismiss");
  });
});

describe("a Run's Properties (ADR-0182 decision 3)", () => {
  test("states the Run's target in Properties instead of on its page", () => {
    const markup = renderOne(session("session-run", { root: "run", view: "results", part: "rows" }, mockQueryRun));

    expect(editorOf(markup)).not.toContain("Target Revision");
    expect(toolOf(markup, "properties")).toContain("Target Revision");
    expect(toolOf(markup, "properties")).toContain(mockQueryRun.runId);
    expect(markup).toContain(mockOverview.sourceRevision);
  });

  test("still invents no binding when the Run carries none", () => {
    const markup = renderOne(session("session-run", { root: "run", view: "results", part: "rows" }, {
      ...mockQueryRun,
      targetBinding: null,
    }));

    expect(toolOf(markup, "properties")).not.toContain("Target Revision");
  });

  test("keeps remote provenance and the cleartext warning on the immutable Run's Properties", () => {
    const markup = renderOne(session("session-remote-run", { root: "run", view: "results", part: "rows" }, {
      ...mockQueryRun,
      targetBinding: {
        targetKind: "parquetFile",
        sourceName: "remote.parquet",
        sourceRevision: "remote-revision-7",
        sourceAccess: {
          kind: "remote",
          connectionId: "connection.analytics",
          connectionName: "Analytics remote",
          connectionRevision: "revision.analytics.7",
          transport: "httpCleartext",
          guardStrength: "versionQualified",
          revisionFingerprint: "version·0a1b2c3d4e5f",
          httpWarning: true,
          targetRevisionId: "target.remote.7",
        },
      },
      remoteReadSummary: {
        policyVersion: 1,
        operation: "liveRead",
        outcome: "succeeded",
        logicalRequests: 7,
        httpAttempts: 8,
        retries: 1,
        throttlingRetries: 0,
        admittedSourceBytes: 4096,
        wireBodyBytes: 8192,
        coalescingOverreadBytes: 0,
        discardedLateBodyBytes: 0,
        listPages: 0,
        listItems: 0,
        uniqueObjects: 1,
        cacheHitRequests: 2,
        cacheHitBytes: 2048,
        cacheMissRequests: 5,
        cacheJoins: 0,
        cacheInsertions: 5,
        cacheEvictions: 0,
        cacheBypasses: 0,
        byteLimited: false,
        warnings: [],
        omittedWarningCount: 0,
      },
    }));

    const properties = toolOf(markup, "properties");
    expect(properties).toContain("HTTP cleartext");
    expect(properties).toContain("Analytics remote");
    expect(properties).toContain("revision.analytics.7");
    expect(properties).toContain("Version-qualified");
    expect(properties).toContain("Remote requests");
    expect(properties).toContain("7 / 8");
    // The page states none of it.
    expect(editorOf(markup)).not.toContain("Analytics remote");
  });
});

describe("a delivered Run stays readable through its own snapshot", () => {
  test("an older Run Tab renders its own snapshot whatever the Session ran since", async () => {
    const older = mockParquetPluginRun("run-older", { totalRows: 111 });
    const markup = await renderMountedOne(runTabSession("session-older", older, { root: "run", view: "results", part: "rows" }));
    expect(markup).toContain('aria-label="Results, 111 rows"');
    expect(markup).not.toContain('aria-label="Results, 222 rows"');
    const results = toolOf(markup, "runResults");
    expect(results).toContain('aria-label="Run result rows"');
    expect(results).toContain("111 rows");
  });

  test("the new-request default cannot redirect an existing Run Tab or its Properties", async () => {
    const run = mockParquetPluginRun("run-before-default-change");
    const { store, openOnlyProvider } = await twoParquetPluginStore();
    store.setDefaultPlugins({ parquet: "parquet-second" });
    const capabilities = store.getSnapshot().capabilities;
    expect(capabilities.frontendModule("parquetFile").descriptor.providerId).toBe(openOnlyProvider);
    const plans = renderOne(runTabSession("session-default", run, { root: "run", view: "plan", phase: "physical.executed" }), { formats: capabilities });
    expect(editorOf(plans)).toContain('aria-label="Plan evidence"');
    expect(toolOf(plans, "properties")).toContain("Results bounds");
    store.stop();
  });

  test("a lost Session keeps its Run Tab readable and navigable between retained pages", async () => {
    const current = runTabSession("session-lost", mockParquetPluginRun("run-lost"), { root: "run", view: "results", part: "rows" });
    current.tab = { ...current.tab, presentation: { state: "lost",
      entryReference: "entry-session-lost", epochReference: "entry-session-lost:1",
      directoryRevision: "2" } };
    const markup = await renderMountedOne(current);
    expect(editorOf(markup)).not.toContain('aria-disabled="true"');
    expect(openingTag(markup, "data-run-view", "plan")).not.toContain("disabled");
    expect(toolOf(markup, "runResults")).toContain('aria-label="Run result rows"');
    const plans: RunRoute = { root: "run", view: "plan", phase: "physical.executed" };
    expect(lostSessionAllowsRoute("run", plans)).toBe(true);
    expect(lostSessionAllowsRoute("run", { root: "query" })).toBe(false);
    expect(lostSessionAllowsRoute("file", plans)).toBe(false);
    expect(lostSessionAllowsRoute("file", page("schema")))
      .toBe(false);
  });

  test("a Run without retained Plan or batch evidence says why, and lists only what it has", async () => {
    const run = mockParquetPluginRun("run-bounded", {
      evidence: runEvidenceFor({ ...mockQueryRun.evidence.plan, artifacts: [] }, null),
      batches: [], totalBatches: 2,
    });
    expect(offeredRunAddresses(run, run.evidence)).toEqual({ delivered: true, results: true, batches: false, phases: [], profile: false });
    const markup = await renderMountedOne(runTabSession("session-bounded", run, { root: "run", view: "results", part: "rows" }));
    const results = toolOf(markup, "runResults");
    // Batches states the batch total and why it is unavailable (ADR-0182).
    const [batches] = elements(results, (tag) => tag.startsWith("<button") && tag.includes('title="2 batches; no batch summaries were retained"'));
    expect(batches).toContain('disabled=""');
    expect(batches).toContain(">Batches</button>");
    expect(results).toContain("2 batches; no batch summaries were retained");
    const outline = outlineOf(markup);
    expect(outline).toContain(">Rows</button>");
    expect(outline).not.toContain(">Batches</button>");
    expect(outline).not.toContain(">Plan</span>");
    expect(outline).not.toContain(">Profile</span>");
  });
});

describe("Explorer indentation and open-path highlighting", () => {
  const SECOND_FILE = "fhv_tripdata_2025-12.parquet";
  // The recorded Session's own folder, so its source is a discovered entry.
  const ROOT_PATH = mockOverview.sourcePath.slice(0, mockOverview.sourcePath.lastIndexOf("/"));

  function twoEntryRoot(entries: Partial<WorkspaceRootBinding["entries"]> = {}): WorkspaceRootBinding {
    const items: WorkspaceEntryBinding[] = [
      discovered("opaque-file", mockOverview.sourceName, mockOverview.sourceName),
      discovered("opaque-second-file", SECOND_FILE, `warehouse/${SECOND_FILE}`),
    ];
    return {
      kind: "localDirectory",
      rootId: "opaque-root",
      displayName: "Data",
      displayPath: ROOT_PATH,
      removing: false,
      entries: { status: "loaded", truncated: false, error: null, items, ...entries },
    };
  }

  /** A Root listing a hundred entries still being recognized. */
  function hundredEntryRoot(): WorkspaceRootBinding {
    return twoEntryRoot({
      items: Array.from({ length: 100 }, (_, index) => ({
        entryId: `opaque-${index}`,
        structuralKind: "file" as const,
        recognition: { status: "checking" as const },
        name: `entry-${index}.parquet`,
        relativeDisplayPath: `entry-${index}.parquet`,
        children: null,
      })),
    });
  }

  function backgroundTab(tabId: string): InspectionTabBinding {
    return fileTabBinding({
      ...mockOverview,
      sessionId: "session-background",
      sourceName: SECOND_FILE,
      sourcePath: `${ROOT_PATH}/warehouse/${SECOND_FILE}`,
      sourceRevision: "rev · fhv:3b07",
    }, { tabId });
  }

  /** The Explorer beside an empty Editor, over `root`. */
  function explorerFor(root: WorkspaceRootBinding, options: ShellOptions = {}): string {
    return labelled(renderWorkbench([emptyPane()], undefined, { ...options, workspaceRoot: root }), "Workspace Explorer");
  }

  /** The Explorer with the active Tab's source and one Tab open in the background. */
  function highlightedExplorer(): string {
    const active = session("tab-active", page());
    return labelled(renderWorkbench([{ ...paneOf(active), tabs: [active.tab, backgroundTab("tab-background")] }],
      undefined, { workspaceRoot: twoEntryRoot() }), "Workspace Explorer");
  }

  /** Two side-by-side Panes, each showing one source; the reader is in `activePaneId`. */
  function splitExplorer(activePaneId: "pane-1" | "pane-2"): string {
    const first = session("tab-first", page());
    const second = backgroundTab("tab-second");
    return labelled(renderWorkbench([
      paneOf(first, "pane-1"),
      { id: "pane-2", tabs: [second], activeTabId: second.tabId, activeSession: { ...first, tab: second }, activeGeneration: null },
    ], twoColumns(), { workspaceRoot: twoEntryRoot(), activePaneId }), "Workspace Explorer");
  }

  test("indents a Workspace Root's direct children one level in from the Root row", () => {
    // Depth 1, not depth 0 — a child row flush with its Root's own row gives
    // no visual evidence of the hierarchy at all. One level is the tree's
    // 8px step, `workbench.tree.indent`'s own default.
    expect(explorerRow(explorerFor(twoEntryRoot()), mockOverview.sourceName)).toContain("--explorer-indent:8px");
  });

  test("keeps discovered file rows free of hover actions", () => {
    const row = explorerRow(explorerFor(twoEntryRoot()), mockOverview.sourceName);
    // The row's one control is the entry itself.
    expect(row.match(/<button\b/g)).toHaveLength(1);
    expect(row).not.toContain(`aria-label="Open ${mockOverview.sourceName}`);
    expect(row).toContain('aria-keyshortcuts="Alt+Enter Shift+Enter"');
    expect(row).toContain("Press Alt+Enter for a fresh tab or Shift+Enter for a fresh tab to the side.");
  });

  test("mounts only an overscanned window of a large discovered page", () => {
    const explorer = explorerFor(hundredEntryRoot());

    // 100 rows of 22px: the scroll range is the row height's own arithmetic,
    // so a denser row shortens the range instead of stranding the listing.
    expect(explorer).toContain('role="presentation" style="height:2200px;width:100%');
    expect(explorer.match(/role="treeitem"/g)?.length).toBeLessThan(20);
    expect(explorer).toContain("entry-0.parquet");
    expect(explorer).not.toContain("entry-99.parquet");
    expect(explorer).not.toContain("opaque-0");
  });

  test("offers a failed page a retry that keeps what was already listed", () => {
    const explorer = explorerFor(twoEntryRoot({
      status: "error",
      error: "Remote listing timed out",
      nextCursor: "opaque-cursor",
    }));

    // Retrying the page that failed is not the same ask as listing the whole
    // location again, and only one of them throws away loaded entries. Both
    // stay on offer: a transient remote failure leaves its Cursor usable, and
    // one dropped by the failure does not.
    expect(buttonsNamed(explorer, "Retry")).toHaveLength(1);
    expect(buttonsNamed(explorer, "Retry from start")).toHaveLength(1);
    // The cursor's own control would be a second name for the same request.
    expect(buttonsNamed(explorer, "Load more")).toHaveLength(0);
    expect(explorer).toContain("Remote listing timed out");
  });

  test("offers only a restart when a failure left no page to resume", () => {
    const explorer = explorerFor(twoEntryRoot({ status: "error", error: "Root unreadable" }));

    expect(buttonsNamed(explorer, "Retry from start")).toHaveLength(1);
    expect(buttonsNamed(explorer, "Retry")).toHaveLength(0);
  });

  test("keeps a refreshing tree readable but stops it being acted on", () => {
    const explorer = explorerFor(twoEntryRoot({ status: "loading" }));
    const rows = entryButtons(explorer);

    // Every Entry reference on screen belongs to the generation the refresh is
    // replacing, so a click would ask about an Entry the native side forgot.
    expect(rows).toHaveLength(2);
    for (const row of rows) {
      expect(row).toContain('aria-disabled="true"');
      expect(row).toContain('draggable="false"');
    }
    // It stays on screen instead of blanking.
    expect(explorer).toContain(mockOverview.sourceName);
    expect(explorer).toContain("Refreshing…");
    expect(explorer).not.toContain("Loading entries…");
  });

  test("keeps a busy Load more standing rather than disabling it under the reader", () => {
    const explorer = explorerFor(twoEntryRoot({ status: "loading", nextCursor: "opaque-cursor" }));
    const loadMore = buttonsNamed(explorer, "Loading more…");

    // A disabled control hands the reader's focus to the document; an
    // aria-disabled one reports the same state and keeps their place.
    expect(loadMore).toHaveLength(1);
    expect(loadMore[0]).toContain('aria-disabled="true" aria-busy="true"');
    expect(loadMore[0]!.match(/^<[^>]*>/)![0]).not.toMatch(/\sdisabled/);
    // Its own request already reports the work, so no second loading row.
    expect(explorer).not.toContain("Loading entries…");
  });

  test("lets the keyboard reach the warning that the listing was capped", () => {
    const explorer = explorerFor(twoEntryRoot({ truncated: true }));

    // It owns no control, but it reports a real limit on what the tree shows,
    // so arrow keys have to be able to land on it.
    const warning = elements(explorer, (tag) => tag.includes('data-explorer-row-index="2"') && tag.includes('tabindex="-1"'));
    expect(warning.some((row) => textOf(row).includes("Listing cap reached at 2 entries"))).toBe(true);
  });

  test("tells assistive technology how large a virtualized listing really is", () => {
    const explorer = explorerFor(hundredEntryRoot());

    // Fewer than twenty rows are mounted, so a reader told only what it can
    // see would hear a listing of twenty rather than one of a hundred.
    expect(explorer).toContain('aria-posinset="1" aria-setsize="100"');
    expect(explorer).toContain('aria-posinset="2" aria-setsize="100"');
  });

  test("keeps discovered sources visually stable while one activation is opening", () => {
    const rows = entryButtons(explorerFor(twoEntryRoot(), { rootSelectionInFlight: true }));

    expect(rows).toHaveLength(2);
    for (const row of rows) {
      expect(row).not.toContain("disabled");
      expect(row).toContain('draggable="true"');
    }
  });

  for (const [title, markup, name, current, dot] of [
    ["marks the active Tab's source as current, not with a dot",
      highlightedExplorer, mockOverview.sourceName, true, false],
    ["marks a Tab open in the background with a subtle dot, not as current",
      highlightedExplorer, SECOND_FILE, false, true],
    ["highlights neither Tab affordance for a source that is not open anywhere",
      () => renderOne(session("tab-active", page()), { workspaceRoot: twoEntryRoot() }), SECOND_FILE, false, false],
    // The selection follows the Pane the reader is in; another Pane's own
    // active source is open elsewhere, so it keeps only the dot.
    ["selects only the active Pane's source when two Panes are side by side",
      () => splitExplorer("pane-1"), mockOverview.sourceName, true, false],
    ["marks another Pane's active source with the dot, not as current",
      () => splitExplorer("pane-1"), SECOND_FILE, false, true],
    ["moves the selection when the reader makes the other Pane active",
      () => splitExplorer("pane-2"), SECOND_FILE, true, false],
    ["leaves the first Pane's source the dot once the reader has left it",
      () => splitExplorer("pane-2"), mockOverview.sourceName, false, true],
  ] as const) {
    test(title, () => {
      const row = explorerRowButton(markup(), name);

      expect(row.includes('aria-current="true"')).toBe(current);
      expect(row.includes("workspace-explorer-entry__open-dot")).toBe(dot);
    });
  }
});

describe("the Source Revision page", () => {
  test("is reached from the Outline, with the hash stated once among the file's Source facts", () => {
    // ADR-0109's page. The landing page's bar names the file, and the path
    // and the Revision are the Properties Tool's Source facts; since ADR-0175
    // the identity line no longer repeats them as a drill, and the Outline's
    // Revision leaf and the breadcrumb are the ways to the page.
    const markup = renderOne(session("session-1", page()));
    expect(editorOf(markup)).not.toContain(mockOverview.sourceRevision);
    const file = toolOf(markup, "properties");
    expect(file).not.toContain('aria-label="Open Revision"');
    expect(file.match(new RegExp(mockOverview.sourceRevision, "g"))?.length ?? 0).toBeGreaterThanOrEqual(1);
    expect(labelled(file, "Source")).toContain(mockOverview.sourceRevision);
    expect(outlineOf(markup)).toContain(">Revision</button>");
  });

  test("renders the page, the breadcrumb and the Outline leaf at the Revision root", () => {
    const markup = renderOne(session("session-1", { root: "revision" }));
    // `source › Revision`, the same shape as `source › Query`.
    const breadcrumbs = breadcrumbsOf(markup);
    expect(breadcrumbs).toContain(mockOverview.sourceName);
    expect(breadcrumbs).toContain("Revision");
    expect(outlineOf(markup)).toContain(">Revision</button>");
    // The page itself: its subject, and what only it states.
    expect(markup).toContain("Source Revision");
    expect(markup).toContain("Local file stamp");
    expect(markup).not.toContain("What the Revision guards");
    // The page names the hash rather than printing it as an address, so it
    // offers no drill back to itself.
    expect(markup).not.toContain('aria-label="Open Revision"');
  });
});

/** The Shell over one Pane holding this Session's Tab. */
function renderOne(current: InspectionSessionBinding, options: ShellOptions = {}): string {
  return renderWorkbench([paneOf(current)], undefined, options);
}

/** Real Tool targets and portals, captured before disposing the isolated DOM. */
async function renderMountedOne(current: InspectionSessionBinding, options: ShellOptions = {}): Promise<string> {
  const dom = await mountReactDom(workbenchElement([paneOf(current)], undefined, options));
  try { return dom.container.innerHTML; }
  finally { await dom.dispose(); }
}

/** The Shell over one Pane holding only an Opening Tab. */
function renderOpening(tab: OpeningTabBinding, options: ShellOptions = {}): string {
  return renderWorkbench([{ id: "pane-1", tabs: [tab], activeTabId: tab.tabId, activeSession: null, activeGeneration: null }],
    undefined, options);
}

/** The active Editor's own tabpanel, without the Tool Views docked around it. */
function editorOf(markup: string): string {
  const [editor] = elements(markup, (tag) => /\sid="inspection-panel-/.test(tag));
  if (editor === undefined) throw new Error("The Shell renders no Editor tabpanel");
  return editor;
}

/** The shared Outline's tree. */
function outlineOf(markup: string): string {
  const [outline] = elements(markup, (tag) => tag.startsWith("<nav") && / tab outline"/.test(tag));
  if (outline === undefined) throw new Error("The Shell renders no shared Outline");
  return outline;
}

const breadcrumbsOf = (markup: string) => labelled(markup, "Structural path");

/** One Tool View, balanced by its own element so account cards inside it cannot end it. */
const toolOf = (markup: string, view: string) => elementWith(markup, "data-workbench-tool-view", view);

/** The Preview Tool's explicit read controls. */
const readButtons = (tool: string) => elements(tool, (tag) => tag.startsWith("<button"))
  .filter((button) => textOf(button).startsWith("Read"));

/** One discovered Explorer row (the tree item), found by the name it shows. */
function explorerRow(markup: string, name: string): string {
  const row = elements(markup, (tag) => tag.includes('role="treeitem"'))
    .find((item) => item.includes(`>${name}</span>`));
  if (row === undefined) throw new Error(`The Explorer lists no ${name}`);
  return row;
}

/** The Explorer entry control of the row showing `name`. */
const explorerRowButton = (markup: string, name: string) => elements(explorerRow(markup, name),
  (tag) => tag.startsWith("<button"))[0]!;

/** The opening tag of every discovered entry control in the Explorer tree, in order. */
const entryButtons = (explorer: string) => elements(explorer, (tag) => tag.includes('role="treeitem"'))
  .flatMap((row) => elements(row, (tag) => tag.startsWith("<button")).slice(0, 1))
  .map((button) => button.match(/^<[^>]*>/)![0]);

function discovered(entryId: string, name: string, relativeDisplayPath: string): WorkspaceEntryBinding {
  return {
    entryId,
    structuralKind: "file",
    recognition: { status: "candidate", targetKind: "parquet" },
    name,
    relativeDisplayPath,
    children: null,
  };
}

/** A local Root listing one Parquet candidate, `events.parquet`. */
function eventsRoot(): WorkspaceRootBinding {
  return {
    kind: "localDirectory",
    rootId: "opaque-root",
    displayName: "Data",
    displayPath: "/Users/test/Data",
    removing: false,
    entries: {
      status: "loaded",
      truncated: false,
      error: null,
      items: [discovered("opaque-entry", "events.parquet", "events.parquet")],
    },
  };
}

/** A Run Tab binding for one delivered, producer-tagged Run snapshot. */
function runTabSession(
  sessionId: string,
  run: QueryRun,
  route: RunRoute,
): InspectionSessionBinding {
  if (!run.providerId) throw new Error("A Run Tab fixture needs its producer");
  const producer = { workerGroupId: run.providerId,
    entryReference: `entry-${sessionId}`, epochReference: `entry-${sessionId}:1` };
  const current = session(sessionId, route, run);
  if (current.tab.kind !== "run") throw new Error("Expected a Run Tab");
  current.tab = { ...current.tab, producer, runId: run.runId };
  current.producer = producer;
  return current;
}

/**
 * A File or Run Tab over the recorded Parquet document the real Worker wrote,
 * with nothing projected beyond its Open result.
 */
function session(
  sessionId: string,
  route: InspectionRoute,
  query: QueryRun | null = null,
  duplicateOrdinal = 1,
): InspectionSessionBinding {
  const overview = { ...mockOverview, sessionId };
  const fileTab = fileTabBinding(overview, { tabId: sessionId, duplicateOrdinal, producer: null });
  const runId = query?.runId ?? "run-test";
  const execution = runExecution({ runId, input: { sql: query?.sql ?? "SELECT * FROM data LIMIT 10",
    captureProfile: { runtimeMetrics: "collect" } } });
  const tab: InspectionTabBinding = route.root === "run"
    ? { ...fileTab, kind: "run", route, runId, displayOrdinal: 1, pinned: false, execution }
    : { ...fileTab, route };
  return {
    tab,
    route,
    document: documentView(overview),
    runSnapshot: route.root === "run" ? query : null,
    runExecution: route.root === "run" ? execution : null,
    runEvidence: route.root === "run" ? query?.evidence ?? null : null,
    runAddresses: route.root === "run" ? offeredRunAddresses(query, query?.evidence ?? null) : null,
    producer: null,
    query: sessionQuery(),
    ui: sessionUi({ queryDraft: "SELECT * FROM data LIMIT 10" }),
    actions: noopSessionActions(),
  };
}

/**
 * Stage one recorded page as the Session projected it. A page the document
 * does not list also records the descriptor the link to it carried, which
 * is what lets its route resolve.
 */
/**
 * Stage a page as the recorded `operation` returned it, opened through a
 * descriptor that projects it by `load` (by default the same operation; a
 * page completed by its detail read is opened by its retained projection).
 */
function withPage(
  current: InspectionSessionBinding,
  pageId: string,
  operation: DocumentOperationRef,
  load: DocumentOperationRef = operation,
): InspectionSessionBinding {
  const projected = recordedPage(parquetDocument, operation, pageId);
  const listed = current.document.overview.document.pages.some((listedPage) => listedPage.id === pageId);
  current.document = {
    ...current.document,
    pages: { ...current.document.pages, [pageId]: { status: "loaded", page: projected } },
    descriptors: listed ? current.document.descriptors : {
      ...current.document.descriptors,
      [pageId]: { id: pageId, title: projected.title, breadcrumbs: projected.breadcrumbs, load },
    },
  };
  return current;
}

/** The Session reads a remote source: its live reads wait for the reader's Read. */
function withRemoteSource(current: InspectionSessionBinding): InspectionSessionBinding {
  current.document = {
    ...current.document,
    overview: { ...current.document.overview, sourceAccess: mockRemoteSourceAccess },
  };
  return current;
}

/** Stage a page the reader opened whose projection is still being read. */
function withLoadingPage(
  current: InspectionSessionBinding,
  pageId: string,
  descriptor: { title: string; breadcrumbs: readonly DocumentBreadcrumb[]; load: DocumentOperationRef } | null,
): InspectionSessionBinding {
  current.document = {
    ...current.document,
    pages: { ...current.document.pages, [pageId]: { status: "loading", requestId: `read-${pageId}`, page: null } },
    descriptors: descriptor === null ? current.document.descriptors
      : { ...current.document.descriptors, [pageId]: { id: pageId, ...descriptor } },
  };
  return current;
}

/** The recorded first window of one rows block, held in the Tab's Preview slot. */
function previewSlot(pageId: string, title: string, operation: DocumentOperationRef): DocumentPreviewSlot {
  return {
    pageId,
    title,
    operation,
    rows: { requestId: `preview-${pageId}`, offset: 0, limit: 50, loading: false, error: null,
      data: recordedRows(parquetDocument, operation) },
  };
}

function trackedOpenAttempt() {
  return {
    openRequestId: "open-native-progress",
    cancelRequest: "idle" as const,
    snapshot: {
      openRequestId: "open-native-progress",
      status: "running" as const,
      progress: {
        phase: "capturingChildren" as const,
        completedUnits: 3,
        totalUnits: 8,
        cancelRequested: false,
        deadlineExceeded: false,
        sealed: false,
        elapsedMillis: 750,
        retainedBytes: 65536,
        reservedRetainedBytes: 524288,
        workingBytes: 32768,
        accountedHighWaterBytes: 131072,
        metadataSourceReadBytes: 49152,
        witnessedSubjects: 2,
        providerPaths: 4,
        opaqueHandles: 3,
        inFlightBlockingTasks: 2,
        openSubjects: 1,
        outstandingReservations: 1,
      },
      remoteReadProgress: {
        policyVersion: 1,
        operation: "parquetOpen" as const,
        logicalRequests: { completed: 2, limit: 8192 },
        httpAttempts: { completed: 2, limit: 16384 },
        admittedSourceBytes: { completed: 65536, limit: 536870912 },
        wireBodyBytes: { completed: 49152, limit: 536870912 },
        objectsObserved: { completed: 1, limit: 100000 },
        listPages: { completed: 0, limit: 64 },
        listItems: { completed: 0, limit: 100000 },
        retries: 0,
        cacheHitRequests: 1,
        cacheHitBytes: 4096,
        elapsedMillis: 700,
        deadlineMillis: 60000,
      },
    },
  };
}

function openingTab(over: Partial<OpeningTabBinding> = {}): OpeningTabBinding {
  return {
    tabId: "opening-test", kind: "opening", openRequestId: "open-native-progress",
    target: {
      sourceName: "orders.parquet",
      sourcePath: "warehouse/orders.parquet",
      targetKind: "parquetFile",
      // This fixture's snapshot carries a remote ledger, and the page now takes
      // that from the request rather than from the snapshot that reports it.
      remote: true,
      replay: {
        kind: "workspaceEntry", rootId: "root-1", entryId: "entry-1",
        mode: "focusOrOpen", openToSide: false,
      },
    },
    deadlineSeconds: 60,
    // What the reducer would have held from `trackedOpenAttempt`'s own count:
    // the page reads the held reading, not the live snapshot, so a binding that
    // stated one and not the other would not be a binding the reducer can make.
    heldPhaseUnits: { completedUnits: 3, totalUnits: 8, metadataCapture: false },
    attempt: trackedOpenAttempt(), cancellable: true,
    failure: null, hasError: false, closing: false,
    ...over,
  };
}
