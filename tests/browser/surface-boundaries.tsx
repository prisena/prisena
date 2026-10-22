// Run through Vite at /tests/browser/surface-boundaries.html. This entry is not
// imported by the application or emitted by its production build. SSR cannot
// test React ErrorBoundary behavior, so these assertions use real createRoot.
// Its Session and Run are the recorded Worker document and Query the Browser
// Mock replays, loaded exactly as the mock-seeded application loads them.
import { useState } from "react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { loadBrowserMockSeed } from "../../src/api";
import { I18nProvider } from "../../src/i18n";
import {
  createFixedFormatCapabilityStore,
  createReducedFormatFrontendsForTest,
  FormatFrontendProvider,
} from "../../src/formats/frontend";
import type {
  DocumentSessionView,
  InspectionSessionBinding,
  InspectorWorkspaceActions,
  QueryRun,
  QueryRunExecution,
  RunRoute,
  SessionActions,
  WorkspacePaneBinding,
} from "../../src/types";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer } from "../../src/workbench/workspaceReducer";
import { projectSessionState } from "../../src/workbench/workspaceSelectors";
import { documentFileRoute, overviewFileRoute } from "../../src/workbench/inspectionRoute";
import { SessionRoute } from "../../src/components/workbench/SessionRoute";
import { WorkbenchDockHost } from "../../src/components/workbench/WorkbenchDockHost";
import { sessionPresentationResetKey } from "../../src/components/workbench/WorkbenchSurfaceBoundary";
import { WorkbenchPaneProjectionProvider, WorkbenchProjectionProvider } from "../../src/components/workbench/WorkbenchProjectionContext";
import { createWorkbenchLayout, projectWorkbenchLayout, transitionWorkbenchLayout, type WorkbenchViewId } from "../../src/workbenchLayout";
import "../../src/styles.css";

const report = document.querySelector<HTMLPreElement>("#report")!;
const fixture = document.querySelector<HTMLDivElement>("#fixture")!;
document.documentElement.style.overflow = "auto";
document.body.style.cssText = "height:auto;overflow:visible;padding:16px";
fixture.style.cssText = "height:720px;position:relative";
const results: string[] = [];
const uncaught: unknown[] = [];
const caught: unknown[] = [];
const sourceActions: string[] = [];
const privateMarker = "PRIVATE_SOURCE_CONTENT_MUST_NOT_APPEAR";
const root = createRoot(fixture, {
  onCaughtError: (error) => { caught.push(error); },
  onUncaughtError: (error) => { uncaught.push(error); },
});
const seed = await loadBrowserMockSeed();
if (seed === null || seed.run === undefined) throw new Error("The Browser Mock records no document and Query to replay");
// Producer-less, so the reduced test directory below decides Callability; so
// is its Run, since a Run Tab reads only a Run of the producer it froze.
const recordedRun: QueryRun = { ...seed.run, providerId: null };
const { worker: _producer, ...producerless } = seed.overview;
const overview: typeof seed.overview = producerless;
const capabilities = createReducedFormatFrontendsForTest({ declared: ["parquet.recognize", "parquet.open", "parquet.schema"] });
const store = createFixedFormatCapabilityStore(capabilities);
// Every Session and Workspace action is recorded and returns a Promise that
// never settles, as an asynchronous action does on a read the fixture never
// performs: a renderer that reads on its own (the Parquet Quick Look projects
// its account a tick after it mounts) waits instead of throwing outside every
// boundary.
const sourceAction = (name: string) => () => {
  sourceActions.push(name);
  return new Promise<never>(() => {});
};
const actions = new Proxy({}, {
  get(_target, name) { return sourceAction(String(name)); },
}) as SessionActions;
const workspaceActions = new Proxy({}, {
  get(_target, name) { return sourceAction(String(name)); },
}) as InspectorWorkspaceActions;
// The Tools a Tab offers (activeTabTools) in the default layout: Properties
// docks in the Secondary Side Bar and the Panel holds the data Tools (ADR-0173,
// ADR-0182). A File Tab offers Preview beside Physical entries, as on a page
// with physical entries, so the injected Tool failure, the Panel's active
// Preview, has a peer Tab in its strip. A Run Tab offers the Panel no Tool.
const FILE_TAB_TOOLS = ["workspaceExplorer", "activeTabOutline", "properties", "preview", "physicalEntries"] as const satisfies readonly WorkbenchViewId[];
const RUN_TAB_TOOLS = ["workspaceExplorer", "activeTabOutline", "properties"] as const satisfies readonly WorkbenchViewId[];

const landingRoute = overviewFileRoute(overview.targetKind);
let state = inspectorWorkspaceReducer(createInspectorWorkspaceState(), {
  type: "session/opened", placement: "current",
  session: { overview, openedAt: "2026-10-22T00:00:00.000Z", route: { root: "file", file: landingRoute } },
});
const projected = projectSessionState(state, overview.sessionId)!;
let session: InspectionSessionBinding = { ...projected, actions };
let failFile = true;
let failRun = false;
let failTool = false;
let fileAttempts = 0;
let toolAttempts = 0;
let manualVisualMode = false;
let testPanelHeight: number | null = null;
// Only the File page reads the Session's projected pages; the injected
// failure throws from inside the real Document renderer's read of them.
// Not enumerable, so React's development prop diffing (which walks enumerable
// props outside any boundary) never trips the injected failure itself.
const documentState: DocumentSessionView = { ...session.document };
Object.defineProperty(documentState, "pages", { enumerable: false, get() {
  fileAttempts += 1;
  if (failFile) throw new Error(privateMarker);
  return projected.document.pages;
} });
session = { ...session, document: documentState };
const fileSession = session;
/** One immutable Run whose row total, which its Run page states, throws while `failRun` holds. */
function injectedRun(runId: string): QueryRun {
  const run = { ...recordedRun, runId };
  Object.defineProperty(run, "totalRows", { enumerable: false, get() {
    if (failRun) throw new Error(privateMarker);
    return recordedRun.totalRows;
  } });
  return run;
}

/** The Run Tab binding of one succeeded Run, over the File Tab's Session. */
function runTabOver(runId: string, route: RunRoute, tabId?: string) {
  const execution: QueryRunExecution = {
    runId, displayOrdinal: 1, state: "succeeded", attemptId: `attempt-${runId}`, acceptedAtMillis: null,
    durationMs: 1, failure: null, input: { sql: recordedRun.sql, captureProfile: { runtimeMetrics: "collect" } },
  };
  return {
    runExecution: execution,
    tab: { ...fileSession.tab, ...(tabId ? { tabId } : {}), kind: "run" as const, route, runId,
      displayOrdinal: 1, pinned: false, execution, producer: null, closeHeld: false },
  };
}

function PeerPane() {
  const [count, setCount] = useState(0);
  return <button data-peer onClick={() => setCount(count + 1)}>Other pane: {count}</button>;
}

function Harness() {
  const [layout, updateLayout] = useState(createWorkbenchLayout);
  const [navigation, navigate] = useState(0);
  const panes: WorkspacePaneBinding[] = [{
    id: "pane-test", tabs: [session.tab], activeTabId: session.tab.tabId,
    activeSession: session, activeGeneration: null,
  }];
  const resized = testPanelHeight === null ? null : transitionWorkbenchLayout(layout, {
    type: "region.resize", region: "bottomPanel", requestedSize: testPanelHeight,
  });
  if (resized && !resized.ok) throw new Error("Invalid test Panel height");
  const effectiveLayout = resized?.ok ? resized.state : layout;
  const projectedLayout = projectWorkbenchLayout(effectiveLayout, manualVisualMode
    ? { width: fixture.clientWidth, height: fixture.clientHeight }
    : { width: 1280, height: 720 },
    session.tab.kind === "run" ? RUN_TAB_TOOLS : FILE_TAB_TOOLS);
  if (!projectedLayout.ok) throw new Error("Invalid test layout");
  return (
    <I18nProvider>
      <FormatFrontendProvider store={store}>
        <WorkbenchProjectionProvider panes={panes} activePaneId="pane-test"
          rootSelectionInFlight={false} runningSessionIds={[]}
          scrollMemory={{ read: () => 0, write() {} }} actions={workspaceActions}>
          <WorkbenchDockHost state={effectiveLayout} projection={projectedLayout.projection}
            activity={null}
            viewResetKey={() => sessionPresentationResetKey(session)}
            onTransition={(event) => updateLayout((current) => {
              const outcome = transitionWorkbenchLayout(current, event);
              if (!outcome.ok) throw new Error("Invalid test layout transition");
              return outcome.state;
            })}
            renderView={(view) => {
              if (view === "preview") {
                toolAttempts += 1;
                if (failTool) throw new Error(privateMarker);
              }
              return <div data-tool={view}>{view} retained content</div>;
            }}
            editor={(
              <div className="fixture-editor">
                <div className="fixture-editor__toolbar">
                  <button type="button" data-navigation onClick={() => navigate(navigation + 1)}>Tabs usable: {navigation}</button>
                  <PeerPane />
                </div>
                <div className="inspection-session-surface">
                  <div className="inspection-session-workarea">
                    <WorkbenchPaneProjectionProvider paneId="pane-test">
                      <SessionRoute session={session} />
                    </WorkbenchPaneProjectionProvider>
                  </div>
                </div>
              </div>
            )}
          />
        </WorkbenchProjectionProvider>
      </FormatFrontendProvider>
    </I18nProvider>
  );
}

function render() { flushSync(() => root.render(<Harness />)); }
function click(selector: string) {
  const button = fixture.querySelector<HTMLButtonElement>(selector);
  if (!button) throw new Error(`Missing control: ${selector}`);
  flushSync(() => button.click());
}
function check(condition: unknown, label: string) {
  if (!condition) throw new Error(label);
  results.push(`PASS ${label}`);
}
const failure = (surface: string) => fixture.querySelector(`[data-surface-failure="${surface}"]`);

try {
  render();
  check(failure("file") !== null, "actual File document render failure is confined to its page");
  check(fixture.querySelector('[data-tool="properties"]'), "File failure keeps a Tool mounted");
  check(!fixture.textContent?.includes(privateMarker), "fallback never exposes the exception payload");
  click("[data-peer]");
  click("[data-navigation]");
  check(fixture.textContent?.includes("Other pane: 1") && fixture.textContent.includes("Tabs usable: 1"),
    "other pane state and Tab controls remain interactive");
  const attempts = fileAttempts;
  session = { ...session, ui: { ...session.ui, queryDraft: "SELECT 2" } };
  render();
  check(fileAttempts === attempts, "parent updates do not retry a failed File renderer");
  click('[data-surface-failure="file"] button');
  check(failure("file") && fileAttempts > attempts, "a persistent error stays local after explicit display retry");
  failFile = false;
  click('[data-surface-failure="file"] button');
  check(!failure("file") && fixture.textContent?.includes("Other pane: 1"), "display retry recovers without remounting the peer pane");
  check(sourceActions.length === 0, "File display retry dispatches no read, Open, Query or Generate action");

  failTool = true;
  render();
  check(failure("tool")?.closest('[data-workbench-tool-view="preview"]'),
    "Tool contribution callback throwing before JSX is confined to its frame");
  check(fixture.querySelector('[data-tool="physicalEntries"]') && fixture.querySelector('[data-tool="properties"]')
    && fixture.querySelector("[data-navigation]"),
  "Tool failure preserves other Tools and the Editor");
  click('[data-workbench-dock-tab-view="physicalEntries"]');
  check(fixture.querySelector('[data-workbench-dock-tab-view="physicalEntries"]')?.getAttribute("aria-selected") === "true",
    "Tool tabs remain interactive after a Tool failure");
  click('[data-workbench-dock-tab-view="preview"]');
  const previousToolAttempts = toolAttempts;
  render();
  check(toolAttempts === previousToolAttempts, "unchanged Tool identity does not automatically retry");
  failTool = false;
  click('[data-surface-failure="tool"] button');
  check(!failure("tool"), "explicit Tool display retry recovers its content");

  failFile = true;
  session = { ...fileSession, tab: { ...fileSession.tab, sourceRevision: "revision-b" } };
  render();
  check(failure("file"), "a new source revision is rendered and can fail independently");
  failFile = false;
  session = { ...session, tab: { ...session.tab, sessionId: "replacement-session" } };
  render();
  check(!failure("file"), "replacing the Session clears the old presentation failure");
  failFile = true;
  session = { ...session, route: { root: "file", file: documentFileRoute(overview.targetKind, "row-groups", overview.document.pages[0]!.id) } };
  render();
  check(failure("file"), "a changed File route receives its own render attempt");
  failFile = false;
  session = { ...session, route: fileSession.route };
  render();
  check(!failure("file"), "navigating to another route clears the old failure");

  failRun = true;
  const runRoute: RunRoute = { root: "run", view: "results", part: "rows" };
  session = { ...fileSession, route: runRoute,
    runSnapshot: injectedRun("run-a"),
    ...runTabOver("run-a", runRoute) };
  render();
  check(failure("run"), "actual Run page failure is confined to its page");
  failRun = false;
  session = { ...session, runSnapshot: injectedRun("run-b"),
    ...runTabOver("run-b", runRoute, session.tab.tabId) };
  render();
  check(!failure("run"), "a replacement immutable Run clears the old failure even with the same Tab and route");
  check(sourceActions.length === 0, "all recovery and identity resets preserve zero source action calls");
  check(uncaught.length === 0 && caught.length >= 5, "React catches every injected failure without an uncaught root error");

  // The minimum admitted Panel is 120px, leaving an 86px Tool body after its
  // own frame and tab strip. The fallback, not an ancestor or the whole page,
  // must scroll to make Retry reachable when its natural content is taller.
  // A Run Tab offers the Panel no Tool, so this is the File Tab's Preview.
  session = fileSession;
  const previousFixtureHeight = fixture.style.height;
  fixture.style.height = `${Math.max(200, Math.min(440, window.innerHeight - fixture.getBoundingClientRect().top - 16))}px`;
  testPanelHeight = 120;
  failTool = true;
  render();
  const shortBody = fixture.querySelector<HTMLElement>("#workbench-tool-view-preview")!;
  const shortFailure = failure("tool") as HTMLElement;
  const shortRetry = shortFailure.querySelector<HTMLButtonElement>("button")!;
  const bodyBounds = shortBody.getBoundingClientRect();
  const failureBounds = shortFailure.getBoundingClientRect();
  const overflowY = getComputedStyle(shortFailure).overflowY;
  results.push(`MEASURE short Tool body=${Math.round(bodyBounds.height)}px fallback=${Math.round(failureBounds.height)}px overflowY=${overflowY} retryBottom=${Math.round(shortRetry.getBoundingClientRect().bottom - bodyBounds.top)}px`);
  check(bodyBounds.height >= 80 && bodyBounds.height <= 100, "regression uses the real short Tool body");
  check(failureBounds.top >= bodyBounds.top && failureBounds.bottom <= bodyBounds.bottom,
    "fallback border and margins fit inside the short Tool body");
  check((overflowY === "auto" || overflowY === "scroll") && shortFailure.scrollHeight > shortFailure.clientHeight,
    "the short fallback owns its overflowing content in a scroll container");
  const pageScroll = document.scrollingElement!.scrollTop;
  shortFailure.scrollTop += Math.max(0,
    shortRetry.getBoundingClientRect().bottom - (failureBounds.top + shortFailure.clientTop + shortFailure.clientHeight) + 2);
  const reachable = shortRetry.getBoundingClientRect();
  const viewportTop = shortFailure.getBoundingClientRect().top + shortFailure.clientTop;
  check(shortFailure.scrollTop > 0 && reachable.top >= viewportTop
    && reachable.bottom <= viewportTop + shortFailure.clientHeight,
  "scrolling the fallback brings the whole Retry button into its visible area");
  check(document.scrollingElement!.scrollTop === pageScroll,
    "reaching Retry scrolls only the fallback, not the page");
  failTool = false;
  click('[data-surface-failure="tool"] button');
  check(!failure("tool") && sourceActions.length === 0,
    "the reachable Retry recovers the short Tool without source actions");
  testPanelHeight = null;
  fixture.style.height = previousFixtureHeight;
  render();
  report.dataset.result = "passed";
} catch (error) {
  report.dataset.result = "failed";
  results.push(`FAIL ${error instanceof Error ? error.message : "unknown test failure"}`);
}
report.textContent = results.join("\n");

// Manual visual QA exists solely in this non-shipping test entry. It uses the
// actual viewport and CSS theme tokens without reading or persisting Settings.
let manualSequence = 0;
const manualStatus = document.querySelector<HTMLSpanElement>("#manual-status")!;
const controls = document.querySelector<HTMLDivElement>("#manual-controls")!;
const testDetails = document.querySelector<HTMLDetailsElement>("#test-details")!;
function sizeManualFixture() {
  if (!manualVisualMode) return;
  const top = fixture.getBoundingClientRect().top;
  fixture.style.height = `${Math.max(200, window.innerHeight - top - 16)}px`;
}
function showFailure(surface: "file" | "run" | "tool") {
  manualVisualMode = true;
  testPanelHeight = new URLSearchParams(window.location.search).get("panel") === "120" ? 120 : null;
  document.documentElement.style.overflow = "hidden";
  document.body.dataset.visualFixture = "true";
  document.body.style.cssText = "height:100%;min-width:0;overflow:hidden;padding:16px;display:grid;grid-template-rows:auto minmax(0,1fr)";
  testDetails.open = false;
  manualSequence += 1;
  failFile = surface === "file";
  failRun = surface === "run";
  failTool = surface === "tool";
  const route: RunRoute = { root: "run", view: "results", part: "rows" };
  session = surface === "run"
    ? { ...fileSession, route, runSnapshot: injectedRun(`visual-run-${manualSequence}`),
      ...runTabOver(`visual-run-${manualSequence}`, route, `visual-run-${manualSequence}`) }
    : { ...fileSession, tab: { ...fileSession.tab, tabId: `visual-file-${manualSequence}` } };
  manualStatus.textContent = `${surface} failure · injected exception remains active`;
  sizeManualFixture();
  render();
  if (surface === "tool") click('[data-workbench-dock-tab-view="preview"]');
}
function setFixtureTheme(theme: "light" | "dark") {
  document.documentElement.dataset.theme = theme;
  document.documentElement.style.colorScheme = theme;
  for (const button of controls.querySelectorAll<HTMLButtonElement>("[data-fixture-theme]")) {
    button.setAttribute("aria-pressed", String(button.dataset.fixtureTheme === theme));
  }
}
for (const button of controls.querySelectorAll<HTMLButtonElement>("[data-inject]")) {
  button.addEventListener("click", () => showFailure(button.dataset.inject as "file" | "run" | "tool"));
}
for (const button of controls.querySelectorAll<HTMLButtonElement>("[data-fixture-theme]")) {
  button.addEventListener("click", () => setFixtureTheme(button.dataset.fixtureTheme as "light" | "dark"));
}
document.querySelector("#allow-retry")!.addEventListener("click", () => {
  failFile = false;
  failRun = false;
  failTool = false;
  manualStatus.textContent = "Exception removed · use the view’s Retry display button";
});
window.addEventListener("resize", () => {
  if (!manualVisualMode) return;
  sizeManualFixture();
  render();
});
testDetails.addEventListener("toggle", () => {
  if (!manualVisualMode) return;
  sizeManualFixture();
  render();
});
controls.hidden = false;
const params = new URLSearchParams(window.location.search);
setFixtureTheme(params.get("theme") === "light" ? "light" : "dark");
const visual = params.get("visual");
if (visual === "file" || visual === "run" || visual === "tool") showFailure(visual);
