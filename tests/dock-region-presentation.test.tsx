import { expect, test } from "bun:test";
import { I18nProvider } from "../src/i18n";
import {
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";
import { WorkbenchDockHost } from "../src/components/workbench/WorkbenchDockHost";
import { PropertiesToolView } from "../src/components/workbench/PropertiesToolView";
import { WorkbenchProjectionProvider } from "../src/components/workbench/WorkbenchProjectionContext";
import { createWorkbenchLayout, type WorkbenchLayoutState, type WorkbenchLayoutTransition, type WorkbenchViewId } from "../src/workbenchLayout";
import { EMPTY_BOTTOM_PANEL, applyLayout, projectLayout, revealView } from "./workbenchLayoutFixtures";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { noopWorkspaceActions, sessionBinding } from "./sessionFixtures";
import { projectActiveTabTools, runTabBinding } from "./workspaceFixtures";
import { paneOf } from "./workbenchFixtures";
import { recordedQueryRun } from "./tabularFixtures";

const generationTools = ["workspaceExplorer", "activeTabOutline"] as const;

function dock(state: WorkbenchLayoutState, transitions: WorkbenchLayoutTransition[], tools: readonly WorkbenchViewId[] = generationTools) {
  return <I18nProvider><WorkbenchDockHost state={state} projection={projectLayout(state, undefined, tools)}
    activity={null} editor={<div>Editor</div>} renderView={view => <div>{view}</div>}
    onTransition={intent => { transitions.push(intent); }} /></I18nProvider>;
}

test("inapplicable Tools keep their assignment and the explicitly requested Panel size", () => {
  const state = createWorkbenchLayout();
  const before = structuredClone(state);
  const panel = projectLayout(state, undefined, generationTools).regions.bottomPanel;
  expect(panel.emptyReason).toBe("inapplicable");
  expect(panel.visible).toBe(true);
  expect(panel.requestedSize).toBe(220);
  expect(panel.effectiveSize).toBe(220);
  expect(state).toEqual(before);
  expect(projectLayout(state, undefined, [...generationTools, "preview"]).regions.bottomPanel)
    .toMatchObject({ emptyReason: null, activeViewId: "preview", requestedSize: 220 });
});

test("a Run Tab's Panel has no applicable Tool and its Secondary Side Bar holds the Run's Properties (ADR-0182 decision 6)", () => {
  const state = createWorkbenchLayout();
  const run = recordedQueryRun;
  const tools = projectActiveTabTools(sessionBinding({ tab: runTabBinding(run.runId), runSnapshot: run }));
  const projection = projectLayout(state, undefined, tools.availableViews);
  // The Panel keeps its size and says so; nothing hides or opens by itself.
  expect(projection.regions.bottomPanel).toMatchObject({
    emptyReason: "inapplicable", visible: true, requestedSize: 220, views: [],
  });
  expect(projection.regions.secondarySidebar).toMatchObject({
    emptyReason: null, visible: true, activeViewId: "properties",
  });
  expect(projection.regions.primarySidebar.views.map(({ id }) => id))
    .toEqual(["workspaceExplorer", "activeTabOutline"]);
  expect(state).toEqual(createWorkbenchLayout());
});

test("genuinely empty and reader-collapsed regions have distinct pure projections", () => {
  const state = createWorkbenchLayout();
  expect(projectLayout(applyLayout(state, ...EMPTY_BOTTOM_PANEL)).regions.bottomPanel.emptyReason).toBe("unassigned");
  const collapsed = applyLayout(state, ...state.regions.bottomPanel.views.map(view => ({ type: "view.collapse", view } as const)));
  expect(projectLayout(collapsed).regions.bottomPanel.emptyReason).toBe("collapsed");
  expect(projectLayout(collapsed).regions.bottomPanel.requestedSize).toBe(220);
});

test("the inapplicable Panel explains itself and Hide Panel sends only the existing visibility intent", async () => {
  const state = createWorkbenchLayout();
  const transitions: WorkbenchLayoutTransition[] = [];
  const dom = await mountReactDom(dock(state, transitions, ["workspaceExplorer", "activeTabOutline", "properties"]));
  try {
    const panel = dom.container.querySelector('[data-workbench-empty-region="bottomPanel"]')!;
    expect(panel.textContent).toContain("The active Tab has no Tool View for this region.");
    expect(panel.textContent).not.toContain("Move a Tool View here");
    await dom.click(buttonNamed(panel, "Hide Panel"));
    expect(transitions).toEqual([{ type: "region.toggle", region: "bottomPanel" }]);
    expect(state.regions.bottomPanel.views).toEqual(["preview", "physicalEntries", "selectedBytes"]);
    expect(state.regions.bottomPanel.visible).toBe(true);
  } finally { await dom.dispose(); }
});

test("a genuinely empty Panel keeps the real drop invitation", async () => {
  const dom = await mountReactDom(dock(applyLayout(createWorkbenchLayout(), ...EMPTY_BOTTOM_PANEL), []));
  try {
    const panel = dom.container.querySelector('[data-workbench-empty-region="bottomPanel"]')!;
    expect(panel.textContent).toContain("Move a Tool View here");
    expect(panel.querySelector("button")).toBeNull();
  } finally { await dom.dispose(); }
});

test("the Panel's maximize action is one icon for every Tool and sends the same restore intent", async () => {
  const state = applyLayout(createWorkbenchLayout(), revealView("preview"));
  const transitions: WorkbenchLayoutTransition[] = [];
  const dom = await mountReactDom(dock(state, transitions, [...generationTools, "preview"]));
  try {
    const maximize = buttonNamed(dom.container, "Maximize Panel");
    // No Tool labels it any more: the Run Result Tool that did is gone (ADR-0182).
    expect(maximize.textContent).toBe("");
    await dom.click(maximize);
    expect(transitions).toEqual([{ type: "panel.toggleMaximized" }]);
    const maximized = applyLayout(state, transitions[0]!);
    await dom.update(dock(maximized, transitions, [...generationTools, "preview"]));
    await dom.click(buttonNamed(dom.container, "Restore Panel Size"));
    expect(transitions).toEqual([{ type: "panel.toggleMaximized" }, { type: "panel.toggleMaximized" }]);
  } finally { await dom.dispose(); }
});

test("a Run Tab's Properties Tool states the Run, not its rows", async () => {
  const run = recordedQueryRun;
  const active = sessionBinding({ tab: runTabBinding(run.runId), runSnapshot: run });
  const store = createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest());
  const dom = await mountReactDom(<I18nProvider><FormatFrontendProvider store={store}>
    <WorkbenchProjectionProvider panes={[paneOf(active)]} activePaneId="pane-1"
      rootSelectionInFlight={false} runningSessionIds={[]} actions={noopWorkspaceActions()}
      scrollMemory={{ read: () => 0, write: () => {} }}><PropertiesToolView /></WorkbenchProjectionProvider>
  </FormatFrontendProvider></I18nProvider>);
  try {
    const tool = dom.container.querySelector('[role="region"]')!;
    expect(tool.getAttribute("aria-label")).toBe("Properties of Run 1");
    expect(tool.textContent).toContain("Results bounds");
    expect(tool.textContent).toContain("Table Bindings");
    // The Run's rows are its page's; no grid is drawn here.
    expect(dom.container.querySelector('[role="grid"]')).toBeNull();
    expect(active.runSnapshot).toBe(run);
  } finally { await dom.dispose(); }
});
