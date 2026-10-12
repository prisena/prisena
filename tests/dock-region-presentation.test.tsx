import { expect, test } from "bun:test";
import { I18nProvider } from "../src/i18n";
import { WorkbenchDockHost } from "../src/components/workbench/WorkbenchDockHost";
import { RunResultToolView } from "../src/components/workbench/RunResultToolView";
import { WorkbenchProjectionProvider } from "../src/components/workbench/WorkbenchProjectionContext";
import { createWorkbenchLayout, type WorkbenchLayoutState, type WorkbenchLayoutTransition, type WorkbenchViewId } from "../src/workbenchLayout";
import { EMPTY_BOTTOM_PANEL, applyLayout, projectLayout, revealView } from "./workbenchLayoutFixtures";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { noopWorkspaceActions, sessionBinding } from "./sessionFixtures";
import { runTabBinding } from "./workspaceFixtures";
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
  expect(projectLayout(state, undefined, [...generationTools, "runResult"]).regions.bottomPanel)
    .toMatchObject({ emptyReason: null, activeViewId: "runResult", requestedSize: 220 });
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
  const dom = await mountReactDom(dock(state, transitions));
  try {
    const panel = dom.container.querySelector('[data-workbench-empty-region="bottomPanel"]')!;
    expect(panel.textContent).toContain("The active Tab has no Tool View for this region.");
    expect(panel.textContent).not.toContain("Move a Tool View here");
    await dom.click(buttonNamed(panel, "Hide Panel"));
    expect(transitions).toEqual([{ type: "region.toggle", region: "bottomPanel" }]);
    expect(state.regions.bottomPanel.views).toEqual(["preview", "physicalEntries", "selectedBytes", "runResult"]);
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

test("Run Result exposes a labeled maximize action and the same restore intent", async () => {
  const state = applyLayout(createWorkbenchLayout(), revealView("runResult"));
  const transitions: WorkbenchLayoutTransition[] = [];
  const dom = await mountReactDom(dock(state, transitions, [...generationTools, "runResult"]));
  try {
    const maximize = buttonNamed(dom.container, "Maximize Panel");
    expect(maximize.textContent).toBe("Maximize Panel");
    await dom.click(maximize);
    expect(transitions).toEqual([{ type: "panel.toggleMaximized" }]);
    const maximized = applyLayout(state, transitions[0]!);
    await dom.update(dock(maximized, transitions, [...generationTools, "runResult"]));
    await dom.click(buttonNamed(dom.container, "Restore Panel Size"));
    expect(transitions).toEqual([{ type: "panel.toggleMaximized" }, { type: "panel.toggleMaximized" }]);
  } finally { await dom.dispose(); }
});

test("Run Result context can be hidden and restored without losing focus or the immutable grid", async () => {
  const run = recordedQueryRun;
  const active = sessionBinding({ tab: runTabBinding(run.runId), runSnapshot: run });
  const dom = await mountReactDom(<I18nProvider><WorkbenchProjectionProvider panes={[paneOf(active)]} activePaneId="pane-1"
    rootSelectionInFlight={false} runningSessionIds={[]} actions={noopWorkspaceActions()}
    scrollMemory={{ read: () => 0, write: () => {} }}><RunResultToolView /></WorkbenchProjectionProvider></I18nProvider>);
  try {
    const grid = dom.container.querySelector('[role="grid"]');
    expect(grid).not.toBeNull();
    const hide = buttonNamed(dom.container, "Hide context");
    hide.focus();
    await dom.click(hide);
    expect(dom.container.querySelector('[data-rail-visible="false"]')).not.toBeNull();
    expect(document.activeElement).toBe(buttonNamed(dom.container, "Show context"));
    expect(dom.container.querySelector('[role="grid"]')).toBe(grid);
    await dom.click(buttonNamed(dom.container, "Show context"));
    expect(dom.container.querySelector('[data-rail-visible="true"]')).not.toBeNull();
    expect(document.activeElement).toBe(buttonNamed(dom.container, "Hide context"));
    expect(active.runSnapshot).toBe(run);
  } finally { await dom.dispose(); }
});
