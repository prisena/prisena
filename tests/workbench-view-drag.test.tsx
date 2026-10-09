import { describe, expect, test } from "bun:test";
import { act, useState } from "react";
import { WorkbenchDockHost } from "../src/components/workbench/WorkbenchDockHost";
import { I18nProvider } from "../src/i18n";
import {
  createWorkbenchLayout,
  transitionWorkbenchLayout,
  type WorkbenchLayoutTransition,
  type WorkbenchViewId,
} from "../src/workbenchLayout";
import { mountReactDom } from "./reactDomFixture";
import { projectLayout } from "./workbenchLayoutFixtures";

/**
 * A View dragged by its header shows where it lands among a Side Bar's Views
 * the way Code-OSS's ViewPaneDropOverlay does: on the half of the View it
 * lands beside, with the header's image hanging from the pointer.
 */

const FILE_VIEWS: readonly WorkbenchViewId[] = ["workspaceExplorer", "activeTabOutline", "properties", "preview"];

function Dock({ record }: { record?(transition: WorkbenchLayoutTransition): void }) {
  const [state, setState] = useState(createWorkbenchLayout);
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

const box = (top: number, bottom: number, left = 48, width = 280) => () => ({
  x: left, y: top, left, top, right: left + width, bottom, width, height: bottom - top,
  toJSON: () => ({}),
}) as DOMRect;

/**
 * Lay the Primary Side Bar out as a page would: the Explorer over the
 * Outline, 300px each, and route hit testing to the Side Bar.
 */
function layOutPrimary(container: ParentNode) {
  const region = container.querySelector<HTMLElement>('[data-workbench-tool-region="primarySidebar"]')!;
  region.getBoundingClientRect = box(0, 600);
  region.querySelector<HTMLElement>(".workbench-dock-region__body")!.getBoundingClientRect = box(0, 600);
  const frame = (view: WorkbenchViewId) => region.querySelector<HTMLElement>(`[data-workbench-tool-view="${view}"]`)!;
  frame("workspaceExplorer").getBoundingClientRect = box(0, 300);
  frame("activeTabOutline").getBoundingClientRect = box(300, 600);
  frame("activeTabOutline").querySelector("header")!.getBoundingClientRect = box(300, 328);
  document.elementFromPoint = () => frame("workspaceExplorer");
  return { region, header: frame("activeTabOutline").querySelector("header")! };
}

const pointer = (type: string, clientY: number) => new window.PointerEvent(type, {
  bubbles: true, button: 0, pointerId: 9, clientX: 120, clientY,
});

describe("dragging a View by its header", () => {
  test("shows the half it lands in, carries the header's image and moves on release", async () => {
    const dom = await mountReactDom(<Dock />);
    try {
      const { region, header } = layOutPrimary(dom.container);
      await act(async () => { header.querySelector("strong")!.dispatchEvent(pointer("pointerdown", 314)); });
      await act(async () => { window.dispatchEvent(pointer("pointermove", 322)); });
      await act(async () => { window.dispatchEvent(pointer("pointermove", 40)); });

      const overlay = region.querySelector<HTMLElement>(".workbench-dock-drop-overlay");
      expect(overlay?.style.top).toBe("0px");
      expect(overlay?.style.height).toBe("150px");
      expect(overlay?.style.width).toBe("280px");
      // The half says where; the Region as a whole does not light up.
      expect(region.classList.contains("is-drop-target")).toBe(false);
      const image = document.body.querySelector<HTMLElement>(".workbench-tool-view-drag-image");
      expect(image?.textContent).toBe("Outline");
      expect(image?.getAttribute("aria-hidden")).toBe("true");
      expect(image?.style.width).toBe("280px");
      expect(image?.style.transform).toBe("translate3d(120px, 40px, 0)");
      expect(document.documentElement.classList.contains("is-sash-dragging")).toBe(true);
      expect(document.documentElement.style.getPropertyValue("--sash-drag-cursor")).toBe("grabbing");

      // The trailing half of the Explorer is the Outline's own slot.
      await act(async () => { window.dispatchEvent(pointer("pointermove", 260)); });
      expect(overlay?.style.top).toBe("150px");
      // Over the dragged View itself there is no drop.
      await act(async () => { window.dispatchEvent(pointer("pointermove", 420)); });
      expect(region.querySelector(".workbench-dock-drop-overlay")).toBeNull();

      await act(async () => { window.dispatchEvent(pointer("pointermove", 40)); });
      await act(async () => { window.dispatchEvent(pointer("pointerup", 40)); });
      expect([...region.querySelectorAll<HTMLElement>("[data-workbench-tool-view]")]
        .map((frame) => frame.dataset.workbenchToolView))
        .toEqual(["activeTabOutline", "workspaceExplorer"]);
      expect(region.querySelector(".workbench-dock-drop-overlay")).toBeNull();
      expect(document.body.querySelector(".workbench-tool-view-drag-image")).toBeNull();
      expect(document.documentElement.classList.contains("is-sash-dragging")).toBe(false);
      expect(document.documentElement.style.getPropertyValue("--sash-drag-cursor")).toBe("");
    } finally {
      await dom.dispose();
    }
  });

  test("leaves a View dropped back into its own slot as it was, collapsed or not", async () => {
    const transitions: WorkbenchLayoutTransition[] = [];
    const dom = await mountReactDom(<Dock record={(transition) => transitions.push(transition)} />);
    try {
      const { region, header } = layOutPrimary(dom.container);
      await act(async () => { header.querySelector<HTMLButtonElement>(".workbench-tool-view__collapse")!.click(); });
      transitions.length = 0;
      await act(async () => { header.querySelector("strong")!.dispatchEvent(pointer("pointerdown", 314)); });
      await act(async () => { window.dispatchEvent(pointer("pointermove", 322)); });
      await act(async () => { window.dispatchEvent(pointer("pointermove", 260)); });
      expect(region.querySelector<HTMLElement>(".workbench-dock-drop-overlay")?.style.top).toBe("150px");
      await act(async () => { window.dispatchEvent(pointer("pointerup", 260)); });
      expect(transitions).toEqual([]);
      expect(region.querySelector('[data-workbench-tool-view="activeTabOutline"]')?.classList.contains("is-collapsed")).toBe(true);
    } finally {
      await dom.dispose();
    }
  });

  test("puts nothing down when Escape ends the drag", async () => {
    const transitions: WorkbenchLayoutTransition[] = [];
    const dom = await mountReactDom(<Dock record={(transition) => transitions.push(transition)} />);
    try {
      const { region, header } = layOutPrimary(dom.container);
      await act(async () => { header.querySelector("strong")!.dispatchEvent(pointer("pointerdown", 314)); });
      await act(async () => { window.dispatchEvent(pointer("pointermove", 322)); });
      await act(async () => { window.dispatchEvent(pointer("pointermove", 40)); });
      expect(region.querySelector(".workbench-dock-drop-overlay")).not.toBeNull();
      await act(async () => { window.dispatchEvent(new window.KeyboardEvent("keydown", { key: "Escape" })); });
      await act(async () => { window.dispatchEvent(pointer("pointerup", 40)); });
      expect(transitions).toEqual([]);
      expect(region.querySelector(".workbench-dock-drop-overlay")).toBeNull();
      expect(document.body.querySelector(".workbench-tool-view-drag-image")).toBeNull();
      expect(document.documentElement.classList.contains("is-sash-dragging")).toBe(false);
    } finally {
      await dom.dispose();
    }
  });
});
