import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import { en } from "../src/i18n/en";
import { WorkbenchIcon } from "../src/components/primitives/WorkbenchIcon";
import { WorkbenchLayoutControls } from "../src/components/workbench/WorkbenchLayoutControls";
import {
  createWorkbenchLayout,
  projectWorkbenchLayout,
  transitionWorkbenchLayout,
  WORKBENCH_VIEW_IDS,
  type WorkbenchLayoutProjection,
  type WorkbenchLayoutState,
  type WorkbenchViewId,
} from "../src/workbenchLayout";

describe("Workbench layout controls", () => {
  test("keeps the common title-bar path compact and exposes a labelled dialog", () => {
    const markup = renderControls(project(defaultLayout()));

    expect(markup).toContain('role="group"');
    expect(markup).toContain('aria-label="Workbench layout controls"');
    expect(markup.match(/data-region=/g) ?? []).toHaveLength(3);
    expect(markup).toContain('aria-haspopup="dialog"');
    expect(markup).toContain('aria-label="Customize Layout"');
    expect(markup).not.toContain("Panel Position");
    expect(markup).not.toContain("Move Active Tab");
  });

  test("matches the Code-OSS title-bar order for layout toggles", () => {
    const markup = renderControls(project(defaultLayout()));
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
    const hiddenSecondary = transitionWorkbenchLayout(defaultLayout(), {
      type: "region.toggle",
      region: "secondarySidebar",
    });
    if (!hiddenSecondary.ok) throw new Error(hiddenSecondary.error.message);

    const markup = renderControls(project(hiddenSecondary.state));
    const secondaryControls = markup.match(
      /<button[^>]*data-region="secondarySidebar"[^>]*>/g,
    ) ?? [];

    expect(secondaryControls).toHaveLength(1);
    for (const control of secondaryControls) {
      expect(control).toContain('aria-pressed="false"');
    }
    expect(markup).toContain("Toggle Secondary Side Bar · Hidden");
  });

  test("offers no switch for a Region this window could only open empty", () => {
    // An Editor Window has no Explorer, so its Primary Side Bar holds nothing
    // it could ever show — and the toggle would be the only way back out of it.
    const editorWindow = projectWorkbenchLayout(
      defaultLayout(),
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
    const betweenTabs = project(defaultLayout(), ["workspaceExplorer"]);
    expect(betweenTabs.regions.bottomPanel.available).toBe(true);
    expect(renderControls(betweenTabs)).toContain('data-region="bottomPanel"');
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

function defaultLayout(): WorkbenchLayoutState {
  return createWorkbenchLayout();
}

function componentSource(): Promise<string> {
  return Bun.file(new URL(
    "../src/components/workbench/WorkbenchLayoutControls.tsx",
    import.meta.url,
  )).text();
}

function project(
  state: WorkbenchLayoutState,
  availableViews: readonly WorkbenchViewId[] = WORKBENCH_VIEW_IDS,
): WorkbenchLayoutProjection {
  const outcome = projectWorkbenchLayout(
    state,
    { width: 1440, height: 920 },
    availableViews,
  );
  if (!outcome.ok) throw new Error(outcome.error.message);
  return outcome.projection;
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
