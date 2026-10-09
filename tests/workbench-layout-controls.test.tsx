import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import { en } from "../src/i18n/en";
import { WorkbenchIcon } from "../src/components/primitives/WorkbenchIcon";
import { WorkbenchLayoutControls } from "../src/components/workbench/WorkbenchLayoutControls";
import {
  createWorkbenchLayout,
  projectWorkbenchLayout,
  WORKBENCH_VIEW_IDS,
  type WorkbenchLayoutProjection,
} from "../src/workbenchLayout";
import { applyLayout, moveView, projectLayout, toggleRegion } from "./workbenchLayoutFixtures";

describe("Workbench layout controls", () => {
  test("keeps the common title-bar path compact and exposes a labelled dialog", () => {
    const markup = renderControls(projectLayout(createWorkbenchLayout()));

    expect(markup).toContain('role="group"');
    expect(markup).toContain('aria-label="Workbench layout controls"');
    expect(markup.match(/data-region=/g) ?? []).toHaveLength(3);
    expect(markup).toContain('aria-haspopup="dialog"');
    expect(markup).toContain('aria-label="Customize Layout"');
    expect(markup).not.toContain("Panel Position");
    expect(markup).not.toContain("Move Active Tab");
  });

  test("matches the Code-OSS title-bar order for layout toggles", () => {
    const markup = renderControls(projectLayout(createWorkbenchLayout()));
    const primary = markup.indexOf('data-region="primarySidebar"');
    const panel = markup.indexOf('data-region="bottomPanel"');
    const secondary = markup.indexOf('data-region="secondarySidebar"');
    const customize = markup.indexOf('aria-label="Customize Layout"');

    expect(primary).toBeGreaterThan(-1);
    expect(panel).toBeGreaterThan(primary);
    expect(secondary).toBeGreaterThan(panel);
    expect(customize).toBeGreaterThan(secondary);
  });

  test("binds four native alignment radios to projection and exact Codicons", async () => {
    const source = await componentSource();
    expect(source.match(/alignment: "(?:left|center|right|justify)"/g) ?? [])
      .toHaveLength(4);
    expect(source).toContain("projection.panelAlignment === item.alignment");
    expect(source).toContain('type="radio"');
    expect(source).toContain("checked={checked}");
    expect(source).toContain("onClick={checked ? alignPanel : undefined}");
    expect(source).toContain("onChange={checked ? () => undefined : alignPanel}");

    const icons = renderToStaticMarkup(
      <>
        <WorkbenchIcon name="panelAlignLeft" />
        <WorkbenchIcon name="panelAlignCenter" />
        <WorkbenchIcon name="panelAlignRight" />
        <WorkbenchIcon name="panelAlignJustify" />
      </>,
    );
    for (const codicon of [
      "layout-panel-left",
      "layout-panel-center",
      "layout-panel-right",
      "layout-panel-justify",
    ]) {
      expect(icons).toContain(`codicon-${codicon}`);
    }
    expect(en["layout.panelAlignment"]).toBe("Panel Alignment");
    expect(en["layout.panelAlignmentNote"])
      .toBe("Choosing an alignment moves the Panel to the bottom.");
  });

  test("uses requested visibility for both the toolbar and dialog controls", () => {
    const hiddenSecondary = applyLayout(createWorkbenchLayout(), toggleRegion("secondarySidebar"));

    const markup = renderControls(projectLayout(hiddenSecondary));
    const secondaryControls = markup.match(
      /<button[^>]*data-region="secondarySidebar"[^>]*>/g,
    ) ?? [];

    expect(secondaryControls).toHaveLength(1);
    for (const control of secondaryControls) {
      expect(control).toContain('aria-pressed="false"');
    }
    expect(markup).toContain("Toggle Secondary Side Bar · Hidden");
    // A Region the window is too narrow to show is still requested open.
    const suppressed = renderControls(projectLayout(createWorkbenchLayout(), { width: 600, height: 500 }));
    expect(suppressed.match(/<button[^>]*data-region="secondarySidebar"[^>]*>/)?.[0])
      .toContain('aria-pressed="true"');
    expect(suppressed).toContain("Toggle Secondary Side Bar · Temporarily unavailable at this window size");
  });

  test("draws a hidden part's toggle with its off mark, as the Code-OSS layout control does", () => {
    // layoutActions.ts, panelActions.ts and auxiliaryBarActions.ts toggle each
    // title-bar control between the part's icon and its `-off` icon.
    const toggles = (markup: string) => Object.fromEntries(
      [...markup.matchAll(/<button[^>]*data-region="(\w+)"[^>]*>(.*?)<\/button>/g)]
        .map((match) => [match[1], match[2]]),
    );
    const shown = toggles(renderControls(projectLayout(createWorkbenchLayout())));
    expect(shown.primarySidebar).toContain("codicon-layout-sidebar-left\"");
    expect(shown.bottomPanel).toContain("codicon-layout-panel\"");
    expect(shown.secondarySidebar).toContain("codicon-layout-sidebar-right\"");

    let hiddenLayout = createWorkbenchLayout();
    for (const region of ["primarySidebar", "bottomPanel", "secondarySidebar"] as const) {
      hiddenLayout = applyLayout(hiddenLayout, toggleRegion(region));
    }
    const hidden = toggles(renderControls(projectLayout(hiddenLayout)));
    expect(hidden.primarySidebar).toContain("codicon-layout-sidebar-left-off");
    expect(hidden.bottomPanel).toContain("codicon-layout-panel-off");
    expect(hidden.secondarySidebar).toContain("codicon-layout-sidebar-right-off");

    // A state is a variant of the part's mark, never a second icon name.
    const off = renderToStaticMarkup(<WorkbenchIcon name="bottomPanel" variant="off" />);
    expect(off).toContain("codicon-layout-panel-off");
  });

  test("offers no switch for a Region this window could only open empty", () => {
    // An Editor Window has no Explorer, so a Primary Side Bar holding only the
    // Explorer holds nothing it could ever show — and the toggle would be the
    // only way back out of it.
    const explorerAlone = applyLayout(createWorkbenchLayout(), moveView("activeTabOutline", "secondarySidebar"));
    const editorWindow = projectWorkbenchLayout(
      explorerAlone,
      { width: 1440, height: 920, activityBarVisible: false },
      WORKBENCH_VIEW_IDS,
      WORKBENCH_VIEW_IDS.filter((view) => view !== "workspaceExplorer"),
    );
    if (!editorWindow.ok) throw new Error(editorWindow.error.message);
    expect(editorWindow.projection.regions.primarySidebar.available).toBe(false);
    expect(editorWindow.projection.regions.primarySidebar.visible).toBe(false);
    expect(editorWindow.projection.regions.secondarySidebar.available).toBe(true);

    const markup = renderControls(editorWindow.projection);
    expect(markup).not.toContain('data-region="primarySidebar"');
    expect(markup).toContain('data-region="secondarySidebar"');
    expect(markup).toContain('data-region="bottomPanel"');
    expect(markup).not.toContain("Primary Side Bar");
    // A Region the *active Tab* has nothing for is a different absence: it
    // keeps its switch, and stays an explicit drop destination.
    const betweenTabs = projectLayout(createWorkbenchLayout(), undefined, ["workspaceExplorer"]);
    expect(betweenTabs.regions.bottomPanel.available).toBe(true);
    expect(renderControls(betweenTabs)).toContain('data-region="bottomPanel"');
    // By default the Outline stands under the Explorer (ADR-0174), so an
    // Editor Window opens that Side Bar with the Outline alone in it.
    const outlineBeside = projectWorkbenchLayout(
      createWorkbenchLayout(),
      { width: 1440, height: 920, activityBarVisible: false },
      WORKBENCH_VIEW_IDS,
      WORKBENCH_VIEW_IDS.filter((view) => view !== "workspaceExplorer"),
    );
    if (!outlineBeside.ok) throw new Error(outlineBeside.error.message);
    expect(outlineBeside.projection.regions.primarySidebar).toMatchObject({
      available: true,
      visible: true,
      views: [{ id: "activeTabOutline", collapsed: false }],
    });
  });

  test("keeps layout intents behind the two-prop adapter", async () => {
    const source = await componentSource();

    expect(source).toMatch(/projection: WorkbenchLayoutProjection;/);
    expect(source).toMatch(
      /onTransition\(transition: WorkbenchLayoutTransition\): void;/,
    );
    expect(source).toContain('type: "region.toggle"');
    expect(source).toContain('type: "panel.align"');
    expect(source).toContain('type: "reset"');
    expect(source).not.toContain('type: "panel.move"');
    expect(source).not.toContain("onOpenChange");
    expect(source.match(/export function/g) ?? []).toHaveLength(1);
  });
});

function componentSource(): Promise<string> {
  return Bun.file(new URL(
    "../src/components/workbench/WorkbenchLayoutControls.tsx",
    import.meta.url,
  )).text();
}

function renderControls(projection: WorkbenchLayoutProjection): string {
  return renderToStaticMarkup(
    <I18nProvider>
      <WorkbenchLayoutControls
        projection={projection}
        onTransition={() => {}}
      />
    </I18nProvider>,
  );
}
