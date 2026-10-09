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
import { applyLayout, projectLayout, toggleRegion } from "./workbenchLayoutFixtures";

/**
 * Every Dock boundary follows the pointer the way a Code-OSS sash does
 * (ADR-0174): what each drag, double-click and key asks of the layout.
 */

const FILE_VIEWS: readonly WorkbenchViewId[] = ["workspaceExplorer", "activeTabOutline", "properties", "preview"];

async function mountDock(state: WorkbenchLayoutState = createWorkbenchLayout()) {
  const transitions: WorkbenchLayoutTransition[] = [];
  const dom = await mountReactDom(
    <I18nProvider locale="en">
      <WorkbenchDockHost
        state={state}
        projection={projectLayout(state, undefined, FILE_VIEWS)}
        activity={null}
        editor={<div>Editor</div>}
        renderView={(view) => <div>{view}-content</div>}
        onTransition={(transition) => transitions.push(transition)}
      />
    </I18nProvider>,
  );
  return { dom, transitions };
}

/** A Dock that applies what it asks for, so every drag re-renders it. */
function StatefulDock() {
  const [state, setState] = useState(createWorkbenchLayout);
  return (
    <I18nProvider locale="en">
      <WorkbenchDockHost
        state={state}
        projection={projectLayout(state, undefined, FILE_VIEWS)}
        activity={null}
        editor={<div>Editor</div>}
        renderView={(view) => <div>{view}-content</div>}
        onTransition={(transition) => setState((current) => {
          const outcome = transitionWorkbenchLayout(current, transition);
          return outcome.ok ? outcome.state : current;
        })}
      />
    </I18nProvider>
  );
}

/** Give each element the height a laid-out page would. */
function layOut(heights: Readonly<Record<string, number>>, container: ParentNode) {
  for (const [view, height] of Object.entries(heights)) {
    const frame = container.querySelector<HTMLElement>(`[data-workbench-tool-view="${view}"]`)!;
    frame.getBoundingClientRect = () => ({
      x: 0, y: 0, left: 0, top: 0, right: 280, bottom: height, width: 280, height,
      toJSON: () => ({}),
    }) as DOMRect;
  }
}

async function drag(element: Element, axis: "x" | "y", ...positions: readonly number[]) {
  const at = (position: number) => (axis === "x" ? { clientX: position } : { clientY: position });
  const [start, ...moves] = positions;
  await act(async () => {
    element.dispatchEvent(new window.PointerEvent("pointerdown", { bubbles: true, button: 0, pointerId: 7, ...at(start!) }));
  });
  for (const position of moves) {
    await act(async () => {
      window.dispatchEvent(new window.PointerEvent("pointermove", { pointerId: 7, ...at(position) }));
    });
  }
  await act(async () => {
    window.dispatchEvent(new window.PointerEvent("pointerup", { pointerId: 7, ...at(moves.at(-1) ?? start!) }));
  });
}

const sashNamed = (container: ParentNode, name: string) => {
  const sash = container.querySelector<HTMLElement>(`[aria-label="${name}"]`);
  if (!sash) throw new Error(`Missing sash: ${name}`);
  return sash;
};

describe("the Dock's sashes", () => {
  test("a pane sash carries a drag through the stack and remembers every expanded View's height", async () => {
    const { dom, transitions } = await mountDock();
    try {
      layOut({ workspaceExplorer: 320, activeTabOutline: 300 }, dom.container);
      const sash = sashNamed(dom.container, "Resize Explorer and Outline");
      expect(sash.getAttribute("role")).toBe("separator");
      expect(sash.getAttribute("aria-valuenow")).toBe("50");
      // While dragged, the whole document keeps the row-resize cursor.
      await act(async () => {
        sash.dispatchEvent(new window.PointerEvent("pointerdown", { bubbles: true, button: 0, pointerId: 3, clientY: 400 }));
      });
      expect(document.documentElement.classList.contains("is-sash-dragging")).toBe(true);
      expect(document.documentElement.style.getPropertyValue("--sash-drag-cursor")).toBe("row-resize");
      expect(sash.hasAttribute("data-sash-active")).toBe(true);
      await act(async () => {
        window.dispatchEvent(new window.PointerEvent("pointermove", { pointerId: 3, clientY: 460 }));
        window.dispatchEvent(new window.PointerEvent("pointerup", { pointerId: 3, clientY: 460 }));
      });
      expect(document.documentElement.classList.contains("is-sash-dragging")).toBe(false);
      expect(document.documentElement.style.getPropertyValue("--sash-drag-cursor")).toBe("");
      expect(sash.hasAttribute("data-sash-active")).toBe(false);
      // Past the Outline's 148px minimum the drag stops.
      await drag(sash, "y", 400, 900);
      expect(transitions).toEqual([
        { type: "region.resizeViews", region: "primarySidebar", sizes: { workspaceExplorer: 380, activeTabOutline: 240 } },
        { type: "region.resizeViews", region: "primarySidebar", sizes: { workspaceExplorer: 472, activeTabOutline: 148 } },
      ]);
    } finally {
      await dom.dispose();
    }
  });

  test("a pane sash shares two Views evenly on a double-click and moves by key", async () => {
    const { dom, transitions } = await mountDock();
    try {
      layOut({ workspaceExplorer: 421, activeTabOutline: 200 }, dom.container);
      const sash = sashNamed(dom.container, "Resize Explorer and Outline");
      await act(async () => {
        sash.dispatchEvent(new window.MouseEvent("dblclick", { bubbles: true }));
      });
      await act(async () => {
        sash.dispatchEvent(new window.KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }));
        sash.dispatchEvent(new window.KeyboardEvent("keydown", { key: "Home", bubbles: true }));
      });
      expect(transitions).toEqual([
        { type: "region.resizeViews", region: "primarySidebar", sizes: { workspaceExplorer: 311, activeTabOutline: 310 } },
        { type: "region.resizeViews", region: "primarySidebar", sizes: { workspaceExplorer: 433, activeTabOutline: 188 } },
        { type: "region.resizeViews", region: "primarySidebar", sizes: { workspaceExplorer: 148, activeTabOutline: 473 } },
      ]);
    } finally {
      await dom.dispose();
    }
  });

  test("a Side Bar dragged below half its minimum snaps closed and opens again in the same drag", async () => {
    const { dom, transitions } = await mountDock();
    try {
      const sash = sashNamed(dom.container, "Resize Primary Side Bar");
      expect(sash.getAttribute("aria-valuemax")).toBe("800");
      // 280px wide: 200px left is 80px, under the 85px snap line.
      await drag(sash, "x", 500, 400, 300, 360);
      expect(transitions).toEqual([
        { type: "region.resize", region: "primarySidebar", requestedSize: 180 },
        { type: "region.toggle", region: "primarySidebar" },
        { type: "region.toggle", region: "primarySidebar" },
        { type: "region.resize", region: "primarySidebar", requestedSize: 170 },
      ]);
    } finally {
      await dom.dispose();
    }
  });

  test("a Region's sash names the one direction left at the end of its travel", async () => {
    const dom = await mountReactDom(<StatefulDock />);
    try {
      const sash = sashNamed(dom.container, "Resize Primary Side Bar");
      const cursor = () => document.documentElement.style.getPropertyValue("--sash-drag-cursor");
      await act(async () => {
        sash.dispatchEvent(new window.PointerEvent("pointerdown", { bubbles: true, button: 0, pointerId: 9, clientX: 500 }));
      });
      expect(cursor()).toBe("col-resize");
      // 280px wide with room to 800: past the stop only shrinking is left.
      await act(async () => {
        window.dispatchEvent(new window.PointerEvent("pointermove", { pointerId: 9, clientX: 1100 }));
      });
      expect(cursor()).toBe("w-resize");
      // The Side Bar re-rendered at its stop, its sash class with it, and the
      // highlight is still there.
      expect(sash.getAttribute("aria-valuenow")).toBe("800");
      expect(sash.classList.contains("is-at-maximum")).toBe(true);
      expect(sash.hasAttribute("data-sash-active")).toBe(true);
      await act(async () => {
        window.dispatchEvent(new window.PointerEvent("pointermove", { pointerId: 9, clientX: 600 }));
      });
      expect(cursor()).toBe("col-resize");
      expect(sash.classList.contains("is-at-maximum")).toBe(false);
      expect(sash.hasAttribute("data-sash-active")).toBe(true);
      await act(async () => {
        window.dispatchEvent(new window.PointerEvent("pointerup", { pointerId: 9, clientX: 600 }));
      });
      expect(cursor()).toBe("");
    } finally {
      await dom.dispose();
    }
  });

  test("a Region's sash returns it to its default size on a double-click", async () => {
    const { dom, transitions } = await mountDock();
    try {
      await act(async () => {
        sashNamed(dom.container, "Resize Bottom Panel")
          .dispatchEvent(new window.MouseEvent("dblclick", { bubbles: true }));
      });
      expect(transitions).toEqual([{ type: "region.resize", region: "bottomPanel", requestedSize: 220 }]);
    } finally {
      await dom.dispose();
    }
  });

  test("a closed Region keeps a sash at its edge that opens it when dragged out", async () => {
    const closed = applyLayout(createWorkbenchLayout(), toggleRegion("secondarySidebar"), toggleRegion("bottomPanel"));
    const { dom, transitions } = await mountDock(closed);
    try {
      const reveal = (region: string) => dom.container
        .querySelector<HTMLElement>(`.workbench-dock-resizer.is-revealing.is-${region}`);
      // Pointer only, and none for the Primary Side Bar, which is open.
      expect(reveal("primarySidebar")).toBeNull();
      expect(reveal("secondarySidebar")?.getAttribute("aria-hidden")).toBe("true");
      expect(reveal("secondarySidebar")?.hasAttribute("tabindex")).toBe(false);
      expect(reveal("bottomPanel")).not.toBeNull();
      // A small tug stays closed; past half the minimum it opens at the size
      // the pointer asks for, never below the minimum.
      await drag(reveal("secondarySidebar")!, "x", 1400, 1360, 1300, 1000);
      await drag(reveal("bottomPanel")!, "y", 860, 600);
      expect(transitions).toEqual([
        { type: "region.toggle", region: "secondarySidebar" },
        { type: "region.resize", region: "secondarySidebar", requestedSize: 170 },
        { type: "region.resize", region: "secondarySidebar", requestedSize: 400 },
        { type: "region.toggle", region: "bottomPanel" },
        { type: "region.resize", region: "bottomPanel", requestedSize: 260 },
      ]);
    } finally {
      await dom.dispose();
    }
  });
});
