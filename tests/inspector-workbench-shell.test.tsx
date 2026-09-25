import { beforeAll, describe, expect, test } from "bun:test";
import { preloadDeferredPresentations } from "../src/components/workbench/deferredPresentations";
import { renderToStaticMarkup } from "react-dom/server";
import {
  InspectorWorkbench,
} from "../src/components/workbench/InspectorWorkbench";
import { nextWorkbenchTabIndex } from "../src/components/workbench/PaneNavigation";
import { I18nProvider } from "../src/i18n";
import {
  makeMockColumnChunks,
  makeMockParquetPageDetail,
  makeMockParquetPages,
  makeMockPaimonResourceVector,
  mockOverview,
  mockQueryResult,
  mockRowGroups,
} from "../src/mockData";
import { ThemeProvider } from "../src/theme";
import { parquetPluginCapabilities } from "../src/formats/frontend/parquetCapabilities";
import { BUNDLED_PARQUET_PLUGINS } from "../src/formats/frontend/plugins.generated";
import { idleGeneratorController } from "./generationFixtures";
import {
  browserPaimonAccountPage,
  browserPaimonCurrentRevisionRoot,
} from "../src/api/paimonBrowserFixtures";
import type {
  InspectionRoute,
  InspectionSessionBinding,
  InspectionSessionReference,
  InspectionTabBinding,
  InspectorActions,
  InspectorData,
  InspectorUiState,
  InspectorWorkspaceActions,
  OpenAttemptSnapshot,
  PluginRunSnapshot,
  ParquetFileRoute,
  ParquetInspectorData,
  PaimonTableRoute,
  PaimonInspectorActions,
  PaimonInspectorData,
  PaimonManifestEntry,
  PaimonManifestEntryPage,
  PaimonManifestPage,
  PaimonTableOverview,
  WorkspaceEntryBinding,
  WorkspacePaneBinding,
  WorkspaceRootBinding,
  WorkspaceSplitNode,
} from "../src/types";
import { fixtureReference } from "./paimonFixtureReferences";
import {
  paimonAccountRequestForRoute,
  paimonRoute,
  parquetRoute,
  parquetRoutePage,
  routeForPaimonBucketCoordinate,
  routeForPaimonDeletionVector,
  routeForPaimonIndexEntry,
} from "../src/workbench/inspectionRoute";
import {
  formatPaimonPartitionValues,
  paimonAccountPageKey,
} from "../src/workbench/paimonCurrentRevisionState";
import {
  FormatFrontendProvider,
  createReducedFormatFrontendsForTest,
  projectPaimonPreview,
  resolvePaimonChildFormat,
  type FormatCapabilities,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";
import { lostSessionAllowsRoute } from "../src/components/workbench/SessionRoute";
import { mockParquetPluginRun, twoParquetPluginStore } from "./pluginRunFixtures";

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

const actions: InspectorActions = {
  targetKind: "parquetFile",
  async pickFile() {},
  selectSection() {},
  async loadRowGroupPage() {},
  async selectRowGroup() {},
  async loadColumnChunkPage() {},
  selectColumn() {},
  async loadParquetPagePage() {},
  selectParquetPage() {},
  async loadParquetPageDetail() {},
  dismissPageDetail() {},
  async loadPreview() {},
  dismissPreview() {},
  updateQueryDraft() {},
  async runQuery() {},
  async loadQuickLook() {},
  expandQuickLook() {},
  setQuickLookHover() {},
  setQuickLookRowFilter() {},
};

const workspaceActions: InspectorWorkspaceActions = {
  async openFormat() {},
  async openFile() {},
  async openOrc() {},
  async openAvro() {},
  async openCsv() {},
  async openPaimonTable() {},
  async openIcebergTable() {},
  async openDeltaTable() {},
  async openHudiTable() {},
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
    const oldRun = session("query-source", { root: "run", page: "summary" }, mockQueryResult);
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
    // Three Start rows and eight target rows, every one a flat link.
    expect(markup.match(/class="workspace-welcome__link"/g) ?? [])
      .toHaveLength(11);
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
      root: "file", file: parquetRoute({ page: "overview" }),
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
      file: parquetRoute({ page: "overview" }),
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
    expect(markup).toContain("Observed from footer");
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
      file: parquetRoute({ page: "overview" }),
    });
    const right = session("session-right-while-opening", {
      root: "file",
      file: parquetRoute({ page: "schema" }),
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
  test("keeps the page and declares the waiting account pending during a structure read", () => {
    const cases = [
      {
        current: session("session-loading-row-groups", {
          root: "file",
          file: parquetRoute({ page: "row-groups" }),
        }),
        busy: "row-groups" as const,
        // The identity bar the loader used to take away with the page.
        subject: "Row groups",
        // The account still reading, and the question standing in for its body.
        waiting: 'aria-label="Row groups"',
        question: null,
      },
      {
        current: session("session-loading-columns", {
          root: "file",
          file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 0 }),
        }),
        busy: "columns" as const,
        subject: "Column Chunk #0",
        waiting: 'aria-label="Column chunk"',
        question: "Reading the requested Column Chunk metadata…",
      },
      {
        current: session("session-loading-pages", {
          root: "file",
          file: parquetRoute({ page: "page", rowGroup: 0, column: 0, parquetPage: 0 }),
        }),
        busy: "pages" as const,
        subject: "Page #0",
        waiting: 'aria-label="Physical Page"',
        question: "Reading the requested physical Page metadata…",
      },
    ];

    for (const { current, busy, subject, waiting, question } of cases) {
      current.ui.busy = busy;
      const markup = renderWorkbench(
        [pane("pane-1", current)],
        { kind: "pane", paneId: "pane-1" },
      );

      expect(markup).not.toContain('class="workbench-loading-state is-structure"');
      expect(markup).toContain('class="account-page__identity"');
      expect(markup).toContain(subject);
      expect(markup).toContain(waiting);
      expect(markup).toContain('class="account-chip account-chip--coverage is-pending">reading…');
      if (question) expect(markup).toContain(question);
      // A read still in flight has settled nothing, so no card may title itself
      // with the outcome its own chip is still waiting for.
      expect(markup).not.toContain("unavailable</span>");
      // The reason an empty table was ever worth replacing: it states a bound
      // the read never reached. A pending card states no rows at all.
      expect(markup).not.toContain('class="empty-table"');
    }
  });

  test("leaves a Paimon page whole while an Outline-driven manifest read runs", () => {
    // `manifests` is the one structure-read token no Account Grid card reads
    // from: the Bound Revision projection replaced that lane, and the Outline
    // still fetches it. Blanking the page for it cost the reader every
    // settled account and bought nothing.
    const current = paimonSession("session-loading-manifests", {
      root: "file",
      file: paimonRoute({ page: "manifests" }),
    });
    current.ui.busy = "manifests";
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );

    expect(markup).not.toContain('class="workbench-loading-state is-structure"');
    expect(markup).toContain("Manifest occurrences");
    expect(markup).toContain('class="account-chip account-chip--coverage is-settled">complete · 2');
    expect(markup).not.toContain("is-pending");
    // The Evidence rail is where a Session-wide read still reports itself.
    expect(markup).toContain("Reading bounded manifest evidence.");
  });

  // The same ADR-0075 clause reached by the other kind of absence: not a busy
  // token but a projection the Session does not hold. Each of these routes
  // carried its own copy of the same centred spinner, and each of them knows
  // enough to name its subject and declare exactly how absent the reading is.
  describe("a Paimon subject the Session has not read yet", () => {
    function paimonPage(
      route: InspectionRoute,
      mutate: (data: PaimonInspectorData) => void = () => {},
    ): string {
      const current = paimonSession("session-absent", route);
      mutate(current.data);
      return renderWorkbench(
        [pane("pane-1", current)],
        { kind: "pane", paneId: "pane-1" },
      );
    }

    test("names a data file the retained account page does not contain", () => {
      const markup = paimonPage(
        {
          root: "file",
          file: paimonRoute({
            page: "data-file",
            dataFileIdentityReference: fixtureReference("id-1"),
            dataFileName: "data-abc-0.parquet",
            fileReference: "df-0",
            within: null,
          }),
        },
        (data) => {
          const page = data.sessionProjection.currentRevisionPage;
          if (page?.kind !== "dataFileIdentities") throw new Error("identity page");
          page.items[0].dataFileIdentityReference = fixtureReference("id-somewhere-else");
        },
      );

      expect(markup).not.toContain('class="workbench-loading-state is-structure"');
      // The Route's retained display label is what the band has to work with,
      // and it is enough to say which file the reader asked about.
      expect(markup).toContain("data-abc-0.parquet");
      // A window that landed without this file is a settled reading about the
      // window, never a wait — this is the case a loading page always got wrong.
      expect(markup).toContain("the retained account page does not contain it");
      expect(markup).not.toContain("is-pending");
    });

    test("declares a nested arena pending while its walk is out", () => {
      for (const physical of [
        { kind: "orcFile" as const, page: { page: "stripes" as const } },
        { kind: "avroFile" as const, page: { page: "blocks" as const } },
      ]) {
        const markup = paimonPage(
          {
            root: "file",
            file: paimonRoute({
              page: "data-file",
              dataFileIdentityReference: fixtureReference("id-1"),
              fileReference: "df-orc-0",
              within: null,
              physical,
            }),
          },
          (data) => {
            data.nestedOrc = null;
            data.nestedAvro = null;
          },
        );

        expect(markup).not.toContain('class="workbench-loading-state is-structure"');
        expect(markup).toContain("Format-native structure");
        expect(markup).toContain('class="account-chip account-chip--coverage is-pending">reading…');
        expect(markup).toContain("Reading the requested format-native file metadata…");
      }
    });

    test("says a nested walk failed rather than leaving it reading forever", () => {
      const current = paimonSession("session-absent", {
        root: "file",
        file: paimonRoute({
          page: "data-file",
          dataFileIdentityReference: fixtureReference("id-1"),
          fileReference: "df-orc-0",
          within: null,
          physical: { kind: "orcFile", page: { page: "stripes" } },
        }),
      });
      current.data.nestedOrc = null;
      current.ui.error = "the ORC footer refused the walk";
      current.ui.errorCategory = "metadata";
      const markup = renderWorkbench(
        [pane("pane-1", current)],
        { kind: "pane", paneId: "pane-1" },
      );

      expect(markup).toContain("the ORC footer refused the walk");
      expect(markup).toContain('class="account-chip account-chip--coverage is-warning');
      expect(markup).not.toContain("is-pending");
      // A read that stopped has to reach a reader who was told to wait for it.
      expect(markup).toContain('role="alert"');
    });
  });

  test("keeps the ready Editor visible during an Outline-only Page load", () => {
    const current = session("session-outline-loading", {
      root: "file",
      file: parquetRoute({ page: "overview" }),
    });
    current.ui.busy = "outline-pages";
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );

    expect(markup).not.toContain('class="workbench-loading-state is-structure"');
    expect(markup).toContain("Observed from footer");
  });

  test("renders the Shell rails around an active Session", () => {
    const current = session("session-shell", {
      root: "file",
      file: parquetRoute({ page: "overview" }),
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
    expect(markup).toContain('aria-label="Browse 320 native Row Groups"');
    expect(markup).toContain('aria-label="Browse 12 physical leaf columns"');
    expect(markup).not.toContain("structure-entrypoints");
    expect(markup).toContain("codicon-symbol-structure");
    expect(markup).toContain("workbench-icon--rowGroup");
    expect(markup.match(/class="kpi__icon"/g)).toHaveLength(4);
    // The Overview's evidence is four account cards plus the Quick Look picture
    // it opens with, each declaring its own coverage — the group column the
    // shared ledger used to spend on labels is the card header now. Counted
    // over the Editor rather than the Shell: the Evidence Tool docked below is
    // an Account Grid page too (ADR-0108), and its three accounts are not the
    // Overview's.
    const editorHost = extractEditorHost(markup);
    expect(editorHost.match(/class="account-card /g)).toHaveLength(5);
    expect(editorHost.match(/account-chip--coverage/g)).toHaveLength(5);
    expect(markup).not.toContain("structure-ledger__group");
  });

  test("gives a Paimon table row its own activation and disclosure controls", () => {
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
          entryId: "opaque-table",
          structuralKind: "directory",
          recognition: { status: "candidate", targetKind: "paimon" },
          name: "pk_mor",
          relativeDisplayPath: "pk_mor",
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

    // Two controls, not one: clicking the row opens the table, and the chevron
    // still discloses the files underneath it.
    expect(markup).toContain('class="workspace-explorer-table__disclosure"');
    expect(markup).toContain('aria-label="Show the contents of pk_mor"');
    expect(markup).toContain('class="workspace-explorer-entry is-table"');
    expect(markup).toContain("pk_mor");
    expect(markup).toContain(">Paimon</span>");
    expect(markup).toContain(
      '<span class="workspace-explorer-entry__name" data-explorer-row-extent="">pk_mor</span><span class="workspace-explorer-table__badge">Paimon</span>',
    );
    expect(markup).not.toContain("opaque-table");
  });

  test("labels each discovered table directory with its native format", () => {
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
      displayName: "test-data",
      displayPath: "/Users/test/test-data",
      removing: false,
      entries: {
        status: "loaded",
        truncated: false,
        error: null,
        items: [
          {
            entryId: "opaque-paimon",
            structuralKind: "directory",
            recognition: { status: "candidate", targetKind: "paimon" },
            name: "append_only",
            relativeDisplayPath: "paimon/append_only",
            children: null,
          },
          {
            entryId: "opaque-delta",
            structuralKind: "directory",
            recognition: { status: "candidate", targetKind: "delta" },
            name: "table-with-dv-small",
            relativeDisplayPath: "delta/table-with-dv-small",
            children: null,
          },
          {
            entryId: "opaque-hudi",
            structuralKind: "directory",
            recognition: { status: "candidate", targetKind: "hudi" },
            name: "v6_nonpartitioned",
            relativeDisplayPath: "hudi/materialized/v6_nonpartitioned",
            children: null,
          },
        ],
      },
    };
    const markup = renderWorkbench(
      [pane],
      { kind: "pane", paneId: pane.id },
      pane.id,
      null,
      root,
    );

    expect(markup).toContain(
      '<span class="workspace-explorer-entry__name" data-explorer-row-extent="">append_only</span><span class="workspace-explorer-table__badge">Paimon</span>',
    );
    expect(markup).toContain(
      '<span class="workspace-explorer-entry__name" data-explorer-row-extent="">table-with-dv-small</span><span class="workspace-explorer-table__badge">Delta</span>',
    );
    expect(markup).toContain(
      '<span class="workspace-explorer-entry__name" data-explorer-row-extent="">v6_nonpartitioned</span><span class="workspace-explorer-table__badge">Hudi</span>',
    );
    expect(markup).toContain(
      "delta/table-with-dv-small\nOpen this Delta Lake table. Use the chevron to browse its files.",
    );
    expect(markup).toContain(
      "hudi/materialized/v6_nonpartitioned\nOpen this Hudi table. Use the chevron to browse its files.",
    );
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
      file: parquetRoute({ page: "overview" }),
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
    const first = session("session-a", { root: "file", file: parquetRoute({ page: "row-groups" }) });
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
      mockQueryResult,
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
    const leftSession = session(
      "session-left",
      { root: "file", file: parquetRoute({ page: "schema" }) },
    );
    const rightSession = session(
      "session-right",
      { root: "run", page: "summary" },
      mockQueryResult,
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
    // The left column's schema route is one wide account card, not a panel.
    expect(markup).toContain('class="account-card is-schema is-body-collection is-wide"');
    expect(markup).toContain("storage-type-tag");
    expect(markup).not.toContain(">Compare<");
  });

  test("assigns one scroll owner for flowed and filled inspection routes", () => {
    const overviewMarkup = renderWorkbench(
      [pane("pane-overview", session("session-overview", {
        root: "file",
        file: parquetRoute({ page: "overview" }),
      }))],
      { kind: "pane", paneId: "pane-overview" },
    );
    const resultsMarkup = renderWorkbench(
      [pane("pane-results", session(
        "session-results",
        { root: "run", page: "results" },
        mockQueryResult,
      ))],
      { kind: "pane", paneId: "pane-results" },
    );
    const rowGroupMarkup = renderWorkbench(
      [pane("pane-row-group", session("session-row-group", {
        root: "file",
        file: parquetRoute({ page: "row-group", rowGroup: 12 }),
      }))],
      { kind: "pane", paneId: "pane-row-group" },
    );
    const queryScanMarkup = renderWorkbench(
      [pane("pane-query-scan", session(
        "session-query-scan",
        { root: "run", page: "query-scan-account" },
        mockQueryResult,
      ))],
      { kind: "pane", paneId: "pane-query-scan" },
    );
    const plansMarkup = renderWorkbench(
      [pane("pane-plans", session(
        "session-plans",
        { root: "run", page: "plans" },
        mockQueryResult,
      ))],
      { kind: "pane", paneId: "pane-plans" },
    );

    expect(overviewMarkup).toContain('class="session-page-scroll is-flow"');
    // Every Account Grid page flows: its cards own their heights, so the route
    // reserves no track for any one of them to stretch into. Only the two
    // surfaces ADR-0075 exempts still fill.
    expect(rowGroupMarkup).toContain('class="session-page-scroll is-flow"');
    expect(queryScanMarkup).toContain('class="session-page-scroll is-flow"');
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
    const query = { ...mockQueryResult, sql: fullSql };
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
    expect(runResultTool).toContain(mockQueryResult.runId);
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
    // A Parquet Run is the producing plugin's private snapshot, and only the
    // pages that Run offers are navigable from its Summary.
    const providerId = BUNDLED_PARQUET_PLUGINS[0]!.declaration.providerId;
    const run: PluginRunSnapshot = {
      kind: "plugin", providerId, runId: mockQueryResult.runId,
      status: "completed", durationMs: mockQueryResult.durationMs,
      sql: mockQueryResult.sql, targetBinding: mockQueryResult.targetBinding,
      privateResult: mockQueryResult,
      offeredRunPageKeys: parquetPluginCapabilities.query!.offeredPages(mockQueryResult),
    };
    const route = { root: "run" as const, page: "plugin" as const, providerId, key: "summary" };
    const current = session("run-summary", { root: "run", page: "summary" }, mockQueryResult);
    if (current.tab.kind !== "run") throw new Error("Expected Run Tab");
    current.tab = { ...current.tab, route, producer: { workerGroupId: providerId,
      entryReference: "entry-summary", epochReference: "entry-summary:1" } };
    current.route = route;
    current.runSnapshot = run;
    current.runPages = run.offeredRunPageKeys;
    current.latestRun = run;
    current.data = { ...current.data, query: null };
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
    expect(metrics).toContain("No Paimon scan");
    expect(metrics).not.toContain('aria-label="Open the Query Scan Account"');
    expect(metrics).not.toContain("Results");
    // The strip carries exactly the four Overview readings, so a Results
    // destination cannot reappear as a fifth cell beside them.
    expect(metrics.match(/class="kpi overview-metric/g)).toHaveLength(4);
    expect(extractSharedOutline(markup)).not.toContain(">Results</button>");
  });

  test("renders a private Run's Plans and Tool without a Session QueryResult", () => {
    const providerId = BUNDLED_PARQUET_PLUGINS[0]!.declaration.providerId;
    const producer = { workerGroupId: providerId,
      entryReference: "entry-private", epochReference: "entry-private:1" };
    const run: PluginRunSnapshot = {
      kind: "plugin", providerId, runId: mockQueryResult.runId,
      status: "completed", durationMs: mockQueryResult.durationMs,
      sql: mockQueryResult.sql, targetBinding: mockQueryResult.targetBinding,
      privateResult: mockQueryResult,
      offeredRunPageKeys: parquetPluginCapabilities.query!.offeredPages(mockQueryResult),
    };
    const route = { root: "run" as const, page: "plugin" as const,
      providerId, key: "plans" };
    const current = session("run-private", { root: "run", page: "plans" }, mockQueryResult);
    if (current.tab.kind !== "run") throw new Error("Expected Run Tab");
    current.tab = { ...current.tab, route, producer };
    current.route = route;
    current.runSnapshot = run;
    current.runPages = run.offeredRunPageKeys;
    current.latestRun = run;
    current.data = { ...current.data, query: null };
    const markup = renderWorkbench([pane("pane-private", current)],
      { kind: "pane", paneId: "pane-private" });
    expect(markup).toContain("Plan evidence");
    expect(markup).toContain("shared-tab-outline__plan-inspector");
    expect(markup).toContain("Run result context");
    expect(markup).toContain('aria-label="Run result rows"');
  });

  test("reads a File Tab's Latest private Run evidence through its plugin", () => {
    const providerId = BUNDLED_PARQUET_PLUGINS[0]!.declaration.providerId;
    const run: PluginRunSnapshot = { kind: "plugin", providerId,
      runId: mockQueryResult.runId, status: "completed",
      durationMs: mockQueryResult.durationMs, sql: mockQueryResult.sql,
      targetBinding: mockQueryResult.targetBinding,
      privateResult: mockQueryResult, offeredRunPageKeys: ["summary"] };
    const current = session("file-private", { root: "query" });
    current.latestRun = run;
    const markup = renderWorkbench([pane("pane-private-file", current)],
      { kind: "pane", paneId: "pane-private-file" });
    expect(markup).toContain("Latest successful Run");
    expect(markup).toContain(mockQueryResult.runId);
    expect(markup).toContain("Output rows");
  });

  test("keeps Run navigation out of a File Tab while the separate Evidence Tool may restate its Latest Run", () => {
    const current = session(
      "session-with-prior-run",
      { root: "query" },
      mockQueryResult,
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
    expect(markup).toContain(mockQueryResult.runId);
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
    expect(evidence).toContain(mockQueryResult.runId);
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

  test("projects the complete Schema while expanding the active field ancestry", () => {
    const current = session("session-schema-field", {
      root: "file",
      file: parquetRoute({ page: "schema-field", fieldId: "pickup_location.borough" }),
    });
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );
    const outline = extractSharedOutline(markup);

    expect(outline).toBeDefined();
    expect(outline).toContain("pickup_location");
    expect(outline).toContain('aria-current="location"');
    expect(outline).toContain(">borough</button>");
    expect(outline).toContain(">payment</button>");
    expect(outline).not.toContain("tip_amount");
  });

  test("ranges Row Groups while showing every Column address under the active group", () => {
    const current = session("session-column", {
      root: "file",
      file: parquetRoute({ page: "column-chunk", rowGroup: 12, column: 9 }),
    });
    current.data.rowGroups = [mockRowGroups[12]];
    current.data.columnChunks = {
      12: {
        status: "available",
        offset: 0,
        limit: 100,
        total: 12,
        items: makeMockColumnChunks(12),
      },
    };
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );
    const outline = extractSharedOutline(markup);

    expect(outline).toBeDefined();
    expect(outline).toContain("Row Groups 0–99");
    expect(outline).toContain("Row Groups 100–199");
    expect(outline).toContain("Row Groups 300–319");
    expect(outline).toContain("Row Group #0");
    expect(outline).toContain("Row Group #12");
    expect(outline).not.toContain("Row Group #319");
    expect(outline).toContain('aria-current="location"');
    expect(outline).toContain(">Column Chunk #9 · pickup_location.borough</button>");
    expect(outline).toContain("vendor_id");
    expect(outline).toContain('aria-label="Expand Column Chunk #0 · vendor_id"');
  });

  test("does not invent a Column Chunk path before that page is loaded", () => {
    const current = session("session-column-loading", {
      root: "file",
      file: parquetRoute({ page: "column-chunk", rowGroup: 12, column: 9 }),
    });
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );
    const outline = extractSharedOutline(markup);

    expect(outline).toBeDefined();
    expect(outline).toContain('aria-current="location"');
    expect(outline).toContain(">Column Chunk #9</button>");
    expect(outline).not.toContain("pickup_location.borough");
  });

  test("keeps a retained Column path after the detailed page moves", () => {
    const current = session("session-column-directory", {
      root: "file",
      file: parquetRoute({ page: "column-chunk", rowGroup: 12, column: 9 }),
    });
    if (current.data.targetKind === "parquetFile") {
      current.data.columnPaths = {
        9: "pickup_location.borough",
      };
      current.data.columnChunks = {};
    }
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );

    expect(extractSharedOutline(markup))
      .toContain("Column Chunk #9 · pickup_location.borough");
    expect(extractBreadcrumbs(markup)).toContain("pickup_location.borough");
  });

  test("derives breadcrumbs from the current structural route", () => {
    const current = session("session-rg", {
      root: "file",
      file: parquetRoute({ page: "row-group", rowGroup: 12 }),
    });
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );
    const breadcrumbs = markup.match(/<nav class="structural-breadcrumbs"[\s\S]*?<\/nav>/)?.[0];

    expect(breadcrumbs).toBeDefined();
    expect(breadcrumbs).toContain(mockOverview.sourceName);
    expect(breadcrumbs).toContain("Row Groups");
    expect(breadcrumbs).toContain("Row Group #12");
    expect(breadcrumbs).toContain("is-tone-file");
    expect(breadcrumbs).toContain("is-tone-row-group");
    expect(breadcrumbs).toContain('aria-current="page"');
  });

  test("keeps unavailable Parquet ancestry as text without offering dead routes", () => {
    const formats = createReducedFormatFrontendsForTest({
      declared: ["parquet.recognize", "parquet.open"],
    });
    const markup = renderWorkbench(
      [pane("pane-reduced-breadcrumb", session("reduced-breadcrumb", {
        root: "file",
        file: parquetRoute({ page: "row-group", rowGroup: 12 }),
      }))],
      { kind: "pane", paneId: "pane-reduced-breadcrumb" },
      "pane-reduced-breadcrumb",
      null,
      null,
      false,
      false,
      formats,
    );
    const breadcrumbs = extractBreadcrumbs(markup);
    const buttons = [...breadcrumbs.matchAll(/<button\b[\s\S]*?<\/button>/g)]
      .map(([button]) => button);

    expect(breadcrumbs).toContain("Row Groups");
    expect(breadcrumbs).toContain("Row Group #12");
    expect(buttons.some((button) => button.includes(mockOverview.sourceName))).toBe(true);
    expect(buttons.some((button) => button.includes("Row Groups"))).toBe(false);
    expect(buttons.some((button) => button.includes("Row Group #12"))).toBe(false);
    expect(breadcrumbs).toContain(
      'class="structural-breadcrumbs__item is-tone-row-group" aria-current="page"',
    );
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
        mockQueryResult,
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

  test("presents Column Chunks as one bounded table inside their Row Group's account", () => {
    const current = session("session-column-shelves", {
      root: "file",
      file: parquetRoute({ page: "row-group", rowGroup: 0 }),
    });
    const chunks = makeMockColumnChunks(0);
    current.data.rowGroups = [mockRowGroups[0]];
    current.data.columnChunks = {
      0: { status: "available", offset: 0, limit: 100, total: chunks.length, items: chunks },
    };

    const markup = renderWorkbench(
      [pane("pane-column-shelves", current)],
      { kind: "pane", paneId: "pane-column-shelves" },
    );

    // The page is a card grid, so a card grid of Column Chunks inside one card
    // would be a second grammar for the same containment step. Every reading
    // the cards carried survives as a column of the table its siblings use.
    expect(markup).not.toContain('class="column-chunk-grid"');
    expect(markup).not.toContain('class="column-chunk-card"');
    expect(markup).toContain('role="table" aria-label="Column chunks for row group 0"');
    expect(markup).toContain('aria-label="Open column chunk vendor_id"');
    expect(markup).toContain("storage-type-pair");
    expect(markup).toContain("storage-codec-tag");
    expect(markup).toContain("compression-ratio-indicator");
    expect(markup).toContain("Data offset");
    expect(markup).toContain("Min … max");
    // Availability is evidence, not health: an absent structure reads as an
    // absent value rather than as a warning dot.
    expect(markup).toContain("Not present");
    expect(markup).not.toContain("availability--notpresent");
  });

  test("keeps Schema sorting sibling-aware instead of flattening the structure", () => {
    const current = session("session-schema-sort", {
      root: "file",
      file: parquetRoute({ page: "schema" }),
    });
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );

    expect(markup).toContain('aria-label="Sort sibling fields by Field / path"');
    expect(markup).not.toContain('aria-label="Sort current window by Field / path"');
    // The tree is one wide account card now; its disclosure buttons are the
    // schema's own, and they keep their expanded state.
    expect(markup).toContain('class="account-card is-schema is-body-collection is-wide"');
    expect(markup).toContain('class="disclosure"');
    expect(markup).toContain('aria-label="Collapse pickup_location"');
    expect(markup).toContain('aria-expanded="true"');
    expect(markup).toContain('aria-controls=');
  });

  test("gives every standard panel header the shared disclosure contract", () => {
    // The Plan pane is one of the two surfaces ADR-0075 exempts on principle,
    // so it is where a standard Panel header still lives: every evidence page
    // is an Account Grid, whose cards declare coverage instead.
    const current = session(
      "session-panel-disclosures",
      { root: "run", page: "plans" },
      mockQueryResult,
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

  test("offers Preview data from both the structure page and its empty Preview Tool", () => {
    const routes: InspectionRoute[] = [
      { root: "file", file: parquetRoute({ page: "overview" }) },
      { root: "file", file: parquetRoute({ page: "schema" }) },
      {
        root: "file",
        file: parquetRoute({ page: "schema-field", fieldId: "pickup_location.borough" }),
      },
      { root: "file", file: parquetRoute({ page: "row-groups" }) },
      { root: "file", file: parquetRoute({ page: "row-group", rowGroup: 0 }) },
      {
        root: "file",
        file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 0 }),
      },
      {
        root: "file",
        file: parquetRoute({ page: "page", rowGroup: 0, column: 0, parquetPage: 1 }),
      },
    ];

    routes.forEach((route, index) => {
      const current = session(`session-scope-${index}`, route);
      const markup = renderWorkbench(
        [pane(`pane-scope-${index}`, current)],
        { kind: "pane", paneId: `pane-scope-${index}` },
      );

      const previewActions = markup.match(
        /<button type="button" class="data-action-button is-preview"[\s\S]*?<\/button>/g,
      ) ?? [];
      expect(previewActions).toHaveLength(2);
      expect(previewActions[0]).toContain("Preview data");
      expect(previewActions[1]).toContain("Preview data");
      // The page's control sits inside the identity bar, not in a strip of its
      // own above the page. A route that drew its own strip spent a band of
      // every File route on one right-aligned button, directly over the bar's
      // own right-aligned readiness tag and revision — and, before that, on an
      // eyebrow and a paragraph that disagreed with the bar about what the page
      // was.
      expect(markup).not.toContain("data-route-page__toolbar");
      expect(markup).not.toContain("PAGE ACTIONS");
      expect(markup).not.toContain("Preview a bounded data window");
      expect(markup).toContain('class="account-page__identity"');
      // Sliced to the grid rather than the claims band, which not every one of
      // these routes carries.
      const barStart = markup.indexOf('class="account-page__identity"');
      const gridStart = markup.indexOf('class="account-page__grid"');
      expect(barStart).toBeGreaterThan(-1);
      expect(gridStart).toBeGreaterThan(barStart);
      const bar = markup.slice(barStart, gridStart);
      expect(bar).toContain('class="account-page__actions"');
      expect(bar).toContain('class="data-action-button is-preview"');
      if (index === 0) {
        const previewButton = markup.match(
          /<button type="button" class="data-action-button is-preview"[\s\S]*?<\/button>/,
        )?.[0];
        expect(previewButton).toContain("codicon-preview");
        expect(previewButton).not.toContain("codicon-run");
      }
    });

    const loading = session("session-scope-loading", routes[0]);
    loading.ui.busy = "preview";
    const loadingMarkup = renderWorkbench(
      [pane("pane-scope-loading", loading)],
      { kind: "pane", paneId: "pane-scope-loading" },
    );
    expect(loadingMarkup).toContain('class="spinner"');
    expect(loadingMarkup).toContain("Loading preview…");

    const pageLoading = session("session-page-scope-loading", routes.at(-1)!);
    pageLoading.ui.busy = "preview";
    const pageLoadingMarkup = renderWorkbench(
      [pane("pane-page-scope-loading", pageLoading)],
      { kind: "pane", paneId: "pane-page-scope-loading" },
    );
    const introspectButton = pageLoadingMarkup.match(
      /<button type="button" class="data-action-button is-introspect"[\s\S]*?<\/button>/,
    )?.[0];
    expect(introspectButton).toBeDefined();
    expect(introspectButton).not.toContain(" disabled");
  });

  test("replaces an unselected Parquet Route while explaining unavailable actions", () => {
    const route: InspectionRoute = {
      root: "file",
      file: parquetRoute({ page: "page", rowGroup: 0, column: 0, parquetPage: 1 }),
    };
    const formats = createReducedFormatFrontendsForTest({
      declared: [
        "parquet.recognize",
        "parquet.open",
        "parquet.row-groups",
        "parquet.column-chunks",
      ],
    });
    const markup = renderWorkbench(
      [pane("pane-reduced-parquet", session("reduced-parquet", route))],
      { kind: "pane", paneId: "pane-reduced-parquet" },
      "pane-reduced-parquet",
      null,
      null,
      false,
      false,
      formats,
    );

    expect(markup).toContain('data-format-function-id="parquet.pages"');
    expect(markup).toContain("No installed Worker declares this format function.");
    expect(markup).toContain('data-callability="notDeclared"');
    expect(markup).not.toContain('class="account-page');
    expect(markup).toMatch(/data-data-action="preview"[^>]*disabled=""/);
    expect(markup).not.toContain('data-data-action="introspect"');
  });

  test("keeps an admitted Parquet Page while disabling unavailable Preview and Introspect", () => {
    const route: InspectionRoute = {
      root: "file",
      file: parquetRoute({ page: "page", rowGroup: 0, column: 0, parquetPage: 1 }),
    };
    const formats = createReducedFormatFrontendsForTest({
      declared: [
        "parquet.recognize",
        "parquet.open",
        "parquet.row-groups",
        "parquet.column-chunks",
        "parquet.pages",
      ],
    });
    const current = session("reduced-parquet-actions", route);
    const pages = makeMockParquetPages(0, 0);
    current.data.pages = {
      "0:0": {
        status: "available",
        rowGroup: 0,
        column: 0,
        offset: 0,
        limit: 100,
        total: pages.length,
        items: pages,
        warnings: [],
      },
    };
    current.data.pageDetail = {
      requestId: "reduced-parquet-detail",
      subjectKey: "session",
      rowGroup: 0,
      column: 0,
      page: 1,
      data: makeMockParquetPageDetail(0, 0, 1),
      loading: false,
      error: null,
    };
    const markup = renderWorkbench(
      [pane("pane-reduced-parquet-actions", current)],
      { kind: "pane", paneId: "pane-reduced-parquet-actions" },
      "pane-reduced-parquet-actions",
      null,
      null,
      false,
      false,
      formats,
    );

    expect(markup).not.toContain("format-function-unavailable");
    expect(markup).toContain('class="account-page');
    expect(markup).toMatch(/data-data-action="preview"[^>]*disabled=""/);
    expect(markup).toMatch(/data-data-action="introspect"[^>]*disabled=""/);
    expect(markup).not.toContain("Inspect bytes");
  });

  test("omits standalone Parquet Quick Look when the startup snapshot does not select it", () => {
    const formats = createReducedFormatFrontendsForTest({
      declared: [
        "parquet.recognize",
        "parquet.open",
        "parquet.row-groups",
      ],
    });
    const markup = renderWorkbench(
      [pane("pane-reduced-parquet-quick-look", session(
        "reduced-parquet-quick-look",
        { root: "file", file: parquetRoute({ page: "row-group", rowGroup: 0 }) },
      ))],
      { kind: "pane", paneId: "pane-reduced-parquet-quick-look" },
      "pane-reduced-parquet-quick-look",
      null,
      null,
      false,
      false,
      formats,
    );

    expect(markup).not.toContain("format-function-unavailable");
    expect(markup).toContain('class="account-page');
    expect(markup).not.toContain('id="quick-look"');
  });

  test("omits a Paimon Parquet child's Quick Look when its parent function is unselected", () => {
    const formats = createReducedFormatFrontendsForTest({
      declared: [
        "paimon.recognize",
        "paimon.open",
        "paimon.membership",
        "paimon.child.parquet.structure",
      ],
    });
    const route: InspectionRoute = {
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: fixtureReference("id-1"),
        fileReference: "df-0",
        within: { page: "row-group", rowGroup: 0 },
      }),
    };
    const markup = renderWorkbench(
      [pane("pane-reduced-paimon-quick-look", paimonSession(
        "reduced-paimon-quick-look",
        route,
      ))],
      { kind: "pane", paneId: "pane-reduced-paimon-quick-look" },
      "pane-reduced-paimon-quick-look",
      null,
      null,
      false,
      false,
      formats,
    );

    expect(markup).not.toContain("format-function-unavailable");
    expect(markup).toContain('class="account-page');
    expect(markup).not.toContain('id="quick-look"');
  });

  test("renders retained Parquet children without links to unselected routes", () => {
    const openOnly = createReducedFormatFrontendsForTest({
      declared: ["parquet.recognize", "parquet.open"],
    });
    const overview = renderWorkbench(
      [pane("pane-reduced-parquet-overview-links", session(
        "reduced-parquet-overview-links",
        { root: "file", file: parquetRoute({ page: "overview" }) },
      ))],
      { kind: "pane", paneId: "pane-reduced-parquet-overview-links" },
      "pane-reduced-parquet-overview-links",
      null,
      null,
      false,
      false,
      openOnly,
    );
    expect(overview).not.toContain('aria-label="Browse ');

    const rowGroupFormats = createReducedFormatFrontendsForTest({
      declared: [
        "parquet.recognize",
        "parquet.open",
        "parquet.row-groups",
      ],
    });
    const rowGroup = session("reduced-row-group-links", {
      root: "file",
      file: parquetRoute({ page: "row-group", rowGroup: 0 }),
    });
    const chunks = makeMockColumnChunks(0);
    const firstChunk = chunks[0]!;
    rowGroup.data.rowGroups = [mockRowGroups[0]!];
    rowGroup.data.columnChunks = {
      0: { status: "available", offset: 0, limit: 100, total: chunks.length, items: chunks },
    };
    const rowGroupMarkup = renderWorkbench(
      [pane("pane-reduced-row-group-links", rowGroup)],
      { kind: "pane", paneId: "pane-reduced-row-group-links" },
      "pane-reduced-row-group-links",
      null,
      null,
      false,
      false,
      rowGroupFormats,
    );
    expect(rowGroupMarkup).toContain(firstChunk.path);
    expect(rowGroupMarkup).not.toContain(
      `aria-label="Open column chunk ${firstChunk.path}"`,
    );

    const columnFormats = createReducedFormatFrontendsForTest({
      declared: [
        "parquet.recognize",
        "parquet.open",
        "parquet.row-groups",
        "parquet.column-chunks",
      ],
    });
    const column = session("reduced-column-links", {
      root: "file",
      file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: firstChunk.ordinal }),
    });
    const pages = makeMockParquetPages(0, firstChunk.ordinal);
    column.data.rowGroups = [mockRowGroups[0]!];
    column.data.columnChunks = {
      0: { status: "available", offset: 0, limit: 100, total: chunks.length, items: chunks },
    };
    column.data.pages = {
      [`0:${firstChunk.ordinal}`]: {
        status: "available",
        rowGroup: 0,
        column: firstChunk.ordinal,
        offset: 0,
        limit: 100,
        total: pages.length,
        items: pages,
        warnings: [],
      },
    };
    const columnMarkup = renderWorkbench(
      [pane("pane-reduced-column-links", column)],
      { kind: "pane", paneId: "pane-reduced-column-links" },
      "pane-reduced-column-links",
      null,
      null,
      false,
      false,
      columnFormats,
    );
    expect(columnMarkup).toContain("Physical Pages");
    expect(columnMarkup).not.toContain('aria-label="Open physical Page 0"');
  });

  test("keeps Paimon child structure independent from its Preview and Introspect functions", () => {
    const route: InspectionRoute = {
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: fixtureReference("id-1"),
        fileReference: "df-0",
        within: { page: "page", rowGroup: 0, column: 0, parquetPage: 1 },
      }),
    };
    const base = [
      "paimon.recognize",
      "paimon.open",
      "paimon.membership",
    ] as const;
    const omitted = createReducedFormatFrontendsForTest({ declared: base });
    const omittedMarkup = renderWorkbench(
      [pane("pane-reduced-paimon", paimonSession("reduced-paimon", route))],
      { kind: "pane", paneId: "pane-reduced-paimon" },
      "pane-reduced-paimon",
      null,
      null,
      false,
      false,
      omitted,
    );
    expect(omittedMarkup).toContain(
      'data-format-function-id="paimon.child.parquet.structure"',
    );
    expect(omittedMarkup).not.toContain('class="account-page');

    const structureOnly = createReducedFormatFrontendsForTest({
      declared: [...base, "paimon.child.parquet.structure"],
    });
    const current = paimonSession("reduced-paimon-actions", route);
    if (!current.data.nested) throw new Error("Paimon Parquet child");
    const pages = makeMockParquetPages(0, 0);
    current.data.nested.pages = {
      "0:0": {
        status: "available",
        rowGroup: 0,
        column: 0,
        offset: 0,
        limit: 100,
        total: pages.length,
        items: pages,
        warnings: [],
      },
    };
    current.data.pageDetail = {
      requestId: "reduced-paimon-detail",
      subjectKey: "file:df-0",
      rowGroup: 0,
      column: 0,
      page: 1,
      data: makeMockParquetPageDetail(0, 0, 1),
      loading: false,
      error: null,
    };
    const structureMarkup = renderWorkbench(
      [pane("pane-reduced-paimon-actions", current)],
      { kind: "pane", paneId: "pane-reduced-paimon-actions" },
      "pane-reduced-paimon-actions",
      null,
      null,
      false,
      false,
      structureOnly,
    );
    expect(structureMarkup).not.toContain("format-function-unavailable");
    expect(structureMarkup).toContain('class="account-page');
    expect(structureMarkup).not.toContain('data-data-action="preview"');
    expect(structureMarkup).not.toContain('data-data-action="introspect"');
    expect(structureMarkup).not.toContain("Inspect bytes");
  });

  test("resolves a Paimon child from exact retained identity before Route fallback", () => {
    const route = paimonRoute({
      page: "data-file",
      dataFileIdentityReference: fixtureReference("id-1"),
      fileReference: "df-0",
      within: { page: "overview" },
    }).page;
    if (route.page !== "data-file") throw new Error("Paimon data-file Route");
    const current = paimonSession("paimon-child-format", {
      root: "file",
      file: { kind: "paimonTable", page: route },
    });
    expect(resolvePaimonChildFormat(current, route)).toBe("parquet");

    const page = current.data.sessionProjection.currentRevisionPage;
    if (page?.kind !== "dataFileIdentities") throw new Error("Paimon identity page");
    current.data.sessionProjection.currentRevisionPage = {
      ...page,
      items: page.items.map((item) => ({ ...item, fileFormat: "unknown" as const })),
    };
    expect(resolvePaimonChildFormat(current, route)).toBe("unknown");
    const unknownFormats = createReducedFormatFrontendsForTest({
      declared: [
        "paimon.recognize",
        "paimon.open",
        "paimon.membership",
        "paimon.child.parquet.structure",
        "paimon.child.parquet.preview",
      ],
    });
    expect(projectPaimonPreview(
      unknownFormats,
      route,
      resolvePaimonChildFormat(current, route),
    ).kind).toBe("unresolved");

    const landingRoute: InspectionRoute = {
      root: "file",
      file: paimonRoute({ ...route, within: null }),
    };
    const landing = paimonSession("paimon-child-format-landing", landingRoute);
    const landingPage = landing.data.sessionProjection.currentRevisionPage;
    if (landingPage?.kind !== "dataFileIdentities") {
      throw new Error("Paimon landing identity page");
    }
    landing.data.sessionProjection.currentRevisionPage = {
      ...landingPage,
      items: landingPage.items.map((item) => ({ ...item, fileFormat: "unknown" as const })),
    };
    const landingMarkup = renderWorkbench(
      [pane("pane-paimon-child-format-landing", landing)],
      { kind: "pane", paneId: "pane-paimon-child-format-landing" },
      "pane-paimon-child-format-landing",
      null,
      null,
      false,
      false,
      unknownFormats,
    );
    expect(landingMarkup).toContain('data-data-action="preview"');

    const mismatchedFileReference = {
      ...route,
      fileReference: "forged-file-reference",
      within: null,
    };
    expect(resolvePaimonChildFormat(current, mismatchedFileReference)).toBeNull();
    expect(() => resolvePaimonChildFormat(current, {
      ...route,
      physical: { kind: "orcFile", page: { page: "overview" } },
    })).toThrow("cannot address Parquet and ORC/Avro children together");
  });

  test("gates managed Query without changing Run or sibling Paimon child formats", () => {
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
        mockQueryResult,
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

    const siblingAvailable = [
      "paimon.recognize",
      "paimon.open",
      "paimon.membership",
      "paimon.child.orc.structure",
      "paimon.child.orc.preview",
      "paimon.child.avro.structure",
      "paimon.child.avro.preview",
    ] as const;
    const siblingFormats = createReducedFormatFrontendsForTest({
      declared: siblingAvailable,
    });
    const children = [
      {
        name: "orc",
        physical: { kind: "orcFile", page: { page: "stream", stripe: 2, stream: 7 } },
        detailFunction: "paimon.child.orc.stream-introspect",
        detailAccountLabel: "Stored payload",
      },
      {
        name: "avro",
        physical: { kind: "avroFile", page: { page: "block", block: 0 } },
        detailFunction: "paimon.child.avro.block-detail",
        detailAccountLabel: "Bounded stored sample",
      },
    ] as const;
    for (const child of children) {
      const childRoute: InspectionRoute = {
        root: "file",
        file: paimonRoute({
          page: "data-file",
          dataFileIdentityReference: fixtureReference("id-1"),
          fileReference: `df-${child.name}-0`,
          within: null,
          physical: child.physical,
        }),
      };
      const current = paimonSession(`reduced-${child.name}`, childRoute);
      if (child.name === "orc" && current.data.nestedOrc) {
        current.data.nestedOrc = {
          ...current.data.nestedOrc,
          streamDetails: {},
          streamDetail: null,
        };
      }
      const markup = renderWorkbench(
        [pane(`pane-reduced-${child.name}`, current)],
        { kind: "pane", paneId: `pane-reduced-${child.name}` },
        `pane-reduced-${child.name}`,
        null,
        null,
        false,
        false,
        siblingFormats,
      );
      expect(markup, child.name).not.toContain("format-function-unavailable");
      expect(markup, child.name).toContain('data-data-action="preview"');
      expect(markup, child.name).not.toContain('data-data-action="introspect"');
      expect(markup, child.name).not.toContain(
        `aria-label="${child.detailAccountLabel}"`,
      );

      const withDetail = createReducedFormatFrontendsForTest({
        declared: [...siblingAvailable, child.detailFunction],
      });
      const admittedMarkup = renderWorkbench(
        [pane(`pane-admitted-${child.name}`, current)],
        { kind: "pane", paneId: `pane-admitted-${child.name}` },
        `pane-admitted-${child.name}`,
        null,
        null,
        false,
        false,
        withDetail,
      );
      expect(admittedMarkup, child.name).toContain('data-data-action="introspect"');
      expect(admittedMarkup, child.name).toContain(
        `aria-label="${child.detailAccountLabel}"`,
      );
    }
  });

  test("drills from a Column Chunk into physical Dictionary and Data Pages", () => {
    const current = session("session-pages", {
      root: "file",
      file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 6 }),
    });
    const chunks = makeMockColumnChunks(0);
    const pages = makeMockParquetPages(0, 6);
    current.data.rowGroups = [mockRowGroups[0]];
    current.data.columnChunks = {
      0: { status: "available", offset: 0, limit: 100, total: chunks.length, items: chunks },
    };
    current.data.pages = {
      "0:6": {
        status: "available",
        rowGroup: 0,
        column: 6,
        offset: 0,
        limit: 100,
        total: pages.length,
        items: pages,
        warnings: [],
      },
    };

    const markup = renderWorkbench(
      [pane("pane-pages", current)],
      { kind: "pane", paneId: "pane-pages" },
    );

    expect(markup).toContain("Physical Pages");
    expect(markup).toContain('class="account-card is-page is-body-collection"');
    expect(markup).toContain("storage-encoding-tag");
    expect(markup).toContain("Dictionary Page");
    expect(markup).toContain("Data Page V1");
    expect(markup).toContain('aria-label="Open physical Page 0"');
  });

  test("keeps the captured Bucket scope inside metadata while loading or failed", () => {
    const current = paimonSession("session-preview-scope", {
      root: "file", file: paimonRoute({ page: "overview" }),
    });
    for (const error of [null, "The Preview execution gate is busy."]) {
      current.data.preview = {
        requestId: "preview-scope", scopeKey: "bucket",
        scope: { kind: "paimon", scope: {
          kind: "bucket", bucketReference: fixtureReference("paimon-bucket-coordinate-test-0"),
        } },
        scopeDisplay: { partitionLabel: "east", bucketId: 0 },
        navigationOffsets: [0], offset: 0, limit: 50,
        loading: error === null, error, data: null,
      };
      const markup = renderWorkbench([pane("pane-preview-scope", current)], {
        kind: "pane", paneId: "pane-preview-scope",
      });
      const tool = extractToolView(markup, "preview");
      const rail = tool.slice(tool.indexOf('class="data-tool-frame__rail"'), tool.indexOf('class="data-tool-frame__separator"'));
      expect(rail).toContain("Bound Paimon table");
      expect(rail).toContain("Partition · east");
      expect(rail).toContain("Bucket #0");
      expect(tool).not.toContain('class="preview-tool-scope"');
      expect(tool.match(/aria-label="Scope"/g)).toHaveLength(1);
      expect(tool).toContain(error ?? "Reading a bounded data window");
    }
  });

  test("shows native Page ancestry and paginated data below the Page details", () => {
    const current = session("session-page-preview", {
      root: "file",
      file: parquetRoute({ page: "page", rowGroup: 0, column: 6, parquetPage: 1 }),
    });
    const chunks = makeMockColumnChunks(0);
    const pages = makeMockParquetPages(0, 6);
    current.data.rowGroups = [mockRowGroups[0]];
    current.data.columnChunks = {
      0: { status: "available", offset: 0, limit: 100, total: chunks.length, items: chunks },
    };
    current.data.pages = {
      "0:6": {
        status: "available",
        rowGroup: 0,
        column: 6,
        offset: 0,
        limit: 100,
        total: pages.length,
        items: pages,
        warnings: [],
      },
    };
    current.data.preview = {
      scope: { kind: "page", rowGroup: 0, column: 6, page: 1 },
      scopeKey: "page:0:6:1",
      requestId: "preview-page-1",
      navigationOffsets: [0],
      offset: 0,
      limit: 2,
      loading: false,
      error: null,
      data: {
        kind: "rows",
        evidenceOrigin: "native",
        semantics: "pageRows",
        offset: 0,
        limit: 2,
        total: 4,
        columns: [{ name: "vendor_id", type: "Int32", typeFamily: "number" }],
        rows: [[1], [2]],
        positions: {
          kind: "parquet",
          rowGroupOrdinals: [0, 0],
          pageOrdinals: [1, 1],
          pageRowOffsets: [0, 1],
          rowRangeSource: "offsetIndex",
        },
        capturedColumns: 1,
        totalColumns: 1,
        byteLimited: false,
        warnings: [],
      },
    };
    current.data.pageDetail = {
      requestId: "page-detail-1",
      subjectKey: "session",
      rowGroup: 0,
      column: 6,
      page: 1,
      data: makeMockParquetPageDetail(0, 6, 1),
      loading: false,
      error: null,
    };

    const markup = renderWorkbench(
      [pane("pane-page-preview", current)],
      { kind: "pane", paneId: "pane-page-preview" },
    );
    const breadcrumbs = markup.match(
      /<nav class="structural-breadcrumbs"[\s\S]*?<\/nav>/,
    )?.[0];
    const outline = extractSharedOutline(markup);
    const previewTool = extractToolView(markup, "preview");
    const physicalTool = extractToolView(markup, "physicalEntries");
    const previewRail = previewTool.slice(
      previewTool.indexOf('class="data-tool-frame__rail"'),
      previewTool.indexOf('class="data-tool-frame__separator"'),
    );

    expect(breadcrumbs).toContain("Row Group #0");
    expect(breadcrumbs).toContain("Data Page V1");
    expect(outline).toContain("Page #1 · Data Page V1");
    expect(markup).toContain("Page identity");
    expect(previewTool).toContain("<strong>Data preview</strong>");
    expect(previewTool).not.toContain('aria-label="Page evidence modes"');
    expect(previewTool).not.toContain(">Physical entries</button>");
    expect(previewTool).toContain('aria-label="Preview context"');
    expect(previewTool.match(/aria-label="Hide metadata"/g)).toHaveLength(1);
    expect(previewTool).toContain("Metadata");
    expect(physicalTool.match(/aria-label="Hide metadata"/g)).toHaveLength(1);
    expect(physicalTool).toContain("Metadata");
    expect(markup).not.toContain('aria-label="Show metadata"');
    expect(previewTool).toContain("Row Group #0");
    expect(previewTool).toContain("Column Chunk #6");
    expect(previewTool).toContain("Page #1");
    expect(previewTool).not.toContain('class="preview-tool-scope"');
    expect(previewRail).toContain("Row Group #0");
    expect(previewRail).toContain("Column Chunk #6");
    expect(previewRail).toContain("Page #1");
    expect(previewRail).toContain('aria-label="Scope"');
    expect(previewTool).toContain(mockOverview.sourceName);
    expect(previewTool).toContain(mockOverview.sourceRevision);
    // Zero-based like the rows, the coverage chip and the Pager six lines above
    // it in the same aside. This label was the last one-based reading left.
    expect(previewTool).toContain("0–1 of 4 · rows represented by this Data Page");
    expect(previewTool).toContain('class="data-tool-view__grid data-tool-view__grid--preview"');
    expect(previewTool).toContain("data-inline-preview--tool");
    expect(previewTool).not.toContain("panel--data");
    expect(previewTool).not.toContain("panel__header");
    expect(previewTool).not.toContain("No Run or Plan is created");
    expect(markup).toContain('data-workbench-tool-view="physicalEntries"');
    expect(markup).toContain('data-workbench-dock-tab-view="physicalEntries"');
    expect(previewTool).toContain("Page row offset");
    expect(previewTool).toContain('aria-label="Sort current window by vendor_id"');
    expect(previewTool).toContain('aria-label="Sort current window by Page row offset"');
    expect(previewTool).toContain('data-column-tone="page"');
    expect(previewTool).not.toContain('aria-label="Sort current window by Physical Page"');
    expect(previewTool).not.toContain("Column Chunk row offset");
    expect(previewTool).not.toContain("data-inline-preview__evidence");
    expect(previewRail).toContain("Column");
    expect(previewRail).toContain("vendor_id");
    expect(previewRail).toContain("Data type");
    expect(previewRail).toContain("Int32");
    expect(previewRail).toContain("Range source");
    expect(previewRail).toContain("Parquet Offset Index");
    expect(previewTool).toContain("Native evidence");
    expect(previewTool).toContain('aria-label="Next window of Data preview"');
    expect(previewTool).toContain('aria-label="Close preview"');
    expect(markup.indexOf("Page identity")).toBeLessThan(markup.indexOf("Data preview"));
    expect(markup).not.toContain(">Page Detail</button>");
  });

  test("renders explicitly loaded Page Detail inline under the current Page without a child route", () => {
    const current = session("session-page-detail", {
      root: "file",
      file: parquetRoute({ page: "page", rowGroup: 0, column: 6, parquetPage: 1 }),
    });
    const chunks = makeMockColumnChunks(0);
    const pages = makeMockParquetPages(0, 6);
    current.data.rowGroups = [mockRowGroups[0]];
    current.data.columnChunks = {
      0: { status: "available", offset: 0, limit: 100, total: chunks.length, items: chunks },
    };
    current.data.pages = {
      "0:6": {
        status: "available",
        rowGroup: 0,
        column: 6,
        offset: 0,
        limit: 100,
        total: pages.length,
        items: pages,
        warnings: [],
      },
    };
    current.data.pageDetail = {
      requestId: "page-detail-1",
      subjectKey: "session",
      rowGroup: 0,
      column: 6,
      page: 1,
      data: makeMockParquetPageDetail(0, 6, 1),
      loading: false,
      error: null,
    };

    const markup = renderWorkbench(
      [pane("pane-page-detail", current)],
      { kind: "pane", paneId: "pane-page-detail" },
    );
    const previewTool = extractToolView(markup, "preview");
    const central = markup.slice(0, markup.indexOf('id="workbench-tool-view-preview"'));

    expect(central).toContain("Page identity");
    expect(central).toContain("Page Detail");
    expect(central).toContain("Codec-decoded Page payload layout");
    expect(central).not.toContain("Decoded physical entries");
    expect(central).not.toContain(">Page Detail</button>");
    expect(previewTool).not.toContain('aria-label="Physical Page context"');
    expect(previewTool).toContain("Preview data");
    expect(markup).toContain('data-workbench-tool-view="physicalEntries"');
    expect(markup).toContain('data-data-action="introspect"');
    const breadcrumbs = extractBreadcrumbs(markup);
    expect(breadcrumbs).not.toContain("Introspect");
    expect(breadcrumbs).not.toContain("Stored payload");
  });

  test("keeps Stored payload as the only typed child directly beneath Page", () => {
    const current = session("session-page-bytes", {
      root: "file",
      file: parquetRoute({
        page: "page-stored-payload",
        rowGroup: 0,
        column: 6,
        parquetPage: 1,
      }),
    });
    const chunks = makeMockColumnChunks(0);
    const pages = makeMockParquetPages(0, 6);
    current.data.rowGroups = [mockRowGroups[0]];
    current.data.columnChunks = {
      0: { status: "available", offset: 0, limit: 100, total: chunks.length, items: chunks },
    };
    current.data.pages = {
      "0:6": {
        status: "available",
        rowGroup: 0,
        column: 6,
        offset: 0,
        limit: 100,
        total: pages.length,
        items: pages,
        warnings: [],
      },
    };
    current.data.pageDetail = {
      requestId: "page-detail-bytes",
      subjectKey: "session",
      rowGroup: 0,
      column: 6,
      page: 1,
      data: makeMockParquetPageDetail(0, 6, 1),
      loading: false,
      error: null,
    };

    const markup = renderWorkbench(
      [pane("pane-page-bytes", current)],
      { kind: "pane", paneId: "pane-page-bytes" },
    );
    const breadcrumbs = extractBreadcrumbs(markup);

    expect(breadcrumbs).toContain("Page #1 · Data Page V1");
    expect(breadcrumbs).toContain("Stored payload");
    expect(breadcrumbs).not.toContain("Introspect");
    expect(markup).toContain('aria-label="Byte sample viewer: On-disk Page payload"');
    // The breadcrumb above already holds the Page, so the card grows no
    // second control that says the same thing.
    expect(markup).not.toContain("Back to Page");
    expect(markup).toContain('data-workbench-dock-tab-view="physicalEntries"');
    expect(markup).toContain('data-workbench-tool-view="physicalEntries"');
  });

  test("separates Row Group collection links from the scoped Preview trail", () => {
    const collection = session("session-row-groups-preview", {
      root: "file",
      file: parquetRoute({ page: "row-groups" }),
    });
    collection.data.preview = {
      scope: { kind: "file" },
      scopeKey: "file",
      requestId: "preview-row-groups",
      navigationOffsets: [0],
      offset: 0,
      limit: 2,
      loading: false,
      error: null,
      data: {
        kind: "rows",
        evidenceOrigin: "native",
        semantics: "logicalRows",
        offset: 0,
        limit: 2,
        total: 2,
        columns: [
          { name: "vendor_id", type: "Int32", typeFamily: "number" },
          { name: "pickup_at", type: "Timestamp(Microsecond, UTC)", typeFamily: "temporal" },
        ],
        rows: [[1, "2025-01-01T00:00:00Z"], [2, "2025-01-01T00:01:00Z"]],
        positions: {
          kind: "parquet",
          rowGroupOrdinals: [11, 12],
          pageOrdinals: [null, null],
          pageRowOffsets: [null, null],
        },
        capturedColumns: 2,
        totalColumns: 2,
        byteLimited: false,
        warnings: [],
      },
    };

    const collectionMarkup = renderWorkbench(
      [pane("pane-row-groups-preview", collection)],
      { kind: "pane", paneId: "pane-row-groups-preview" },
    );
    const collectionPreview = collectionMarkup.slice(collectionMarkup.indexOf("Data preview"));

    expect(collectionPreview).toContain('aria-label="Open Row Group #11 metadata"');
    expect(collectionPreview).toContain('aria-label="Open Row Group #12 metadata"');
    expect(collectionPreview.indexOf(">RG<")).toBeLessThan(
      collectionPreview.indexOf(">vendor_id<"),
    );

    const detail = session("session-row-group-preview", {
      root: "file",
      file: parquetRoute({ page: "row-group", rowGroup: 12 }),
    });
    detail.data.rowGroups = [mockRowGroups[12]];
    detail.data.preview = {
      ...collection.data.preview,
      scope: { kind: "rowGroup", rowGroup: 12 },
      scopeKey: "row-group:12",
      requestId: "preview-row-group-12",
      // This fixture is a standalone Parquet row-group preview, which owns
      // Parquet positions independently from the shared rows envelope.
      data: collection.data.preview.data?.kind === "rows"
        ? { ...collection.data.preview.data, semantics: "logicalRows", positions: { kind: "parquet", rowGroupOrdinals: [12, 12], pageOrdinals: [null, null], pageRowOffsets: [null, null] } }
        : collection.data.preview.data,
    };
    const detailMarkup = renderWorkbench(
      [pane("pane-row-group-preview", detail)],
      { kind: "pane", paneId: "pane-row-group-preview" },
    );
    const detailPreview = detailMarkup.slice(detailMarkup.indexOf("Data preview"));

    expect(detailPreview).toContain("Row Group #12");
    expect(detailPreview).not.toContain('aria-label="Open Row Group #12 metadata"');
    expect(detailPreview).not.toContain(">RG<");
  });

  test("renders Column Chunk values in one sortable table with Page ownership", () => {
    const current = session("session-column-vector", {
      root: "file",
      file: parquetRoute({ page: "column-chunk", rowGroup: 0, column: 6 }),
    });
    const chunks = makeMockColumnChunks(0);
    current.data.rowGroups = [mockRowGroups[0]];
    current.data.columnChunks = {
      0: { status: "available", offset: 0, limit: 100, total: chunks.length, items: chunks },
    };
    current.data.preview = {
      scope: { kind: "columnChunk", rowGroup: 0, column: 6 },
      scopeKey: "column:0:6",
      requestId: "preview-column-6",
      navigationOffsets: [0, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 24, 26, 28, 30, 32, 34, 36, 38, 40, 42, 44, 46, 48, 50, 52, 54, 56, 58, 60, 62, 64],
      offset: 64,
      limit: 2,
      loading: false,
      error: null,
      data: {
        kind: "rows",
        evidenceOrigin: "native",
        semantics: "columnValues",
        offset: 64,
        limit: 2,
        total: 100,
        columns: [{ name: chunks[6].path, type: chunks[6].logicalType, typeFamily: chunks[6].logicalTypeFamily }],
        rows: [["Cash"], ["Credit card"]],
        positions: {
          kind: "parquet",
          rowGroupOrdinals: [0, 0],
          pageOrdinals: [4, 4],
          pageRowOffsets: [10, 11],
        },
        capturedColumns: 1,
        totalColumns: 1,
        byteLimited: false,
        warnings: [],
      },
    };

    const markup = renderWorkbench(
      [pane("pane-column-vector", current)],
      { kind: "pane", paneId: "pane-column-vector" },
    );
    const previewTool = extractToolView(markup, "preview");
    const rail = previewTool.slice(
      previewTool.indexOf('class="data-tool-frame__rail"'),
      previewTool.indexOf('class="data-tool-frame__separator"'),
    );

    expect(markup).toContain('class="data-tool-view is-preview"');
    expect(markup).not.toContain('class="data-route-page__preview"');
    expect(markup).not.toContain('class="column-value-vector ');
    expect(markup).toContain("Column Chunk #6");
    expect(markup).not.toContain("Page #");
    expect(markup).not.toContain("column-value-vector__rg");
    expect(markup).not.toContain("Values in this Column Chunk");
    expect(markup).toContain("Column Chunk row offset");
    expect(markup).toContain("Page row offset");
    expect(markup).toContain("Physical Page");
    expect(markup).toContain("#4");
    expect(markup).toContain(chunks[6].path);
    expect(markup).toContain(chunks[6].logicalType);
    expect(previewTool).not.toContain('class="preview-tool-scope"');
    expect(rail).toContain("Row Group #0");
    expect(rail).toContain("Column Chunk #6");
    expect(rail).toContain('aria-label="Scope"');
    expect(rail).toContain("Column");
    expect(rail).toContain(chunks[6].path);
    expect(rail).toContain("Data type");
    expect(rail).toContain(chunks[6].logicalType);
    expect(markup).toContain('aria-label="Sort current window by Physical Page"');
    expect(markup).toContain('aria-label="Sort current window by Column Chunk row offset"');
    expect(markup).toContain('aria-label="Sort current window by Page row offset"');
    expect(markup).toContain('data-column-tone="column-chunk"');
    expect(markup).toContain('data-column-tone="page"');
    expect(markup).toContain(`aria-label="Sort current window by ${chunks[6].path}"`);
    expect(markup).not.toContain("No Run or Plan is created");
    expect(markup).toContain(">64<");
    expect(markup).toContain("Credit card");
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
    expect(markup).not.toContain("Open Parquet File…");
    expect(markup).not.toContain("Open Paimon Table…");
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
  test("renders the exact Query Scan Account terminal on its Run Route", () => {
    const query = {
      ...mockQueryResult,
      targetBinding: {
        targetKind: "paimonTable" as const,
        sourceName: "pk_mor",
        sourceRevision: "main@snapshot-4·schema-1",
        branch: "main",
        snapshotId: 4,
        schemaId: 1,
      },
      queryScanAccountAvailability: {
        status: "notImplemented" as const,
        reason: "samePassObserverUnavailable" as const,
        dependencyRevision: "403a2b2e9bfc4ea66cd7e633619f1460efd18bc8",
      },
    };
    const current = session(
      "session-run-scan",
      { root: "run", page: "query-scan-account" },
      query,
    );
    const markup = renderWorkbench(
      [pane("pane-run-scan", current)],
      { kind: "pane", paneId: "pane-run-scan" },
    );

    expect(markup).toContain("Query Scan Account");
    expect(markup).toContain("Same-pass observer unavailable");
    expect(markup).toContain("403a2b2e9bfc4ea66cd7e633619f1460efd18bc8");
    expect(markup).not.toContain("paimonRunEvidenceLeaseReference");
  });

  test("keeps target evidence in the Bottom Tool instead of duplicating it in Summary", () => {
    const current = session("session-run", { root: "run", page: "summary" }, mockQueryResult);
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );

    expect(markup).not.toContain("What this Run read");
    expect(markup).toContain("This Run snapshot");
    expect(markup).toContain(mockQueryResult.runId);
    expect(markup).toContain(mockOverview.sourceRevision);
  });

  test("does not recreate Paimon binding fields in the Editor", () => {
    const current = session("session-run", { root: "run", page: "summary" }, {
      ...mockQueryResult,
      targetBinding: {
        targetKind: "paimonTable",
        sourceName: "pk_mor",
        sourceRevision: "main@snapshot-4·schema-1",
        branch: "main",
        snapshotId: 4,
        schemaId: 1,
      },
    });
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );

    expect(markup).not.toContain("What this Run read");
    expect(markup).not.toContain("<dt>Snapshot ID</dt>");
    expect(markup).not.toContain("<dt>Schema ID</dt>");
    expect(markup).not.toContain("<dt>Branch</dt>");
    expect(current.data.query?.targetBinding).toEqual({
      targetKind: "paimonTable",
      sourceName: "pk_mor",
      sourceRevision: "main@snapshot-4·schema-1",
      branch: "main",
      snapshotId: 4,
      schemaId: 1,
    });
  });

  test("still invents no binding when the Run carries none", () => {
    const current = session("session-run", { root: "run", page: "summary" }, {
      ...mockQueryResult,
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
      ...mockQueryResult,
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
        operation: "query",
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

describe("a delivered private Run stays readable through its own producer", () => {
  test("an older Run Tab renders its snapshot while the Session's Latest Run is newer", () => {
    const older = mockParquetPluginRun("run-older", { totalRows: 111 });
    const newer = mockParquetPluginRun("run-newer", { totalRows: 222 });
    const markup = renderWorkbench([pane("pane-older",
      privateRunSession("session-older", older, "summary", newer))],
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
    store.setDefaultPlugins({ parquet: "parquet-basic" });
    const capabilities = store.getSnapshot().capabilities;
    expect(capabilities.frontendModule("parquetFile").descriptor.providerId).toBe(openOnlyProvider);
    const plans = renderWorkbench([pane("pane-default",
      privateRunSession("session-default", run, "plans"))],
    { kind: "pane", paneId: "pane-default" }, undefined, null, null, false, false, capabilities);
    expect(plans).toContain("Plan evidence");
    expect(plans).toContain("Run result context");
    expect(plans).toContain('aria-label="Run result rows"');
    store.stop();
  });

  test("a lost Session keeps its Run Tab readable and navigable between retained pages", () => {
    const run = mockParquetPluginRun("run-lost");
    const current = privateRunSession("session-lost", run, "summary");
    current.tab = { ...current.tab, presentation: { state: "lost",
      entryReference: "entry-session-lost", epochReference: "entry-session-lost:1",
      directoryRevision: "2" } };
    const markup = renderWorkbench([pane("pane-lost", current)],
      { kind: "pane", paneId: "pane-lost" });
    expect(markup).toContain("run-summary-page");
    expect(markup).not.toContain("session-lost__evidence");
    expect(markup).toMatch(/aria-label="Open [\d,]+ Plan artifacts"/);
    expect(markup).toContain('aria-label="Run result rows"');
    const plans = { root: "run" as const, page: "plugin" as const,
      providerId: run.providerId, key: "plans" };
    expect(lostSessionAllowsRoute("run", plans)).toBe(true);
    expect(lostSessionAllowsRoute("run", { root: "query" })).toBe(false);
    expect(lostSessionAllowsRoute("file", plans)).toBe(false);
    expect(lostSessionAllowsRoute("file", { root: "file", file: parquetRoute({ page: "schema" }) }))
      .toBe(false);
  });

  test("a Run without retained Plan or Arrow evidence explains its missing pages", () => {
    const run = mockParquetPluginRun("run-bounded", {
      planEvidence: { ...mockQueryResult.planEvidence, artifacts: [] },
      batches: [], totalBatches: 2,
    });
    expect(run.offeredRunPageKeys).toEqual(["summary"]);
    const markup = renderWorkbench([pane("pane-bounded",
      privateRunSession("session-bounded", run, "summary"))],
    { kind: "pane", paneId: "pane-bounded" });
    expect(markup).toContain("this Run offers no Plans page");
    expect(markup).toContain("this Run offers no Arrow page");
    expect(markup).not.toMatch(/aria-label="Open [\d,]+ Plan artifacts"/);
    expect(markup).not.toMatch(/aria-label="Open [\d,]+ retained Arrow batches"/);
  });

});

describe("Explorer indentation and open-path highlighting", () => {
  function twoEntryRoot(): WorkspaceRootBinding {
    const fileEntry: WorkspaceEntryBinding = {
      entryId: "opaque-file",
      structuralKind: "file",
      recognition: { status: "candidate", targetKind: "parquet" },
      name: mockOverview.sourceName,
      relativeDisplayPath: "yellow_tripdata_2025-01.parquet",
      children: null,
    };
    const tableEntry: WorkspaceEntryBinding = {
      entryId: "opaque-table",
      structuralKind: "directory",
      recognition: { status: "candidate", targetKind: "paimon" },
      name: "pk_mor",
      relativeDisplayPath: "warehouse/fx.db/pk_mor",
      children: null,
    };
    return {
      kind: "localDirectory",
      rootId: "opaque-root",
      displayName: "Data",
      displayPath: "/Users/you/Data",
      removing: false,
      entries: {
        status: "loaded",
        truncated: false,
        error: null,
        items: [fileEntry, tableEntry],
      },
    };
  }

  function backgroundTab(tabId: string): InspectionTabBinding {
    return {
      sessionId: "session-background",
      targetKind: "paimonTable",
      sourceName: "pk_mor",
      sourcePath: "/Users/you/Data/warehouse/fx.db/pk_mor",
      sourceRevision: paimonOverview.sourceRevision,
      fileSize: paimonOverview.fileSize,
      modifiedAt: paimonOverview.modifiedAt,
      openedAt: paimonOverview.modifiedAt,
      duplicateOrdinal: 1,
      presentation: { state: "live" as const },
      resourceReport: "notReported" as const,
      tabId,
      kind: "file",
      hasError: false,
      closing: false,
      route: { root: "file", file: paimonRoute({ page: "overview" }) },
    };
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
    const fileRow = markup.match(
      /<button type="button" class="workspace-explorer-entry is-file[^>]*>/,
    )?.[0] ?? "";
    const tableRow = markup.match(
      /<button type="button" class="workspace-explorer-entry is-table[^>]*>/,
    )?.[0] ?? "";

    // Every Entry reference on screen belongs to the generation the refresh is
    // replacing, so a click would ask about an Entry the native side forgot.
    expect(fileRow).toContain('aria-disabled="true"');
    expect(tableRow).toContain('aria-disabled="true"');
    expect(tableRow).toContain('draggable="false"');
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
    const fileRow = markup.match(
      /<button type="button" class="workspace-explorer-entry is-file[^>]*>/,
    )?.[0] ?? "";
    const tableRow = markup.match(
      /<button type="button" class="workspace-explorer-entry is-table[^>]*>/,
    )?.[0] ?? "";

    for (const row of [fileRow, tableRow]) {
      expect(row).not.toContain("disabled");
      expect(row).toContain('draggable="true"');
    }
  });

  test("marks the active Tab's source with a strong highlight, not a dot", () => {
    const active = session("tab-active", { root: "file", file: parquetRoute({ page: "overview" }) });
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
    const fileRow = markup.match(/<button type="button" class="workspace-explorer-entry is-file[^>]*>[\s\S]*?<\/button>/)?.[0];

    expect(fileRow).toContain("is-active-source");
    expect(fileRow).toContain('aria-current="true"');
    expect(fileRow).not.toContain("workspace-explorer-entry__open-dot");
  });

  test("marks a Tab open in the background with a subtle dot, not the active highlight", () => {
    const active = session("tab-active", { root: "file", file: parquetRoute({ page: "overview" }) });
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
    const tableRow = markup.match(/<button type="button" class="workspace-explorer-entry is-table[^>]*>[\s\S]*?<\/button>/)?.[0];

    expect(tableRow).toContain("workspace-explorer-entry__open-dot");
    expect(tableRow).not.toContain("is-active-source");
    expect(tableRow).not.toContain('aria-current="true"');
  });

  test("highlights neither Tab affordance for a source that is not open anywhere", () => {
    const active = session("tab-active", { root: "file", file: parquetRoute({ page: "overview" }) });
    const markup = renderWorkbench(
      [pane("pane-1", active)],
      { kind: "pane", paneId: "pane-1" },
      "pane-1",
      null,
      twoEntryRoot(),
    );
    const tableRow = markup.match(/<button type="button" class="workspace-explorer-entry is-table[^>]*>[\s\S]*?<\/button>/)?.[0];

    expect(tableRow).not.toContain("is-active-source");
    expect(tableRow).not.toContain("workspace-explorer-entry__open-dot");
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

/** A Run Tab binding for one delivered private plugin snapshot. */
function privateRunSession(
  sessionId: string,
  run: PluginRunSnapshot,
  key: string,
  latestRun: PluginRunSnapshot = run,
): ParquetSessionBinding {
  const producer = { workerGroupId: run.providerId,
    entryReference: `entry-${sessionId}`, epochReference: `entry-${sessionId}:1` };
  const route = { root: "run" as const, page: "plugin" as const, providerId: run.providerId, key };
  const current = session(sessionId, { root: "run", page: "summary" });
  if (current.tab.kind !== "run") throw new Error("Expected a Run Tab");
  current.tab = { ...current.tab, route, producer, runId: run.runId };
  current.route = route;
  current.producer = producer;
  current.runSnapshot = run;
  current.runPages = run.offeredRunPageKeys;
  current.latestRun = latestRun;
  current.data = { ...current.data, query: null };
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
        paimonRetained: makeMockPaimonResourceVector({
          currentRevisionRetainedBytes: 16 * 1024,
          dataFileIdentityReferences: 7,
          partitionIdentities: 2,
          bucketCoordinates: 4,
          historyRetainedBytes: 4 * 1024,
          historySnapshots: 8,
          remoteClosureRetainedBytes: 2 * 1024,
          positiveObjectRevisions: 17,
          negativeObservations: 1,
          closureMembers: 18,
          physicalStructureRetainedBytes: 1024,
          orcNormalizedRecords: 6,
        }),
        paimonReserved: makeMockPaimonResourceVector({
          currentRevisionRetainedBytes: 8 * 1024,
          historyRetainedBytes: 2 * 1024,
          remoteClosureRetainedBytes: 1024,
          physicalStructureRetainedBytes: 512,
        }),
        paimonPhysicalWorkingBytes: 32 * 1024,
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

/**
 * The Parquet fixture Session.
 *
 * The narrowed `data` is the point: these tests reach straight into
 * `current.data.rowGroups` to stage a window, and against the bare union that
 * is a property access on a type that may not have it. Saying which member the
 * helper builds is both true and what lets the assertions stay direct.
 */
type ParquetSessionBinding = InspectionSessionBinding & {
  data: ParquetInspectorData;
};

function session(
  sessionId: string,
  route: InspectionRoute,
  query: InspectorData["query"] = null,
  duplicateOrdinal = 1,
): ParquetSessionBinding {
  const sessionReference: InspectionSessionReference = {
    sessionId,
    targetKind: "parquetFile",
    sourceName: mockOverview.sourceName,
    sourcePath: mockOverview.sourcePath,
    sourceRevision: mockOverview.sourceRevision,
    fileSize: mockOverview.fileSize,
    modifiedAt: mockOverview.modifiedAt,
    openedAt: mockOverview.modifiedAt,
    duplicateOrdinal,
    presentation: { state: "live" },
    resourceReport: "notReported",
  };
  const filePage = route.root === "file" ? parquetRoutePage(route.file) : null;
  const ui: InspectorUiState = {
    quickLookExpanded: [],
    quickLookHover: null,
    quickLookRowFilter: {},
    activeSection: route.root === "query"
      ? "query"
      : route.root === "run"
        ? "plan"
        : filePage?.page === "schema" || filePage?.page === "schema-field"
          ? "schema"
          : filePage?.page === "overview"
            ? "overview"
            : "row-groups",
    selectedRowGroup: filePage
      && (
        filePage.page === "row-group"
        || filePage.page === "column-chunk"
        || filePage.page === "page"
      )
      ? filePage.rowGroup
      : null,
    selectedColumn: null,
    queryDraft: "SELECT * FROM data LIMIT 10",
    busy: null,
    error: null,
    errorCategory: null,
  };
  const tab = route.root === "run"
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
      };
  return {
    tab,
    route,
    runSnapshot: route.root === "run" ? query : null,
    runPages: route.root === "run" && query
      ? parquetPluginCapabilities.query?.offeredPages(query) ?? null : null,
    data: {
      quickLook: {},
      targetKind: "parquetFile",
      overview: mockOverview,
      rowGroups: [],
      rowGroupOffset: 0,
      rowGroupLimit: 100,
      rowGroupTotal: mockOverview.rowGroupCount,
      columnPaths: {},
      columnChunks: {},
      pages: {},
      preview: null,
      pageDetail: null,
      query,
    },
    latestRun: query,
    ui,
    actions,
  };
}

describe("Paimon table breadcrumbs", () => {
  test("stops at the source at the root, since Overview is what it points at", () => {
    const markup = renderWorkbench(
      [pane("pane-1", paimonSession(
        "session-paimon",
        { root: "file", file: paimonRoute({ page: "overview" }) },
      ))],
      { kind: "pane", paneId: "pane-1" },
    );
    const breadcrumbs = extractBreadcrumbs(markup);
    expect(breadcrumbs).toContain(paimonOverview.sourceName);
    // A second crumb reading "Overview" would restate the crumb beside it.
    expect(breadcrumbs).not.toContain("Overview");
    expect(breadcrumbs).not.toContain("Manifest occurrences");
  });

  test("names the Bound Revision identity path and data file, not opaque IDs", () => {
    const markup = renderWorkbench(
      [pane("pane-1", paimonSession(
        "session-paimon",
        {
          root: "file",
          file: paimonRoute({
            page: "data-file",
            dataFileIdentityReference: fixtureReference("id-1"),
            manifest: "mf-1",
            entry: 0,
            fileReference: "df-0",
            within: null,
          }),
        },
      ))],
      { kind: "pane", paneId: "pane-1" },
    );
    const breadcrumbs = extractBreadcrumbs(markup);
    expect(breadcrumbs).toContain("Bound Revision");
    expect(breadcrumbs).toContain("Data file membership");
    expect(breadcrumbs).not.toContain(">id-1<");
    expect(breadcrumbs).toContain("data-abc-0.parquet");
    expect(breadcrumbs).toContain("is-tone-manifest");
    expect(breadcrumbs).toContain("is-tone-data-file");
  });

  test("scopes Snapshot metadata and Bound schema beneath the same Bound Revision", () => {
    for (const page of ["snapshot", "schema"] as const) {
      const markup = renderWorkbench(
        [pane("pane-1", paimonSession(
          "session-paimon",
          { root: "file", file: paimonRoute({ page }) },
        ))],
        { kind: "pane", paneId: "pane-1" },
      );
      const breadcrumbs = extractBreadcrumbs(markup);
      expect(breadcrumbs).toContain("Bound Revision");
      expect(breadcrumbs).toContain(page === "snapshot" ? "Snapshot metadata" : "Bound schema");
    }
  });

  test("keeps Reader Support beside Bound Revision rather than beneath it", () => {
    const markup = renderWorkbench(
      [pane("pane-1", paimonSession(
        "session-paimon",
        { root: "file", file: paimonRoute({ page: "capabilities" }) },
      ))],
      { kind: "pane", paneId: "pane-1" },
    );
    const breadcrumbs = extractBreadcrumbs(markup);
    expect(breadcrumbs).toContain("Paimon reader support");
    expect(breadcrumbs).not.toContain("Bound Revision");
    expect(markup).toContain('aria-label="Physical artifact capabilities"');
  });

  test("shows the addressed Partition and Bucket above a deep Physical layout page", () => {
    const partitions = browserPaimonAccountPage(paimonOverview, {
      kind: "partitions",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (partitions.kind !== "partitions") throw new Error("partition page");
    const partition = partitions.items[0]!;
    const partitionLabel = partition.typedValues.status === "available"
      ? formatPaimonPartitionValues(partition.typedValues.values)
      : partition.rawBinaryRowHex;
    const bucketRequest = {
      kind: "bucketCoordinates" as const,
      parent: {
        kind: "partition" as const,
        partitionReference: partition.partitionReference,
      },
      offset: 0,
      limit: 100,
    };
    const buckets = browserPaimonAccountPage(paimonOverview, bucketRequest);
    if (buckets.kind !== "bucketCoordinates") throw new Error("bucket page");
    const bucket = buckets.items[0]!;
    const markup = renderWorkbench(
      [pane("pane-1", paimonSession(
        "session-paimon",
        routeForPaimonBucketCoordinate(bucket, partitionLabel),
      ))],
      { kind: "pane", paneId: "pane-1" },
    );
    const breadcrumbs = extractBreadcrumbs(markup);
    expect(breadcrumbs).toContain("Bound Revision");
    expect(breadcrumbs).toContain("Physical layout");
    expect(breadcrumbs).toContain(partitionLabel);
    expect(breadcrumbs).toContain(`${bucket.mode} · bucket ${bucket.bucketId}`);
    expect(breadcrumbs).not.toContain(partition.partitionReference);
    expect(breadcrumbs).not.toContain(bucket.bucketCoordinateReference);
  });

  test("keeps a data file beneath the Bucket Reveal Path that opened it", () => {
    const partitions = browserPaimonAccountPage(paimonOverview, {
      kind: "partitions",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (partitions.kind !== "partitions") throw new Error("partition page");
    const partition = partitions.items[0]!;
    const partitionLabel = partition.typedValues.status === "available"
      ? formatPaimonPartitionValues(partition.typedValues.values)
      : partition.rawBinaryRowHex;
    const buckets = browserPaimonAccountPage(paimonOverview, {
      kind: "bucketCoordinates",
      parent: { kind: "partition", partitionReference: partition.partitionReference },
      offset: 0,
      limit: 100,
    });
    if (buckets.kind !== "bucketCoordinates") throw new Error("bucket page");
    const bucket = buckets.items[0]!;
    const request = {
      kind: "dataFileIdentities" as const,
      parent: {
        kind: "bucketCoordinate" as const,
        bucketCoordinateReference: bucket.bucketCoordinateReference,
      },
      offset: 0,
      limit: 100,
    };
    const identities = browserPaimonAccountPage(paimonOverview, request);
    if (identities.kind !== "dataFileIdentities") throw new Error("identity page");
    const identity = identities.items[0]!;
    const route = {
      root: "file" as const,
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: identity.dataFileIdentityReference,
        dataFileName: identity.fileName,
        fileReference: identity.fileReference,
        within: null,
        accountRequest: request,
        revealPath: {
          kind: "bucketCoordinate",
          partitionReference: partition.partitionReference,
          partitionLabel,
          bucketCoordinateReference: bucket.bucketCoordinateReference,
          bucketMode: bucket.mode,
          bucketId: bucket.bucketId,
        },
      } as never),
    };
    const markup = renderWorkbench(
      [pane("pane-1", paimonSession("session-paimon", route))],
      { kind: "pane", paneId: "pane-1" },
    );
    const breadcrumbs = extractBreadcrumbs(markup);
    expect(breadcrumbs).toContain("Physical layout");
    expect(breadcrumbs).toContain(partitionLabel);
    expect(breadcrumbs).toContain(`${bucket.mode} · bucket ${bucket.bucketId}`);
    expect(breadcrumbs).toContain(identity.fileName);
    expect(breadcrumbs).not.toContain("Data file membership");
  });

  test("keeps a data file beneath the Manifest Entry Reveal Path that opened it", () => {
    const occurrences = browserPaimonAccountPage(paimonOverview, {
      kind: "manifestOccurrences",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (occurrences.kind !== "manifestOccurrences") throw new Error("occurrence page");
    const occurrence = occurrences.items[0]!;
    const entries = browserPaimonAccountPage(paimonOverview, {
      kind: "manifestEntries",
      parent: {
        kind: "manifestArtifact",
        manifestArtifactReference: occurrence.manifestArtifactReference,
      },
      offset: 0,
      limit: 100,
    });
    if (entries.kind !== "manifestEntries") throw new Error("entry page");
    const entry = entries.items.find((item) => item.dataFileIdentityReference !== null)!;
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: 100,
    };
    const identities = browserPaimonAccountPage(paimonOverview, request);
    if (identities.kind !== "dataFileIdentities") throw new Error("identity page");
    const identity = identities.items.find((item) => (
      item.dataFileIdentityReference === entry.dataFileIdentityReference
    ))!;
    const route = {
      root: "file" as const,
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: identity.dataFileIdentityReference,
        dataFileName: identity.fileName,
        fileReference: identity.fileReference,
        within: null,
        accountRequest: request,
        revealPath: {
          kind: "manifestEntry",
          manifestRole: occurrence.role,
          declaringManifestList: occurrence.declaringManifestList,
          manifestOccurrenceReference: occurrence.manifestOccurrenceReference,
          manifestFileName: occurrence.manifestFileName,
          sourceOrdinal: occurrence.sourceOrdinal,
          manifestArtifactReference: occurrence.manifestArtifactReference,
          manifestEntryReference: entry.manifestEntryReference,
          changeKind: entry.changeKind,
          entryFileName: entry.fileName,
        },
      } as never),
    };
    const markup = renderWorkbench(
      [pane("pane-1", paimonSession("session-paimon", route))],
      { kind: "pane", paneId: "pane-1" },
    );
    const breadcrumbs = extractBreadcrumbs(markup);
    expect(breadcrumbs).toContain("Manifest occurrences");
    expect(breadcrumbs).toContain(occurrence.manifestFileName);
    expect(breadcrumbs).toContain(`Add · ${entry.fileName}`);
    expect(breadcrumbs).toContain(identity.fileName);
    expect(breadcrumbs).not.toContain("Data file membership");
  });

  test("names a selected Changelog occurrence and renders its detail", () => {
    const request = {
      kind: "changelogEntries" as const,
      parent: null,
      offset: 0,
      limit: 100,
    };
    const page = browserPaimonAccountPage(paimonOverview, request);
    if (page.kind !== "changelogEntries") throw new Error("changelog page");
    const item = page.items[0]!;
    const markup = renderWorkbench(
      [pane("pane-1", paimonSession(
        "session-paimon",
        {
          root: "file",
          file: paimonRoute({
            page: "changelog",
            manifestEntryReference: item.manifestEntryReference,
            accountRequest: request,
          }),
        },
      ))],
      { kind: "pane", paneId: "pane-1" },
    );
    const breadcrumbs = extractBreadcrumbs(markup);
    expect(breadcrumbs).toContain("Changelog artifacts");
    expect(breadcrumbs).toContain(item.fileName);
    expect(markup).toContain("Changelog occurrence");
  });

  test("keeps an Index Entry above a selected Deletion Vector declaration", () => {
    const indexes = browserPaimonAccountPage(paimonOverview, {
      kind: "indexEntries",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (indexes.kind !== "indexEntries") throw new Error("index page");
    const index = indexes.items[0]!;
    const indexRoute = routeForPaimonIndexEntry(index);
    const request = paimonAccountRequestForRoute(indexRoute);
    if (!request || request.kind !== "deletionVectors") {
      throw new Error("deletion-vector request");
    }
    const declarations = browserPaimonAccountPage(paimonOverview, request);
    if (declarations.kind !== "deletionVectors") throw new Error("declaration page");
    const declaration = declarations.items[0]!;
    const markup = renderWorkbench(
      [pane("pane-1", paimonSession(
        "session-paimon",
        routeForPaimonDeletionVector(declaration, request, index.indexType),
      ))],
      { kind: "pane", paneId: "pane-1" },
    );
    const breadcrumbs = extractBreadcrumbs(markup);
    expect(breadcrumbs).toContain("Table indexes");
    expect(breadcrumbs).toContain(index.indexType);
    expect(breadcrumbs).toContain(declaration.declaredFileName);
    expect(markup).toContain("Deletion-vector declaration");

    if (!declaration.dataFileIdentityReference) throw new Error("exact identity association");
    const identityRequest = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: 100,
    };
    const identities = browserPaimonAccountPage(paimonOverview, identityRequest);
    if (identities.kind !== "dataFileIdentities") throw new Error("identity page");
    const identity = identities.items.find((candidate) => (
      candidate.dataFileIdentityReference === declaration.dataFileIdentityReference
    ));
    if (!identity) throw new Error("deletion-vector identity");
    const identityMarkup = renderWorkbench(
      [pane("pane-1", paimonSession("session-paimon", {
        root: "file",
        file: paimonRoute({
          page: "data-file",
          dataFileIdentityReference: identity.dataFileIdentityReference,
          dataFileName: identity.fileName,
          fileReference: identity.fileReference,
          within: null,
          accountRequest: identityRequest,
          revealPath: {
            kind: "deletionVector",
            indexEntryReference: index.indexEntryReference,
            indexLabel: index.indexType,
            declarationReference: declaration.declarationReference,
            declaredFileName: declaration.declaredFileName,
          },
        }),
      }))],
      { kind: "pane", paneId: "pane-1" },
    );
    const identityBreadcrumbs = extractBreadcrumbs(identityMarkup);
    expect(identityBreadcrumbs).toContain("Table indexes");
    expect(identityBreadcrumbs).toContain(index.indexType);
    expect(identityBreadcrumbs).toContain(declaration.declaredFileName);
    expect(identityBreadcrumbs).toContain(identity.fileName);
    expect(identityBreadcrumbs).not.toContain("Data file membership");
  });

  test("continues into the nested Row Group trail once drilled in", () => {
    const markup = renderWorkbench(
      [pane("pane-1", paimonSession(
        "session-paimon",
        {
          root: "file",
          file: paimonRoute({
            page: "data-file",
            dataFileIdentityReference: fixtureReference("id-1"),
            manifest: "mf-1",
            entry: 0,
            fileReference: "df-0",
            within: { page: "row-group", rowGroup: 3 },
          }),
        },
      ))],
      { kind: "pane", paneId: "pane-1" },
    );
    const breadcrumbs = extractBreadcrumbs(markup);
    // The nested trail reuses the exact tones a standalone Parquet file uses,
    // because it names the same kind of thing: a Row Group is a Row Group
    // whether it is reached directly or drilled into from a table.
    expect(breadcrumbs).toContain("data-abc-0.parquet");
    expect(breadcrumbs).toContain("Row Groups");
    expect(breadcrumbs).toContain("Row Group #3");
    expect(breadcrumbs).toContain("is-tone-row-group");
    expect(breadcrumbs).toContain('aria-current="page"');
  });

  test("keeps Paimon child ancestry while disabling only unselected child routes", () => {
    const formats = createReducedFormatFrontendsForTest({
      declared: [
        "paimon.recognize",
        "paimon.open",
        "paimon.snapshot",
        "paimon.membership",
      ],
    });
    const markup = renderWorkbench(
      [pane("pane-reduced-paimon-breadcrumb", paimonSession(
        "reduced-paimon-breadcrumb",
        {
          root: "file",
          file: paimonRoute({
            page: "data-file",
            dataFileIdentityReference: fixtureReference("id-1"),
            manifest: "mf-1",
            entry: 0,
            fileReference: "df-0",
            within: { page: "row-group", rowGroup: 3 },
          }),
        },
      ))],
      { kind: "pane", paneId: "pane-reduced-paimon-breadcrumb" },
      "pane-reduced-paimon-breadcrumb",
      null,
      null,
      false,
      false,
      formats,
    );
    const breadcrumbs = extractBreadcrumbs(markup);
    const buttons = [...breadcrumbs.matchAll(/<button\b[\s\S]*?<\/button>/g)]
      .map(([button]) => button);

    expect(breadcrumbs).toContain("Bound Revision");
    expect(breadcrumbs).toContain("Data file membership");
    expect(breadcrumbs).toContain("data-abc-0.parquet");
    expect(breadcrumbs).toContain("Row Groups");
    expect(breadcrumbs).toContain("Row Group #3");
    expect(buttons.some((button) => button.includes("Bound Revision"))).toBe(true);
    expect(buttons.some((button) => button.includes("Data file membership"))).toBe(true);
    expect(buttons.some((button) => button.includes("data-abc-0.parquet"))).toBe(true);
    expect(buttons.some((button) => button.includes("Row Groups"))).toBe(false);
    expect(buttons.some((button) => button.includes("Row Group #3"))).toBe(false);
  });

  test("keeps ORC Stripe and Stream terms native inside a Paimon data file", () => {
    const markup = renderWorkbench(
      [pane("pane-1", paimonSession(
        "session-paimon",
        {
          root: "file",
          file: paimonRoute({
            page: "data-file",
            dataFileIdentityReference: fixtureReference("id-1"),
            fileReference: "df-orc-0",
            within: null,
            physical: {
              kind: "orcFile",
              page: { page: "stream", stripe: 2, stream: 7 },
            },
          }),
        },
      ))],
      { kind: "pane", paneId: "pane-1" },
    );
    const breadcrumbs = extractBreadcrumbs(markup);
    expect(breadcrumbs).toContain("Stripes");
    expect(breadcrumbs).toContain("Stripe 2");
    expect(breadcrumbs).toContain("Column 1");
    expect(breadcrumbs).toContain("Stream 7");
    expect(markup).toContain("Preview data");
    // Introspect is the Stream page's own single control now, not a second
    // toolbar copy of the same operation — and this fixture's Stream detail is
    // already admitted, so there is nothing left for it to admit. What must
    // still be here is the evidence that admission produced.
    expect(markup).not.toContain('data-data-action="introspect"');
    expect(markup).toContain("Identity and storage evidence for Stream 7");
    expect(markup).toContain("Inspect bytes");
    expect(markup).not.toContain("ORC Row Groups");

    const stored = renderWorkbench(
      [pane("pane-1", paimonSession(
        "session-paimon",
        {
          root: "file",
          file: paimonRoute({
            page: "data-file",
            dataFileIdentityReference: fixtureReference("id-1"),
            fileReference: "df-orc-0",
            within: null,
            physical: {
              kind: "orcFile",
              page: { page: "stream-stored-payload", stripe: 2, stream: 7 },
            },
          }),
        },
      ))],
      { kind: "pane", paneId: "pane-1" },
    );
    // The Stream is still one breadcrumb away even nested inside a Paimon data
    // file, which is why the payload card carries no way back of its own.
    expect(extractBreadcrumbs(stored)).toContain("Stream 7");
    expect(extractBreadcrumbs(stored)).toContain("Stored payload");
    expect(stored).not.toContain("Back to Stream");
    expect(stored).not.toContain('data-data-action="introspect"');
  });
});

type PaimonDataFileRoute = Extract<PaimonTableRoute, { page: "data-file" }>;

describe("route height mode", () => {
  function heightMode(route: InspectionRoute): string {
    const markup = renderWorkbench(
      [pane("pane-1", paimonSession("session-paimon", route))],
      { kind: "pane", paneId: "pane-1" },
    );
    return markup.match(/class="session-page-content is-([a-z-]+)"/)?.[1] ?? "";
  }

  test("lets bounded Current Revision ledgers wrap without stretching short pages", () => {
    expect(heightMode({
      root: "file",
      file: paimonRoute({ page: "manifests" }),
    })).toBe("flow");
    expect(heightMode({
      root: "file",
      file: paimonRoute({ page: "manifest", manifest: "mf-1" }),
    })).toBe("flow");
  });

  test("lets the routes whose panels wrap their content flow", () => {
    // Schema wraps its cards, so handing it a height would stretch the panel
    // into empty space below them.
    for (const page of ["overview", "snapshot", "schema", "capabilities"] as const) {
      expect(heightMode({ root: "file", file: paimonRoute({ page }) })).toBe("flow");
    }
  });

  test("lets every File route flow now that cards own their own height", () => {
    const dataFile: Omit<PaimonDataFileRoute, "within"> = {
      page: "data-file",
      dataFileIdentityReference: fixtureReference("id-1"),
      manifest: "mf-1",
      entry: 0,
      fileReference: "df-0",
    };
    // The data file's own page, and every nested Parquet level under it, are
    // Account Grids: a collection measures against its own card, so none of
    // them asks the route to reserve a track. `stack-fill` existed only to
    // carry a Paimon identity panel above a filling table, and that panel is
    // now a card like any other.
    const nested: (ParquetFileRoute | null)[] = [
      null,
      { page: "row-groups" },
      { page: "row-group", rowGroup: 0 },
    ];
    for (const within of nested) {
      expect(heightMode({
        root: "file",
        file: paimonRoute({ ...dataFile, within }),
      })).toBe("flow");
    }
  });

  test("lets a nested ORC or Avro collection own its own height rather than the route", () => {
    // ORC and Avro moved onto the Account Grid, where a collection measures
    // itself against its own card. The route reserving a `fill` track for them
    // — and `stack-fill` to keep the Paimon identity panel above it in the same
    // scroll owner — is what those cards replaced, so every one of these flows.
    const dataFile: PaimonDataFileRoute = {
      page: "data-file",
      dataFileIdentityReference: fixtureReference("id-1"),
      manifest: "mf-1",
      entry: 0,
      fileReference: "df-0",
      within: null,
    };
    const arenas: NonNullable<
      Extract<PaimonTableRoute, { page: "data-file" }>["physical"]
    >[] = [
      { kind: "orcFile", page: { page: "stripes" } },
      { kind: "orcFile", page: { page: "schema" } },
      { kind: "avroFile", page: { page: "blocks" } },
      { kind: "avroFile", page: { page: "schema" } },
    ];
    for (const physical of arenas) {
      expect(heightMode({
        root: "file",
        file: paimonRoute({ ...dataFile, physical }),
      })).toBe("flow");
    }
  });
});

describe("the Preview data control across every route", () => {
  function control(route: InspectionRoute) {
    const markup = renderWorkbench(
      [pane("pane-1", paimonSession("session-paimon", route))],
      { kind: "pane", paneId: "pane-1" },
    );
    const button = markup.match(
      /<button[^>]*class="data-action-button is-preview"[^>]*>[\s\S]*?<\/button>/,
    )?.[0];
    return {
      present: Boolean(button),
      disabled: Boolean(button?.includes("disabled")),
      label: button ?? "",
      // Where the control sits, not just whether it exists. It belongs to the
      // identity bar; a page that grew a strip of its own would still satisfy
      // `present`.
      inIdentityBar: markup.indexOf('class="account-page__actions"') > -1
        && markup.indexOf('class="account-page__actions"')
          > markup.indexOf('class="account-page__identity"')
        && markup.indexOf('class="account-page__actions"')
          < markup.indexOf('class="account-page__grid"'),
    };
  }

  const tableLevel: Array<[string, InspectionRoute]> = [
    ["overview", { root: "file", file: paimonRoute({ page: "overview" }) }],
    ["snapshot", { root: "file", file: paimonRoute({ page: "snapshot" }) }],
    ["schema", { root: "file", file: paimonRoute({ page: "schema" }) }],
    ["manifests", { root: "file", file: paimonRoute({ page: "manifests" }) }],
    ["manifest", {
      root: "file",
      file: paimonRoute({
        page: "manifest",
        manifest: "mf-1",
        manifestOccurrenceReference: fixtureReference("mo-1"),
      }),
    }],
  ];

  test("offers logical Preview at table scopes and leaves Manifest metadata without a row control", () => {
    for (const [label, route] of tableLevel) {
      const found = control(route);
      expect(found.present, label).toBe(["overview", "snapshot", "schema"].includes(label));
      if (found.present) expect(found.inIdentityBar).toBe(true);
    }
  });

  test("offers a Preview at a data file the walk authorized", () => {
    const found = control({
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: fixtureReference("id-1"),
        manifest: "mf-1",
        entry: 0,
        fileReference: "df-0",
        within: null,
      }),
    });
    expect(found.present).toBe(true);
    expect(found.disabled).toBe(false);
    expect(found.label).toContain("Preview data");
    expect(found.inIdentityBar).toBe(true);
  });

  test("is absent at a data file whose rows cannot be read", () => {
    // The Data file panel already states why in its own section, so a control
    // here adds a dead button and nothing else.
    const found = control({
      root: "file",
      file: paimonRoute({
        page: "data-file",
        dataFileIdentityReference: fixtureReference("id-2"),
        manifest: "mf-1",
        entry: 1,
        fileReference: null,
        within: null,
      }),
    });
    expect(found.present).toBe(false);
  });
});

describe("Snapshot and Schema pages", () => {
  function markupAt(route: InspectionRoute) {
    return renderWorkbench(
      [pane("pane-1", paimonSession("session-paimon", route))],
      { kind: "pane", paneId: "pane-1" },
    );
  }

  test("Snapshot reads the declared fields and the file's own text", () => {
    const markup = markupAt({ root: "file", file: paimonRoute({ page: "snapshot" }) });
    // The ledger is the page: its caption names the subject and its row groups
    // carry the framing a wrapping Panel used to repeat.
    expect(markup).toContain("What snapshot 4 declares");
    expect(markup).toContain("Commit identifier");
    // The file remains authoritative — stated by the card's provenance chip
    // under ADR-0075 — while the default presentation is a lossless, immutable
    // formatted projection with exact Source available.
    expect(markup).toContain('class="account-chip account-chip--provenance">source artifact<');
    expect(markup).toContain("readonly-json-viewer");
    expect(markup).toContain("Formatted");
    expect(markup).toContain("Source");
    expect(markup).toContain("Read only");
    expect(markup).toContain("&quot;commitKind&quot;");
  });

  test("Snapshot says so plainly when the table has none", () => {
    const markup = renderWorkbench(
      [pane("pane-1", paimonSession(
        "session-paimon",
        { root: "file", file: paimonRoute({ page: "snapshot" }) },
        { snapshotId: undefined },
      ))],
      { kind: "pane", paneId: "pane-1" },
    );
    expect(markup).toContain("nothing bound to read");
    expect(markup).not.toContain("readonly-json-viewer");
  });

  test("Schema gives each column one row, marked by role", () => {
    const markup = markupAt({ root: "file", file: paimonRoute({ page: "schema" }) });
    expect(markup).toContain('aria-label="Paimon table fields"');
    expect(markup).toContain("vendor_id");
    expect(markup).toContain("BIGINT NOT NULL");
    // The role cell says which position a key holds rather than only that it is
    // one, which is what a composite primary key needs stated.
    expect(markup).toContain("Primary key #2");
    expect(markup).toContain("not null");
    expect(markup).toContain("nullable");
    expect(markup).toContain("2 in the primary key");
  });

  test("Schema shows the schema file's own text, as Snapshot does", () => {
    const markup = markupAt({ root: "file", file: paimonRoute({ page: "schema" }) });
    // The typed rows are decoder output; the file's text is the authoritative
    // evidence behind them, and ADR-0024 wants it reachable on both routes.
    // Under ADR-0075 that claim is the card's provenance chip rather than a tag
    // the panel drew for itself.
    expect(markup).toContain("Schema file");
    expect(markup).toContain('class="account-chip account-chip--provenance">source artifact<');
    expect(markup).toContain("readonly-json-viewer");
    expect(markup).toContain("&quot;primaryKeys&quot;");
  });

  test("Schema says so plainly when the file's text was not retained", () => {
    const markup = renderWorkbench(
      [pane("pane-1", paimonSession(
        "session-paimon",
        { root: "file", file: paimonRoute({ page: "schema" }) },
        { schemaJson: undefined },
      ))],
      { kind: "pane", paneId: "pane-1" },
    );
    expect(markup).toContain("could not be retained");
    expect(markup).not.toContain("readonly-json-viewer");
  });
});

describe("Paimon session outline", () => {
  test("projects retained Manifest occurrences as expandable owners of Artifact entries", () => {
    const current = currentRevisionPaimonSession();
    const markup = renderWorkbench(
      [pane("pane-1", current)],
      { kind: "pane", paneId: "pane-1" },
    );
    const outline = markup.match(
      /<nav[^>]*class="inspection-session-outline[\s\S]*?<\/nav>/,
    )?.[0];

    expect(outline).toBeDefined();
    expect(outline).toContain(">Manifest occurrences</button>");
    expect(outline).toContain(">Occurrence 0 · manifest-browser-base-0</button>");
    expect(outline).toContain('aria-label="Expand Occurrence 0 · manifest-browser-base-0"');
    // The Editor already projects the matching retained Artifact entries. The
    // occurrence Route therefore advances the evidence chain instead of
    // reloading the occurrence ledger into itself.
    expect(markup).toContain("region=east/bucket-0/data-browser-east-0.parquet");
  });

  test("keeps every destination reachable inside the Bound Revision gateway", () => {
    const markup = renderWorkbench(
      [pane("pane-1", paimonSession(
        "session-paimon",
        { root: "file", file: paimonRoute({ page: "overview" }) },
      ))],
      { kind: "pane", paneId: "pane-1" },
    );
    const outline = markup.match(
      /<nav[^>]*class="inspection-session-outline[\s\S]*?<\/nav>/,
    )?.[0];

    // The old free-standing entry cards stay gone. The shallow directory now
    // lives inside its Bound Revision parent instead of beside it.
    expect(markup).not.toContain("structure-entrypoints");
    expect(markup).toContain('aria-label="Open Bound Revision"');
    expect(markup).toContain('aria-label="Open Snapshot metadata"');
    expect(markup).toContain('aria-label="Open Bound schema"');
    expect(markup).toContain('aria-label="Open Manifest occurrences"');
    expect(markup).toContain('aria-label="Open Data file membership"');
    expect(markup).toContain('aria-label="Open Physical layout"');
    expect(markup).toContain('aria-label="Open Changelog artifacts"');
    expect(markup).toContain('aria-label="Open Table indexes"');

    // Query has no metric that names it, so it must still be reachable —
    // losing a destination is not a simplification. The native levels under
    // File are covered by the next test, which opens the tree.
    expect(outline).toBeDefined();
    expect(outline).toContain(">Query</button>");
    expect(outline).toContain(">pk_mor</button>");
  });

  test("offers only the Bound Revision destinations admitted by a reduced startup snapshot", () => {
    const schemaOnly = createReducedFormatFrontendsForTest({
      declared: ["paimon.recognize", "paimon.open", "paimon.schema"],
    });
    const overviewSession = paimonSession(
      "paimon-schema-only",
      { root: "file", file: paimonRoute({ page: "overview" }) },
    );
    const overview = renderWorkbench(
      [pane("pane-paimon-schema-only", overviewSession)],
      { kind: "pane", paneId: "pane-paimon-schema-only" },
      "pane-paimon-schema-only",
      null,
      null,
      false,
      false,
      schemaOnly,
    );
    expect(overview).toContain('aria-label="Open Bound schema"');
    for (const unavailable of [
      "Open Bound Revision",
      "Open Snapshot metadata",
      "Open Manifest occurrences",
      "Open Data file membership",
      "Open Physical layout",
      "Open Changelog artifacts",
      "Open Table indexes",
    ]) expect(overview).not.toContain(`aria-label="${unavailable}"`);

    const snapshotOnly = createReducedFormatFrontendsForTest({
      declared: ["paimon.recognize", "paimon.open", "paimon.snapshot"],
    });
    const revisionSession = paimonSession(
      "paimon-snapshot-only",
      { root: "file", file: paimonRoute({ page: "current-revision" }) },
    );
    const revision = renderWorkbench(
      [pane("pane-paimon-snapshot-only", revisionSession)],
      { kind: "pane", paneId: "pane-paimon-snapshot-only" },
      "pane-paimon-snapshot-only",
      null,
      null,
      false,
      false,
      snapshotOnly,
    );
    expect(revision).toContain('aria-label="Open Snapshot metadata"');
    expect(revision).not.toContain('aria-label="Open Bound schema"');
    expect(revision).not.toContain('aria-label="Open Manifest occurrences"');
    expect(revision).not.toContain('aria-label="Open Data file membership"');
  });

  test("carries the native levels and Query, which every File Tab has", () => {
    const markup = renderWorkbench(
      [pane("pane-1", paimonSession(
        "session-paimon",
        { root: "file", file: paimonRoute({ page: "manifests" }) },
      ))],
      { kind: "pane", paneId: "pane-1" },
    );
    const outline = markup.match(
      /<nav[^>]*class="inspection-session-outline[\s\S]*?<\/nav>/,
    )?.[0];
    expect(outline).toBeDefined();
    expect(outline).toContain(">pk_mor</button>");
    expect(outline).toContain(">Bound Revision</button>");
    expect(outline).toContain(">Current state</span>");
    expect(outline).toContain(">Metadata lineage</span>");
    expect(outline).toContain(">Snapshot metadata</button>");
    expect(outline).toContain(">Bound schema</button>");
    expect(outline).toContain(">Manifest occurrences</button>");
    expect(outline).not.toContain(">Paimon reader support</button>");
    // Query is not a Parquet-only destination; a Paimon table is queried the
    // same way, and its outline has to be able to get there.
    expect(outline).toContain(">Query</button>");
    expect(outline).not.toContain(">Row Groups</button>");
  });

  test("descends through Bound Revision to the data file identity reached", () => {
    const markup = renderWorkbench(
      [pane("pane-1", paimonSession(
        "session-paimon",
        {
          root: "file",
          file: paimonRoute({
            page: "data-file",
            dataFileIdentityReference: fixtureReference("id-1"),
            manifest: "mf-1",
            entry: 0,
            fileReference: "df-0",
            within: null,
          }),
        },
      ))],
      { kind: "pane", paneId: "pane-1" },
    );
    const outline = markup.match(
      /<nav[^>]*class="inspection-session-outline[\s\S]*?<\/nav>/,
    )?.[0];
    expect(outline).toContain("Bound Revision");
    expect(outline).toContain("Current state");
    expect(outline).toContain("Data file membership");
    expect(outline).toContain("data-abc-0.parquet");
  });

  test("keeps a root Paimon Outline collapsed and never advertises unavailable levels", () => {
    const markup = renderWorkbench(
      [pane("pane-1", paimonSession(
        "session-paimon",
        { root: "file", file: paimonRoute({ page: "overview" }) },
        { snapshotId: undefined },
      ))],
      { kind: "pane", paneId: "pane-1" },
    );
    const outline = markup.match(
      /<nav[^>]*class="inspection-session-outline[\s\S]*?<\/nav>/,
    )?.[0];
    // Offering a destination the bound snapshot cannot support would be a
    // navigation promise the table cannot keep.
    expect(outline).not.toContain(">Snapshot</button>");
    expect(outline).not.toContain(">Manifest occurrences</button>");
    expect(outline).toContain('aria-label="Expand pk_mor"');
    expect(outline).toContain(">Query</button>");
  });
});

describe("the Source Revision drill", () => {
  test("makes the identity bar's hash the way to the Revision page", () => {
    // ADR-0109. Inside the shell the hash is a control, because the shell is
    // the one host that can say where it leads. Outside it the header stays a
    // plain span, which is what keeps every format's presentation test able to
    // render an identity bar with nowhere to navigate to.
    const markup = renderWorkbench(
      [pane("pane-1", session(
        "session-1",
        { root: "file", file: parquetRoute({ page: "overview" }) },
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

const paimonOverview: PaimonTableOverview = {
  targetKind: "paimonTable",
  sessionId: "session-paimon",
  sourceName: "pk_mor",
  sourcePath: "/tmp/warehouse/fx.db/pk_mor",
  sourceRevision: "main@snapshot-4·schema-0",
  fileSize: 4_096,
  modifiedAt: "2026-08-07T00:00:00.000Z",
  warnings: [],
  branch: "main",
  snapshotId: 4,
  schemaId: 0,
  commitKind: "APPEND",
  commitIdentifier: 9_223_372_036_854_775_807,
  snapshotJson: '{\n  "id" : 4,\n  "commitKind" : "APPEND"\n}',
  schemaJson: '{\n  "id" : 0,\n  "primaryKeys" : [ "vendor_id", "trip_id" ]\n}',
  manifestCount: 1,
  manifestEntryCount: 1,
  dataFileCount: 1,
  primaryKeys: ["vendor_id", "trip_id"],
  partitionKeys: [],
  fields: [
    { id: 0, name: "vendor_id", dataType: "INT NOT NULL", typeFamily: "number", nullable: false, primaryKey: true, partitionKey: false },
    { id: 1, name: "trip_id", dataType: "BIGINT NOT NULL", typeFamily: "number", nullable: false, primaryKey: true, partitionKey: false },
    { id: 2, name: "fare_amount", dataType: "DECIMAL(10, 2)", typeFamily: "number", nullable: true, primaryKey: false, partitionKey: false },
  ],
  options: [],
  containment: {
    status: "clean",
    validatedEntries: 1,
    validatedBytes: 512,
    truncatedRejections: false,
    rejections: [],
  },
  query: { status: "enabled" },
};

const paimonActions: PaimonInspectorActions = {
  targetKind: "paimonTable",
  async revealMetadata() {},
  async loadCurrentRevisionRoot() {},
  async loadCurrentRevisionPage() {},
  async loadCurrentRevisionRawValue() {},
  async loadOutlineStructure() {},
  async revealDataFileIdentity() {},
  async loadCurrentRevisionText() {},
  async openDataFileReferenceAsTarget() {},
  selectSection() {},
  async loadRowGroupPage() {},
  async selectRowGroup() {},
  async loadColumnChunkPage() {},
  selectColumn() {},
  async loadParquetPagePage() {},
  selectParquetPage() {},
  async loadParquetPageDetail() {},
  dismissPageDetail() {},
  async loadPreview() {},
  dismissPreview() {},
  updateQueryDraft() {},
  async runQuery() {},
  async loadQuickLook() {},
  expandQuickLook() {},
  setQuickLookHover() {},
  setQuickLookRowFilter() {},
  async loadManifestPage() {},
  async selectManifest() {},
  async loadManifestEntryPage() {},
  async selectDataFile() {},
  async loadSchemaPage() {},
  async loadStripePage() {},
  async selectStripe() {},
  async selectOrcColumn() {},
  selectOrcStream() {},
  async introspectOrcStream() {},
  dismissOrcStreamDetail() {},
  async loadAvroSchemaPage() {},
  async loadAvroBlockPage() {},
  selectAvroBlock() {},
  async introspectAvroBlock() {},
  async openDataFileAsTarget() {},
};

type PaimonSessionBinding = InspectionSessionBinding & {
  data: PaimonInspectorData;
};

function paimonSession(
  sessionId: string,
  route: InspectionRoute,
  overviewOverrides: Partial<PaimonTableOverview> = {},
): PaimonSessionBinding {
  const overview: PaimonTableOverview = { ...paimonOverview, ...overviewOverrides };
  const sessionReference: InspectionSessionReference = {
    sessionId,
    targetKind: "paimonTable",
    sourceName: paimonOverview.sourceName,
    sourcePath: paimonOverview.sourcePath,
    sourceRevision: paimonOverview.sourceRevision,
    fileSize: paimonOverview.fileSize,
    modifiedAt: paimonOverview.modifiedAt,
    openedAt: paimonOverview.modifiedAt,
    duplicateOrdinal: 1,
    presentation: { state: "live" as const },
    resourceReport: "notReported" as const,
  };
  const tab = {
    ...sessionReference,
    tabId: sessionId,
    kind: "file" as const,
    hasError: false,
    closing: false,
    route: route as Exclude<InspectionRoute, { root: "run" }>,
  };
  const manifestEntry: PaimonManifestEntry = {
    ordinal: 0,
    kind: "add",
    bucket: 0,
    totalBuckets: 1,
    level: 0,
    fileName: "data-abc-0.parquet",
    fileFormat: "parquet",
    fileSize: 1_024,
    rowCount: 3,
    minSequenceNumber: 0,
    maxSequenceNumber: 2,
    schemaId: 0,
    partitionBinaryRow: "",
    partitionBytes: 0,
    retainedValueReference: "retained-manifest-entry-0",
    nativeEntryBytes: 0,
    nativeEntryPreviewHex: "",
    nativeEntryPreviewTruncated: false,
    drillIn: { status: "available", fileReference: "df-0" },
  };
  const manifests: PaimonManifestPage = {
    status: "available",
    offset: 0,
    limit: 100,
    total: 1,
    items: [{
      reference: "mf-1",
      fileName: "manifest-abc-0",
      role: "delta",
      observedFileSize: 512,
      entryCount: 1,
      entries: { status: "decoded" },
    }],
  };
  const manifestEntries: Record<string, PaimonManifestEntryPage> = {
    "mf-1": {
      status: "available",
      manifest: "mf-1",
      manifestFileName: "manifest-abc-0",
      offset: 0,
      limit: 100,
      total: 1,
      items: [
        manifestEntry,
        {
          ...manifestEntry,
          ordinal: 1,
          fileName: "data-def-0.orc",
          fileFormat: "orc" as const,
          drillIn: {
            status: "notImplemented" as const,
            reason:
              "Opening this data file's internal structure is not implemented in this slice.",
          },
        },
      ],
      entries: { status: "decoded" },
    },
  };
  const accountRequest = paimonAccountRequestForRoute(route);
  let currentRevisionPage = accountRequest
    ? browserPaimonAccountPage(overview, accountRequest)
    : null;
  const routePage = route.root === "file" && route.file.kind === "paimonTable"
    ? route.file.page
    : null;
  if (
    routePage?.page === "data-file"
    && currentRevisionPage?.kind === "dataFileIdentities"
  ) {
    const legacyEntry = manifestEntries["mf-1"].items[routePage.entry ?? 0]
      ?? manifestEntries["mf-1"].items[0];
    const routedOrc = routePage.physical?.kind === "orcFile";
    const routedAvro = routePage.physical?.kind === "avroFile";
    const baseIdentity = currentRevisionPage.items[0];
    currentRevisionPage = {
      ...currentRevisionPage,
      total: 1,
      coverage: {
        status: "complete",
        examined: 1,
        retained: 1,
        omitted: 0,
        // Only a complete coverage declares a limit; the others have no window
        // figure to carry forward.
        limit: currentRevisionPage.coverage.status === "complete"
          ? currentRevisionPage.coverage.limit
          : null,
      },
      items: [{
        ...baseIdentity,
        dataFileIdentityReference: routePage.dataFileIdentityReference
          ?? baseIdentity.dataFileIdentityReference,
        fileName: routedOrc
          ? "data-def-0.orc"
          : routedAvro
            ? "data-def-0.avro"
            : legacyEntry.fileName,
        fileFormat: routedOrc ? "orc" : routedAvro ? "avro" : legacyEntry.fileFormat,
        fileReference: routePage.fileReference,
        structureAvailability: routePage.fileReference
          ? { status: "available" }
          : {
              status: "notImplemented",
              basis: "prisenaOwnedPinnedFormat",
              reason: "productCut",
            },
      }],
    };
  }
  const data: PaimonInspectorData = {
    quickLook: {},
    targetKind: "paimonTable",
    overview,
    sessionProjection: {
      currentRevision: overview.schemaJson === undefined
        ? null
        : browserPaimonCurrentRevisionRoot(overview),
      currentRevisionRootPending: false,
      currentRevisionRootError: overview.schemaJson === undefined
        ? "The bound Schema text could not be retained."
        : null,
      currentRevisionPage,
      currentRevisionPagePending: null,
      currentRevisionPageError: null,
      outlineAccountPages: {},
      outlineStructure: { files: [], pending: [], errors: {} },
      retainedText: {
        snapshotJson: {
          committed: overview.snapshotJson ?? null,
          pending: false,
          error: null,
        },
        schemaJson: {
          committed: overview.schemaJson ?? null,
          pending: false,
          error: null,
        },
      },
      currentRevisionRawValue: null,
      history: null,
      nonParquetPhysicalStructure: null,
    },
    manifests,
    manifestEntries,
    nested: {
      rowGroups: [{
        ordinal: 3,
        rows: 500,
        columns: 2,
        compressedBytes: 1_024,
        uncompressedBytes: 2_048,
        offset: 0,
        totalByteSize: 2_048,
        indexCoverage: 1,
        bloomCoverage: 0,
      }],
      rowGroupOffset: 0,
      rowGroupLimit: 100,
      rowGroupTotal: 12,
      columnPaths: {},
      columnChunks: {},
      pages: {},
    },
    nestedOrc: routePage?.page === "data-file"
      && routePage.physical?.kind === "orcFile"
      ? {
          fileEvidence: null,
          schema: {
            offset: 0,
            limit: 100,
            total: 2,
            items: [
              { columnId: 0, kind: "STRUCT", typeFamily: "nested", children: [1] },
              { columnId: 1, fieldName: "id", kind: "INT", typeFamily: "number", children: [] },
            ],
          },
          stripes: {
            offset: 0,
            limit: 100,
            total: 1,
            items: [{
              stripeReference: "orc-stripe-2",
              ordinal: 2,
              offset: 3,
              indexBytes: 63,
              dataBytes: 17,
              footerBytes: 63,
              rows: 2,
              columnCount: 2,
              streamCount: 1,
            }],
          },
          columns: {
            2: {
              offset: 0,
              limit: 100,
              total: 1,
              items: [{
                columnReference: "orc-column-2-1",
                stripeOrdinal: 2,
                columnId: 1,
                encoding: "DIRECT_V2",
              }],
            },
          },
          streams: {
            "2:all": {
              offset: 0,
              limit: 100,
              total: 1,
              items: [{
                streamReference: "orc-stream-2-7",
                stripeOrdinal: 2,
                streamOrdinal: 7,
                columnId: 1,
                kind: "DATA",
                offset: 66,
                length: 6,
                section: "data",
              }],
            },
          },
          streamDetails: {
            "2:7": {
              stream: {
                streamReference: "orc-stream-2-7",
                stripeOrdinal: 2,
                streamOrdinal: 7,
                columnId: 1,
                kind: "DATA",
                offset: 66,
                length: 6,
                section: "data",
              },
              storedSampleBase64: "T1JD",
              sampledBytes: 3,
              sampleTruncated: true,
              storageEntries: {
                offset: 0,
                limit: 100,
                total: 1,
                items: [{
                  ordinal: 0,
                  kind: "compressedChunk",
                  streamRelativeOffset: 0,
                  fileOffset: 66,
                  headerBytes: 3,
                  payloadBytes: 3,
                  storedBytes: 6,
                }],
              },
              rowIndexEntries: { offset: 0, limit: 100, total: 0, items: [] },
              bloomEntries: { offset: 0, limit: 100, total: 0, items: [] },
              warnings: [],
            },
          },
          streamDetail: {
            requestId: "orc-detail-shell",
            subjectKey: "file:df-orc-0",
            stripe: 2,
            stream: 7,
            offset: 0,
            limit: 100,
            data: {
              stream: {
                streamReference: "orc-stream-2-7",
                stripeOrdinal: 2,
                streamOrdinal: 7,
                columnId: 1,
                kind: "DATA",
                offset: 66,
                length: 6,
                section: "data",
              },
              storedSampleBase64: "T1JD",
              sampledBytes: 3,
              sampleTruncated: true,
              storageEntries: {
                offset: 0,
                limit: 100,
                total: 1,
                items: [{
                  ordinal: 0,
                  kind: "compressedChunk",
                  streamRelativeOffset: 0,
                  fileOffset: 66,
                  headerBytes: 3,
                  payloadBytes: 3,
                  storedBytes: 6,
                }],
              },
              rowIndexEntries: { offset: 0, limit: 100, total: 0, items: [] },
              bloomEntries: { offset: 0, limit: 100, total: 0, items: [] },
              warnings: [],
            },
            loading: false,
            error: null,
          },
          preview: null,
          pageDetail: null,
        }
      : null,
    nestedAvro: routePage?.page === "data-file"
      && routePage.physical?.kind === "avroFile"
      ? {
          fileEvidence: null,
          header: {
            writerSchemaJson: '{"type":"record","name":"Row","fields":[{"name":"id","type":"int"}]}',
          },
          schema: {
            offset: 0,
            limit: 100,
            total: 1,
            items: [{ pointer: "", kind: "record", typeFamily: "nested", name: "Row" }],
          },
          blocks: {
            offset: 0,
            limit: 100,
            total: 1,
            items: [{
              blockReference: "avro-block-0",
              ordinal: 0,
              framingOffset: 240,
              payloadOffset: 242,
              storedBytes: 14,
              objectCount: 1,
              syncOffset: 256,
            }],
          },
          blockDetails: {},
          blockDetail: null,
          preview: null,
          pageDetail: null,
        }
      : null,
    preview: null,
    pageDetail: null,
    query: null,
  };
  return {
    tab,
    route,
    data,
    latestRun: null,
    ui: {
      quickLookExpanded: [],
      quickLookHover: null,
      quickLookRowFilter: {},
      activeSection: "overview",
      selectedRowGroup: null,
      selectedColumn: null,
      queryDraft: "",
      busy: null,
      error: null,
      errorCategory: null,
    },
    actions: paimonActions,
  };
}

function currentRevisionPaimonSession(): InspectionSessionBinding {
  const occurrenceRequest = {
    kind: "manifestOccurrences" as const,
    parent: null,
    offset: 0,
    limit: 100,
  };
  const occurrences = browserPaimonAccountPage(paimonOverview, occurrenceRequest);
  if (occurrences.kind !== "manifestOccurrences") throw new Error("occurrence page");
  const occurrence = occurrences.items[0]!;
  const entriesRequest = {
    kind: "manifestEntries" as const,
    parent: {
      kind: "manifestArtifact" as const,
      manifestArtifactReference: occurrence.manifestArtifactReference,
    },
    offset: 0,
    limit: 100,
  };
  const entries = browserPaimonAccountPage(paimonOverview, entriesRequest);
  const route: InspectionRoute = {
    root: "file",
    file: paimonRoute({
      page: "manifest",
      manifest: occurrence.manifestFileName,
      manifestOccurrenceReference: occurrence.manifestOccurrenceReference,
      accountRequest: entriesRequest,
    }),
  };
  const base = paimonSession("session-paimon", route);
  if (base.data.targetKind !== "paimonTable") throw new Error("Paimon session");
  return {
    ...base,
    data: {
      ...base.data,
      sessionProjection: {
        currentRevision: browserPaimonCurrentRevisionRoot(paimonOverview),
        currentRevisionRootPending: false,
        currentRevisionRootError: null,
        currentRevisionPage: entries,
        currentRevisionPagePending: null,
        currentRevisionPageError: null,
        outlineAccountPages: {
          [paimonAccountPageKey(occurrenceRequest)]: occurrences,
        },
        outlineStructure: { files: [], pending: [], errors: {} },
        retainedText: {
          snapshotJson: { committed: null, pending: false, error: null },
          schemaJson: { committed: null, pending: false, error: null },
        },
        currentRevisionRawValue: null,
        history: null,
        nonParquetPhysicalStructure: null,
      },
    },
    actions: {
      ...paimonActions,
      async loadCurrentRevisionRoot() {},
      async loadCurrentRevisionPage() {},
      async loadOutlineStructure() {},
      async revealDataFileIdentity() {},
      async loadCurrentRevisionRawValue() {},
      async loadCurrentRevisionText() {},
    },
  };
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
    heldPhaseUnits: { completedUnits: 3, totalUnits: 8, rowGroups: false },
    attempt: trackedOpenAttempt(), cancellable: true,
    failure: null, hasError: false, closing: false,
    ...over,
  };
}
