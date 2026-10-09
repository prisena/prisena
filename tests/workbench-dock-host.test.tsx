import { describe, expect, test } from "bun:test";
import type { ComponentProps } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  WorkbenchDockHost,
  dockInsertionIndex,
  projectedInsertionIndexToStateIndex,
} from "../src/components/workbench/WorkbenchDockHost";
import { I18nProvider } from "../src/i18n";
import {
  createWorkbenchLayout,
  type WorkbenchLayoutState,
  type WorkbenchViewId,
  type WorkbenchViewport,
} from "../src/workbenchLayout";
import { elementWith, elements, labelled, openingTag } from "./markupQueries";
import {
  EMPTY_BOTTOM_PANEL,
  MAXIMIZE_PANEL,
  alignPanel,
  applyLayout,
  movePanel,
  moveView,
  projectLayout,
  propertiesInPanelLayout,
  resizeRegion,
  revealView,
  toggleRegion,
} from "./workbenchLayoutFixtures";

const FILE_VIEWS: readonly WorkbenchViewId[] = ["workspaceExplorer", "activeTabOutline", "properties", "preview"];
const BOTTOM_ALIGNMENTS = ["left", "center", "right", "justify"] as const;

/** The Dock over one layout state, projected into the desktop viewport unless a test says otherwise. */
function renderDock(
  state: WorkbenchLayoutState = createWorkbenchLayout(),
  { views, viewport, ...props }: { views?: readonly WorkbenchViewId[]; viewport?: WorkbenchViewport }
    & Partial<ComponentProps<typeof WorkbenchDockHost>> = {},
): string {
  return renderToStaticMarkup(
    <I18nProvider>
      <WorkbenchDockHost
        state={state}
        projection={projectLayout(state, viewport, views)}
        activity={null}
        editor={<div>Editor</div>}
        renderView={(view) => <div>{view}-content</div>}
        onTransition={() => {}}
        {...props}
      />
    </I18nProvider>,
  );
}

/** The opening tag of the control with this accessible name. */
const control = (markup: string, name: string) => openingTag(markup, "aria-label", name);

describe("Workbench Dock host", () => {
  test("stacks the Outline under the Explorer, draws Properties beside the page, and keeps data Tools in the Panel", () => {
    const markup = renderDock(undefined, { views: FILE_VIEWS });
    const primary = elementWith(markup, "data-workbench-tool-region", "primarySidebar");
    const side = elementWith(markup, "data-workbench-tool-region", "secondarySidebar");

    // A stacked Side Bar on the left: the Explorer first, the Outline under
    // it with a sash between them; the Properties sheet alone on the right.
    const explorer = primary.indexOf('data-workbench-tool-view="workspaceExplorer"');
    const sash = primary.indexOf('aria-label="Resize Explorer and Outline"');
    const outline = primary.indexOf('data-workbench-tool-view="activeTabOutline"');
    expect(explorer).toBeGreaterThan(-1);
    expect(sash).toBeGreaterThan(explorer);
    expect(outline).toBeGreaterThan(sash);
    expect(side).toContain('data-workbench-tool-view="properties"');
    expect(side).not.toContain("activeTabOutline");
    expect(side).not.toContain("workbench-dock-stack-sash");
    expect(side).toContain("properties-content");
    expect(markup).not.toContain('data-workbench-dock-tab-view="properties"');
    expect(markup).toContain(
      'id="workbench-dock-tab-bottomPanel-preview" type="button" role="tab" aria-selected="true"',
    );
  });

  test("keeps a borrowed Primary column within what the Editor can spare", () => {
    // The Side Bar was dragged wide, then closed; Connections still draws the
    // column at the Region's requested size, which projection does not count.
    const state = applyLayout(createWorkbenchLayout(), resizeRegion("primarySidebar", 1164), toggleRegion("primarySidebar"));
    const markup = renderDock(state, {
      views: FILE_VIEWS,
      primaryActivity: { active: true, label: "Connections", content: <div>connections</div> },
    });
    // 1440px less the standalone rail (56), the Secondary sash and Side Bar
    // (4 + 360) leaves the Editor 1020px; the column takes all but its 220.
    expect(markup).toContain("--dock-primary-size:800px");
    expect(control(markup, "Resize Primary Side Bar")).toContain('aria-valuemax="800"');
  });

  test("renders only the File Tab's Properties and Preview Tools with a coherent tablist", () => {
    const markup = renderDock(propertiesInPanelLayout(), { views: FILE_VIEWS });

    expect(markup).toContain('data-workbench-dock-tab-view="properties"');
    expect(markup).toContain('data-workbench-dock-tab-view="preview"');
    expect(markup).not.toContain('data-workbench-dock-tab-view="physicalEntries"');
    expect(markup).not.toContain('data-workbench-dock-tab-view="runResult"');
    expect(control(markup, "Maximize Panel")).not.toContain('disabled=""');
    expect(control(markup, "Maximize Panel")).toContain('aria-pressed="false"');
    expect(markup).toContain(
      'id="workbench-dock-tab-bottomPanel-properties" type="button" role="tab" aria-selected="true" aria-controls="workbench-dock-panel-bottomPanel-properties" tabindex="0"',
    );
    expect(markup).toContain(
      'id="workbench-dock-panel-bottomPanel-properties" role="tabpanel" aria-labelledby="workbench-dock-tab-bottomPanel-properties"',
    );
    expect(markup).toContain("preview-content");
    expect(markup).not.toContain("runResult-content");
  });

  test("renders Physical entries as a peer Bottom Panel tab immediately after Preview", () => {
    const markup = renderDock(undefined, { views: [...FILE_VIEWS, "physicalEntries"] });

    const preview = markup.indexOf('data-workbench-dock-tab-view="preview"');
    const physical = markup.indexOf('data-workbench-dock-tab-view="physicalEntries"');
    expect(preview).toBeGreaterThan(-1);
    expect(physical).toBeGreaterThan(preview);
    expect(markup.slice(preview + 1, physical)).not.toContain(
      'data-workbench-dock-tab-view="',
    );
  });

  test("projects a Run Result as the sole effective Panel tab", () => {
    const markup = renderDock(undefined, { views: ["workspaceExplorer", "activeTabOutline", "runResult"] });

    expect(markup).toContain('data-workbench-dock-tab-view="runResult"');
    expect(markup).not.toContain('data-workbench-dock-tab-view="properties"');
    expect(markup).not.toContain('data-workbench-dock-tab-view="preview"');
    expect(markup).not.toContain('data-workbench-dock-tab-view="physicalEntries"');
    expect(markup).toContain(
      'id="workbench-dock-tab-bottomPanel-runResult" type="button" role="tab" aria-selected="true" aria-controls="workbench-dock-panel-bottomPanel-runResult" tabindex="0"',
    );
    expect(markup).toContain("runResult-content");
    expect(markup).not.toContain("file-content");
    expect(markup).not.toContain("preview-content");
  });

  test("keeps a requested-visible Region as an explicit contextual drop target", () => {
    const panel = labelled(renderDock(undefined, { views: ["workspaceExplorer", "activeTabOutline"] }), "Bottom Panel");

    expect(panel).not.toContain('role="tablist"');
    expect(panel).toContain('data-workbench-empty-region="bottomPanel"');
  });

  test("maps contextual insertion slots without rewriting hidden View order", () => {
    const state = propertiesInPanelLayout();

    expect(projectedInsertionIndexToStateIndex(
      state,
      projectLayout(state, undefined, FILE_VIEWS),
      "properties",
      "bottomPanel",
      1,
    )).toBe(1);
    expect(applyLayout(state, { type: "view.reorder", view: "properties", toIndex: 1 })).toMatchObject({
      regions: {
        bottomPanel: { views: ["preview", "properties", "physicalEntries", "runResult"] },
      },
    });
  });

  test("uses one Panel title row with View, maximize, and close actions", () => {
    const panel = labelled(renderDock(propertiesInPanelLayout()), "Bottom Panel");

    expect(panel).toContain('role="tablist"');
    expect(panel).toContain('aria-label="Move Properties"');
    expect(panel).toContain('aria-label="Maximize Panel"');
    expect(panel).toContain('aria-label="Close Panel"');
    expect(elementWith(panel, "id", "workbench-dock-panel-bottomPanel-properties")).not.toContain("<header");
  });

  test("mounts a bottom Panel beside the center stack at the Shell grid seam", () => {
    const markup = renderDock(undefined, {
      activity: <div>Activity</div>,
      editor: <div data-editor-marker="true">Editor</div>,
    });

    const closedCenterStack = [
      '<div class="workspace-center-stack">',
      '<div class="workspace-editor-host">',
      '<div data-editor-marker="true">Editor</div>',
      "</div>",
      "</div>",
    ].join("");
    const centerEnd = markup.indexOf(closedCenterStack) + closedCenterStack.length;
    const sash = control(markup, "Resize Bottom Panel");
    const sashStart = markup.indexOf(sash);
    const panelStart = markup.indexOf('aria-label="Bottom Panel"');

    expect(markup).toContain(closedCenterStack);
    expect(centerEnd).toBeGreaterThan(closedCenterStack.length - 1);
    expect(sashStart).toBeGreaterThanOrEqual(centerEnd);
    expect(panelStart).toBeGreaterThan(sashStart);
    expect(sash).toContain('aria-orientation="horizontal"');
    // 920px viewport - 67px Shell chrome - 4px sash - 35px Editor restore
    // strip. This finite accessibility edge is also the actual pointer/End-key
    // edge; it must not fall back to the historical 410px fixed ceiling.
    expect(sash).toContain('aria-valuemax="814"');
    expect(sash).not.toContain("Infinity");

    const tall = renderDock(undefined, { viewport: { width: 1440, height: 1079 } });
    expect(control(tall, "Resize Bottom Panel")).toContain('aria-valuemax="973"');
  });

  test("allows every bottom Panel alignment to maximize", () => {
    for (const alignment of BOTTOM_ALIGNMENTS) {
      const markup = renderDock(applyLayout(createWorkbenchLayout(), alignPanel(alignment)));

      expect(control(markup, "Maximize Panel")).not.toContain('disabled=""');
      expect(control(markup, "Maximize Panel")).toContain('aria-pressed="false"');
    }
  });

  test("keeps side-docked Panel ordering and vertical resize geometry", () => {
    for (const position of ["left", "right"] as const) {
      const markup = renderDock(applyLayout(createWorkbenchLayout(), movePanel(position)), {
        editor: <div data-editor-marker="true">Editor</div>,
      });
      const sash = control(markup, "Resize Bottom Panel");
      const centerStart = markup.indexOf('data-editor-marker="true"');
      const panelStart = markup.indexOf('aria-label="Bottom Panel"');
      const sashStart = markup.indexOf(sash);

      expect(centerStart).toBeGreaterThan(-1);
      expect(panelStart).toBeGreaterThan(-1);
      expect(sashStart).toBeGreaterThan(-1);
      expect(
        position === "left"
          ? panelStart < sashStart && sashStart < centerStart
          : centerStart < sashStart && sashStart < panelStart,
      ).toBe(true);
      expect(sash).toContain('aria-orientation="vertical"');
      expect(control(markup, "Maximize Panel")).not.toContain('disabled=""');
    }
  });

  test("exposes a pressed Restore action while every bottom alignment is maximized", () => {
    for (const alignment of BOTTOM_ALIGNMENTS) {
      const markup = renderDock(applyLayout(createWorkbenchLayout(), alignPanel(alignment), MAXIMIZE_PANEL), {
        activity: <div data-activity-marker>Activity</div>,
        editor: <div data-editor-marker>Editor</div>,
      });
      expect(control(markup, "Restore Panel Size")).toContain('aria-pressed="true"');
      expect(markup).not.toContain('aria-label="Resize Bottom Panel"');
    }
  });

  test("resolves an exact insertion slot before, between, or after Views", () => {
    const spans = [
      { start: 0, end: 20 },
      { start: 20, end: 40 },
      { start: 40, end: 60 },
    ];
    expect(dockInsertionIndex(2, spans)).toBe(0);
    expect(dockInsertionIndex(22, spans)).toBe(1);
    expect(dockInsertionIndex(70, spans)).toBe(3);
    expect(dockInsertionIndex(58, spans)).toBe(3);
  });

  test("holds the chosen slot inside the sticky band of one View", () => {
    const spans = [{ start: 0, end: 100 }, { start: 100, end: 200 }];
    // Leading and trailing 40% commit outright.
    expect(dockInsertionIndex(30, spans, 1)).toBe(0);
    expect(dockInsertionIndex(70, spans, 0)).toBe(1);
    // The middle 20% keeps whichever neighbouring slot was already showing,
    // so a pointer resting near the midpoint cannot flicker between them.
    expect(dockInsertionIndex(50, spans, 0)).toBe(0);
    expect(dockInsertionIndex(50, spans, 1)).toBe(1);
    // With no slot to hold, the band falls back to the midpoint split.
    expect(dockInsertionIndex(45, spans, null)).toBe(0);
    expect(dockInsertionIndex(55, spans, null)).toBe(1);
    // A remembered slot that does not neighbour this View is ignored.
    expect(dockInsertionIndex(55, spans, 2)).toBe(1);
  });

  test("renders an origin Region as a drop destination after its final View moves", () => {
    const markup = renderDock(applyLayout(createWorkbenchLayout(), ...EMPTY_BOTTOM_PANEL));

    expect(markup).toContain('data-workbench-empty-region="bottomPanel"');
    // An empty tabbed region has no Tab strip, so it is marked to give its
    // note the whole region rather than the strip's track.
    expect(markup).toMatch(/class="workbench-dock-region is-bottomPanel is-tabbed is-empty"/);
    expect(markup).toContain('role="note" tabindex="0"');
    expect(markup).toContain('aria-label="Bottom Panel. Move a Tool View here"');
    expect(markup).toContain("Move a Tool View here");
  });
});
