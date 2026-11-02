import { describe, expect, test } from "bun:test";
import { act, useState } from "react";
import { Popover } from "../src/components/overlays/Popover";
import { WorkbenchDockHost } from "../src/components/workbench/WorkbenchDockHost";
import { WorkbenchLayoutControls } from "../src/components/workbench/WorkbenchLayoutControls";
import { I18nProvider } from "../src/i18n";
import {
  createWorkbenchLayout,
  transitionWorkbenchLayout,
  type WorkbenchLayoutState,
  type WorkbenchLayoutTransition,
  type WorkbenchViewId,
  type WorkbenchViewport,
} from "../src/workbenchLayout";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { applyLayout, movePanel, moveView, projectLayout, toggleRegion } from "./workbenchLayoutFixtures";

const FILE_VIEWS: readonly WorkbenchViewId[] = ["workspaceExplorer", "activeTabOutline", "properties", "preview"];
const MINIMUM = { width: 400, height: 270 };

async function mountLayout(initial = createWorkbenchLayout(), viewport: WorkbenchViewport = MINIMUM) {
  let current = initial;
  const transitions: WorkbenchLayoutTransition[] = [];
  function Layout() {
    const [state, setState] = useState(initial);
    current = state;
    const projection = projectLayout(state, viewport, FILE_VIEWS);
    const transition = (intent: WorkbenchLayoutTransition) => {
      transitions.push(intent);
      setState((previous) => {
        const next = transitionWorkbenchLayout(previous, intent);
        if (!next.ok) throw new Error(next.error.message);
        return next.state;
      });
    };
    return <I18nProvider locale="en">
      <WorkbenchLayoutControls projection={projection} onTransition={transition} />
      <WorkbenchDockHost state={state} projection={projection} onTransition={transition}
        activity={null} editor={<div><input aria-label="File editor" defaultValue="retained File state" /><input aria-label="Run editor" defaultValue="retained Run state" /></div>}
        renderView={(view) => <div data-view-identity={view}>{view}</div>} />
    </I18nProvider>;
  }
  const dom = await mountReactDom(<Layout />);
  const trigger = buttonNamed(dom.container, "Customize Layout");
  const open = async () => { trigger.focus(); await dom.click(trigger); };
  return { dom, trigger, open, transitions, state: () => current };
}

async function activateByKeyboard(button: HTMLButtonElement) {
  // happy-dom does not synthesize a native button's click default action.
  // Preserve its actual focus/keyboard event path, then emit that detail=0 click.
  button.focus();
  await act(async () => {
    button.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    button.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 0 }));
    button.dispatchEvent(new KeyboardEvent("keyup", { key: "Enter", bubbles: true }));
  });
}

/** Inject measured geometry only; browser visual qualification stays separate. */
function shortPopupGeometry(popup: HTMLElement, first: HTMLElement, last: HTMLElement) {
  Object.defineProperties(popup, {
    clientHeight: { configurable: true, value: 180 },
    scrollHeight: { configurable: true, value: 720 },
    clientTop: { configurable: true, value: 1 },
  });
  const rect = (top: number, height: number): DOMRect => ({
    x: 0, y: top, left: 0, right: 356, top, bottom: top + height, width: 356, height,
    toJSON: () => ({}),
  });
  popup.getBoundingClientRect = () => rect(40, 182);
  first.getBoundingClientRect = () => rect(141 - popup.scrollTop, 32);
  last.getBoundingClientRect = () => rect(721 - popup.scrollTop, 27);
}

async function tabFrom(element: HTMLElement, backwards = false) {
  await act(async () => {
    element.focus();
    element.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", shiftKey: backwards, bubbles: true, cancelable: true }));
  });
}

describe("recovering Tools suppressed by a small window", () => {
  test("explicitly moves Explorer into the bottom Panel at 400×270, preserving editor and View identities", async () => {
    const initial = applyLayout(createWorkbenchLayout(), toggleRegion("bottomPanel"));
    const layout = await mountLayout(initial);
    const { dom } = layout;
    try {
      const file = dom.container.querySelector<HTMLInputElement>('[aria-label="File editor"]')!;
      const run = dom.container.querySelector<HTMLInputElement>('[aria-label="Run editor"]')!;
      await dom.input(file, "edited File");
      expect(dom.container.querySelector('[data-workbench-tool-region="primarySidebar"]')).toBeNull();
      await layout.open();
      expect(layout.transitions).toEqual([]);
      const action = buttonNamed(document, "Move Explorer to Bottom Panel");
      expect(action.type).toBe("button");
      expect(action.tabIndex).toBe(0);
      await activateByKeyboard(action);
      expect(layout.transitions).toEqual([
        { type: "panel.move", position: "bottom" },
        { type: "view.move", view: "workspaceExplorer", toRegion: "bottomPanel" },
      ]);
      expect(dom.container.querySelector('[data-workbench-tool-region="bottomPanel"] [data-view-identity="workspaceExplorer"]')).not.toBeNull();
      expect(dom.container.querySelector('[aria-label="File editor"]')).toBe(file);
      expect(dom.container.querySelector('[aria-label="Run editor"]')).toBe(run);
      expect(file.value).toBe("edited File");
      expect(run.value).toBe("retained Run state");
      const final = layout.state();
      expect(final.regions.primarySidebar.requestedSize).toBe(initial.regions.primarySidebar.requestedSize);
      expect(final.regions.secondarySidebar).toEqual(initial.regions.secondarySidebar);
      expect(Object.values(final.regions).flatMap(({ views }) => views).sort())
        .toEqual(Object.values(initial.regions).flatMap(({ views }) => views).sort());
      const projection = projectLayout(final, MINIMUM, FILE_VIEWS);
      expect(projection.editor.width).toBeGreaterThanOrEqual(220);
      expect(projection.editor.height).toBeGreaterThanOrEqual(35);
      expect(projection.regions.primarySidebar.suppressed).toBe(true);
      expect(document.querySelector('[role="dialog"]')).toBeNull();
      await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)); });
      expect(document.activeElement === layout.trigger).toBe(true);
    } finally { await dom.dispose(); }
  });

  test("turns a suppressed side Panel downward and reveals its existing View without reordering it", async () => {
    const initial = applyLayout(createWorkbenchLayout(), moveView("workspaceExplorer", "bottomPanel", 0), movePanel("right"));
    const layout = await mountLayout(initial);
    try {
      await layout.open();
      await layout.dom.click(buttonNamed(document, "Move Explorer to Bottom Panel"));
      expect(layout.transitions).toEqual([
        { type: "panel.move", position: "bottom" },
        { type: "view.reveal", view: "workspaceExplorer" },
      ]);
      expect(layout.state().regions.bottomPanel.views).toEqual(initial.regions.bottomPanel.views);
      expect(layout.state().regions.bottomPanel.activeViewId).toBe("workspaceExplorer");
      expect(projectLayout(layout.state(), MINIMUM, FILE_VIEWS).regions.bottomPanel.visible).toBe(true);
    } finally { await layout.dom.dispose(); }
  });

  test("offers only currently available suppressed Views and Escape preserves the layout and restores focus", async () => {
    const layout = await mountLayout();
    try {
      await layout.open();
      expect(buttonNamed(document, "Move Explorer to Bottom Panel")).toBeDefined();
      expect(buttonNamed(document, "Move Outline to Bottom Panel")).toBeDefined();
      expect(buttonNamed(document, "Move Properties to Bottom Panel")).toBeDefined();
      expect(document.querySelector('[data-recover-workbench-view="preview"]')).toBeNull();
      expect(document.querySelector('[data-recover-workbench-view="planOperator"]')).toBeNull();
      buttonNamed(document, "Move Explorer to Bottom Panel").focus();
      await act(async () => { document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })); });
      expect(document.querySelector('[role="dialog"]')).toBeNull();
      await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)); });
      expect(document.activeElement === layout.trigger).toBe(true);
      expect(layout.transitions).toEqual([]);
      expect(layout.state()).toEqual(createWorkbenchLayout());
    } finally { await layout.dom.dispose(); }
  });

  test("keeps the focused control visible when Radix loops Tab in either direction", async () => {
    const layout = await mountLayout();
    try {
      await layout.open();
      const popup = document.querySelector<HTMLElement>('[role="dialog"]')!;
      const first = buttonNamed(document, "Move Explorer to Bottom Panel");
      const last = buttonNamed(document, "Reset Layout");
      shortPopupGeometry(popup, first, last);
      popup.scrollTop = 540;
      await tabFrom(last);
      expect(document.activeElement === first).toBe(true);
      expect(first.getBoundingClientRect().top).toBeGreaterThanOrEqual(41);
      expect(first.getBoundingClientRect().bottom).toBeLessThanOrEqual(221);
      const firstScroll = popup.scrollTop;
      await act(async () => { first.blur(); first.focus(); });
      expect(popup.scrollTop).toBe(firstScroll);
      await tabFrom(first, true);
      expect(document.activeElement === last).toBe(true);
      expect(last.getBoundingClientRect().top).toBeGreaterThanOrEqual(41);
      expect(last.getBoundingClientRect().bottom).toBeLessThanOrEqual(221);
      expect(popup.scrollTop).toBeGreaterThanOrEqual(0);
      expect(popup.scrollTop).toBeLessThanOrEqual(540);
      expect(layout.transitions).toEqual([]);
    } finally { await layout.dom.dispose(); }
  });

  test("a Popover without the optional focus callback keeps its existing focus loop and scroll behavior", async () => {
    const dom = await mountReactDom(<Popover trigger={<button type="button">Other popover</button>}
      ariaLabel="Other popover" contentClassName="other-popover">
      <button type="button">First unchanged</button><button type="button">Last unchanged</button>
    </Popover>);
    try {
      await dom.click(buttonNamed(dom.container, "Other popover"));
      const popup = document.querySelector<HTMLElement>('[role="dialog"]')!;
      const first = buttonNamed(document, "First unchanged");
      const last = buttonNamed(document, "Last unchanged");
      shortPopupGeometry(popup, first, last);
      popup.scrollTop = 540;
      await tabFrom(last);
      expect(document.activeElement === first).toBe(true);
      expect(popup.scrollTop).toBe(540);
      popup.scrollTop = 0;
      await tabFrom(first, true);
      expect(document.activeElement === last).toBe(true);
      expect(popup.scrollTop).toBe(0);
    } finally { await dom.dispose(); }
  });

  test("keeps the normal-size Customize Layout unchanged and does not offer hidden or occluded Views", async () => {
    for (const [state, viewport] of [
      [createWorkbenchLayout(), { width: 1440, height: 920 }],
      [applyLayout(createWorkbenchLayout(), toggleRegion("primarySidebar"), toggleRegion("secondarySidebar")), MINIMUM],
      [applyLayout(createWorkbenchLayout(), { type: "panel.toggleMaximized" }), MINIMUM],
    ] as const) {
      const layout = await mountLayout(state, viewport);
      try {
        await layout.open();
        expect(document.querySelector('[data-recover-workbench-view]')).toBeNull();
        expect(layout.transitions).toEqual([]);
        expect(layout.state()).toEqual(state);
      } finally { await layout.dom.dispose(); }
    }
  });
});
