import { describe, expect, test } from "bun:test";
import { act, useState } from "react";
import { WorkbenchDockHost } from "../src/components/workbench/WorkbenchDockHost";
import { I18nProvider } from "../src/i18n";
import {
  createWorkbenchLayout,
  transitionWorkbenchLayout,
  type WorkbenchLayoutState,
  type WorkbenchLayoutTransition,
  type WorkbenchViewId,
} from "../src/workbenchLayout";
import { mountReactDom } from "./reactDomFixture";
import { applyLayout, moveView, projectLayout } from "./workbenchLayoutFixtures";

/**
 * A View dragged by its header shows where it lands among a Side Bar's Views
 * the way Code-OSS's ViewPaneDropOverlay does: on the half of the View it
 * lands beside, with the header's image hanging from the pointer.
 */

const FILE_VIEWS: readonly WorkbenchViewId[] = ["workspaceExplorer", "activeTabOutline", "properties", "preview"];

function Dock({ initial, record }: {
  initial?: WorkbenchLayoutState;
  record?(transition: WorkbenchLayoutTransition): void;
}) {
  const [state, setState] = useState(() => initial ?? createWorkbenchLayout());
  return (
    <I18nProvider locale="en">
      <WorkbenchDockHost
        state={state}
        projection={projectLayout(state, undefined, FILE_VIEWS)}
        activity={null}
        editor={<div>Editor</div>}
        renderView={(view) => <div>{view}-content</div>}
        onTransition={(transition) => {
          record?.(transition);
          setState((current) => {
            const outcome = transitionWorkbenchLayout(current, transition);
            return outcome.ok ? outcome.state : current;
          });
        }}
      />
    </I18nProvider>
  );
}

interface Box { readonly left: number; readonly top: number; readonly right: number; readonly bottom: number }

function place(element: Element, { left, top, right, bottom }: Box) {
  element.getBoundingClientRect = () => ({
    x: left, y: top, left, top, right, bottom, width: right - left, height: bottom - top,
    toJSON: () => ({}),
  }) as DOMRect;
}

const contains = (element: Element, x: number, y: number) => {
  const { left, top, right, bottom } = element.getBoundingClientRect();
  return x >= left && x < right && y >= top && y < bottom;
};

/**
 * Lay out a Region as a page would: a 1px border around a body whose Views
 * stack from `top`, each given as [View, start, end].
 */
function layOutRegion(
  container: ParentNode,
  region: string,
  outer: Box,
  frames: ReadonlyArray<readonly [WorkbenchViewId, number, number]>,
) {
  const element = container.querySelector<HTMLElement>(`[data-workbench-tool-region="${region}"]`)!;
  place(element, outer);
  Object.defineProperty(element, "clientTop", { configurable: true, value: 1 });
  Object.defineProperty(element, "clientLeft", { configurable: true, value: 1 });
  const inner = { left: outer.left + 1, top: outer.top + 1, right: outer.right - 1, bottom: outer.bottom - 1 };
  place(element.querySelector(".workbench-dock-region__body")!, inner);
  for (const [view, start, end] of frames) {
    const frame = element.querySelector<HTMLElement>(`[data-workbench-tool-view="${view}"]`)!;
    place(frame, { ...inner, top: start, bottom: end });
    const header = frame.querySelector("header");
    if (header) place(header, { ...inner, top: start, bottom: start + 28 });
  }
  return element;
}

/** Hit testing finds the innermost laid-out element under the point. */
function routeHits(container: ParentNode) {
  document.elementFromPoint = (x: number, y: number) => {
    const candidates = [...container.querySelectorAll<HTMLElement>(
      "[data-workbench-dock-tab-view], [data-workbench-tool-view], [data-workbench-tool-region]",
    )].filter((element) => contains(element, x, y));
    return candidates.at(-1) ?? null;
  };
}

/** The Explorer over the Outline in a Primary Side Bar 600px tall. */
function layOutPrimary(container: ParentNode) {
  const region = layOutRegion(container, "primarySidebar", { left: 48, top: 0, right: 329, bottom: 602 }, [
    ["workspaceExplorer", 1, 301],
    ["activeTabOutline", 301, 601],
  ]);
  routeHits(container);
  return region;
}

const pointer = (type: string, clientX: number, clientY: number) => new window.PointerEvent(type, {
  bubbles: true, button: 0, pointerId: 9, clientX, clientY,
});

/** Press on a View's header title and pass the 5px threshold. */
async function pickUp(region: ParentNode, view: WorkbenchViewId, x: number, y: number) {
  const title = region.querySelector(`[data-workbench-tool-view="${view}"] > header strong`)!;
  await act(async () => { title.dispatchEvent(pointer("pointerdown", x, y)); });
  await act(async () => { window.dispatchEvent(pointer("pointermove", x + 3, y - 7)); });
}

async function moveTo(x: number, y: number) {
  await act(async () => { window.dispatchEvent(pointer("pointermove", x, y)); });
}

async function release(x: number, y: number) {
  await act(async () => { window.dispatchEvent(pointer("pointerup", x, y)); });
}

const order = (region: ParentNode) => [...region.querySelectorAll<HTMLElement>("[data-workbench-tool-view]")]
  .map((frame) => frame.dataset.workbenchToolView);

function expectReleased() {
  expect(document.querySelector(".workbench-dock-drop-overlay")).toBeNull();
  expect(document.body.querySelector(".workbench-tool-view-drag-image")).toBeNull();
  expect(document.documentElement.classList.contains("is-sash-dragging")).toBe(false);
  expect(document.documentElement.style.getPropertyValue("--sash-drag-cursor")).toBe("");
}

describe("dragging a View by its header", () => {
  test("shows the half it lands in, carries the header's image and moves on release", async () => {
    const dom = await mountReactDom(<Dock />);
    try {
      const region = layOutPrimary(dom.container);
      await pickUp(region, "activeTabOutline", 120, 315);
      await moveTo(120, 40);

      // Placed inside the Region's 1px border, over the Explorer's top half.
      const overlay = region.querySelector<HTMLElement>(".workbench-dock-drop-overlay");
      expect(overlay?.style.top).toBe("0px");
      expect(overlay?.style.left).toBe("0px");
      expect(overlay?.style.width).toBe("279px");
      expect(overlay?.style.height).toBe("150px");
      // The half says where; the Region as a whole does not light up.
      expect(region.classList.contains("is-drop-target")).toBe(false);
      const image = document.body.querySelector<HTMLElement>(".workbench-tool-view-drag-image");
      expect(image?.textContent).toBe("Outline");
      expect(image?.getAttribute("aria-hidden")).toBe("true");
      expect(image?.style.width).toBe("279px");
      expect(image?.style.transform).toBe("translate3d(120px, 40px, 0)");
      expect(document.documentElement.classList.contains("is-sash-dragging")).toBe(true);
      expect(document.documentElement.style.getPropertyValue("--sash-drag-cursor")).toBe("grabbing");

      // The trailing half of the Explorer is the Outline's own slot.
      await moveTo(120, 260);
      expect(overlay?.style.top).toBe("150px");
      // Over the dragged View itself there is no drop.
      await moveTo(120, 420);
      expect(region.querySelector(".workbench-dock-drop-overlay")).toBeNull();

      await moveTo(120, 40);
      await release(120, 40);
      expect(order(region)).toEqual(["activeTabOutline", "workspaceExplorer"]);
      expectReleased();
    } finally {
      await dom.dispose();
    }
  });

  test("leaves a View dropped back into its own slot as it was, even past a View this context hides", async () => {
    const collapsedOutline = (state: WorkbenchLayoutState) => applyLayout(state, {
      type: "view.collapse", view: "activeTabOutline",
    });
    for (const initial of [
      collapsedOutline(createWorkbenchLayout()),
      // Selected bytes sits between the two, but a page off its Bytes page does not show it.
      collapsedOutline(applyLayout(createWorkbenchLayout(), moveView("selectedBytes", "primarySidebar", 1))),
    ]) {
      const transitions: WorkbenchLayoutTransition[] = [];
      const dom = await mountReactDom(<Dock initial={initial} record={(transition) => transitions.push(transition)} />);
      try {
        const region = layOutRegion(dom.container, "primarySidebar", { left: 48, top: 0, right: 329, bottom: 602 }, [
          ["workspaceExplorer", 1, 573],
          ["activeTabOutline", 573, 601],
        ]);
        routeHits(dom.container);
        expect(order(region)).toEqual(["workspaceExplorer", "activeTabOutline"]);
        await pickUp(region, "activeTabOutline", 120, 590);
        await moveTo(120, 500);
        expect(region.querySelector<HTMLElement>(".workbench-dock-drop-overlay")?.style.top).toBe("286px");
        await release(120, 500);
        expect(transitions).toEqual([]);
        expect(region.querySelector('[data-workbench-tool-view="activeTabOutline"]')?.classList.contains("is-collapsed")).toBe(true);
        expectReleased();
      } finally {
        await dom.dispose();
      }
    }
  });

  test("takes a View from the other Side Bar in between two Views", async () => {
    const dom = await mountReactDom(<Dock />);
    try {
      const primary = layOutPrimary(dom.container);
      const secondary = layOutRegion(dom.container, "secondarySidebar", { left: 700, top: 0, right: 981, bottom: 602 }, [
        ["properties", 1, 601],
      ]);
      routeHits(dom.container);
      await pickUp(secondary, "properties", 800, 15);
      await moveTo(120, 320);
      expect(secondary.querySelector(".workbench-dock-drop-overlay")).toBeNull();
      const overlay = primary.querySelector<HTMLElement>(".workbench-dock-drop-overlay");
      expect(overlay?.style.top).toBe("300px");
      expect(overlay?.style.height).toBe("150px");
      await release(120, 320);
      expect(order(primary)).toEqual(["workspaceExplorer", "properties", "activeTabOutline"]);
      expectReleased();
    } finally {
      await dom.dispose();
    }
  });

  test("marks the slot between the Panel's Tool Tabs and lights the Panel whole", async () => {
    const dom = await mountReactDom(<Dock />);
    try {
      const primary = layOutPrimary(dom.container);
      const panel = dom.container.querySelector<HTMLElement>('[data-workbench-tool-region="bottomPanel"]')!;
      place(panel, { left: 48, top: 610, right: 981, bottom: 860 });
      place(panel.querySelector('[data-workbench-dock-tab-view="preview"]')!, { left: 60, top: 614, right: 160, bottom: 638 });
      await pickUp(primary, "activeTabOutline", 120, 315);
      await moveTo(150, 626);
      expect(panel.classList.contains("is-drop-target")).toBe(true);
      const tabs = [...panel.querySelector('[role="tablist"]')!.children].map((child) => (
        child.classList.contains("workbench-dock-drop-position")
          ? "|"
          : child.querySelector<HTMLElement>("[data-workbench-dock-tab-view]")?.dataset.workbenchDockTabView
      ));
      expect(tabs).toEqual(["preview", "|"]);
      expect(document.querySelector(".workbench-dock-drop-overlay")).toBeNull();
      await release(150, 626);
      expect([...panel.querySelectorAll<HTMLElement>("[data-workbench-dock-tab-view]")]
        .map((tab) => tab.dataset.workbenchDockTabView))
        .toEqual(["preview", "activeTabOutline"]);
      expect(order(primary)).toEqual(["workspaceExplorer"]);
      expectReleased();
    } finally {
      await dom.dispose();
    }
  });

  test("puts nothing down when Escape, a lost focus or a cancelled pointer ends the drag", async () => {
    const endings: ReadonlyArray<() => Event> = [
      () => new window.KeyboardEvent("keydown", { key: "Escape" }),
      () => new window.Event("blur"),
      () => pointer("pointercancel", 120, 40),
    ];
    for (const ending of endings) {
      const transitions: WorkbenchLayoutTransition[] = [];
      const dom = await mountReactDom(<Dock record={(transition) => transitions.push(transition)} />);
      try {
        const region = layOutPrimary(dom.container);
        await pickUp(region, "activeTabOutline", 120, 315);
        await moveTo(120, 40);
        expect(region.querySelector(".workbench-dock-drop-overlay")).not.toBeNull();
        await act(async () => { window.dispatchEvent(ending()); });
        expectReleased();
        // The drag is over: a later release drops nothing.
        await release(120, 40);
        expect(transitions).toEqual([]);
        expect(order(region)).toEqual(["workspaceExplorer", "activeTabOutline"]);
      } finally {
        await dom.dispose();
      }
    }
  });
});
