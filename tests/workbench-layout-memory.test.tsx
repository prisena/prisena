import { beforeAll, describe, expect, test } from "bun:test";
import { InspectorWorkbench } from "../src/components/workbench/InspectorWorkbench";
import { preloadDeferredPresentations } from "../src/components/workbench/deferredPresentations";
import { FormatFrontendProvider, createFixedFormatCapabilityStore } from "../src/formats/frontend";
import type { WorkbenchLayoutState } from "../src/generated/wire/types";
import { I18nProvider } from "../src/i18n";
import { ThemeProvider } from "../src/theme";
import type { WorkspacePaneBinding } from "../src/types";
import { createWorkbenchLayout } from "../src/workbenchLayout";
import {
  flushWorkbenchState,
  loadWorkbenchState,
  resetWorkbenchStateForTests,
  type WorkbenchStateBridge,
} from "../src/workbenchState";
import { idleGeneratorController } from "./generationFixtures";
import { completeNativeCapabilities } from "./nativeHostFake";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { noopWorkspaceActions, sessionBinding } from "./sessionFixtures";
import { emptyPane, paneOf } from "./workbenchFixtures";
import { applyLayout, moveView, toggleRegion } from "./workbenchLayoutFixtures";

/**
 * The Tool Dock layout across restarts (ADR-0173): a window starts from the
 * remembered layout, the startup Welcome closes every Region over it without
 * forgetting it, and only a Workspace window hands its layout back.
 */

beforeAll(preloadDeferredPresentations);

function rememberingBridge(layout: WorkbenchLayoutState | null) {
  const written: WorkbenchLayoutState[] = [];
  const bridge: WorkbenchStateBridge = {
    read: async () => ({ layout, presentation: {} }),
    rememberLayout: async (next) => {
      written.push(next);
    },
    rememberChoice: async () => {},
    listen: async () => () => {},
  };
  return { bridge, written };
}

function workbench(panes: WorkspacePaneBinding[], auxiliaryWindow = false) {
  return (
    <I18nProvider locale="en">
      <FormatFrontendProvider store={createFixedFormatCapabilityStore(completeNativeCapabilities())}>
        <ThemeProvider>
          <InspectorWorkbench auxiliaryWindow={auxiliaryWindow} generatorController={idleGeneratorController()}
            workspaceRoot={null} panes={panes} layout={{ kind: "pane", paneId: panes[0]!.id }}
            activePaneId={panes[0]!.id} rootSelectionInFlight={false} runningSessionIds={[]} error={null}
            errorCategory={null} workspaceActions={noopWorkspaceActions()} />
        </ThemeProvider>
      </FormatFrontendProvider>
    </I18nProvider>
  );
}

const regions = (container: ParentNode) => [...container.querySelectorAll("[data-workbench-tool-region]")]
  .map((region) => region.getAttribute("data-workbench-tool-region"))
  .sort();

const regionOf = (container: ParentNode, view: string) => container
  .querySelector(`[data-workbench-tool-view="${view}"]`)
  ?.closest("[data-workbench-tool-region]")
  ?.getAttribute("data-workbench-tool-region") ?? null;

// The reader moved the Outline to the right, closed the Primary Side Bar and
// docked Properties in the Panel.
const remembered = applyLayout(
  createWorkbenchLayout(),
  moveView("activeTabOutline", "secondarySidebar"),
  toggleRegion("primarySidebar"),
  moveView("properties", "bottomPanel", 0),
);

describe("the remembered Tool Dock layout", () => {
  test("starts the Welcome closed and opens the remembered Regions with the first Tab", async () => {
    const fake = rememberingBridge(remembered);
    resetWorkbenchStateForTests(fake.bridge);
    await loadWorkbenchState();
    const dom = await mountReactDom(workbench([emptyPane()]));
    try {
      expect(regions(dom.container)).toEqual([]);
      await dom.update(workbench([paneOf(sessionBinding())]));
      expect(regions(dom.container)).toEqual(["bottomPanel", "secondarySidebar"]);
      expect(regionOf(dom.container, "properties")).toBe("bottomPanel");
      expect(regionOf(dom.container, "activeTabOutline")).toBe("secondarySidebar");
      // Ending the Welcome is not a change of layout, so nothing is written.
      flushWorkbenchState();
      expect(fake.written).toEqual([]);
    } finally {
      await dom.dispose();
    }
  });

  test("a Workspace window hands back the layout the reader changes", async () => {
    const fake = rememberingBridge(null);
    resetWorkbenchStateForTests(fake.bridge);
    await loadWorkbenchState();
    const dom = await mountReactDom(workbench([paneOf(sessionBinding())]));
    try {
      // With nothing remembered, the Outline stands under the Explorer and
      // Properties beside the page.
      expect(regionOf(dom.container, "activeTabOutline")).toBe("primarySidebar");
      expect(regionOf(dom.container, "properties")).toBe("secondarySidebar");
      await dom.click(buttonNamed(dom.container, "Close Panel"));
      flushWorkbenchState();
      expect(fake.written).toHaveLength(1);
      expect(fake.written[0]!.regions.bottomPanel.visible).toBe(false);
      expect(fake.written[0]!.regions.primarySidebar.views).toEqual(["workspaceExplorer", "activeTabOutline"]);
      expect(fake.written[0]!.regions.secondarySidebar.views).toEqual(["properties", "planOperator"]);
      expect(fake.written[0]!.viewSizes).toEqual({});
    } finally {
      await dom.dispose();
    }
  });

  test("an Editor Window starts from the remembered layout but keeps none of its own", async () => {
    const fake = rememberingBridge(remembered);
    resetWorkbenchStateForTests(fake.bridge);
    await loadWorkbenchState();
    const dom = await mountReactDom(workbench([paneOf(sessionBinding())], true));
    try {
      expect(regionOf(dom.container, "properties")).toBe("bottomPanel");
      await dom.click(buttonNamed(dom.container, "Close Panel"));
      flushWorkbenchState();
      expect(fake.written).toEqual([]);
    } finally {
      await dom.dispose();
    }
  });
});
