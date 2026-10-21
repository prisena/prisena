import { describe, expect, test } from "bun:test";

import {
  DEFAULT_STACKED_VIEW_SIZE,
  WORKBENCH_REGION_SIZE_BOUNDS,
  WORKBENCH_WELCOME_MASK,
  createWorkbenchLayout,
  defaultWorkbenchRegionSize,
  equalizeWorkbenchViewStack,
  maskWorkbenchLayout,
  projectWorkbenchLayout,
  resizeWorkbenchViewStack,
  restoreWorkbenchLayout,
  transitionMaskedWorkbenchLayout,
  transitionWorkbenchLayout,
  workbenchRegionDragBounds,
  workbenchRegionSizeBounds,
  workbenchRegionSnapSize,
  workbenchStackItems,
  workbenchStackSashMovable,
  type MaskedWorkbenchLayout,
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
  propertiesInPanelLayout,
  resizeRegion,
  resizeViews,
  revealView,
  toggleRegion,
} from "./workbenchLayoutFixtures";

describe("Workbench Layout", () => {
  test("stacks the Outline under the Explorer and docks Properties beside the page", () => {
    expect(createWorkbenchLayout()).toEqual({
      regions: {
        primarySidebar: {
          views: ["workspaceExplorer", "activeTabOutline"],
          activeViewId: "workspaceExplorer",
          visible: true,
          requestedSize: 280,
        },
        secondarySidebar: {
          views: ["properties", "planOperator"],
          activeViewId: "properties",
          visible: true,
          requestedSize: 360,
        },
        bottomPanel: {
          views: ["preview", "physicalEntries", "selectedBytes", "runResults"],
          activeViewId: "preview",
          visible: true,
          requestedSize: 220,
        },
      },
      collapsedViews: [],
      viewSizes: {},
      panelPosition: "bottom",
      panelAlignment: "justify",
      panelCrossSize: 320,
      panelMaximized: false,
    });
    expect(projectLayout(createWorkbenchLayout())).toMatchObject({ panelCanMaximize: true });
  });

  test("draws the Welcome with every Region closed without rewriting the requested layout", () => {
    const reset = createWorkbenchLayout();
    const welcome = maskWorkbenchLayout(reset, WORKBENCH_WELCOME_MASK);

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
      editor: { width: 1384, height: 853 },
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
    const state = applyLayout(propertiesInPanelLayout(), alignPanel("center"));
    const fileProjection = projectLayout(
      state,
      undefined,
      ["workspaceExplorer", "activeTabOutline", "properties", "preview"],
    );
    // A Run Tab adds its Results and selected Plan operator Tools.
    const runProjection = projectLayout(
      state,
      undefined,
      ["workspaceExplorer", "activeTabOutline", "properties", "runResults", "planOperator"],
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
          activeViewId: "properties",
          views: [{ id: "properties", collapsed: false }, { id: "runResults", collapsed: false }],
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
      views: ["properties", "preview", "physicalEntries", "selectedBytes", "runResults"],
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
            effectiveSize: 853,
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
      ["workspaceExplorer", "activeTabOutline", "properties", "runResults", "planOperator"],
    );

    expect(fileProjection.regions.bottomPanel.activeViewId).toBe("preview");
    // The Run projects Results without replacing the requested File Tool.
    expect(runProjection.regions.bottomPanel).toMatchObject({ activeViewId: "runResults", emptyReason: null });
    expect(previewActive.regions.bottomPanel.activeViewId).toBe("preview");
  });

  test("reveals from Welcome locally while Reset restores every default Region", () => {
    const welcome: MaskedWorkbenchLayout = { state: createWorkbenchLayout(), mask: WORKBENCH_WELCOME_MASK };

    const revealed = transitionMaskedWorkbenchLayout(welcome, revealView("workspaceExplorer"));
    expect(maskWorkbenchLayout(revealed.state, revealed.mask)).toMatchObject({
      collapsedViews: [],
      regions: {
        primarySidebar: {
          views: ["workspaceExplorer", "activeTabOutline"],
          activeViewId: "workspaceExplorer",
          visible: true,
          requestedSize: 280,
        },
        secondarySidebar: { visible: false },
        bottomPanel: { visible: false },
      },
    });
    // Only the opened Region left the mask; the others keep their requested
    // visibility underneath for when the first Tab ends the Welcome.
    expect(revealed.mask).toEqual(["secondarySidebar", "bottomPanel"]);
    expect(revealed.state).toEqual(createWorkbenchLayout());
    expect(transitionMaskedWorkbenchLayout(welcome, RESET_LAYOUT)).toEqual({
      state: createWorkbenchLayout(),
      mask: [],
    });
  });

  test("keeps a masked Region's remembered visibility and maximized Panel under the Welcome", () => {
    const remembered = applyLayout(
      createWorkbenchLayout(),
      toggleRegion("primarySidebar"),
      MAXIMIZE_PANEL,
    );
    const welcome: MaskedWorkbenchLayout = { state: remembered, mask: WORKBENCH_WELCOME_MASK };
    // The Welcome draws nothing maximized over itself.
    expect(maskWorkbenchLayout(remembered, WORKBENCH_WELCOME_MASK)).toMatchObject({
      panelMaximized: false,
      regions: {
        primarySidebar: { visible: false },
        secondarySidebar: { visible: false },
        bottomPanel: { visible: false },
      },
    });
    // Resizing a Side Bar and opening the Secondary Side Bar change only what
    // they touch; the Panel stays masked and keeps its maximized mode.
    const moved = transitionMaskedWorkbenchLayout(
      transitionMaskedWorkbenchLayout(welcome, resizeRegion("primarySidebar", 300)),
      toggleRegion("secondarySidebar"),
    );
    expect(moved.mask).toEqual(["primarySidebar", "bottomPanel"]);
    expect(moved.state).toEqual(applyLayout(remembered, resizeRegion("primarySidebar", 300)));
    // Ending the Welcome shows the remembered layout exactly.
    expect(maskWorkbenchLayout(moved.state, [])).toEqual(moved.state);
    // A transition's own rules hold under the mask: aligning or turning the
    // Panel leaves maximized mode even while the Panel is masked.
    for (const transition of [alignPanel("center"), movePanel("right")]) {
      const changed = transitionMaskedWorkbenchLayout(welcome, transition);
      expect(changed.mask).toEqual(WORKBENCH_WELCOME_MASK);
      expect(changed.state).toEqual(applyLayout(remembered, transition));
      expect(changed.state.panelMaximized).toBe(false);
    }
    // Opening the masked Panel through Maximize takes what the reader sees.
    const maximized = transitionMaskedWorkbenchLayout(welcome, MAXIMIZE_PANEL);
    expect(maximized.mask).toEqual(["primarySidebar", "secondarySidebar"]);
    expect(maximized.state).toMatchObject({ panelMaximized: true, regions: { bottomPanel: { visible: true } } });
    const reopened = transitionMaskedWorkbenchLayout(welcome, toggleRegion("bottomPanel"));
    expect(reopened.state).toMatchObject({ panelMaximized: false, regions: { bottomPanel: { visible: true } } });
    // An invalid transition changes nothing, mask included.
    expect(transitionMaskedWorkbenchLayout(welcome, resizeRegion("primarySidebar", 10))).toBe(welcome);
  });

  test("restores a remembered layout only when every transition could have produced it", () => {
    const remembered = applyLayout(createWorkbenchLayout(), movePanel("right"), resizeRegion("bottomPanel", 300));
    expect(restoreWorkbenchLayout(remembered)).toBe(remembered);
    expect(restoreWorkbenchLayout(null)).toBeNull();
    // Another build's View set, or a size this build's Region refuses, is
    // refused whole rather than repaired.
    expect(restoreWorkbenchLayout({
      ...remembered,
      regions: {
        ...remembered.regions,
        secondarySidebar: { ...remembered.regions.secondarySidebar, views: ["activeTabOutline"] },
      },
    })).toBeNull();
    expect(restoreWorkbenchLayout({
      ...remembered,
      regions: {
        ...remembered.regions,
        primarySidebar: { ...remembered.regions.primarySidebar, requestedSize: 100 },
      },
    })).toBeNull();
    // Any finite width a sash could reach is kept (ADR-0174), and so are the
    // stacked Views' shares.
    const wide = applyLayout(
      remembered,
      resizeRegion("primarySidebar", 900),
      resizeViews("primarySidebar", { workspaceExplorer: 180, activeTabOutline: 460 }),
    );
    expect(restoreWorkbenchLayout(wide)).toBe(wide);
    expect(restoreWorkbenchLayout({ ...wide, viewSizes: { workspaceExplorer: 0 } })).toBeNull();
    // A Panel remembered maximized while closed opens in normal mode.
    const closedMaximized: WorkbenchLayoutState = {
      ...createWorkbenchLayout(),
      panelMaximized: true,
      regions: {
        ...createWorkbenchLayout().regions,
        bottomPanel: { ...createWorkbenchLayout().regions.bottomPanel, visible: false },
      },
    };
    expect(restoreWorkbenchLayout(closedMaximized)).toEqual({ ...closedMaximized, panelMaximized: false });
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

    const revealed = applyLayout(expanded, toggleRegion("primarySidebar"), revealView("activeTabOutline"));
    expect(revealed).toMatchObject({
      collapsedViews: [],
      regions: {
        primarySidebar: {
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
    const moved = applyLayout(createWorkbenchLayout(), moveView("activeTabOutline", "secondarySidebar", 0));
    expect(moved).toMatchObject({
      regions: {
        primarySidebar: {
          views: ["workspaceExplorer"],
          activeViewId: "workspaceExplorer",
          visible: true,
        },
        secondarySidebar: {
          views: ["activeTabOutline", "properties", "planOperator"],
          activeViewId: "activeTabOutline",
          visible: true,
        },
        bottomPanel: {
          views: ["preview", "physicalEntries", "selectedBytes", "runResults"],
          activeViewId: "preview",
          visible: true,
        },
      },
    });

    expect(applyLayout(moved, { type: "view.reorder", view: "properties", toIndex: 0 })).toMatchObject({
      regions: {
        secondarySidebar: {
          views: ["properties", "activeTabOutline", "planOperator"],
          activeViewId: "activeTabOutline",
        },
      },
    });
  });

  test("activates the revealed View in a tabbed Bottom Panel", () => {
    const moved = applyLayout(propertiesInPanelLayout(), moveView("activeTabOutline", "bottomPanel"));
    expect(moved).toMatchObject({
      regions: {
        bottomPanel: {
          views: ["properties", "preview", "physicalEntries", "selectedBytes", "runResults", "activeTabOutline"],
          activeViewId: "activeTabOutline",
        },
        secondarySidebar: {
          views: ["planOperator"],
          activeViewId: "planOperator",
          visible: true,
        },
      },
    });

    expect(applyLayout(moved, revealView("properties"))).toMatchObject({
      regions: { bottomPanel: { activeViewId: "properties", visible: true } },
    });
  });

  test("closes a maximized Panel in normal mode when its last Tool is hidden", () => {
    const maximized = applyLayout(
      createWorkbenchLayout(),
      MAXIMIZE_PANEL,
      { type: "view.toggleCollapsed", view: "preview" },
      { type: "view.toggleCollapsed", view: "physicalEntries" },
      { type: "view.toggleCollapsed", view: "runResults" },
    );
    expect(maximized).toMatchObject({
      panelMaximized: true,
      regions: { bottomPanel: { visible: true, activeViewId: "selectedBytes" } },
    });
    const closed = applyLayout(maximized, { type: "view.toggleCollapsed", view: "selectedBytes" });
    expect(closed).toMatchObject({
      panelMaximized: false,
      regions: { bottomPanel: { visible: false, activeViewId: null } },
    });
    // A closed Panel never keeps the Editor replaced, which a remembered
    // layout would otherwise carry into the next launch.
    expect(projectLayout(closed).editor.height).toBeGreaterThan(0);
  });

  test("hides one Bottom Panel View without hiding its siblings", () => {
    const hidden = applyLayout(
      propertiesInPanelLayout(),
      moveView("workspaceExplorer", "bottomPanel"),
      { type: "view.toggleCollapsed", view: "workspaceExplorer" },
    );
    expect(hidden).toMatchObject({
      collapsedViews: ["workspaceExplorer"],
      regions: {
        bottomPanel: {
          views: ["properties", "preview", "physicalEntries", "selectedBytes", "runResults", "workspaceExplorer"],
          activeViewId: "runResults",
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
    // Code-OSS's Part minimums and no fixed ceiling (ADR-0174).
    expect(WORKBENCH_REGION_SIZE_BOUNDS).toEqual({
      primarySidebar: { minimum: 170, maximum: Number.POSITIVE_INFINITY },
      secondarySidebar: { minimum: 170, maximum: Number.POSITIVE_INFINITY },
      bottomPanel: { minimum: 77, maximum: Number.POSITIVE_INFINITY },
    });
    const resized = applyLayout(createWorkbenchLayout(), resizeRegion("primarySidebar", 960));
    expect(resized).toMatchObject({ regions: { primarySidebar: { requestedSize: 960 } } });

    expect(transitionWorkbenchLayout(createWorkbenchLayout(), resizeRegion("bottomPanel", 76))).toEqual({
      ok: false,
      error: {
        code: "invalid-size",
        message: "Requested bottomPanel size 76px is outside 77..Infinitypx.",
        region: "bottomPanel",
        minimum: 77,
        maximum: Number.POSITIVE_INFINITY,
        received: 76,
      },
    });

    expect(applyLayout(resized, RESET_LAYOUT)).toEqual(createWorkbenchLayout());
  });

  test("drags an unbounded bottom Panel to the viewport restore strip", () => {
    const resized = applyLayout(createWorkbenchLayout(), resizeRegion("bottomPanel", 10_000));

    expect(resized.regions.bottomPanel.requestedSize).toBe(10_000);
    // Each height less the 67px Shell chrome, the 4px sash, and the 35px
    // Editor restore strip.
    for (const viewport of [
      { height: 427, effectiveSize: 321 },
      { height: 544, effectiveSize: 438 },
      { height: 545, effectiveSize: 439 },
      { height: 920, effectiveSize: 814 },
      { height: 1079, effectiveSize: 973 },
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
      minimum: 170,
      maximum: Number.POSITIVE_INFINITY,
    });
    expect(transitionWorkbenchLayout(right, resizeRegion("bottomPanel", 150))).toMatchObject({
      ok: false,
      error: { code: "invalid-size", minimum: 170, maximum: Number.POSITIVE_INFINITY },
    });
  });

  test("charges a side-docked Panel to the width budget, not the height", () => {
    const right = applyLayout(createWorkbenchLayout(), movePanel("right"));
    expect(projectLayout(right, { width: 1800, height: 920 })).toMatchObject({
      panelPosition: "right",
      // Width pays for three columns: 1800 - 56 chrome (the joined rail
      // card) - 3 4px sashes - 280 - 360 - 320. Height only pays for the
      // 59px chrome.
      editor: { width: 776, height: 853 },
      regions: { bottomPanel: { effectiveSize: 320, visible: true } },
    });
  });

  test("suppresses a side-docked Panel before the Explorer when width runs out", () => {
    const left = applyLayout(createWorkbenchLayout(), movePanel("left"));
    // At 730px the Panel only has to shrink to its 170px floor.
    expect(projectLayout(left, { width: 730, height: 900 })).toMatchObject({
      responsiveSuppression: ["secondarySidebar"],
      editor: { width: 220 },
      regions: {
        primarySidebar: { effectiveSize: 280, visible: true },
        bottomPanel: { effectiveSize: 170, visible: true },
      },
    });
    // At 600px it gives up its column, and the Explorer still holds.
    expect(projectLayout(left, { width: 600, height: 900 })).toMatchObject({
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
        width: 740,
        height: 629,
        minimumWidth: 220,
        minimumHeight: 70,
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
      editor: { width: 380, height: 409 },
      responsiveSuppression: [],
      regions: {
        primarySidebar: { effectiveSize: 280, visible: true },
        secondarySidebar: { effectiveSize: 360, visible: true },
        bottomPanel: { effectiveSize: 220, visible: true },
      },
    });
    // Below that the Editor holds its 220px and the Secondary Side Bar gives
    // way first.
    expect(projectLayout(createWorkbenchLayout(), { width: 900, height: 500 })).toMatchObject({
      editor: { width: 220, height: 209 },
      responsiveSuppression: [],
      regions: {
        primarySidebar: { effectiveSize: 280, visible: true },
        secondarySidebar: { effectiveSize: 340, visible: true },
      },
    });

    expect(projectLayout(createWorkbenchLayout(), { width: 600, height: 500 })).toMatchObject({
      editor: { width: 264, height: 209 },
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
    // Window spends 52px of chrome plus the rail's 4px inter-card gap.
    expect(projectLayout(createWorkbenchLayout(), { width: 276, height: 427 })).toMatchObject({
      editor: { width: 220, height: 136 },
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
      width: 275,
      height: 700,
    })).toEqual({
      ok: false,
      error: {
        code: "viewport-too-small",
        message: "Viewport cannot preserve the 220x70px Editor minimum.",
        viewport: { width: 275, height: 700 },
        minimumViewport: { width: 276, height: 137 },
      },
    });
    // Code-OSS's 400x270 minimum window holds the Editor with room to spare.
    expect(projectWorkbenchLayout(createWorkbenchLayout(), { width: 400, height: 270 }))
      .toMatchObject({ ok: true });
  });

  test("returns a typed outcome for an invalid reorder index", () => {
    expect(transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "view.reorder",
      view: "workspaceExplorer",
      toIndex: 2,
    })).toEqual({
      ok: false,
      error: {
        code: "invalid-index",
        message: "Index 2 is outside the allowed range 0..1.",
        minimum: 0,
        maximum: 1,
        received: 2,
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
            requestedSize: 76,
          },
        },
      },
      { ...base, collapsedViews: ["properties", "properties"] },
      { ...base, viewSizes: { properties: 0 } },
      { ...base, viewSizes: { properties: 12.5 } },
      { ...base, viewSizes: { properties: 16_385 } },
      { ...base, viewSizes: { terminal: 200 } } as unknown as WorkbenchLayoutState,
      { ...base, viewSizes: null } as unknown as WorkbenchLayoutState,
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

describe("Workbench Layout sizing (ADR-0174)", () => {
  test("remembers stacked Views' heights as their shares of the Side Bar", () => {
    const sized = applyLayout(
      createWorkbenchLayout(),
      resizeViews("primarySidebar", { workspaceExplorer: 199.6, activeTabOutline: 433 }),
    );
    expect(sized.viewSizes).toEqual({ workspaceExplorer: 200, activeTabOutline: 433 });
    expect(projectLayout(sized).regions.primarySidebar.views).toEqual([
      { id: "workspaceExplorer", collapsed: false, size: 200 },
      { id: "activeTabOutline", collapsed: false, size: 433 },
    ]);
    // A View nobody sized takes the default share, and keeps its own share
    // wherever it is moved.
    expect(projectLayout(createWorkbenchLayout()).regions.secondarySidebar.views)
      .toEqual([
        { id: "properties", collapsed: false, size: DEFAULT_STACKED_VIEW_SIZE },
        { id: "planOperator", collapsed: false, size: DEFAULT_STACKED_VIEW_SIZE },
      ]);
    const moved = applyLayout(sized, moveView("activeTabOutline", "secondarySidebar"));
    expect(projectLayout(moved).regions.secondarySidebar.views)
      .toContainEqual({ id: "activeTabOutline", collapsed: false, size: 433 });
    expect(applyLayout(sized, RESET_LAYOUT)).toEqual(createWorkbenchLayout());
  });

  test("refuses View sizes for the Panel, for another Region's View, or out of bounds", () => {
    const layout = createWorkbenchLayout();
    expect(transitionWorkbenchLayout(layout, resizeViews("bottomPanel", { preview: 200 })))
      .toMatchObject({ ok: false, error: { code: "invalid-state" } });
    expect(transitionWorkbenchLayout(layout, resizeViews("primarySidebar", { properties: 200 })))
      .toMatchObject({
        ok: false,
        error: { code: "invalid-state", message: "View properties is not stacked in primarySidebar." },
      });
    for (const size of [0, 16_385, Number.NaN, Number.POSITIVE_INFINITY]) {
      expect(transitionWorkbenchLayout(layout, resizeViews("primarySidebar", { workspaceExplorer: size })))
        .toMatchObject({ ok: false, error: { code: "invalid-size", minimum: 1, maximum: 16_384 } });
    }
  });

  test("drags a pane sash the way Code-OSS SplitView does, carrying on past a View's minimum", () => {
    const stack = workbenchStackItems([
      { size: 300, collapsed: false },
      { size: 200, collapsed: false },
      { size: 200, collapsed: false },
    ]);
    // Down: the View above grows; the ones below give way nearest first, each
    // to its 148px minimum, and the sash stops when none has more to give.
    expect(resizeWorkbenchViewStack(stack, 0, 30)).toEqual([330, 170, 200]);
    expect(resizeWorkbenchViewStack(stack, 0, 80)).toEqual([380, 148, 172]);
    expect(resizeWorkbenchViewStack(stack, 0, 500)).toEqual([404, 148, 148]);
    // Up: the Views above give way, the nearest first.
    expect(resizeWorkbenchViewStack(stack, 1, -100)).toEqual([252, 148, 300]);
    expect(resizeWorkbenchViewStack(stack, 1, -1_000)).toEqual([148, 148, 404]);
    // A sash that does not stand between two Views moves nothing.
    expect(resizeWorkbenchViewStack(stack, 2, 40)).toEqual([300, 200, 200]);
    expect(resizeWorkbenchViewStack(stack, 0, Number.NaN)).toEqual([300, 200, 200]);
  });

  test("keeps collapsed headers fixed and lets a short Side Bar shrink to its headers", () => {
    const collapsedBetween = workbenchStackItems([
      { size: 300, collapsed: false },
      { size: 28, collapsed: true },
      { size: 200, collapsed: false },
    ]);
    expect(resizeWorkbenchViewStack(collapsedBetween, 0, 100)).toEqual([352, 28, 148]);
    expect(resizeWorkbenchViewStack(collapsedBetween, 1, -100)).toEqual([200, 28, 300]);
    // Two Views in 200px cannot both keep 148px, so either may shrink to its
    // 28px header rather than the sash freezing.
    const short = workbenchStackItems([
      { size: 100, collapsed: false },
      { size: 100, collapsed: false },
    ]);
    expect(resizeWorkbenchViewStack(short, 0, 60)).toEqual([160, 40]);
    expect(resizeWorkbenchViewStack(short, 0, -90)).toEqual([28, 172]);
    // A View already below its minimum is never forced to grow.
    const uneven = workbenchStackItems([
      { size: 420, collapsed: false },
      { size: 120, collapsed: false },
    ]);
    expect(resizeWorkbenchViewStack(uneven, 0, 50)).toEqual([420, 120]);
    expect(resizeWorkbenchViewStack(uneven, 0, -500)).toEqual([148, 392]);
  });

  test("shares the nearest expanded Views evenly on a sash double-click", () => {
    const stack = workbenchStackItems([
      { size: 401, collapsed: false },
      { size: 28, collapsed: true },
      { size: 100, collapsed: false },
    ]);
    expect(equalizeWorkbenchViewStack(stack, 0)).toEqual([251, 28, 250]);
    expect(equalizeWorkbenchViewStack(stack, 1)).toEqual([251, 28, 250]);
    expect(workbenchStackSashMovable(
      [{ collapsed: false }, { collapsed: true }, { collapsed: false }],
      1,
    )).toBe(true);
    // A collapsed View at the end has nothing to trade with.
    expect(workbenchStackSashMovable([{ collapsed: false }, { collapsed: true }], 0)).toBe(false);
    expect(equalizeWorkbenchViewStack(
      workbenchStackItems([{ size: 300, collapsed: false }, { size: 28, collapsed: true }]),
      0,
    )).toEqual([300, 28]);
  });

  test("drags a Region until the Editor keeps its own minimum, open or closed", () => {
    const layout = createWorkbenchLayout();
    const projection = projectLayout(layout);
    // 1440x920: the Editor is 740x629, and keeps 220px across or the 35px
    // restore strip above a bottom Panel.
    expect(workbenchRegionDragBounds(layout, projection, "primarySidebar"))
      .toEqual({ minimum: 170, maximum: 800 });
    expect(workbenchRegionDragBounds(layout, projection, "secondarySidebar"))
      .toEqual({ minimum: 170, maximum: 880 });
    expect(workbenchRegionDragBounds(layout, projection, "bottomPanel"))
      .toEqual({ minimum: 77, maximum: 814 });
    // A closed Region opens into the same room: its sash track and, for the
    // Primary Side Bar, the rail's own gap are accounted for.
    for (const region of ["primarySidebar", "secondarySidebar", "bottomPanel"] as const) {
      const closed = applyLayout(layout, toggleRegion(region));
      expect(workbenchRegionDragBounds(closed, projectLayout(closed), region))
        .toEqual(workbenchRegionDragBounds(layout, projection, region));
    }
    // A side-docked Panel is a width like a Side Bar.
    const right = applyLayout(layout, movePanel("right"));
    expect(workbenchRegionDragBounds(right, projectLayout(right), "bottomPanel"))
      .toEqual({ minimum: 170, maximum: 320 + 416 - 220 });
    // A Region with no room left to grow keeps what it has.
    const crowded = projectLayout(layout, { width: 900, height: 500 });
    expect(workbenchRegionDragBounds(layout, crowded, "secondarySidebar"))
      .toEqual({ minimum: 170, maximum: 340 });
  });

  test("snaps a Region closed below half its minimum and resets it to its default", () => {
    expect(workbenchRegionSnapSize(WORKBENCH_REGION_SIZE_BOUNDS.primarySidebar)).toBe(85);
    expect(workbenchRegionSnapSize(WORKBENCH_REGION_SIZE_BOUNDS.bottomPanel)).toBe(38);
    const layout = createWorkbenchLayout();
    expect(defaultWorkbenchRegionSize(layout, "primarySidebar")).toBe(280);
    expect(defaultWorkbenchRegionSize(layout, "secondarySidebar")).toBe(360);
    expect(defaultWorkbenchRegionSize(layout, "bottomPanel")).toBe(220);
    expect(defaultWorkbenchRegionSize(applyLayout(layout, movePanel("left")), "bottomPanel")).toBe(320);
  });
});
