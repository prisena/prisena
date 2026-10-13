import { beforeAll, describe, expect, test } from "bun:test";
import { act } from "react";
import { InspectorWorkbench } from "../src/components/workbench/InspectorWorkbench";
import { preloadDeferredPresentations } from "../src/components/workbench/deferredPresentations";
import { FormatFrontendProvider, createFixedFormatCapabilityStore } from "../src/formats/frontend";
import { I18nProvider } from "../src/i18n";
import { ThemeProvider } from "../src/theme";
import { PARQUET_PAGES, mockOverview, parquetDocument, recordedPage } from "./documentFixtures";
import { idleGeneratorController } from "./generationFixtures";
import { completeNativeCapabilities } from "./nativeHostFake";
import type { InspectionSessionBinding, SessionActions } from "../src/types";
import { noopWorkspaceActions, parquetPageRoute, sessionBinding } from "./sessionFixtures";
import { paneOf } from "./workbenchFixtures";
import { buttonNamed, mountReactDom } from "./reactDomFixture";

beforeAll(preloadDeferredPresentations);

function filePage(detail: boolean, actions?: Partial<SessionActions>) {
  if (!detail) return sessionBinding({ actions });
  const pageId = "page:0:0:1";
  const page = recordedPage(parquetDocument, PARQUET_PAGES.page001Detail, pageId);
  return sessionBinding({ route: parquetPageRoute(pageId), actions, document: {
    pages: { [pageId]: { status: "loaded", page } },
    descriptors: { [pageId]: { id: pageId, title: page.title, breadcrumbs: page.breadcrumbs, load: PARQUET_PAGES.page001 } },
  } });
}

function workbench(session: InspectionSessionBinding, auxiliaryWindow = false) {
  const pane = paneOf(session);
  return <I18nProvider locale="en"><FormatFrontendProvider store={createFixedFormatCapabilityStore(completeNativeCapabilities())}>
    <ThemeProvider><InspectorWorkbench auxiliaryWindow={auxiliaryWindow} generatorController={idleGeneratorController()} workspaceRoot={null}
      panes={[pane]} layout={{ kind: "pane", paneId: pane.id }} activePaneId={pane.id} rootSelectionInFlight={false}
      runningSessionIds={[]} error={null} errorCategory={null} workspaceActions={noopWorkspaceActions()} />
    </ThemeProvider>
  </FormatFrontendProvider></I18nProvider>;
}

async function mountWorkbench(detail: boolean, auxiliaryWindow = false) {
  return mountReactDom(workbench(filePage(detail), auxiliaryWindow));
}

function properties(container: ParentNode) {
  return container.querySelector<HTMLElement>('[data-workbench-tool-view="properties"]');
}

async function moveProperties(dom: Awaited<ReturnType<typeof mountReactDom>>, region: string) {
  const move = buttonNamed(dom.container, "Move Properties");
  await act(async () => { move.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })); });
  const item = [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find(element => element.textContent === `Move Properties to ${region}`);
  if (!item) throw new Error(`Missing move menu item for ${region}`);
  await dom.click(item);
}

describe("Page Tool reveal through the Workbench", () => {
  for (const detail of [false, true]) for (const activity of ["Generator", "Connections", "Explorer"]) {
    test(`${detail ? "Page Detail" : "file page"} reveals Properties in the primary side bar from ${activity}`, async () => {
      const dom = await mountWorkbench(detail);
      try {
        await moveProperties(dom, "Primary Side Bar");
        const identity = properties(dom.container)!.querySelector("h2")!.textContent;
        const region = properties(dom.container)!.closest("[data-workbench-tool-region]")!.getAttribute("data-workbench-tool-region");
        await dom.click(buttonNamed(dom.container, activity === "Generator" ? "Data generator" : activity));
        await dom.click(buttonNamed(dom.container.querySelector('[data-workbench-editor]') ?? dom.container, "Properties"));
        const revealed = properties(dom.container);
        expect(revealed).not.toBeNull();
        expect(revealed!.closest("[data-workbench-tool-region]")!.getAttribute("data-workbench-tool-region")).toBe(region);
        expect(revealed!.querySelector("h2")!.textContent).toBe(identity);
        expect(identity).toBe(detail ? "Page #1" : mockOverview.sourceName);
        expect(dom.container.querySelector('[aria-label="Explorer"]')!.getAttribute("aria-selected")).toBe("true");
      } finally { await dom.dispose(); }
    });
  }

  for (const region of ["Secondary Side Bar", "Bottom Panel"]) for (const activity of ["Generator", "Connections"]) {
    test(`revealing Properties in the ${region} preserves ${activity}`, async () => {
      const dom = await mountWorkbench(false);
      try {
        // Properties starts in the Secondary Side Bar (ADR-0173).
        if (region !== "Secondary Side Bar") await moveProperties(dom, region);
        expect(properties(dom.container)!.closest("[data-workbench-tool-region]")!.getAttribute("data-workbench-tool-region"))
          .toBe(region === "Secondary Side Bar" ? "secondarySidebar" : "bottomPanel");
        await dom.click(buttonNamed(dom.container, activity === "Generator" ? "Data generator" : activity));
        await dom.click(buttonNamed(dom.container, "Properties"));
        expect(properties(dom.container)).not.toBeNull();
        expect(buttonNamed(dom.container, activity === "Generator" ? "Data generator" : activity).getAttribute("aria-selected")).toBe("true");
      } finally { await dom.dispose(); }
    });
  }

  test("Editor Windows reveal Properties without an Activity Bar", async () => {
    const dom = await mountWorkbench(true, true);
    try {
      await dom.click(buttonNamed(dom.container, "Properties"));
      expect(properties(dom.container)?.querySelector("h2")?.textContent).toBe("Page #1");
      expect(dom.container.querySelector('[aria-label="Activity Bar"]')).toBeNull();
    } finally { await dom.dispose(); }
  });
});

describe("the Preview Tool's own read through the Workbench (ADR-0179)", () => {
  /** The ask waits one task, so the Workbench's leases are open when it lands. */
  const settle = () => act(async () => { await new Promise((resolve) => setTimeout(resolve, 10)); });

  test("asks for its page's rows while it is the Panel's selected Tool, and not behind another", async () => {
    let asks = 0;
    const actions = { ensurePreview: async () => { asks += 1; } };
    const dom = await mountReactDom(workbench(filePage(true, actions)));
    try {
      await settle();
      // Preview is the Panel's selected Tool by default.
      expect(asks).toBe(1);
      const tab = (view: string) => dom.container.querySelector<HTMLElement>(`[data-workbench-dock-tab-view="${view}"]`)!;
      await dom.click(tab("physicalEntries"));
      // Behind Physical entries the Tool asks nothing, even as its Tab's binding changes.
      await dom.update(workbench(filePage(true, actions)));
      await settle();
      expect(asks).toBe(1);
      await dom.click(tab("preview"));
      await settle();
      expect(asks).toBe(2);
    } finally { await dom.dispose(); }
  });
});
