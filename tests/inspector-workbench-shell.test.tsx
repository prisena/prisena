import { openableFormatManifests } from "../src/formats/frontend/targetPresentation";
import { beforeAll, describe, expect, test } from "bun:test";
import { preloadDeferredPresentations } from "../src/components/workbench/deferredPresentations";
import { renderToStaticMarkup } from "react-dom/server";
import {
  InspectorWorkbench,
} from "../src/components/workbench/InspectorWorkbench";
import { nextWorkbenchTabIndex } from "../src/components/workbench/PaneNavigation";
import { I18nProvider } from "../src/i18n";
import { ThemeProvider } from "../src/theme";
import { offeredRunPages } from "../src/workbench/runPages";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import { idleGeneratorController } from "./generationFixtures";
import type {
  DocumentOperationRef,
  DocumentPreviewSlot,
  FileRoute,
  InspectionRoute,
  InspectionSessionBinding,
  InspectionSessionReference,
  InspectionTabBinding,
  InspectorWorkspaceActions,
  QueryRun,
  RunRoutePage,
  WorkspaceEntryBinding,
  WorkspacePaneBinding,
  WorkspaceRootBinding,
  WorkspaceSplitNode,
} from "../src/types";
import { documentFileRoute, overviewFileRoute } from "../src/workbench/inspectionRoute";
import {
  FormatFrontendProvider,
  createReducedFormatFrontendsForTest,
  type FormatCapabilities,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";
import { lostSessionAllowsRoute } from "../src/components/workbench/SessionRoute";
import { mockParquetPluginRun, twoParquetPluginStore } from "./pluginRunFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { PARQUET_PAGES, mockOverview, parquetDocument, recordedListing, recordedPage, recordedRows } from "./documentFixtures";
import { documentView, noopSessionActions } from "./sessionFixtures";
import { completeNativeCapabilities } from "./nativeHostFake";

// Deferred views load after the first paint in the app; these server renders
// assert the loaded pages, so their modules are fetched first.
beforeAll(() => preloadDeferredPresentations());

const completeFormatFrontends = createCompleteFormatFrontendsForTest();

Object.defineProperty(globalThis, "window", {
  configurable: true,
  value: {
    matchMedia: () => ({
      matches: true,
      addEventListener() {},
      removeEventListener() {},
    }),
  },
});

const actions = noopSessionActions();

const workspaceActions: InspectorWorkspaceActions = {
  async openFormat() {},
  async openFile() {},
  async openGeneratedTarget() {},
  openGenerationTab() {},
  async pickWorkspaceRoot() {},
  async loadWorkspaceEntries() {},
  async activateWorkspaceEntry() {},
  async removeWorkspaceRoot() { return true; },
  async openMountedRoot() {},
  async cancelOpenAttempt() {},
  async retryFailedOpen() {},
  async reopenLostSession() {},
  activatePane() {},
  activateTab() {},
  async closeTab() {},
  moveTab() {},
  splitTab() {},
  movePaneGroup() {},
  splitPaneGroup() {},
  async openLatestRevision() {},
  dismissError() {},
  navigate() {},
  setSplitRatio() {},
};

describe("Inspector Workbench shell", () => {
  test("shows query loading only on the initiating File Tab and keeps its editor mounted but hidden", () => {
    const source = session("query-source", { root: "query" });
    if (source.tab.kind !== "file") throw Error("Expected File Tab");
    source.tab.queryProgress = { sql: "SELECT * FROM data", startedAtMillis: 1000 };
    const markup = renderWorkbench([pane("pane-1", source)], { kind: "pane", paneId: "pane-1" }, "pane-1", "query-source");
    expect(markup).toContain('hidden="" class="session-page-scroll is-fill"');
    expect(markup).toContain('query-loading-page');
    // The lazy editor can emit only its mount node during SSR after preload;
    // the containing Query editor remains mounted in either module state.
    expect(markup).toContain('query-editor-panel');
    expect(markup).toContain('sql-editor--codemirror');
    expect(markup).toContain('aria-busy="true"');
    const oldRun = session("query-source", { root: "run", page: "summary" }, mockQueryRun);
    expect(renderWorkbench([pane("pane-1", oldRun)], { kind: "pane", paneId: "pane-1" }, "pane-1", "query-source"))
      .not.toContain('query-loading-page');
  });

  test("keeps another Session's Query action available while one Query runs", () => {
    const first = session("session-first", { root: "query" });
    const second = session("session-second", { root: "query" });
    const markup = renderWorkbench(
      [pane("pane-1", first), pane("pane-2", second)],
      { kind: "split", id: "split-query", orientation: "vertical", ratio: 50,
        first: { kind: "pane", paneId: "pane-1" },
        second: { kind: "pane", paneId: "pane-2" } },
      "pane-2", "session-first",
    );
    expect(markup).toContain("Run &amp; Observe");
    expect(markup).not.toContain("Another Session’s query is running");
    expect(markup).not.toMatch(/<button[^>]*disabled=""[^>]*>Run &amp; Observe<\/button>/);
  });

  test("renders a true Welcome workspace with every Tool Region closed", () => {
    const pane: WorkspacePaneBinding = {
      id: "pane-1",
      tabs: [],
      activeTabId: null,
      activeSession: null,
      activeGeneration: null,
    };
    const markup = renderWorkbench([pane], { kind: "pane", paneId: pane.id });

    expect(markup).toContain("Your data engineering workbench");
    expect(markup).toContain(
      "Open a supported file to inspect its structure and data, or add a local folder to explore.",
    );
    expect(markup).toContain('class="workspace-welcome__container"');
    expect(markup).toContain(">Open File…<");
    expect(markup).toContain(">Open Folder…<");
    expect(markup).toContain(">Open from Connection…<");
    expect(markup).toContain("Supported targets");
    // Three Start rows and one row per presented target, every one a flat link.
    expect(markup.match(/class="workspace-welcome__link"/g) ?? [])
      .toHaveLength(3 + openableFormatManifests().length);
    expect(markup).toContain("<dt>Quick Access</dt>");
    expect(markup).toContain("<dd><kbd>⌘</kbd><kbd>P</kbd></dd>");
    // Welcome's Start/target actions remain flat links. Inactive Activities
    // stay mounted while hidden and can legitimately own their own menus.
    expect(markup).not.toContain('workspace-welcome-command');
    expect(markup).not.toContain('workspace-welcome__action-card');
    expect(markup).not.toContain('open-source-split-button__separator');
    expect(markup).not.toContain('aria-label="Open File… options"');
    expect(markup).not.toContain('aria-label="Open workspace options"');
    const welcomeStart = markup.indexOf('class="workspace-empty-column workspace-welcome"');
    const welcomeEnd = markup.indexOf('class="workspace-welcome__footnote"', welcomeStart);
    expect(welcomeStart).toBeGreaterThan(-1);
    expect(welcomeEnd).toBeGreaterThan(welcomeStart);
    expect(markup.slice(welcomeStart, welcomeEnd)).not.toContain('aria-haspopup="menu"');
    expect(markup).not.toContain('aria-label="Open local source"');
    // No drag region anywhere: the row moves its own window by name (ADR-0127).
    expect(markup).not.toContain("data-tauri-drag-region");
    expect(markup).toContain('class="app-chrome__native-controls"');
    expect(markup).not.toContain('class="traffic-lights"');
    expect(markup).toContain('class="command-center"');
    expect(markup).toContain('aria-keyshortcuts="Meta+P"');
    expect(markup).toContain('aria-expanded="false"');
    expect(markup).toContain('aria-haspopup="dialog"');
    // The keybinding moved out of the trigger and into its tooltip. The scope
    // is the trigger itself, not the page: the Welcome's own Quick Access row
    // draws the same shortcut as two `kbd` chips on purpose.
    expect(markup).toContain(
      'title="Search Open a Workspace Root or target… (⌘P)"',
    );
    expect(markup.match(/<button[^>]*class="command-center"[\s\S]*?<\/button>/)?.[0] ?? "")
      .not.toContain("<kbd");
    expect(markup).toContain('class="quick-input-anchor"');
    expect(markup).toContain("Open a Workspace Root or target…");
    expect(markup).not.toContain("Open Parquet…");
    expect(markup).not.toContain('data-workspace-tab=');
    expect(markup.match(/role="tabpanel"/g) ?? []).toHaveLength(0);
    expect(markup).not.toContain('class="inspection-session-surface');
    expect(markup).toContain('aria-label="Activity Bar"');
    expect(markup).toContain('aria-label="Explorer"');
    expect(markup).toContain('aria-label="Connections"');
    expect(markup).not.toContain('class="activity-bar__item is-command"');
    expect(markup).not.toContain('aria-label="Reveal Outline"');
    expect(markup).not.toContain('aria-label="Reveal Evidence"');
    expect(markup).not.toContain('aria-label="Primary Side Bar"');
    expect(markup).not.toContain('aria-label="Secondary Side Bar"');
    expect(markup).not.toContain('aria-label="Bottom Panel"');
    expect(markup).not.toContain('aria-label="Bottom Panel · Tool Views"');
    expect(markup).toContain('aria-label="Status Bar"');
    expect(markup).toContain("No source selected");
    expect(markup).not.toContain("Running query…");
  });

  test("keeps Welcome Open commands available while another Session runs Query", () => {
    const pane: WorkspacePaneBinding = {
      id: "pane-1",
      tabs: [],
      activeTabId: null,
      activeSession: null,
      activeGeneration: null,
    };
    const markup = renderWorkbench(
      [pane],
      { kind: "pane", paneId: pane.id },
      pane.id,
      "session-running",
    );

    const welcome = markup.match(
      /<div class="workspace-welcome__container">[\s\S]*?<\/div>/,
    )?.[0] ?? "";

    expect(welcome).toContain("Open File…");
    expect(welcome).not.toContain('aria-busy="true"');
    expect(welcome).not.toContain(' disabled=""');
  });

  test("shows one central busy status while a Workspace Root is being chosen", () => {
    const pane: WorkspacePaneBinding = {
      id: "pane-1",
      tabs: [],
      activeTabId: null,
      activeSession: null,
      activeGeneration: null,
    };
    const markup = renderWorkbench(
      [pane],
      { kind: "pane", paneId: pane.id },
      pane.id,
      null,
      null,
      false,
      true,
    );

    expect(markup).toContain('class="workbench-loading-state is-opening-local"');
    expect(markup.match(/role="status"/g) ?? []).toHaveLength(1);
    expect(markup).toContain('aria-busy="true"');
    expect(markup).toContain('<span class="spinner" aria-hidden="true"></span>');
    // This state is the Root pick, and says so: a source Open has had its own
    // Tab and its own page since ADR-0116.
    expect(markup).toContain("Opening folder…");
    expect(markup).toContain(
      "Waiting for a folder to be chosen, then reading its top level.",
    );
    expect(markup).not.toContain('class="workspace-empty-column"');
    expect(markup).not.toContain("Explore local table structure");
    expect(markup).not.toContain('class="empty-table"');
  });

  test("shows source-scoped progress inside its named Tab without budget denominators", () => {
    const tab = openingTab();
    const currentPane: WorkspacePaneBinding = {
      id: "pane-1", tabs: [tab], activeTabId: tab.tabId,
      activeSession: null, activeGeneration: null,
    };
    const markup = renderWorkbench(
      [currentPane], { kind: "pane", paneId: currentPane.id }, currentPane.id,
      null, null, false, true,
    );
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
    const tab = openingTab();
    const currentPane: WorkspacePaneBinding = {
      id: "pane-1", tabs: [tab], activeTabId: tab.tabId,
      activeSession: null, activeGeneration: null,
    };
    const markup = renderWorkbench(
      [currentPane], { kind: "pane", paneId: currentPane.id }, currentPane.id,
      null, null, false, true,
    );
    // The Tab itself: busy, spinning, and named to a screen reader.
    expect(markup).toContain('aria-busy="true"');
    expect(markup).toContain('<span class="workbench-tab__icon" aria-hidden="true"><span class="spinner"');
    expect(markup).toContain('<span class="visually-hidden">Opening…</span>');
    // The breadcrumb wears the file tone every other surface already gives it,
    // so the crumb does not change colour when the Session lands in this slot.
    expect(markup).toContain('class="structural-breadcrumbs__item is-tone-file"');
    // Every Tab kind's Route strip is marked as taking no text selection
    // (ADR-0118), including one that has not published a Session yet.
    expect(markup).toContain('class="session-navigation" data-no-text-selection=""');
    // The Status Bar draws the format emblem its Session branch always draws.
    expect(markup).toContain('class="status-bar__kind is-parquet"');
    // The Outline says why it is empty rather than "no active tab".
    expect(markup).toContain("The outline will appear when this source is ready.");
    // The Command Center row says which column the Open went to.
    expect(markup).toContain("Quick Access: orders.parquet Opening…");
    // Nothing announces a failure, because nothing failed.
    expect(markup).not.toContain("Could not open");
  });

  test("a failed Open is stated on its Tab and announced by the Shell exactly once", () => {
    const failed = openingTab({
      failure: "The source changed.", hasError: true, attempt: null, cancellable: false,
    });
    const currentPane: WorkspacePaneBinding = {
      id: "pane-1", tabs: [failed], activeTabId: failed.tabId,
      activeSession: null, activeGeneration: null,
    };
    const markup = renderWorkbench(
      [currentPane], { kind: "pane", paneId: currentPane.id }, currentPane.id,
    );
    // Stated on the page…
    expect(markup).toContain("Could not open this source");
    expect(markup).toContain("The source changed.");
    expect(markup).toContain("Close Tab");
    expect(markup).toContain('data-account-action="retry"');
    // …and announced once, from the Shell, because the page renders only while
    // its Tab is active and its own copy invites the reader to switch away.
    expect(markup.match(/role="alert"/g) ?? []).toHaveLength(1);
    expect(markup).toContain(
      '<div class="visually-hidden" role="alert">Could not open orders.parquet: The source changed.</div>',
    );
    // The Tab and its panel are no longer busy, and the readings are gone with
    // the attempt that produced them rather than shown as dashes.
    expect(markup).not.toContain('aria-busy="true"');
    expect(markup).not.toContain("Metadata requested");
    expect(markup).toContain("This source could not be opened.");
  });

  test("switching to an existing file hides the other Tab's loading page", () => {
    const current = session("session-existing-with-progress", {
      root: "file", file: fileRoute(),
    });
    const currentPane = pane("pane-1", current);
    currentPane.tabs.push(openingTab());
    const markup = renderWorkbench(
      [currentPane], { kind: "pane", paneId: "pane-1" }, "pane-1",
      null, null, false, true,
    );
    expect(markup).toContain("orders.parquet");
    expect(markup).not.toContain('class="opening-page ');
    expect(markup).not.toContain('class="open-attempt-bar"');
    expect(markup).toContain('class="inspection-session-surface');
    expect(markup).toContain('class="structure-ledger account-facts"');
    expect(markup).not.toContain('role="dialog"');
  });

  test("keeps an existing Editor mounted while another local item is opening", () => {
    const current = session("session-existing-while-opening", {
      root: "file",
      file: fileRoute(),
    });
    // A source Open is an Opening Tab, not a Workspace-wide flag. This modelled
    // it with the flag that used to mean "a source Open is running" and now
    // means "a Root is being picked" — two domains, and only the second one has
    // any business greying out the Open Folder button.
    const currentPane = pane("pane-1", current);
    currentPane.tabs.push(openingTab());
    const markup = renderWorkbench(
      [currentPane],
      { kind: "pane", paneId: "pane-1" },
      "pane-1",
      null,
      null,
      false,
      false,
    );

    expect(markup).not.toContain('class="workbench-loading-state is-opening-local"');
    expect(markup).not.toContain("Preparing local access…");
    expect(markup).toContain('class="inspection-session-surface');
    expect(markup).toContain('aria-label="Open account"');
    const openFolderButton = markup.match(
      /<button id="workspace-open-folder-button"[\s\S]*?<\/button>/,
    )?.[0] ?? "";
    const closeButton = markup.match(
      /<button type="button" class="workbench-tab__close"[\s\S]*?<\/button>/,
    )?.[0] ?? "";
    const openLatestButton = markup.match(
      /<button type="button"[^>]*aria-label="Open Latest"[\s\S]*?<\/button>/,
    )?.[0] ?? "";
    for (const control of [openFolderButton, closeButton, openLatestButton]) {
      expect(control).not.toContain("disabled");
    }
  });

  test("keeps both split Editors mounted while another source is opening", () => {
    const left = session("session-left-while-opening", {
      root: "file",
      file: fileRoute(),
    });
    const right = session("session-right-while-opening", {
      root: "file",
      file: fileRoute("schema"),
    });
    const layout: WorkspaceSplitNode = {
      kind: "split",
      id: "split-opening",
      orientation: "vertical",
      ratio: 50,
      first: { kind: "pane", paneId: "pane-1" },
      second: { kind: "pane", paneId: "pane-2" },
    };
    const markup = renderWorkbench(
      [pane("pane-1", left), pane("pane-2", right)],
      layout,
      "pane-2",
      null,
      null,
      false,
      true,
    );

    // No status region that SAYS anything. A bare `role="status"` count stopped
    // meaning "a loader is showing" once every table began carrying an empty,
    // always-mounted region for its sort announcement — a live region has to be
    // in the DOM before its first text, or the first sort is never announced.
    expect(markup).not.toMatch(/role="status"[^>]*>[^<]/);
    expect(markup.match(/is-opening-local/g) ?? []).toHaveLength(0);
    expect(markup.match(/class="inspection-session-surface/g) ?? []).toHaveLength(2);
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
    const cases = [
      // A page the document lists, projected on arrival.
      {
        current: withLoadingPage(session("session-loading-row-groups", page("row-groups")), "row-groups", null),
        subject: "Row Groups",
        question: "Projecting this page from the Session&#x27;s retained evidence…",
      },
      // A page a link opened, known only by its descriptor while it is read.
      {
        current: withLoadingPage(session("session-loading-row-group", page("row-group:0")), "row-group:0", {
          title: rowGroup.title, breadcrumbs: rowGroup.breadcrumbs, load: PARQUET_PAGES.rowGroup0,
        }),
        subject: "Row Group #0",
        question: "Projecting this page from the Session&#x27;s retained evidence…",
      },
      {
        current: withLoadingPage(session("session-loading-page", page("page:0:0:1")), "page:0:0:1", {
          title: pageOne.title, breadcrumbs: pageOne.breadcrumbs, load: PARQUET_PAGES.page001,
        }),
        subject: "Page #1",
        question: "Projecting this page from the Session&#x27;s retained evidence…",
      },
    ];

    for (const { current, subject, question } of cases) {
      current.ui.busy = "page";
      const markup = renderWorkbench(
        [pane("pane-1", current)],
        { kind: "pane", paneId: "pane-1" },
        "pane-1",
        null,
        null,
        false,
        false,
        // The Worker's directory states each Function's class, which is
        // what the waiting page says about its read.
        completeNativeCapabilities(),
      );

      expect(markup).not.toContain('class="workbench-loading-state is-structure"');
      expect(markup).toContain('class="account-page__identity"');
      expect(markup).toContain(subject);
      expect(markup).toContain('class="account-chip account-chip--coverage is-pending">reading…');
      expect(markup).toContain(question);
      // A read still in flight has settled nothing, so no card may title itself
      // with the outcome its own chip is still waiting for.
      expect(markup).not.toContain("unavailable</span>");
      // A pending card states no rows at all.
      expect(markup).not.toContain('class="empty-table"');
    }
  });

  test("keeps the ready Editor visible during an Outline-only listing", () => {
    const current = session("session-outline-loading", page());
    current.ui.busy = "outline";
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );

    expect(markup).not.toContain('class="workbench-loading-state is-structure"');
    expect(markup).toContain("Open account");
  });

  test("renders the Shell rails around an active Session", () => {
    const current = session("session-shell", {
      root: "file",
      file: fileRoute(),
    });
    const paneBinding: WorkspacePaneBinding = {
      id: "pane-1",
      tabs: [current.tab],
      activeTabId: current.tab.tabId,
      activeSession: current,
      activeGeneration: null,
    };
    const markup = renderWorkbench(
      [paneBinding],
      { kind: "pane", paneId: paneBinding.id },
      paneBinding.id,
      current.tab.sessionId,
      null,
      true,
    );

    expect(markup).toContain('aria-pressed="true"');
    expect(markup).toContain('role="separator"');
    expect(markup).toContain('aria-label="Resize Primary Side Bar"');
    expect(markup).toContain('aria-label="Resize Secondary Side Bar"');
    expect(markup).toContain('aria-label="Resize Bottom Panel"');
    expect(markup).toContain("Running query…");
    expect(markup).toContain(">guarded<");
    expect(markup).toContain("Browser mock");
    expect(markup).not.toContain("structure-entrypoints");
    // The landing page is the document's own: the Quick Look picture its
    // custom block draws, then one account card per block, each declaring
    // its own coverage. Counted over the Editor rather than the Shell: the
    // Evidence Tool docked below is an Account Grid page too (ADR-0108).
    const editorHost = extractEditorHost(markup);
    const blocks = mockOverview.document.pages[0]!.blocks;
    expect(editorHost.match(/class="account-card /g)).toHaveLength(blocks.length);
    expect(editorHost.match(/account-chip--coverage/g)).toHaveLength(blocks.length);
    expect(editorHost).toContain('aria-label="Quick look"');
    expect(editorHost).toContain('aria-label="Logical rows of the file"');
    expect(markup).not.toContain("structure-ledger__group");
  });

  test("renders bounded Workspace discovery separately from open Tabs", () => {
    const pane: WorkspacePaneBinding = {
      id: "pane-1",
      tabs: [],
      activeTabId: null,
      activeSession: null,
      activeGeneration: null,
    };
    const root: WorkspaceRootBinding = {
      kind: "localDirectory",
      rootId: "opaque-root",
      displayName: "Data",
      displayPath: "/Users/test/Data",
      removing: false,
      entries: {
        status: "loaded",
        truncated: false,
        error: null,
        items: [{
          entryId: "opaque-entry",
          structuralKind: "file",
          recognition: { status: "candidate", targetKind: "parquet" },
          name: "events.parquet",
          relativeDisplayPath: "events.parquet",
          children: null,
        }],
      },
    };
    const markup = renderWorkbench(
      [pane],
      { kind: "pane", paneId: pane.id },
      pane.id,
      null,
      root,
    );

    expect(markup).toContain('class="workspace-explorer');
    expect(markup).toContain("/Users/test/Data");
    expect(markup).toContain(
      "Open another folder in a new Window, or focus it if already open",
    );
    expect(markup).toContain('aria-label="Open from Connection"');
    expect(markup).toContain('id="workspace-open-connection-button"');
    expect(markup).toContain("events.parquet");
    expect(markup).not.toContain("opaque-entry");
    expect(markup).not.toContain('data-workspace-tab=');
  });

  test("renders the Explorer without a Root as an upstream welcome pane", () => {
    const only = session("session-welcome-pane", {
      root: "file",
      file: fileRoute(),
    });
    const pane: WorkspacePaneBinding = {
      id: "pane-1",
      tabs: [only.tab],
      activeTabId: only.tab.tabId,
      activeSession: only,
      activeGeneration: null,
    };
    const markup = renderWorkbench([pane], { kind: "pane", paneId: pane.id });

    // A pane, not a notice: the Root header's own 28px grammar, collapsible,
    // titled with `EmptyView.NAME`.
    expect(markup).toContain(
      'class="workspace-explorer-root workspace-explorer__welcome-pane"',
    );
    expect(markup).toMatch(
      /class="workspace-explorer-root__toggle" aria-expanded="true"[^>]*>[\s\S]*?<strong>No Folder Opened<\/strong>/,
    );
    // The welcome column, in upstream's order: lead, primary action, the
    // discovery sentence, the Connection lead, the Connection action.
    const welcomeStart = markup.indexOf('class="workspace-explorer__welcome"');
    const welcome = markup.slice(welcomeStart, markup.indexOf("</section>", welcomeStart));
    expect(welcome).toContain("<p>You have not yet opened a folder.</p>");
    expect(welcome).toContain(
      "<p>Open a local folder to discover supported candidates without reading them yet.</p>",
    );
    expect(welcome).toContain(
      "<p>You can also open a mounted S3 path from a Connection.</p>",
    );
    const actions = [...welcome.matchAll(
      /class="workspace-explorer__welcome-button"[^>]*>([^<]*)</g,
    )].map((match) => match[1]);
    expect(actions).toEqual(["Open Folder", "Open from Connection"]);
    expect(welcome.indexOf("You have not yet opened a folder."))
      .toBeLessThan(welcome.indexOf("Open Folder"));
    expect(welcome.indexOf("You can also open a mounted S3 path from a Connection."))
      .toBeLessThan(welcome.indexOf("Open from Connection"));
    // The heading keeps its own open-folder control and its focus target.
    expect(markup).toContain('id="workspace-open-folder-button"');
    // Nothing is left of the centred glyph-and-chip empty state.
    expect(markup).not.toContain("workspace-explorer__empty");
    expect(markup).not.toContain("No folder open<");
  });

  test("keeps File Tab titles stable while routes change inside them", () => {
    const first = session("session-a", { root: "file", file: fileRoute("row-groups") });
    const second = session("session-b", { root: "query" }, null, 2);
    const pane: WorkspacePaneBinding = {
      id: "pane-1",
      tabs: [first.tab, second.tab],
      activeTabId: second.tab.tabId,
      activeSession: second,
      activeGeneration: null,
    };
    const markup = renderWorkbench([pane], { kind: "pane", paneId: pane.id });

    expect(markup.match(/data-workspace-tab=/g)).toHaveLength(2);
    expect(markup.match(/role="tablist"/g)).toHaveLength(3);
    expect(markup.match(/role="tabpanel"/g)).toHaveLength(3);
    expect(markup).toContain('aria-label="File and Run tabs in workspace column 1"');
    expect(markup).toContain('aria-label="More Editor actions"');
    expect(markup).toContain('aria-haspopup="menu"');
    expect(markup.match(/aria-keyshortcuts="[^"]*Alt\+Shift\+ArrowLeft[^"]*"/g)).toHaveLength(2);
    expect(markup).not.toContain("PINNED");
    expect(markup).not.toContain("PREVIEW");
    expect(markup).toContain("File size");
    expect(markup).toContain("#2");
    expect(markup).toContain(">File</button>");
    expect(markup).toContain(">Query</button>");
    // Scoped to the Outline, which is where a Run destination would appear. The
    // Evidence Tool names the same words in its boundary scope — it restates
    // the Latest Run as a fact, which is exactly what it is allowed to do.
    expect(extractSharedOutline(markup)).not.toContain("Latest Run");
    expect(markup).not.toContain(">Summary</button>");
    expect(markup).toContain('class="inspection-session-outline shared-tab-outline__tree"');
    expect(markup).toContain('aria-haspopup="dialog"');
    expect(markup).toContain('aria-label="Structural path"');
    expect(markup).not.toContain("Query ·");
    expect(markup).not.toContain("session-root-nav");
    expect(markup).not.toContain("side-navigator");
    expect(markup).not.toContain("Pane 1");
  });

  test("renders one Run Tab whose Summary and evidence routes stay inside it", () => {
    const current = session(
      "run-tab-a",
      { root: "run", page: "plans" },
      mockQueryRun,
    );
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );

    expect(markup.match(/data-workspace-tab=/g)).toHaveLength(1);
    expect(markup).toContain("Run · 01JQ4Q7B");
    expect(markup).toContain('aria-label="Run · 01JQ4Q7B tab outline"');
    expect(markup).toContain('aria-label="Structural path"');
    expect(markup).toContain(">Plans</span>");
    expect(markup).toContain(">Run</span>");
    expect(markup).toContain("This Run snapshot");
    expect(markup).not.toContain("Latest successful Run");
    expect(markup).not.toContain(">File</button>");
    expect(markup).not.toContain(">Query</button>");
    expect(extractSharedOutline(markup)).not.toContain(">Results</button>");
    const outlineTool = extractToolView(markup, "activeTabOutline");
    expect(outlineTool).toContain('class="plan-node-inspector"');
    expect(markup.match(/class="plan-node-inspector"/g)).toHaveLength(1);
  });

  test("renders two independent columns with their own tablists and one layout separator", () => {
    const leftSession = withPage(session(
      "session-left",
      { root: "file", file: fileRoute("schema") },
    ), "schema", PARQUET_PAGES.schema);
    const rightSession = session(
      "session-right",
      { root: "run", page: "summary" },
      mockQueryRun,
    );
    const panes: WorkspacePaneBinding[] = [
      pane("pane-1", leftSession),
      pane("pane-2", rightSession),
    ];
    const layout: WorkspaceSplitNode = {
      kind: "split",
      id: "split-1",
      orientation: "vertical",
      ratio: 50,
      first: { kind: "pane", paneId: "pane-1" },
      second: { kind: "pane", paneId: "pane-2" },
    };
    const markup = renderWorkbench(panes, layout, "pane-2");

    expect(markup.match(/role="tablist"/g)).toHaveLength(4);
    expect(markup.match(/data-workspace-tab=/g)).toHaveLength(2);
    // Two Editor tabpanels plus the active Run Result Tool. File-only
    // Evidence and Preview are not mounted for an active Run Tab.
    expect(markup.match(/role="tabpanel"/g)).toHaveLength(3);
    expect(
      markup.match(/<section[^>]*class="workspace-column [^"]*" role="region"/g),
    ).toHaveLength(2);
    expect(markup.match(/class="workspace-split-divider[^"]*"/g)).toHaveLength(1);
    expect(markup.match(/class="inspection-session-outline shared-tab-outline__tree"/g)).toHaveLength(1);
    expect(markup).not.toContain('class="inspection-session-outline__toggle"');
    expect(markup).toContain('id="shared-active-tab-outline"');
    expect(markup).toContain('aria-controls="workbench-tool-view-activeTabOutline"');
    expect(markup).toContain('aria-label="Workspace column 1"');
    expect(markup).toContain('aria-label="Workspace column 2"');
    expect(markup).toContain("Execution Run");
    // The left column's Schema page is account cards, its tree one of them.
    expect(markup).toContain('class="account-card is-schema is-body-fields" aria-label="Parquet schema"');
    expect(markup).toContain('role="tree" aria-label="Parquet schema"');
    expect(markup).not.toContain(">Compare<");
  });

  test("assigns one scroll owner for flowed and filled inspection routes", () => {
    const overviewMarkup = renderWorkbench(
      [pane("pane-overview", session("session-overview", {
        root: "file",
        file: fileRoute(),
      }))],
      { kind: "pane", paneId: "pane-overview" },
    );
    const resultsMarkup = renderWorkbench(
      [pane("pane-results", session(
        "session-results",
        { root: "run", page: "results" },
        mockQueryRun,
      ))],
      { kind: "pane", paneId: "pane-results" },
    );
    const rowGroupMarkup = renderWorkbench(
      [pane("pane-row-group", withPage(session("session-row-group", page("row-group:0")),
        "row-group:0", PARQUET_PAGES.rowGroup0))],
      { kind: "pane", paneId: "pane-row-group" },
    );
    const plansMarkup = renderWorkbench(
      [pane("pane-plans", session(
        "session-plans",
        { root: "run", page: "plans" },
        mockQueryRun,
      ))],
      { kind: "pane", paneId: "pane-plans" },
    );

    expect(overviewMarkup).toContain('class="session-page-scroll is-flow"');
    // Every Account Grid page flows: its cards own their heights, so the route
    // reserves no track for any one of them to stretch into. Only the two
    // surfaces ADR-0075 exempts still fill.
    expect(rowGroupMarkup).toContain('class="session-page-scroll is-flow"');
    expect(resultsMarkup).toContain('class="session-page-scroll is-flow"');
    // The filling table on the Results route belongs to the Run Result Tool
    // View, which is where the rows live — not to the Editor.
    expect(resultsMarkup).toContain('class="virtual-table is-fill"');
    expect(plansMarkup).toContain('class="session-page-scroll is-fill"');
  });

  test("keeps bounded result cells in the Run Result Tool instead of the Editor", () => {
    const fullSql = [
      "SELECT vendor_id, pickup_at, passenger_count, trip_distance, fare_amount, payment_type",
      "FROM data",
      "WHERE pickup_at >= timestamp '2025-01-01'",
      "ORDER BY pickup_at DESC",
    ].join("\n");
    const query = { ...mockQueryRun, sql: fullSql };
    const markup = renderWorkbench(
      [pane("pane-results", session(
        "session-results",
        { root: "run", page: "results" },
        query,
      ))],
      { kind: "pane", paneId: "pane-results" },
    );
    const runResultTool = extractToolView(markup, "runResult");
    expect(runResultTool).toContain('class="virtual-table is-fill"');
    expect(runResultTool).toContain("This Run snapshot");
    expect(runResultTool).toContain('class="data-tool-view__context"');
    expect(runResultTool).toContain("Run result context");
    expect(runResultTool).toContain(mockQueryRun.runId);
    expect(runResultTool).toContain("SQL");
    expect(runResultTool).toContain('class="data-tool-view__sql-scroll"');
    expect(runResultTool).toContain('role="region" aria-label="SQL" tabindex="0"');
    expect(runResultTool).toContain('<code class="sql-highlighted-code__tokens">');
    expect(runResultTool).toContain(
      '<span class="sql-token sql-token--keyword">SELECT</span>',
    );
    expect(runResultTool).toContain(
      '<span class="sql-token sql-token--identifier">vendor_id</span>',
    );
    expect(runResultTool).toContain(
      '<span class="sql-token sql-token--keyword">DESC</span>',
    );
    expect(markup.replace(runResultTool, "")).not.toContain('class="virtual-table is-fill"');
    expect(markup).toContain('data-workbench-dock-tab-view="runResult"');
    expect(markup).not.toContain('data-workbench-dock-tab-view="evidence"');
    expect(markup).not.toContain('data-workbench-dock-tab-view="preview"');
    // The Editor still says the rows are not its to hold, but as an account
    // whose coverage carries the reason rather than as a bare signpost — the
    // undeclared frame the Account Grid replaced.
    expect(markup).toContain("account-page run-results-page");
    expect(markup).toContain("not applicable");
    expect(markup).toContain("This Run&#x27;s rows are shown in the Run Result Tool View.");
    expect(markup).not.toContain('class="run-result-tool-bridge"');
  });

  test("keeps Results out of Run Summary navigation because the Tool owns it", () => {
    // Every plugin's Run uses the shared pages, and only the pages that Run
    // offers are navigable from its Summary.
    const providerId = BUNDLED_PLUGINS[0]!.declaration.providerId;
    const run: QueryRun = { ...mockQueryRun, providerId };
    const current = session("run-summary", { root: "run", page: "summary" }, run);
    if (current.tab.kind !== "run") throw new Error("Expected Run Tab");
    current.tab = { ...current.tab, producer: { workerGroupId: providerId,
      entryReference: "entry-summary", epochReference: "entry-summary:1" } };
    current.latestRun = null;
    const markup = renderWorkbench(
      [pane("pane-summary", current)],
      { kind: "pane", paneId: "pane-summary" },
    );
    // The Run's own readings carry the way in, so a destination is a metric
    // action label rather than a card in a separate entry row.
    expect(markup).toContain('class="kpi-strip overview-metric-strip"');
    const metrics = markup.slice(
      markup.indexOf('class="kpi-strip'),
      markup.indexOf("run-sql-evidence"),
    );

    expect(metrics).toMatch(/aria-label="Open [\d,]+ Plan artifacts"/);
    expect(metrics).toMatch(/aria-label="Open [\d,]+ retained Arrow batches"/);
    expect(metrics).not.toContain("Results");
    // The strip carries exactly the three Overview readings, so a Results
    // destination cannot reappear as a fourth cell beside them.
    expect(metrics.match(/class="kpi overview-metric/g)).toHaveLength(3);
    expect(extractSharedOutline(markup)).not.toContain(">Results</button>");
  });

  test("renders a Run Tab's Plans and Tool from its own snapshot without a Session QueryRun", () => {
    const providerId = BUNDLED_PLUGINS[0]!.declaration.providerId;
    const producer = { workerGroupId: providerId,
      entryReference: "entry-private", epochReference: "entry-private:1" };
    const run: QueryRun = { ...mockQueryRun, providerId };
    const current = session("run-private", { root: "run", page: "plans" }, run);
    if (current.tab.kind !== "run") throw new Error("Expected Run Tab");
    current.tab = { ...current.tab, producer };
    current.latestRun = null;
    const markup = renderWorkbench([pane("pane-private", current)],
      { kind: "pane", paneId: "pane-private" });
    expect(markup).toContain("Plan evidence");
    expect(markup).toContain("shared-tab-outline__plan-inspector");
    expect(markup).toContain("Run result context");
    expect(markup).toContain('aria-label="Run result rows"');
  });

  test("reads a File Tab's Latest producer-tagged Run evidence through the shared Evidence", () => {
    const providerId = BUNDLED_PLUGINS[0]!.declaration.providerId;
    const run: QueryRun = { ...mockQueryRun, providerId };
    const current = session("file-private", { root: "query" });
    current.latestRun = run;
    const markup = renderWorkbench([pane("pane-private-file", current)],
      { kind: "pane", paneId: "pane-private-file" });
    expect(markup).toContain("Latest successful Run");
    expect(markup).toContain(mockQueryRun.runId);
    expect(markup).toContain("Output rows");
  });

  test("keeps Run navigation out of a File Tab while the separate Evidence Tool may restate its Latest Run", () => {
    const current = session(
      "session-with-prior-run",
      { root: "query" },
      mockQueryRun,
    );
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );
    const outline = extractSharedOutline(markup);
    const previewTool = extractToolView(markup, "preview");
    const evidence = extractEvidenceTool(markup);

    expect(outline).toBeDefined();
    expect(outline).not.toContain("Latest Run");
    expect(outline).not.toContain(">Run</span>");
    expect(outline).not.toContain("Summary");
    expect(outline).not.toContain("Plans");
    expect(previewTool).toContain("No preview open");
    expect(markup).toContain('data-workbench-dock-tab-view="evidence"');
    expect(markup).toContain('data-workbench-dock-tab-view="preview"');
    expect(markup).not.toContain('data-workbench-dock-tab-view="runResult"');
    expect(markup).toContain(mockQueryRun.runId);
    expect(markup).toContain("This Tool View restates existing typed Session and Run facts.");

    // The Tool speaks the middle page's grammar in the Panel's own form
    // (ADR-0108): one identity line about the Tab, then three ledger groups
    // that each declare their coverage and their origin the way a card does.
    expect(evidence).toContain('class="evidence-strip__identity');
    expect(evidence).toContain('<span class="eyebrow">File Tab</span>');
    expect(evidence.match(/class="evidence-strip__group /g) ?? []).toHaveLength(3);
    expect(evidence).toContain('<span class="evidence-strip__title">Source</span>');
    expect(evidence).toContain('<span class="evidence-strip__title">Session</span>');
    expect(evidence).toContain(
      '<span class="evidence-strip__title">Latest successful Run</span>',
    );
    expect(evidence.match(/account-chip--provenance/g) ?? []).toHaveLength(3);
    expect(evidence).toContain(mockQueryRun.runId);
    // The notice is a footnote line now — no dashed boundary block, and no
    // table footer either.
    expect(evidence).toContain(
      '<p class="evidence-strip__note">This Tool View restates existing typed Session and Run facts. It owns no evidence, history, native I/O, or shell process.</p>',
    );
    // A Panel is not a page: the page form's frames stay out of it, and the
    // File Tab's magnitudes stay on the page that owns them.
    expect(evidence).not.toContain("account-card");
    expect(evidence).not.toContain("account-page");
    expect(evidence).not.toContain("account-boundary");
    expect(evidence).not.toContain("overview-metric");
  });

  test("states the Evidence Run account as not applicable when no Run was captured", () => {
    const current = session("session-without-run", { root: "query" });
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );
    const evidence = extractEvidenceTool(markup);

    // No Run means no rows, so the group is its head: it states its reason in
    // the chip rather than in prose, and takes the whole strip because that
    // reason is a sentence.
    expect(evidence).toContain('class="evidence-strip__group is-data is-none"');
    expect(evidence).toContain(
      "not applicable · No successful Run is captured for this Session.",
    );
    const runGroup = evidence.slice(
      evidence.indexOf('class="evidence-strip__group is-data is-none"'),
    );
    expect(runGroup.slice(0, runGroup.indexOf("</section>"))).not.toContain("<table");
    // A group that renders no rows reports no reading, so it names no origin.
    expect(evidence.match(/account-chip--provenance/g) ?? []).toHaveLength(2);
    expect(evidence).not.toContain("observed read");
    // The two accounts that do hold evidence are untouched by the absence.
    expect(evidence).toContain('<span class="evidence-strip__title">Source</span>');
    expect(evidence).toContain('<span class="evidence-strip__title">Session</span>');
    expect(evidence).toContain('<span class="account-chip account-chip--coverage is-settled">complete · 3</span>');
  });

  test("labels Query as single-file and maps data to the active file Revision", () => {
    const current = session("session-single-file-query", { root: "query" });
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );
    const binding = markup.match(
      /<div class="query-source-binding"[\s\S]*?<\/div>/,
    )?.[0];

    expect(markup).toContain('role="heading" aria-level="2">Single-file query</span>');
    expect(binding).toBeDefined();
    expect(binding).toContain("Table binding");
    expect(binding).toContain("<code>data</code>");
    expect(binding).toContain(mockOverview.sourceName);
    expect(binding).toContain("Current file Revision");
    expect(binding).toContain(
      `aria-label="Table data represents the current file ${mockOverview.sourceName}"`,
    );
  });

  test("lists the document's own pages in the Outline and marks the current one", () => {
    const current = withPage(session("session-schema", page("schema")), "schema", PARQUET_PAGES.schema);
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );
    const outline = extractSharedOutline(markup);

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
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );
    const outline = extractSharedOutline(markup);

    // The listed page opens its ancestry, and is the location.
    expect(outline).toContain('aria-label="Collapse File"');
    expect(outline).toContain('aria-label="Collapse Row Groups · 12"');
    expect(outline).toMatch(/aria-current="location"[^>]*>[\s\S]*?>Row Group #0/);
    expect(outline).toContain(">Row Group #11");
    // The Schema node was not listed, so it shows no children.
    expect(outline).toContain('aria-label="Expand Schema · 13"');
  });

  test("derives breadcrumbs from the page's own trail", () => {
    const current = withPage(session("session-rg", page("row-group:0")), "row-group:0", PARQUET_PAGES.rowGroup0);
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );
    const breadcrumbs = extractBreadcrumbs(markup);

    expect(breadcrumbs).toContain(mockOverview.sourceName);
    expect(breadcrumbs).toContain("Row Groups");
    expect(breadcrumbs).toContain("Row Group #0");
    expect(breadcrumbs).toContain("is-tone-file");
    expect(breadcrumbs).toContain("is-tone-page");
    expect(breadcrumbs).toMatch(/aria-current="page"[\s\S]*?Row Group #0/);
  });

  test("keeps trail entries that name no page this Session knows as text", () => {
    const pageOne = withPage(session("session-page-trail", page("page:0:0:1")), "page:0:0:1", PARQUET_PAGES.page001);
    const buttons = (current: InspectionSessionBinding) => {
      const breadcrumbs = extractBreadcrumbs(renderWorkbench(
        [pane("pane-1", current)],
        { kind: "pane", paneId: "pane-1" },
      ));
      return [...breadcrumbs.matchAll(/<button\b[\s\S]*?<\/button>/g)].map(([button]) => button);
    };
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

  test("leaves Workbench-owned Revision and Run breadcrumbs interactive", () => {
    const formats = createReducedFormatFrontendsForTest({
      declared: ["parquet.recognize", "parquet.open"],
    });
    const routes = [
      session("reduced-revision-breadcrumb", { root: "revision" }),
      session(
        "reduced-run-breadcrumb",
        { root: "run", page: "summary" },
        mockQueryRun,
      ),
    ];

    for (const current of routes) {
      const markup = renderWorkbench(
        [pane(`pane-${current.tab.tabId}`, current)],
        { kind: "pane", paneId: `pane-${current.tab.tabId}` },
        `pane-${current.tab.tabId}`,
        null,
        null,
        false,
        false,
        formats,
      );
      const breadcrumbs = extractBreadcrumbs(markup);

      expect(breadcrumbs).toContain('<button type="button"');
      expect(breadcrumbs).toContain('aria-current="page"');
    }
  });

  test("presents a projected table block as one bounded, sortable table in its account", () => {
    const current = withPage(session("session-column-chunks", page("row-group:0")), "row-group:0",
      PARQUET_PAGES.rowGroup0);
    const markup = renderWorkbench(
      [pane("pane-column-chunks", current)],
      { kind: "pane", paneId: "pane-column-chunks" },
    );

    expect(markup).toContain('class="account-card is-schema is-body-collection is-wide" aria-label="Column Chunks"');
    expect(markup).toContain('role="table" aria-label="Column Chunks"');
    expect(markup).toContain('class="account-chip account-chip--coverage is-settled">complete · 15</span>');
    expect(markup).toContain('aria-label="Sort current window by Column path"');
    expect(markup).toContain('aria-label="Sort current window by Data offset"');
    // Each Column Chunk is a link to its own deferred page.
    expect(markup).toContain('class="document-link is-deferredPage" aria-label="Open vendor_id"');
  });

  test("gives every standard panel header the shared disclosure contract", () => {
    // The Plan pane is one of the two surfaces ADR-0075 exempts on principle,
    // so it is where a standard Panel header still lives: every evidence page
    // is an Account Grid, whose cards declare coverage instead.
    const current = session(
      "session-panel-disclosures",
      { root: "run", page: "plans" },
      mockQueryRun,
    );
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );
    const headerCount = markup.match(/class="panel__header(?: |")/g)?.length ?? 0;
    const disclosureCount = markup.match(/data-panel-disclosure="true"/g)?.length ?? 0;

    expect(headerCount).toBeGreaterThan(0);
    expect(disclosureCount).toBe(headerCount);
    expect(markup.match(/aria-expanded="true"/g)?.length ?? 0).toBeGreaterThanOrEqual(headerCount);
    for (const bodyId of [...markup.matchAll(/data-panel-disclosure="true"[^>]*aria-controls="([^"]+)"/g)].map((match) => match[1])) {
      expect(markup).toContain(`id="${bodyId}"`);
    }
  });

  test("hands a page's rows to the Preview Tool, which reads them only on request", () => {
    const routes: Array<[string, DocumentOperationRef | null]> = [
      ["overview", null],
      ["row-group:0", PARQUET_PAGES.rowGroup0],
      ["column-chunk:0:0", PARQUET_PAGES.columnChunk00],
      ["page:0:0:1", PARQUET_PAGES.page001],
    ];
    for (const [pageId, load] of routes) {
      const current = session(`session-rows-${pageId}`, page(pageId));
      if (load !== null) withPage(current, pageId, load);
      const markup = renderWorkbench(
        [pane(`pane-rows-${pageId}`, current)],
        { kind: "pane", paneId: `pane-rows-${pageId}` },
      );
      const editor = extractEditorHost(markup);
      const previewTool = extractToolView(markup, "preview");
      // The page keeps a pointer card; the rows themselves are the Tool's.
      expect(editor).toContain("read into the Preview Tool on request");
      expect(editor).not.toContain('role="grid"');
      expect(previewTool).toContain("Preview this page");
      expect(previewTool).toMatch(/<button type="button" class="document-action">Read [^<]+<\/button>/);
      expect(previewTool).not.toContain('role="grid"');
    }

    const reading = session("session-rows-reading", page());
    reading.ui.busy = "preview";
    const readingTool = extractToolView(renderWorkbench(
      [pane("pane-rows-reading", reading)],
      { kind: "pane", paneId: "pane-rows-reading" },
    ), "preview");
    expect(readingTool).toMatch(/<button type="button" class="document-action" disabled="">Read /);
  });

  test("replaces a route whose Open cannot be requested while explaining why", () => {
    const formats = createReducedFormatFrontendsForTest({ declared: [] });
    const markup = renderWorkbench(
      [pane("pane-no-open", session("no-open", page("schema")))],
      { kind: "pane", paneId: "pane-no-open" },
      "pane-no-open",
      null,
      null,
      false,
      false,
      formats,
    );

    expect(markup).toContain('data-format-function-id="parquet.open"');
    expect(markup).toContain("No installed Worker declares this format function.");
    expect(markup).toContain('data-callability="notDeclared"');
    expect(markup).not.toContain('class="account-page');
  });

  test("keeps a page whose read the producer cannot serve, explaining it instead of offering it", () => {
    const formats = createReducedFormatFrontendsForTest({
      declared: ["parquet.recognize", "parquet.open"],
    });
    const render = (current: InspectionSessionBinding) => renderWorkbench(
      [pane(`pane-${current.tab.tabId}`, current)],
      { kind: "pane", paneId: `pane-${current.tab.tabId}` },
      `pane-${current.tab.tabId}`,
      null,
      null,
      false,
      false,
      formats,
    );
    // A listed page the Open-only Worker cannot project.
    const schema = render(session("reduced-schema", page("schema")));
    expect(schema).not.toContain("format-function-unavailable");
    expect(schema).toContain('class="account-page');
    expect(schema).toContain("not served now");
    expect(schema).toContain("The plugin that opened this Session cannot serve this read now.");
    expect(schema).not.toContain('<button type="button" class="document-action">Read</button>');

    // The landing page still reads nothing, and offers no Preview read.
    const overview = render(session("reduced-overview", page()));
    const editor = extractEditorHost(overview);
    expect(editor).toContain("Open account");
    expect(editor).toContain("not served now");
    const previewTool = extractToolView(overview, "preview");
    expect(previewTool).toContain("The plugin that opened this Session cannot serve this read now.");
    expect(previewTool).not.toContain('class="document-action"');

    // An already projected page keeps its evidence; its explicit live read
    // (the Page detail link) still leads to a page that explains itself.
    const pageOne = withPage(session("reduced-page", page("page:0:0:1")), "page:0:0:1", PARQUET_PAGES.page001);
    const pageMarkup = render(pageOne);
    expect(pageMarkup).toContain("Page identity");
    expect(pageMarkup).toContain('aria-label="Open Page #1 detail"');
  });

  test("keeps a custom block's own renderer on the landing page", () => {
    const markup = renderWorkbench(
      [pane("pane-quick-look", session("session-quick-look", page()))],
      { kind: "pane", paneId: "pane-quick-look" },
    );
    const editor = extractEditorHost(markup);
    // The Quick Look block is drawn by the producer's renderer, inside the
    // one Document page, before the page's facts.
    expect(editor).toContain('class="document-custom" data-custom-kind="parquet.quick-look" data-page-id="overview"');
    expect(editor.indexOf("parquet.quick-look")).toBeLessThan(editor.indexOf('aria-label="Source"'));
  });

  test("gates managed Query without changing Run", () => {
    const queryFormats = createReducedFormatFrontendsForTest({
      declared: ["parquet.recognize", "parquet.open"],
    });
    const queryMarkup = renderWorkbench(
      [pane("pane-reduced-query", session("reduced-query", { root: "query" }))],
      { kind: "pane", paneId: "pane-reduced-query" },
      "pane-reduced-query",
      null,
      null,
      false,
      false,
      queryFormats,
    );
    expect(queryMarkup).toContain('data-format-function-id="parquet.query"');
    expect(queryMarkup).not.toContain("query-editor-panel");
    expect(queryMarkup).not.toContain('data-data-action="run"');

    const runMarkup = renderWorkbench(
      [pane("pane-reduced-run", session(
        "reduced-run",
        { root: "run", page: "summary" },
        mockQueryRun,
      ))],
      { kind: "pane", paneId: "pane-reduced-run" },
      "pane-reduced-run",
      null,
      null,
      false,
      false,
      queryFormats,
    );
    expect(runMarkup).not.toContain("format-function-unavailable");
    expect(runMarkup).toContain("run-summary");
  });

  test("drills from a Column Chunk into its physical Pages", () => {
    const current = withPage(session("session-pages", page("column-chunk:0:0")), "column-chunk:0:0",
      PARQUET_PAGES.columnChunk00);
    const markup = renderWorkbench(
      [pane("pane-pages", current)],
      { kind: "pane", paneId: "pane-pages" },
    );

    expect(markup).toContain('aria-label="Physical Pages"');
    expect(markup).toContain("Dictionary Page");
    expect(markup).toContain("Data Page V2");
    expect(markup).toContain('class="document-link is-deferredPage" aria-label="Open Page #0"');
    expect(markup).toContain('class="document-link is-deferredPage" aria-label="Open Page #1"');
  });

  test("shows a Page's ancestry, facts and the rows window read into the Preview Tool", () => {
    const current = withPage(session("session-page-preview", page("page:0:0:1")), "page:0:0:1", PARQUET_PAGES.page001);
    const pageRows = { functionId: "parquet.preview",
      request: { scope: { column: 0, kind: "page", page: 1, rowGroup: 0 } } };
    current.document = { ...current.document, preview: previewSlot("page:0:0:1", "Logical rows of this Page", pageRows) };
    const markup = renderWorkbench(
      [pane("pane-page-preview", current)],
      { kind: "pane", paneId: "pane-page-preview" },
    );
    const breadcrumbs = extractBreadcrumbs(markup);
    const previewTool = extractToolView(markup, "preview");
    const previewRail = previewTool.slice(
      previewTool.indexOf('class="data-tool-frame__rail"'),
      previewTool.indexOf('class="data-tool-frame__separator"'),
    );

    expect(breadcrumbs).toContain("Row Group #0");
    expect(breadcrumbs).toContain("vendor_id");
    expect(breadcrumbs).toContain("Page #1");
    expect(markup).toContain("Page identity");
    expect(markup).toContain("Parquet Offset Index");
    // The window is the Tool's: its scope, bounds, notes and provenance
    // columns are the plugin's own words, and positions are not rows.
    expect(previewTool).toContain("<strong>Data preview</strong>");
    expect(previewTool).toContain('aria-label="Preview context"');
    expect(previewRail).toContain("Logical rows of this Page");
    expect(previewRail).toContain("Page-to-row mapping from the Parquet Offset Index.");
    expect(previewRail).toContain(mockOverview.sourceRevision);
    expect(previewTool).toContain('aria-label="Sort current window by Page row"');
    expect(previewTool).toContain('aria-label="Sort current window by vendor_id"');
    expect(previewTool).toContain('aria-label="Close preview"');
    // The page states where its rows went instead of drawing them.
    expect(extractEditorHost(markup)).toContain("shown in the Preview Tool");
  });

  test("reads Page detail as its own page, with physical entries in their Tool", () => {
    const current = withPage(session("session-page-detail", page("page-detail:0:0:1")), "page-detail:0:0:1",
      PARQUET_PAGES.pageDetail001);
    const markup = renderWorkbench(
      [pane("pane-page-detail", current)],
      { kind: "pane", paneId: "pane-page-detail" },
    );
    const editor = extractEditorHost(markup);
    const physicalTool = extractToolRegion(markup, "physicalEntries");

    expect(editor).toContain("Page header");
    expect(editor).toContain("On-disk Page payload");
    expect(editor).toContain("Codec-decoded Page payload layout");
    // Decoded entries are physical evidence: the page points at their Tool.
    expect(editor).toContain("shown in the Physical entries Tool");
    expect(markup).toContain('data-workbench-dock-tab-view="physicalEntries"');
    expect(physicalTool).toContain("Decoded physical entries");
    expect(physicalTool).toContain("Page #1 detail");
    expect(extractBreadcrumbs(markup)).toContain("Detail");
  });

  test("implements local roving keyboard navigation for Workbench Tabs", () => {
    expect(nextWorkbenchTabIndex("ArrowLeft", 0, 3)).toBe(2);
    expect(nextWorkbenchTabIndex("ArrowRight", 2, 3)).toBe(0);
    expect(nextWorkbenchTabIndex("Home", 2, 3)).toBe(0);
    expect(nextWorkbenchTabIndex("End", 0, 3)).toBe(2);
    expect(nextWorkbenchTabIndex("Enter", 1, 3)).toBeNull();
  });

  test("disables closing a Tab whose Session query is running", () => {
    const current = session("session-running", { root: "query" });
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
      "pane-1",
      current.tab.sessionId,
    );
    const closeButton = markup.match(
      /<button type="button" class="workbench-tab__close"[\s\S]*?<\/button>/,
    )?.[0];

    expect(closeButton).toBeDefined();
    expect(closeButton).toContain("disabled");
    expect(closeButton).toContain("Wait for the current read or query");
  });

  test("accepts source-opening entry points while a query is running so native can queue them", () => {
    const current = session("session-running", { root: "query" });
    const root: WorkspaceRootBinding = {
      kind: "localDirectory",
      rootId: "opaque-root",
      displayName: "Data",
      displayPath: "/Users/test/Data",
      removing: false,
      entries: {
        status: "loaded",
        truncated: false,
        error: null,
        items: [{
          entryId: "opaque-entry",
          structuralKind: "file",
          recognition: { status: "candidate", targetKind: "parquet" },
          name: "events.parquet",
          relativeDisplayPath: "events.parquet",
          children: null,
        }],
      },
    };
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
      "pane-1",
      current.tab.sessionId,
      root,
    );
    const openFolderButton = markup.match(
      /<button id="workspace-open-folder-button"[\s\S]*?<\/button>/,
    )?.[0];
    const explorerFileButton = markup.match(
      /<button type="button" class="workspace-explorer-entry is-file"[\s\S]*?<\/button>/,
    )?.[0];

    expect(markup).toContain('class="command-center"');
    expect(markup).not.toContain("Open Parquet file…");
    expect(openFolderButton).not.toContain("disabled");
    expect(markup).not.toContain('class="activity-bar__item is-command"');
    expect(explorerFileButton).not.toContain("disabled");
    expect(explorerFileButton).toContain('draggable="true"');
  });

  test("keeps categorized Session failures visible on their owning Tab", () => {
    const current = session("session-error", { root: "query" });
    current.ui.error = "SQL planning failed";
    current.ui.errorCategory = "query";
    current.tab.hasError = true;

    const markup = renderWorkbench(
      [pane("pane-error", current)],
      { kind: "pane", paneId: "pane-error" },
    );

    expect(markup).toContain('class="workbench-tab__error"');
    expect(markup).toContain('data-error-category="query"');
    expect(markup).toContain("SQL planning failed");
    expect(markup).toContain("Dismiss");
  });
});

describe("a Run's evidence projection", () => {

  test("keeps target evidence in the Bottom Tool instead of duplicating it in Summary", () => {
    const current = session("session-run", { root: "run", page: "summary" }, mockQueryRun);
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );

    expect(markup).not.toContain("What this Run read");
    expect(markup).toContain("This Run snapshot");
    expect(markup).toContain(mockQueryRun.runId);
    expect(markup).toContain(mockOverview.sourceRevision);
  });

  test("still invents no binding when the Run carries none", () => {
    const current = session("session-run", { root: "run", page: "summary" }, {
      ...mockQueryRun,
      targetBinding: null,
    });
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );

    expect(markup).not.toContain("What this Run read");
  });

  test("keeps remote provenance and the cleartext warning on the immutable Run projection", () => {
    const current = session("session-remote-run", { root: "run", page: "summary" }, {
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
    });
    const markup = renderWorkbench(
      [pane("pane-remote-run", current)],
      { kind: "pane", paneId: "pane-remote-run" },
    );

    expect(markup).toContain('data-run-http-warning="true"');
    expect(markup).toContain("HTTP cleartext");
    expect(markup).toContain("Analytics remote");
    expect(markup).toContain("revision.analytics.7");
    expect(markup).toContain("Version-qualified");
    expect(markup).toContain("Remote requests");
    expect(markup).toContain("7 / 8");
  });
});

describe("a delivered Run stays readable through its own snapshot", () => {
  test("an older Run Tab renders its snapshot while the Session's Latest Run is newer", () => {
    const older = mockParquetPluginRun("run-older", { totalRows: 111 });
    const newer = mockParquetPluginRun("run-newer", { totalRows: 222 });
    const markup = renderWorkbench([pane("pane-older",
      runTabSession("session-older", older, "summary", newer))],
    { kind: "pane", paneId: "pane-older" });
    expect(markup).toContain("run-summary-page");
    expect(markup).toContain("111 fully drained output rows");
    expect(markup).not.toContain("222 fully drained output rows");
    expect(markup).toContain("Run result context");
    expect(markup).toContain('aria-label="Run result rows"');
  });

  test("the new-request default cannot redirect an existing Run Tab or its Result Tool", async () => {
    const run = mockParquetPluginRun("run-before-default-change");
    const { store, openOnlyProvider } = await twoParquetPluginStore();
    store.setDefaultPlugins({ parquet: "parquet-second" });
    const capabilities = store.getSnapshot().capabilities;
    expect(capabilities.frontendModule("parquetFile").descriptor.providerId).toBe(openOnlyProvider);
    const plans = renderWorkbench([pane("pane-default",
      runTabSession("session-default", run, "plans"))],
    { kind: "pane", paneId: "pane-default" }, undefined, null, null, false, false, capabilities);
    expect(plans).toContain("Plan evidence");
    expect(plans).toContain("Run result context");
    expect(plans).toContain('aria-label="Run result rows"');
    store.stop();
  });

  test("a lost Session keeps its Run Tab readable and navigable between retained pages", () => {
    const run = mockParquetPluginRun("run-lost");
    const current = runTabSession("session-lost", run, "summary");
    current.tab = { ...current.tab, presentation: { state: "lost",
      entryReference: "entry-session-lost", epochReference: "entry-session-lost:1",
      directoryRevision: "2" } };
    const markup = renderWorkbench([pane("pane-lost", current)],
      { kind: "pane", paneId: "pane-lost" });
    expect(markup).toContain("run-summary-page");
    expect(markup).not.toContain("session-lost__evidence");
    expect(markup).toMatch(/aria-label="Open [\d,]+ Plan artifacts"/);
    expect(markup).toContain('aria-label="Run result rows"');
    const plans = { root: "run" as const, page: "plans" as const };
    expect(lostSessionAllowsRoute("run", plans)).toBe(true);
    expect(lostSessionAllowsRoute("run", { root: "query" })).toBe(false);
    expect(lostSessionAllowsRoute("file", plans)).toBe(false);
    expect(lostSessionAllowsRoute("file", page("schema")))
      .toBe(false);
  });

  test("a Run without retained Plan or Arrow evidence explains its missing pages", () => {
    const run = mockParquetPluginRun("run-bounded", {
      planEvidence: { ...mockQueryRun.planEvidence, artifacts: [] },
      batches: [], totalBatches: 2,
    });
    expect(offeredRunPages(run)).toEqual(["summary"]);
    const markup = renderWorkbench([pane("pane-bounded",
      runTabSession("session-bounded", run, "summary"))],
    { kind: "pane", paneId: "pane-bounded" });
    expect(markup).toContain("this Run offers no Plans page");
    expect(markup).toContain("this Run offers no Arrow page");
    expect(markup).not.toMatch(/aria-label="Open [\d,]+ Plan artifacts"/);
    expect(markup).not.toMatch(/aria-label="Open [\d,]+ retained Arrow batches"/);
  });

});

describe("Explorer indentation and open-path highlighting", () => {
  const SECOND_FILE = "fhv_tripdata_2025-12.parquet";
  // The recorded Session's own folder, so its source is a discovered entry.
  const ROOT_PATH = mockOverview.sourcePath.slice(0, mockOverview.sourcePath.lastIndexOf("/"));

  function twoEntryRoot(): WorkspaceRootBinding {
    const fileEntry: WorkspaceEntryBinding = {
      entryId: "opaque-file",
      structuralKind: "file",
      recognition: { status: "candidate", targetKind: "parquet" },
      name: mockOverview.sourceName,
      relativeDisplayPath: mockOverview.sourceName,
      children: null,
    };
    const secondEntry: WorkspaceEntryBinding = {
      entryId: "opaque-second-file",
      structuralKind: "file",
      recognition: { status: "candidate", targetKind: "parquet" },
      name: SECOND_FILE,
      relativeDisplayPath: `warehouse/${SECOND_FILE}`,
      children: null,
    };
    return {
      kind: "localDirectory",
      rootId: "opaque-root",
      displayName: "Data",
      displayPath: ROOT_PATH,
      removing: false,
      entries: {
        status: "loaded",
        truncated: false,
        error: null,
        items: [fileEntry, secondEntry],
      },
    };
  }

  function backgroundTab(tabId: string): InspectionTabBinding {
    return {
      sessionId: "session-background",
      targetKind: "parquetFile",
      sourceName: SECOND_FILE,
      sourcePath: `${ROOT_PATH}/warehouse/${SECOND_FILE}`,
      sourceRevision: "rev · fhv:3b07",
      fileSize: mockOverview.fileSize,
      modifiedAt: mockOverview.modifiedAt,
      openedAt: mockOverview.modifiedAt,
      duplicateOrdinal: 1,
      presentation: { state: "live" as const },
      resourceReport: "notReported" as const,
      tabId,
      kind: "file",
      hasError: false,
      closing: false,
      route: { root: "file", file: fileRoute() },
      producer: null,
    };
  }

  /** One discovered file row, found by the name it shows. */
  function fileRowNamed(markup: string, name: string): string | undefined {
    return [...markup.matchAll(
      /<button type="button" class="workspace-explorer-entry is-file[^>]*>[\s\S]*?<\/button>/g,
    )].map((match) => match[0]).find((row) => row.includes(`>${name}</span>`));
  }

  test("indents a Workspace Root's direct children one level in from the Root row", () => {
    const root = twoEntryRoot();
    const markup = renderWorkbench(
      [{ id: "pane-1", tabs: [], activeTabId: null, activeSession: null, activeGeneration: null }],
      { kind: "pane", paneId: "pane-1" },
      "pane-1",
      null,
      root,
    );
    const fileRow = markup.match(
      /<div class="workspace-explorer-file workspace-explorer-tree__row"[^>]*style="[^"]*"/,
    )?.[0];

    // Depth 1, not depth 0 — a child row flush with its Root's own row gives
    // no visual evidence of the hierarchy at all. One level is the tree's
    // 8px step, `workbench.tree.indent`'s own default.
    expect(fileRow).toContain("--explorer-indent:8px");
  });

  test("keeps discovered file rows free of hover actions", () => {
    const markup = renderWorkbench(
      [{ id: "pane-1", tabs: [], activeTabId: null, activeSession: null, activeGeneration: null }],
      { kind: "pane", paneId: "pane-1" },
      "pane-1",
      null,
      twoEntryRoot(),
    );
    const fileRow = markup.match(
      /<div class="workspace-explorer-file workspace-explorer-tree__row"[\s\S]*?<\/div>/,
    )?.[0] ?? "";
    expect(fileRow).not.toContain("workspace-explorer-file__actions");
    expect(fileRow).not.toContain(`aria-label="Open ${mockOverview.sourceName}`);
    expect(fileRow).toContain('aria-keyshortcuts="Alt+Enter Shift+Enter"');
    expect(fileRow).toContain("Press Alt+Enter for a fresh tab or Shift+Enter for a fresh tab to the side.");
  });

  test("mounts only an overscanned window of a large discovered page", () => {
    const root: WorkspaceRootBinding = {
      ...twoEntryRoot(),
      entries: {
        status: "loaded",
        truncated: false,
        error: null,
        items: Array.from({ length: 100 }, (_, index) => ({
          entryId: `opaque-${index}`,
          structuralKind: "file" as const,
          recognition: { status: "checking" as const },
          name: `entry-${index}.parquet`,
          relativeDisplayPath: `entry-${index}.parquet`,
          children: null,
        })),
      },
    };
    const markup = renderWorkbench(
      [{ id: "pane-1", tabs: [], activeTabId: null, activeSession: null, activeGeneration: null }],
      { kind: "pane", paneId: "pane-1" },
      "pane-1",
      null,
      root,
    );

    // 100 rows of 22px: the scroll range is the row height's own arithmetic,
    // so a denser row shortens the range instead of stranding the listing.
    expect(markup).toContain(
      'class="workspace-explorer-tree__spacer" role="presentation" style="height:2200px;width:100%',
    );
    expect(markup.match(/workspace-explorer-file workspace-explorer-tree__row/g)?.length).toBeLessThan(20);
    expect(markup).toContain("entry-0.parquet");
    expect(markup).not.toContain("entry-99.parquet");
    expect(markup).not.toContain("opaque-0");
  });

  test("offers a failed page a retry that keeps what was already listed", () => {
    const root = twoEntryRoot();
    const markup = renderWorkbench(
      [{ id: "pane-1", tabs: [], activeTabId: null, activeSession: null, activeGeneration: null }],
      { kind: "pane", paneId: "pane-1" },
      "pane-1",
      null,
      {
        ...root,
        entries: {
          ...root.entries,
          status: "error",
          error: "Remote listing timed out",
          nextCursor: "opaque-cursor",
        },
      },
    );

    // Retrying the page that failed is not the same ask as listing the whole
    // location again, and only one of them throws away loaded entries. Both
    // stay on offer: a transient remote failure leaves its Cursor usable, and
    // one dropped by the failure does not.
    expect(markup).toContain(">Retry</button>");
    expect(markup).toContain(">Retry from start</button>");
    // The cursor's own control would be a second name for the same request.
    expect(markup).not.toContain("workspace-explorer__load-more");
    expect(markup).toContain("Remote listing timed out");
  });

  test("offers only a restart when a failure left no page to resume", () => {
    const root = twoEntryRoot();
    const markup = renderWorkbench(
      [{ id: "pane-1", tabs: [], activeTabId: null, activeSession: null, activeGeneration: null }],
      { kind: "pane", paneId: "pane-1" },
      "pane-1",
      null,
      {
        ...root,
        entries: { ...root.entries, status: "error", error: "Root unreadable" },
      },
    );

    expect(markup).toContain(">Retry from start</button>");
    expect(markup).not.toContain(">Retry</button>");
  });

  test("keeps a refreshing tree readable but stops it being acted on", () => {
    const root = twoEntryRoot();
    const markup = renderWorkbench(
      [{ id: "pane-1", tabs: [], activeTabId: null, activeSession: null, activeGeneration: null }],
      { kind: "pane", paneId: "pane-1" },
      "pane-1",
      null,
      { ...root, entries: { ...root.entries, status: "loading" } },
    );
    const rows = [...markup.matchAll(
      /<button type="button" class="workspace-explorer-entry is-file[^>]*>/g,
    )].map((match) => match[0]);

    // Every Entry reference on screen belongs to the generation the refresh is
    // replacing, so a click would ask about an Entry the native side forgot.
    expect(rows).toHaveLength(2);
    for (const row of rows) {
      expect(row).toContain('aria-disabled="true"');
      expect(row).toContain('draggable="false"');
    }
  });

  test("keeps a busy Load more standing rather than disabling it under the reader", () => {
    const root = twoEntryRoot();
    const markup = renderWorkbench(
      [{ id: "pane-1", tabs: [], activeTabId: null, activeSession: null, activeGeneration: null }],
      { kind: "pane", paneId: "pane-1" },
      "pane-1",
      null,
      {
        ...root,
        entries: { ...root.entries, status: "loading", nextCursor: "opaque-cursor" },
      },
    );

    // A disabled control hands the reader's focus to the document; an
    // aria-disabled one reports the same state and keeps their place.
    expect(markup).toContain('aria-disabled="true" aria-busy="true"');
    expect(markup).toMatch(/class="workspace-explorer__load-more"(?![^>]*\sdisabled)/);
    expect(markup).toContain("Loading more…");
    // Its own request already reports the work, so no second loading row.
    expect(markup).not.toContain("Loading entries…");
  });

  test("keeps a refreshing listing on screen instead of blanking it", () => {
    const root = twoEntryRoot();
    const markup = renderWorkbench(
      [{ id: "pane-1", tabs: [], activeTabId: null, activeSession: null, activeGeneration: null }],
      { kind: "pane", paneId: "pane-1" },
      "pane-1",
      null,
      { ...root, entries: { ...root.entries, status: "loading" } },
    );

    expect(markup).toContain(mockOverview.sourceName);
    expect(markup).toContain("Refreshing…");
    expect(markup).not.toContain("Loading entries…");
  });

  test("lets the keyboard reach the warning that the listing was capped", () => {
    const root = twoEntryRoot();
    const markup = renderWorkbench(
      [{ id: "pane-1", tabs: [], activeTabId: null, activeSession: null, activeGeneration: null }],
      { kind: "pane", paneId: "pane-1" },
      "pane-1",
      null,
      { ...root, entries: { ...root.entries, truncated: true } },
    );

    // It owns no control, but it reports a real limit on what the tree shows,
    // so arrow keys have to be able to land on it.
    expect(markup).toMatch(
      /class="workspace-explorer__state is-warning"[^>]*data-explorer-row-index="2"[^>]*tabindex="-1"/,
    );
    expect(markup).toContain("Listing cap reached at 2 entries");
  });

  test("tells assistive technology how large a virtualized listing really is", () => {
    const root: WorkspaceRootBinding = {
      ...twoEntryRoot(),
      entries: {
        status: "loaded",
        truncated: false,
        error: null,
        items: Array.from({ length: 100 }, (_, index) => ({
          entryId: `opaque-${index}`,
          structuralKind: "file" as const,
          recognition: { status: "checking" as const },
          name: `entry-${index}.parquet`,
          relativeDisplayPath: `entry-${index}.parquet`,
          children: null,
        })),
      },
    };
    const markup = renderWorkbench(
      [{ id: "pane-1", tabs: [], activeTabId: null, activeSession: null, activeGeneration: null }],
      { kind: "pane", paneId: "pane-1" },
      "pane-1",
      null,
      root,
    );

    // Fewer than twenty rows are mounted, so a reader told only what it can
    // see would hear a listing of twenty rather than one of a hundred.
    expect(markup).toContain('aria-posinset="1" aria-setsize="100"');
    expect(markup).toContain('aria-posinset="2" aria-setsize="100"');
  });

  test("keeps discovered sources visually stable while one activation is opening", () => {
    const markup = renderWorkbench(
      [{ id: "pane-1", tabs: [], activeTabId: null, activeSession: null, activeGeneration: null }],
      { kind: "pane", paneId: "pane-1" },
      "pane-1",
      null,
      twoEntryRoot(),
      false,
      true,
    );
    const rows = [...markup.matchAll(
      /<button type="button" class="workspace-explorer-entry is-file[^>]*>/g,
    )].map((match) => match[0]);

    expect(rows).toHaveLength(2);
    for (const row of rows) {
      expect(row).not.toContain("disabled");
      expect(row).toContain('draggable="true"');
    }
  });

  test("marks the active Tab's source with a strong highlight, not a dot", () => {
    const active = session("tab-active", { root: "file", file: fileRoute() });
    const pane: WorkspacePaneBinding = {
      id: "pane-1",
      tabs: [active.tab, backgroundTab("tab-background")],
      activeTabId: active.tab.tabId,
      activeSession: active,
      activeGeneration: null,
    };
    const markup = renderWorkbench(
      [pane],
      { kind: "pane", paneId: "pane-1" },
      "pane-1",
      null,
      twoEntryRoot(),
    );
    const fileRow = fileRowNamed(markup, mockOverview.sourceName);

    expect(fileRow).toContain("is-active-source");
    expect(fileRow).toContain('aria-current="true"');
    expect(fileRow).not.toContain("workspace-explorer-entry__open-dot");
  });

  test("marks a Tab open in the background with a subtle dot, not the active highlight", () => {
    const active = session("tab-active", { root: "file", file: fileRoute() });
    const pane: WorkspacePaneBinding = {
      id: "pane-1",
      tabs: [active.tab, backgroundTab("tab-background")],
      activeTabId: active.tab.tabId,
      activeSession: active,
      activeGeneration: null,
    };
    const markup = renderWorkbench(
      [pane],
      { kind: "pane", paneId: "pane-1" },
      "pane-1",
      null,
      twoEntryRoot(),
    );
    const backgroundRow = fileRowNamed(markup, SECOND_FILE);

    expect(backgroundRow).toContain("workspace-explorer-entry__open-dot");
    expect(backgroundRow).not.toContain("is-active-source");
    expect(backgroundRow).not.toContain('aria-current="true"');
  });

  test("highlights neither Tab affordance for a source that is not open anywhere", () => {
    const active = session("tab-active", { root: "file", file: fileRoute() });
    const markup = renderWorkbench(
      [pane("pane-1", active)],
      { kind: "pane", paneId: "pane-1" },
      "pane-1",
      null,
      twoEntryRoot(),
    );
    const closedRow = fileRowNamed(markup, SECOND_FILE);

    expect(closedRow).toBeDefined();
    expect(closedRow).not.toContain("is-active-source");
    expect(closedRow).not.toContain("workspace-explorer-entry__open-dot");
  });
});

function renderWorkbench(
  panes: WorkspacePaneBinding[],
  layout: WorkspaceSplitNode,
  activePaneId = panes[0]?.id ?? "pane-1",
  runningSessionId: string | null = null,
  workspaceRoot: WorkspaceRootBinding | null = null,
  browserPreview = false,
  rootSelectionInFlight = false,
  admittedFormatFunctions: FormatCapabilities = completeFormatFrontends,
) {
  return renderToStaticMarkup(
    <I18nProvider locale="en">
      <FormatFrontendProvider store={createFixedFormatCapabilityStore(admittedFormatFunctions)}>
        <ThemeProvider>
          <InspectorWorkbench
            generatorController={idleGeneratorController()}
            workspaceRoot={workspaceRoot}
            panes={panes}
            layout={layout}
            activePaneId={activePaneId}
            rootSelectionInFlight={rootSelectionInFlight}
            runningSessionIds={runningSessionId ? [runningSessionId] : []}
            error={null}
            errorCategory={null}
            browserPreview={browserPreview}
            workspaceActions={workspaceActions}
          />
        </ThemeProvider>
      </FormatFrontendProvider>
    </I18nProvider>,
  );
}

/** A Run Tab binding for one delivered, producer-tagged Run snapshot. */
function runTabSession(
  sessionId: string,
  run: QueryRun,
  page: RunRoutePage,
  latestRun: QueryRun = run,
): InspectionSessionBinding {
  if (!run.providerId) throw new Error("A Run Tab fixture needs its producer");
  const producer = { workerGroupId: run.providerId,
    entryReference: `entry-${sessionId}`, epochReference: `entry-${sessionId}:1` };
  const current = session(sessionId, { root: "run", page }, run);
  if (current.tab.kind !== "run") throw new Error("Expected a Run Tab");
  current.tab = { ...current.tab, producer, runId: run.runId };
  current.producer = producer;
  current.latestRun = latestRun;
  return current;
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

function pane(id: string, current: InspectionSessionBinding): WorkspacePaneBinding {
  return {
    id,
    tabs: [current.tab],
    activeTabId: current.tab.tabId,
    activeSession: current,
    activeGeneration: null,
  };
}

/** The File Route of one page of the recorded Parquet document; `overview` lands. */
function fileRoute(pageId = "overview"): FileRoute {
  return pageId === "overview"
    ? overviewFileRoute("parquetFile")
    : documentFileRoute("parquetFile", pageId, "overview");
}

function page(pageId = "overview"): Extract<InspectionRoute, { root: "file" }> {
  return { root: "file", file: fileRoute(pageId) };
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
  const sessionReference: InspectionSessionReference = {
    sessionId,
    targetKind: "parquetFile",
    sourceName: overview.sourceName,
    sourcePath: overview.sourcePath,
    sourceRevision: overview.sourceRevision,
    fileSize: overview.fileSize,
    modifiedAt: overview.modifiedAt,
    openedAt: overview.modifiedAt,
    duplicateOrdinal,
    presentation: { state: "live" },
    resourceReport: "notReported",
  };
  const tab: InspectionTabBinding = route.root === "run"
    ? {
        ...sessionReference,
        tabId: sessionId,
        kind: "run" as const,
        hasError: false,
        closing: false,
        route,
        runId: query?.runId ?? "run-test",
        producer: null,
      }
    : {
        ...sessionReference,
        tabId: sessionId,
        kind: "file" as const,
        hasError: false,
        closing: false,
        route,
        producer: null,
      };
  return {
    tab,
    route,
    document: documentView(overview),
    runSnapshot: route.root === "run" ? query : null,
    runPages: route.root === "run" && query ? offeredRunPages(query) : null,
    producer: null,
    latestRun: query,
    ui: {
      queryDraft: "SELECT * FROM data LIMIT 10",
      busy: null,
      error: null,
      errorCategory: null,
    },
    actions,
  };
}

/**
 * Stage one recorded page as the Session projected it. A page the document
 * does not list also records the descriptor the link to it carried, which
 * is what lets its route resolve.
 */
function withPage(
  current: InspectionSessionBinding,
  pageId: string,
  operation: DocumentOperationRef,
): InspectionSessionBinding {
  const projected = recordedPage(parquetDocument, operation, pageId);
  const listed = current.document.overview.document.pages.some((listedPage) => listedPage.id === pageId);
  current.document = {
    ...current.document,
    pages: { ...current.document.pages, [pageId]: { status: "loaded", page: projected } },
    descriptors: listed ? current.document.descriptors : {
      ...current.document.descriptors,
      [pageId]: { id: pageId, title: projected.title, breadcrumbs: projected.breadcrumbs, load: operation },
    },
  };
  return current;
}

/** Stage a page the reader opened whose projection is still being read. */
function withLoadingPage(
  current: InspectionSessionBinding,
  pageId: string,
  descriptor: { title: string; breadcrumbs: readonly string[]; load: DocumentOperationRef } | null,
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

describe("the Source Revision drill", () => {
  test("makes the identity bar's hash the way to the Revision page", () => {
    // ADR-0109. Inside the shell the hash is a control, because the shell is
    // the one host that can say where it leads. Outside it the header stays a
    // plain span, which is what keeps every format's presentation test able to
    // render an identity bar with nowhere to navigate to.
    const markup = renderWorkbench(
      [pane("pane-1", session(
        "session-1",
        { root: "file", file: fileRoute() },
      ))],
      { kind: "pane", paneId: "pane-1" },
    );
    expect(markup).toContain('aria-label="Open Revision"');
    expect(markup).toContain(`class="table-drill-link source-revision"`);
    expect(markup).toContain(mockOverview.sourceRevision);
  });

  test("renders the page, the breadcrumb and the Outline leaf at the Revision root", () => {
    const markup = renderWorkbench(
      [pane("pane-1", session("session-1", { root: "revision" }))],
      { kind: "pane", paneId: "pane-1" },
    );
    // `source › Revision`, the same shape as `source › Query`.
    const breadcrumbs = extractBreadcrumbs(markup);
    expect(breadcrumbs).toContain(mockOverview.sourceName);
    expect(breadcrumbs).toContain("Revision");
    expect(extractSharedOutline(markup)).toContain(">Revision</button>");
    // The page itself: its subject, and the four accounts it states.
    expect(markup).toContain("Source Revision");
    expect(markup).toContain("Local file stamp");
    expect(markup).toContain("What the Revision guards");
    // Its own level class, so the route can be styled without a new hook.
    expect(markup).toContain("is-level-revision");
    // The page names the hash rather than printing it as an address, so it
    // offers no drill back to itself.
    expect(markup).not.toContain('aria-label="Open Revision"');
  });
});

function extractBreadcrumbs(markup: string): string {
  const match = markup.match(/<nav class="structural-breadcrumbs"[\s\S]*?<\/nav>/);
  expect(match).toBeDefined();
  return match![0];
}

function extractSharedOutline(markup: string): string {
  const match = markup.match(
    /<nav class="inspection-session-outline shared-tab-outline__tree"[\s\S]*?<\/nav>/,
  );
  expect(match).toBeDefined();
  return match![0];
}

function extractToolView(markup: string, view: string): string {
  const match = markup.match(new RegExp(
    `<article[^>]*data-workbench-tool-view="${view}"[\\s\\S]*?<\\/article>`,
  ));
  expect(match).toBeDefined();
  return match![0];
}

/**
 * One Tool View's markup up to the next Tool View, for a Tool whose body
 * holds account cards (each an `<article>` that ends `extractToolView`).
 */
function extractToolRegion(markup: string, view: string): string {
  const start = markup.indexOf(`data-workbench-tool-view="${view}"`);
  expect(start).toBeGreaterThanOrEqual(0);
  const next = markup.indexOf("data-workbench-tool-view=", start + 1);
  return next < 0 ? markup.slice(start) : markup.slice(start, next);
}

/**
 * The Evidence Tool View's own markup.
 *
 * `extractToolView` cannot serve it: Evidence renders an Account Grid page
 * (ADR-0108) and an account card is itself an `<article>`, so that helper's
 * non-greedy close tag lands inside the first card. The Tool View markers bound
 * the region instead — Evidence runs to whichever view the Dock renders next.
 */
function extractEvidenceTool(markup: string): string {
  const start = markup.indexOf('data-workbench-tool-view="evidence"');
  expect(start).toBeGreaterThanOrEqual(0);
  const next = markup.indexOf('data-workbench-tool-view=', start + 1);
  return next < 0 ? markup.slice(start) : markup.slice(start, next);
}

/**
 * The Editor's own page, without the Tool Views docked around it.
 *
 * Both the middle page and the Evidence Tool are Account Grid pages now, so a
 * count of cards taken over the whole Shell counts both. The Editor host is the
 * one region the middle page renders into, and in the default layout the Bottom
 * Panel follows it.
 */
function extractEditorHost(markup: string): string {
  const start = markup.indexOf('class="workspace-center-stack"');
  expect(start).toBeGreaterThanOrEqual(0);
  const end = markup.indexOf('data-workbench-tool-region="bottomPanel"', start);
  return end < 0 ? markup.slice(start) : markup.slice(start, end);
}

function openingTab(
  over: Partial<import("../src/types").OpeningTabBinding> = {},
): import("../src/types").OpeningTabBinding {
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
    heldPhaseUnits: { completedUnits: 3, totalUnits: 8 },
    attempt: trackedOpenAttempt(), cancellable: true,
    failure: null, hasError: false, closing: false,
    ...over,
  };
}
