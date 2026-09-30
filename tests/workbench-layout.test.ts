import { describe, expect, test } from "bun:test";

import {
  WORKBENCH_REGION_SIZE_BOUNDS,
  createWorkbenchLayout,
  createWelcomeWorkbenchLayout,
  projectWorkbenchLayout,
  transitionWorkbenchLayout,
  workbenchRegionSizeBounds,
  type WorkbenchLayoutState,
  type WorkbenchLayoutTransition,
} from "../src/workbenchLayout";
import {
  EMPTY_BOTTOM_PANEL,
  MAXIMIZE_PANEL,
  RESET_LAYOUT,
  alignPanel,
  applyLayout,
  movePanel,
  moveView,
  projectLayout,
  resizeRegion,
  revealView,
  toggleRegion,
} from "./workbenchLayoutFixtures";

describe("Workbench Layout", () => {
  test("creates owner-approved Variant A without domain state", () => {
    expect(createWorkbenchLayout()).toEqual({
      regions: {
        primarySidebar: {
          views: ["workspaceExplorer"],
          activeViewId: "workspaceExplorer",
          visible: true,
          requestedSize: 280,
        },
        secondarySidebar: {
          views: ["activeTabOutline"],
          activeViewId: "activeTabOutline",
          visible: true,
          requestedSize: 360,
        },
        bottomPanel: {
          views: ["properties", "preview", "physicalEntries", "runResult"],
          activeViewId: "properties",
          visible: true,
          requestedSize: 220,
        },
      },
      collapsedViews: [],
      panelPosition: "bottom",
      panelAlignment: "justify",
      panelCrossSize: 320,
      panelMaximized: false,
    });
    expect(projectLayout(createWorkbenchLayout())).toMatchObject({ panelCanMaximize: true });
  });

  test("creates a closed Welcome preset without rewriting Reset placement", () => {
    const reset = createWorkbenchLayout();
    const welcome = createWelcomeWorkbenchLayout();

    expect(welcome).toEqual({
      ...reset,
      regions: {
        primarySidebar: { ...reset.regions.primarySidebar, visible: false },
        secondarySidebar: { ...reset.regions.secondarySidebar, visible: false },
        bottomPanel: { ...reset.regions.bottomPanel, visible: false },
      },
    });
    expect(reset.regions.primarySidebar.visible).toBe(true);
    expect(reset.regions.secondarySidebar.visible).toBe(true);
    expect(reset.regions.bottomPanel.visible).toBe(true);
    expect(projectLayout(welcome)).toMatchObject({
      editor: { width: 1380, height: 861 },
      responsiveSuppression: [],
      regions: {
        primarySidebar: {
          requestedVisible: false,
          visible: false,
          suppressed: false,
          requestedSize: 280,
          effectiveSize: 0,
        },
        secondarySidebar: {
          requestedVisible: false,
          visible: false,
          suppressed: false,
          requestedSize: 360,
          effectiveSize: 0,
        },
        bottomPanel: {
          requestedVisible: false,
          visible: false,
          suppressed: false,
          requestedSize: 220,
          effectiveSize: 0,
        },
      },
    });
  });

  test("filters contextually unavailable Views without rewriting layout memory", () => {
    const state = applyLayout(createWorkbenchLayout(), alignPanel("center"));
    const fileProjection = projectLayout(
      state,
      undefined,
      ["workspaceExplorer", "activeTabOutline", "properties", "preview"],
    );
    const runProjection = projectLayout(
      state,
      undefined,
      ["workspaceExplorer", "activeTabOutline", "runResult"],
    );
    const introspectedPageProjection = projectLayout(
      state,
      undefined,
      [
        "workspaceExplorer",
        "activeTabOutline",
        "properties",
        "preview",
        "physicalEntries",
      ],
    );

    expect(fileProjection).toMatchObject({
      panelAlignment: "center",
      panelCanMaximize: true,
      regions: {
        bottomPanel: {
          activeViewId: "properties",
          views: [
            { id: "properties", collapsed: false },
            { id: "preview", collapsed: false },
          ],
        },
      },
    });
    expect(runProjection).toMatchObject({
      panelAlignment: "center",
      panelCanMaximize: true,
      regions: {
        bottomPanel: {
          activeViewId: "runResult",
          views: [{ id: "runResult", collapsed: false }],
        },
      },
    });
    expect(introspectedPageProjection).toMatchObject({
      regions: {
        bottomPanel: {
          views: [
            { id: "properties", collapsed: false },
            { id: "preview", collapsed: false },
            { id: "physicalEntries", collapsed: false },
          ],
        },
      },
    });
    expect(state.regions.bottomPanel).toEqual({
      views: ["properties", "preview", "physicalEntries", "runResult"],
      activeViewId: "properties",
      visible: true,
      requestedSize: 220,
    });
    expect(state.panelAlignment).toBe("center");
  });

  test("stores and projects every Panel alignment", () => {
    for (const alignment of ["left", "center", "right", "justify"] as const) {
      const state = applyLayout(createWorkbenchLayout(), alignPanel(alignment));
      expect(state.panelAlignment).toBe(alignment);
      expect(projectLayout(state)).toMatchObject({
        panelPosition: "bottom",
        panelAlignment: alignment,
        panelCanMaximize: true,
      });
      const maximized = applyLayout(state, MAXIMIZE_PANEL);
      expect(projectLayout(maximized)).toMatchObject({
        panelAlignment: alignment,
        panelCanMaximize: true,
        panelMaximized: true,
        editor: { width: 0, height: 0 },
        responsiveSuppression: [],
        regions: {
          primarySidebar: {
            requestedVisible: true,
            visible: false,
            suppressed: false,
            occluded: true,
            effectiveSize: 0,
          },
          secondarySidebar: {
            requestedVisible: true,
            visible: false,
            suppressed: false,
            occluded: true,
            effectiveSize: 0,
          },
          bottomPanel: {
            visible: true,
            suppressed: false,
            occluded: false,
            effectiveSize: 861,
          },
        },
      });
    }
  });

  test("aligns a side Panel at bottom atomically and preserves valid maximize capability", () => {
    const centered = applyLayout(createWorkbenchLayout(), alignPanel("center"));
    const right = applyLayout(centered, movePanel("right"));
    expect(right.panelAlignment).toBe("center");

    const aligned = applyLayout(right, resizeRegion("bottomPanel", 400), MAXIMIZE_PANEL, alignPanel("left"));

    expect(aligned).toMatchObject({
      panelPosition: "bottom",
      panelAlignment: "left",
      panelCrossSize: 400,
      panelMaximized: false,
      regions: { bottomPanel: { requestedSize: 220 } },
    });
    expect(applyLayout(aligned, MAXIMIZE_PANEL)).toMatchObject({ panelMaximized: true });
    expect(applyLayout(aligned, alignPanel("center"), MAXIMIZE_PANEL)).toMatchObject({ panelMaximized: true });
    expect(applyLayout(aligned, RESET_LAYOUT)).toEqual(createWorkbenchLayout());
  });

  test("rejects an unknown Panel alignment transition", () => {
    const transition = {
      type: "panel.align",
      alignment: "stretch",
    } as unknown as WorkbenchLayoutTransition;

    expect(transitionWorkbenchLayout(createWorkbenchLayout(), transition))
      .toEqual({
        ok: false,
        error: {
          code: "invalid-state",
          message: "Panel alignment stretch is not one of left, center, right, justify.",
        },
      });
  });

  test("restores each context's requested active View through effective projection", () => {
    const previewActive = applyLayout(createWorkbenchLayout(), revealView("preview"));
    const fileProjection = projectLayout(
      previewActive,
      undefined,
      ["workspaceExplorer", "activeTabOutline", "properties", "preview"],
    );
    const runProjection = projectLayout(
      previewActive,
      undefined,
      ["workspaceExplorer", "activeTabOutline", "runResult"],
    );

    expect(fileProjection.regions.bottomPanel.activeViewId).toBe("preview");
    expect(runProjection.regions.bottomPanel.activeViewId).toBe("runResult");
    expect(previewActive.regions.bottomPanel.activeViewId).toBe("preview");
  });

  test("reveals from Welcome locally while Reset restores every default Region", () => {
    const welcome = createWelcomeWorkbenchLayout();

    expect(applyLayout(welcome, revealView("workspaceExplorer"))).toMatchObject({
      collapsedViews: [],
      regions: {
        primarySidebar: {
          views: ["workspaceExplorer"],
          activeViewId: "workspaceExplorer",
          visible: true,
          requestedSize: 280,
        },
        secondarySidebar: { visible: false },
        bottomPanel: { visible: false },
      },
    });
    expect(applyLayout(welcome, RESET_LAYOUT)).toEqual(createWorkbenchLayout());
  });

  test("maximizes a center-aligned Panel without rewriting its remembered size", () => {
    // The maximized projection itself is the center case of "stores and
    // projects every Panel alignment"; this is what maximizing leaves behind.
    const initial = applyLayout(createWorkbenchLayout(), alignPanel("center"));
    const maximized = applyLayout(initial, MAXIMIZE_PANEL);
    expect(maximized).toMatchObject({
      panelMaximized: true,
      regions: { bottomPanel: { requestedSize: 220, visible: true } },
    });
    expect(applyLayout(maximized, MAXIMIZE_PANEL)).toEqual(initial);
  });

  test("maximizes a side Panel across the Editor and close restores normal mode", () => {
    const maximized = applyLayout(createWorkbenchLayout(), movePanel("right"), MAXIMIZE_PANEL);
    expect(projectLayout(maximized)).toMatchObject({
      panelPosition: "right",
      panelCanMaximize: true,
      panelMaximized: true,
      editor: { width: 0 },
      regions: {
        primarySidebar: {
          visible: true,
          occluded: false,
          effectiveSize: 280,
        },
        secondarySidebar: {
          visible: true,
          occluded: false,
          effectiveSize: 360,
        },
        bottomPanel: { visible: true, occluded: false },
      },
    });
    expect(applyLayout(maximized, toggleRegion("bottomPanel"))).toMatchObject({
      panelMaximized: false,
      regions: { bottomPanel: { visible: false, requestedSize: 320 } },
    });
  });

  test("restores a maximized non-center side Panel before moving it to bottom", () => {
    const bottom = applyLayout(createWorkbenchLayout(), movePanel("right"), MAXIMIZE_PANEL, movePanel("bottom"));

    expect(bottom).toMatchObject({
      panelPosition: "bottom",
      panelAlignment: "justify",
      panelMaximized: false,
    });
    expect(projectLayout(bottom)).toMatchObject({
      panelCanMaximize: true,
      panelMaximized: false,
    });
  });

  test("collapses, toggles, and reveals a View through one transition seam", () => {
    const collapsed = applyLayout(createWorkbenchLayout(), { type: "view.collapse", view: "activeTabOutline" });
    expect(collapsed).toMatchObject({ collapsedViews: ["activeTabOutline"] });

    const expanded = applyLayout(collapsed, { type: "view.toggleCollapsed", view: "activeTabOutline" });
    expect(expanded).toMatchObject({ collapsedViews: [] });

    const revealed = applyLayout(expanded, toggleRegion("secondarySidebar"), revealView("activeTabOutline"));
    expect(revealed).toMatchObject({
      collapsedViews: [],
      regions: {
        secondarySidebar: {
          activeViewId: "activeTabOutline",
          visible: true,
        },
      },
    });
  });

  test("toggles one Region without rewriting its Views or any other Region", () => {
    const collapsed = applyLayout(
      createWorkbenchLayout(),
      moveView("activeTabOutline", "primarySidebar"),
      { type: "view.collapse", view: "activeTabOutline" },
    );

    const hidden = applyLayout(collapsed, toggleRegion("primarySidebar"));
    expect(hidden).toEqual({
      ...collapsed,
      regions: {
        ...collapsed.regions,
        primarySidebar: {
          ...collapsed.regions.primarySidebar,
          visible: false,
        },
      },
    });

    expect(applyLayout(hidden, toggleRegion("primarySidebar"))).toEqual(collapsed);
  });

  test("moves and reorders Views without creating domain ownership", () => {
    const moved = applyLayout(createWorkbenchLayout(), moveView("properties", "secondarySidebar", 0));
    expect(moved).toMatchObject({
      regions: {
        secondarySidebar: {
          views: ["properties", "activeTabOutline"],
          activeViewId: "properties",
          visible: true,
        },
        bottomPanel: {
          views: ["preview", "physicalEntries", "runResult"],
          activeViewId: "preview",
          visible: true,
        },
      },
    });

    expect(applyLayout(moved, { type: "view.reorder", view: "activeTabOutline", toIndex: 0 })).toMatchObject({
      regions: {
        secondarySidebar: {
          views: ["activeTabOutline", "properties"],
          activeViewId: "properties",
        },
      },
    });
  });

  test("activates the revealed View in a tabbed Bottom Panel", () => {
    const moved = applyLayout(createWorkbenchLayout(), moveView("activeTabOutline", "bottomPanel"));
    expect(moved).toMatchObject({
      regions: {
        bottomPanel: {
          views: ["properties", "preview", "physicalEntries", "runResult", "activeTabOutline"],
          activeViewId: "activeTabOutline",
        },
        secondarySidebar: {
          views: [],
          activeViewId: null,
          visible: true,
        },
      },
    });

    expect(applyLayout(moved, revealView("properties"))).toMatchObject({
      regions: { bottomPanel: { activeViewId: "properties", visible: true } },
    });
  });

  test("hides one Bottom Panel View without hiding its siblings", () => {
    const hidden = applyLayout(
      createWorkbenchLayout(),
      moveView("workspaceExplorer", "bottomPanel"),
      { type: "view.toggleCollapsed", view: "workspaceExplorer" },
    );
    expect(hidden).toMatchObject({
      collapsedViews: ["workspaceExplorer"],
      regions: {
        bottomPanel: {
          views: ["properties", "preview", "physicalEntries", "runResult", "workspaceExplorer"],
          activeViewId: "runResult",
          visible: true,
        },
      },
    });

    expect(applyLayout(hidden, revealView("workspaceExplorer"))).toMatchObject({
      collapsedViews: [],
      regions: {
        bottomPanel: {
          activeViewId: "workspaceExplorer",
          visible: true,
        },
      },
    });
  });

  test("keeps requested Region size separate and reports invalid input as data", () => {
    expect(WORKBENCH_REGION_SIZE_BOUNDS).toEqual({
      primarySidebar: { minimum: 180, maximum: 420 },
      secondarySidebar: { minimum: 200, maximum: 420 },
      bottomPanel: { minimum: 120, maximum: Number.POSITIVE_INFINITY },
    });
    const resized = applyLayout(createWorkbenchLayout(), resizeRegion("primarySidebar", 360));
    expect(resized).toMatchObject({ regions: { primarySidebar: { requestedSize: 360 } } });

    expect(transitionWorkbenchLayout(createWorkbenchLayout(), resizeRegion("bottomPanel", 99))).toEqual({
      ok: false,
      error: {
        code: "invalid-size",
        message: "Requested bottomPanel size 99px is outside 120..Infinitypx.",
        region: "bottomPanel",
        minimum: 120,
        maximum: Number.POSITIVE_INFINITY,
        received: 99,
      },
    });

    expect(applyLayout(resized, RESET_LAYOUT)).toEqual(createWorkbenchLayout());
  });

  test("drags an unbounded bottom Panel to the viewport restore strip", () => {
    const resized = applyLayout(createWorkbenchLayout(), resizeRegion("bottomPanel", 10_000));

    expect(resized.regions.bottomPanel.requestedSize).toBe(10_000);
    // Each height less the 59px Shell chrome, the 4px sash, and the 35px
    // Editor restore strip.
    for (const viewport of [
      { height: 419, effectiveSize: 321 },
      { height: 544, effectiveSize: 446 },
      { height: 545, effectiveSize: 447 },
      { height: 920, effectiveSize: 822 },
      { height: 1079, effectiveSize: 981 },
    ]) {
      expect(projectLayout(resized, { width: 1440, height: viewport.height })).toMatchObject({
        editor: { height: 35 },
        regions: {
          bottomPanel: {
            requestedSize: 10_000,
            effectiveSize: viewport.effectiveSize,
            visible: true,
          },
        },
      });
    }
  });

  test("swaps the remembered Panel size only when the dock orientation changes", () => {
    const initial = createWorkbenchLayout();
    const right = applyLayout(initial, movePanel("right"));
    // The 220px height parks in panelCrossSize; the remembered 320px becomes
    // the live width.
    expect(right).toMatchObject({
      panelPosition: "right",
      panelCrossSize: 220,
      regions: { bottomPanel: { requestedSize: 320 } },
    });

    const left = applyLayout(right, resizeRegion("bottomPanel", 400), movePanel("left"));
    // Sliding across the Editor keeps the same orientation, so the width rides
    // along untouched.
    expect(left).toMatchObject({
      panelPosition: "left",
      panelCrossSize: 220,
      regions: { bottomPanel: { requestedSize: 400 } },
    });

    expect(applyLayout(left, movePanel("bottom"))).toMatchObject({
      panelPosition: "bottom",
      panelCrossSize: 400,
      regions: { bottomPanel: { requestedSize: 220 } },
    });

    expect(transitionWorkbenchLayout(initial, movePanel("bottom"))).toEqual({ ok: true, state: initial });
  });

  test("bounds a side-docked Panel as a width and rejects Bottom-only sizes", () => {
    const right = applyLayout(createWorkbenchLayout(), movePanel("right"));
    expect(workbenchRegionSizeBounds(right, "bottomPanel")).toEqual({
      minimum: 200,
      maximum: 420,
    });
    expect(transitionWorkbenchLayout(right, resizeRegion("bottomPanel", 150))).toMatchObject({
      ok: false,
      error: { code: "invalid-size", minimum: 200, maximum: 420 },
    });
  });

  test("charges a side-docked Panel to the width budget, not the height", () => {
    const right = applyLayout(createWorkbenchLayout(), movePanel("right"));
    expect(projectLayout(right, { width: 1800, height: 920 })).toMatchObject({
      panelPosition: "right",
      // Width pays for three columns: 1800 - 56 chrome (the joined rail
      // card) - 3 4px sashes - 280 - 360 - 320. Height only pays for the
      // 59px chrome.
      editor: { width: 772, height: 861 },
      regions: { bottomPanel: { effectiveSize: 320, visible: true } },
    });
  });

  test("suppresses a side-docked Panel before the Explorer when width runs out", () => {
    const left = applyLayout(createWorkbenchLayout(), movePanel("left"));
    // At 1000px the Panel only has to shrink to its 200px floor.
    expect(projectLayout(left, { width: 1000, height: 900 })).toMatchObject({
      responsiveSuppression: ["secondarySidebar"],
      regions: { bottomPanel: { effectiveSize: 200, visible: true } },
    });
    // At 900px it gives up its column, and the Explorer still holds.
    expect(projectLayout(left, { width: 900, height: 900 })).toMatchObject({
      responsiveSuppression: ["secondarySidebar", "bottomPanel"],
      regions: {
        primarySidebar: { visible: true },
        bottomPanel: { visible: false, suppressed: true },
      },
    });
  });

  test("keeps a requested-visible Region open when its final View moves away", () => {
    const emptied = applyLayout(createWorkbenchLayout(), ...EMPTY_BOTTOM_PANEL);
    expect(emptied.regions.bottomPanel).toMatchObject({
      views: [],
      activeViewId: null,
      visible: true,
    });
    expect(projectLayout(emptied)).toMatchObject({
      regions: {
        bottomPanel: {
          requestedVisible: true,
          visible: true,
          suppressed: false,
          effectiveSize: 220,
          activeViewId: null,
          views: [],
        },
      },
    });

    expect(applyLayout(emptied, toggleRegion("bottomPanel"))).toMatchObject({
      regions: {
        bottomPanel: {
          views: [],
          activeViewId: null,
          visible: false,
        },
      },
    });
  });

  test("projects requested sizes while preserving the Editor minimum", () => {
    expect(projectLayout(createWorkbenchLayout())).toMatchObject({
      editor: {
        width: 736,
        height: 637,
        minimumWidth: 520,
        minimumHeight: 360,
      },
      responsiveSuppression: [],
      regions: {
        primarySidebar: {
          requestedVisible: true,
          visible: true,
          suppressed: false,
          occluded: false,
          requestedSize: 280,
          effectiveSize: 280,
        },
        secondarySidebar: {
          requestedVisible: true,
          visible: true,
          suppressed: false,
          occluded: false,
          requestedSize: 360,
          effectiveSize: 360,
        },
        bottomPanel: {
          requestedVisible: true,
          visible: true,
          suppressed: false,
          occluded: false,
          requestedSize: 220,
          effectiveSize: 220,
        },
      },
    });
  });

  test("shrinks then deterministically suppresses Regions without mutating requests", () => {
    expect(projectLayout(createWorkbenchLayout(), { width: 1080, height: 700 })).toMatchObject({
      editor: { width: 520, height: 417 },
      responsiveSuppression: [],
      regions: {
        primarySidebar: { effectiveSize: 280, visible: true },
        secondarySidebar: { effectiveSize: 216, visible: true },
        bottomPanel: { effectiveSize: 220, visible: true },
      },
    });

    expect(projectLayout(createWorkbenchLayout(), { width: 900, height: 500 })).toMatchObject({
      editor: { width: 560, height: 217 },
      responsiveSuppression: ["secondarySidebar"],
      regions: {
        primarySidebar: { effectiveSize: 280, visible: true },
        secondarySidebar: {
          requestedVisible: true,
          effectiveSize: 0,
          visible: false,
          suppressed: true,
        },
        bottomPanel: {
          requestedVisible: true,
          effectiveSize: 220,
          visible: true,
          suppressed: false,
        },
      },
    });
    expect(createWorkbenchLayout().regions.secondarySidebar.requestedSize).toBe(360);
  });

  test("suppresses both Sidebars in a stable order at the minimum projection", () => {
    // With both Sidebars suppressed the rail stands alone, so the smallest
    // Window spends 56px of chrome plus the rail's 4px inter-card gap.
    expect(projectLayout(createWorkbenchLayout(), { width: 580, height: 419 })).toMatchObject({
      editor: { width: 520, height: 136 },
      responsiveSuppression: [
        "secondarySidebar",
        "primarySidebar",
      ],
      regions: {
        bottomPanel: { effectiveSize: 220, visible: true, suppressed: false },
      },
    });
  });

  test("returns a typed outcome when a viewport cannot preserve the Editor", () => {
    expect(projectWorkbenchLayout(createWorkbenchLayout(), {
      width: 579,
      height: 700,
    })).toEqual({
      ok: false,
      error: {
        code: "viewport-too-small",
        message: "Viewport cannot preserve the 520x360px Editor minimum.",
        viewport: { width: 579, height: 700 },
        minimumViewport: { width: 580, height: 419 },
      },
    });
  });

  test("returns a typed outcome for an invalid reorder index", () => {
    expect(transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "view.reorder",
      view: "workspaceExplorer",
      toIndex: 1,
    })).toEqual({
      ok: false,
      error: {
        code: "invalid-index",
        message: "Index 1 is outside the allowed range 0..0.",
        minimum: 0,
        maximum: 0,
        received: 1,
      },
    });
  });

  test("rejects every malformed state invariant at transition and projection", () => {
    const base = createWorkbenchLayout();
    const withPrimary = (patch: Partial<WorkbenchLayoutState["regions"]["primarySidebar"]>) => ({
      ...base,
      regions: { ...base.regions, primarySidebar: { ...base.regions.primarySidebar, ...patch } },
    });
    const malformed: readonly WorkbenchLayoutState[] = [
      withPrimary({ views: ["workspaceExplorer", "properties"] }),
      withPrimary({ activeViewId: "properties" }),
      withPrimary({ requestedSize: Number.NaN }),
      {
        ...base,
        regions: {
          ...base.regions,
          bottomPanel: {
            ...base.regions.bottomPanel,
            requestedSize: 99,
          },
        },
      },
      { ...base, collapsedViews: ["properties", "properties"] },
      {
        ...base,
        panelAlignment: "stretch",
      } as unknown as WorkbenchLayoutState,
      {
        ...base,
        collapsedViews: ["notAWorkbenchView"],
      } as unknown as WorkbenchLayoutState,
      {
        ...base,
        regions: { ...base.regions, bottomPanel: null },
      } as unknown as WorkbenchLayoutState,
    ];

    for (const state of malformed) {
      expect(transitionWorkbenchLayout(state, toggleRegion("primarySidebar")))
        .toMatchObject({ ok: false, error: { code: "invalid-state" } });
      expect(projectWorkbenchLayout(state, {
        width: 1440,
        height: 920,
      })).toMatchObject({ ok: false, error: { code: "invalid-state" } });
    }
  });
});
