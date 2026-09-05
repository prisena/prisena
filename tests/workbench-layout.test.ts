import { describe, expect, test } from "bun:test";

import {
  WORKBENCH_REGION_SIZE_BOUNDS,
  createWorkbenchLayout,
  createWelcomeWorkbenchLayout,
  projectWorkbenchLayout,
  transitionWorkbenchLayout,
  workbenchRegionSizeBounds,
  type WorkbenchLayoutOutcome,
  type WorkbenchLayoutState,
  type WorkbenchLayoutTransition,
} from "../src/workbenchLayout";

function expectOk(outcome: WorkbenchLayoutOutcome): WorkbenchLayoutState {
  if (!outcome.ok) {
    throw new Error(`expected transition to succeed: ${outcome.error.message}`);
  }
  return outcome.state;
}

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
          views: ["evidence", "preview", "physicalEntries", "runResult"],
          activeViewId: "evidence",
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
    expect(projectWorkbenchLayout(
      createWorkbenchLayout(),
      { width: 1440, height: 920 },
    )).toMatchObject({
      ok: true,
      projection: { panelCanMaximize: true },
    });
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
    expect(projectWorkbenchLayout(welcome, { width: 1440, height: 920 }))
      .toMatchObject({
        ok: true,
        projection: {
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
        },
      });
  });

  test("filters contextually unavailable Views without rewriting layout memory", () => {
    const state = expectOk(transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "panel.align",
      alignment: "center",
    }));
    const fileProjection = projectWorkbenchLayout(
      state,
      { width: 1440, height: 920 },
      ["workspaceExplorer", "activeTabOutline", "evidence", "preview"],
    );
    const runProjection = projectWorkbenchLayout(
      state,
      { width: 1440, height: 920 },
      ["workspaceExplorer", "activeTabOutline", "runResult"],
    );
    const introspectedPageProjection = projectWorkbenchLayout(
      state,
      { width: 1440, height: 920 },
      [
        "workspaceExplorer",
        "activeTabOutline",
        "evidence",
        "preview",
        "physicalEntries",
      ],
    );

    expect(fileProjection).toMatchObject({
      ok: true,
      projection: {
        panelAlignment: "center",
        panelCanMaximize: true,
        regions: {
          bottomPanel: {
            activeViewId: "evidence",
            views: [
              { id: "evidence", collapsed: false },
              { id: "preview", collapsed: false },
            ],
          },
        },
      },
    });
    expect(runProjection).toMatchObject({
      ok: true,
      projection: {
        panelAlignment: "center",
        panelCanMaximize: true,
        regions: {
          bottomPanel: {
            activeViewId: "runResult",
            views: [{ id: "runResult", collapsed: false }],
          },
        },
      },
    });
    expect(introspectedPageProjection).toMatchObject({
      ok: true,
      projection: {
        regions: {
          bottomPanel: {
            views: [
              { id: "evidence", collapsed: false },
              { id: "preview", collapsed: false },
              { id: "physicalEntries", collapsed: false },
            ],
          },
        },
      },
    });
    expect(state.regions.bottomPanel).toEqual({
      views: ["evidence", "preview", "physicalEntries", "runResult"],
      activeViewId: "evidence",
      visible: true,
      requestedSize: 220,
    });
    expect(state.panelAlignment).toBe("center");
  });

  test("stores and projects every Panel alignment", () => {
    for (const alignment of ["left", "center", "right", "justify"] as const) {
      const state = expectOk(transitionWorkbenchLayout(createWorkbenchLayout(), {
        type: "panel.align",
        alignment,
      }));
      expect(state.panelAlignment).toBe(alignment);
      expect(projectWorkbenchLayout(state, { width: 1440, height: 920 }))
        .toMatchObject({
          ok: true,
          projection: {
            panelPosition: "bottom",
            panelAlignment: alignment,
            panelCanMaximize: true,
          },
        });
      const maximized = expectOk(transitionWorkbenchLayout(state, {
        type: "panel.toggleMaximized",
      }));
      expect(projectWorkbenchLayout(maximized, { width: 1440, height: 920 }))
        .toMatchObject({
          ok: true,
          projection: {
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
          },
        });
    }
  });

  test("aligns a side Panel at bottom atomically and preserves valid maximize capability", () => {
    const centered = expectOk(transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "panel.align",
      alignment: "center",
    }));
    const right = expectOk(transitionWorkbenchLayout(centered, {
      type: "panel.move",
      position: "right",
    }));
    expect(right.panelAlignment).toBe("center");

    const widened = expectOk(transitionWorkbenchLayout(right, {
      type: "region.resize",
      region: "bottomPanel",
      requestedSize: 400,
    }));
    const maximized = expectOk(transitionWorkbenchLayout(widened, {
      type: "panel.toggleMaximized",
    }));
    const aligned = expectOk(transitionWorkbenchLayout(maximized, {
      type: "panel.align",
      alignment: "left",
    }));

    expect(aligned).toMatchObject({
      panelPosition: "bottom",
      panelAlignment: "left",
      panelCrossSize: 400,
      panelMaximized: false,
      regions: { bottomPanel: { requestedSize: 220 } },
    });
    expect(transitionWorkbenchLayout(aligned, {
      type: "panel.toggleMaximized",
    })).toMatchObject({ ok: true, state: { panelMaximized: true } });
    const centerAligned = expectOk(transitionWorkbenchLayout(aligned, {
      type: "panel.align",
      alignment: "center",
    }));
    expect(transitionWorkbenchLayout(centerAligned, {
      type: "panel.toggleMaximized",
    })).toMatchObject({ ok: true, state: { panelMaximized: true } });
    expect(transitionWorkbenchLayout(aligned, { type: "reset" })).toEqual({
      ok: true,
      state: createWorkbenchLayout(),
    });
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
    const previewActive = expectOk(transitionWorkbenchLayout(
      createWorkbenchLayout(),
      { type: "view.reveal", view: "preview" },
    ));
    const fileProjection = projectWorkbenchLayout(
      previewActive,
      { width: 1440, height: 920 },
      ["workspaceExplorer", "activeTabOutline", "evidence", "preview"],
    );
    const runProjection = projectWorkbenchLayout(
      previewActive,
      { width: 1440, height: 920 },
      ["workspaceExplorer", "activeTabOutline", "runResult"],
    );

    expect(fileProjection).toMatchObject({
      ok: true,
      projection: { regions: { bottomPanel: { activeViewId: "preview" } } },
    });
    expect(runProjection).toMatchObject({
      ok: true,
      projection: { regions: { bottomPanel: { activeViewId: "runResult" } } },
    });
    expect(previewActive.regions.bottomPanel.activeViewId).toBe("preview");
  });

  test("reveals from Welcome locally while Reset restores every default Region", () => {
    const welcome = createWelcomeWorkbenchLayout();
    const revealed = transitionWorkbenchLayout(welcome, {
      type: "view.reveal",
      view: "workspaceExplorer",
    });

    expect(revealed).toMatchObject({
      ok: true,
      state: {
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
      },
    });
    expect(transitionWorkbenchLayout(welcome, { type: "reset" })).toEqual({
      ok: true,
      state: createWorkbenchLayout(),
    });
  });

  test("maximizes the default justified bottom Panel", () => {
    const maximized = expectOk(transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "panel.toggleMaximized",
    }));

    expect(projectWorkbenchLayout(maximized, { width: 1440, height: 920 }))
      .toMatchObject({
        ok: true,
        projection: {
          panelAlignment: "justify",
          panelCanMaximize: true,
          panelMaximized: true,
          editor: { height: 0 },
          regions: { bottomPanel: { effectiveSize: 861, visible: true } },
        },
      });
  });

  test("maximizes a center-aligned Panel without rewriting its remembered size", () => {
    const initial = expectOk(transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "panel.align",
      alignment: "center",
    }));
    const maximized = expectOk(transitionWorkbenchLayout(initial, {
      type: "panel.toggleMaximized",
    }));
    expect(maximized).toMatchObject({
      panelMaximized: true,
      regions: { bottomPanel: { requestedSize: 220, visible: true } },
    });
    expect(projectWorkbenchLayout(maximized, { width: 1440, height: 920 }))
      .toMatchObject({
        ok: true,
        projection: {
          panelCanMaximize: true,
          panelMaximized: true,
          editor: { height: 0 },
          regions: { bottomPanel: { effectiveSize: 861, visible: true } },
        },
      });
    expect(transitionWorkbenchLayout(maximized, {
      type: "panel.toggleMaximized",
    })).toEqual({ ok: true, state: initial });
  });

  test("maximizes a side Panel across the Editor and close restores normal mode", () => {
    const right = expectOk(transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "panel.move",
      position: "right",
    }));
    const maximized = expectOk(transitionWorkbenchLayout(right, {
      type: "panel.toggleMaximized",
    }));
    expect(projectWorkbenchLayout(maximized, { width: 1440, height: 920 }))
      .toMatchObject({
        ok: true,
        projection: {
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
        },
      });
    const closed = expectOk(transitionWorkbenchLayout(maximized, {
      type: "region.toggle",
      region: "bottomPanel",
    }));
    expect(closed).toMatchObject({
      panelMaximized: false,
      regions: { bottomPanel: { visible: false, requestedSize: 320 } },
    });
  });

  test("restores a maximized non-center side Panel before moving it to bottom", () => {
    const right = expectOk(transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "panel.move",
      position: "right",
    }));
    const maximized = expectOk(transitionWorkbenchLayout(right, {
      type: "panel.toggleMaximized",
    }));
    const bottom = expectOk(transitionWorkbenchLayout(maximized, {
      type: "panel.move",
      position: "bottom",
    }));

    expect(bottom).toMatchObject({
      panelPosition: "bottom",
      panelAlignment: "justify",
      panelMaximized: false,
    });
    expect(projectWorkbenchLayout(bottom, { width: 1440, height: 920 }))
      .toMatchObject({
        ok: true,
        projection: {
          panelCanMaximize: true,
          panelMaximized: false,
        },
      });
  });

  test("collapses, toggles, and reveals a View through one transition seam", () => {
    const initial = createWorkbenchLayout();
    const collapsed = transitionWorkbenchLayout(initial, {
      type: "view.collapse",
      view: "activeTabOutline",
    });
    expect(collapsed).toMatchObject({
      ok: true,
      state: { collapsedViews: ["activeTabOutline"] },
    });
    if (!collapsed.ok) throw new Error("expected collapse to succeed");

    const expanded = transitionWorkbenchLayout(collapsed.state, {
      type: "view.toggleCollapsed",
      view: "activeTabOutline",
    });
    expect(expanded).toMatchObject({ ok: true, state: { collapsedViews: [] } });
    if (!expanded.ok) throw new Error("expected toggle to succeed");

    const hidden = transitionWorkbenchLayout(expanded.state, {
      type: "region.toggle",
      region: "secondarySidebar",
    });
    if (!hidden.ok) throw new Error("expected region toggle to succeed");
    const revealed = transitionWorkbenchLayout(hidden.state, {
      type: "view.reveal",
      view: "activeTabOutline",
    });
    expect(revealed).toMatchObject({
      ok: true,
      state: {
        collapsedViews: [],
        regions: {
          secondarySidebar: {
            activeViewId: "activeTabOutline",
            visible: true,
          },
        },
      },
    });
  });

  test("toggles one Region without rewriting its Views or any other Region", () => {
    const moved = transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "view.move",
      view: "activeTabOutline",
      toRegion: "primarySidebar",
    });
    if (!moved.ok) throw new Error("expected move to succeed");
    const collapsed = transitionWorkbenchLayout(moved.state, {
      type: "view.collapse",
      view: "activeTabOutline",
    });
    if (!collapsed.ok) throw new Error("expected collapse to succeed");

    const hidden = transitionWorkbenchLayout(collapsed.state, {
      type: "region.toggle",
      region: "primarySidebar",
    });
    if (!hidden.ok) throw new Error("expected Region toggle to succeed");
    expect(hidden.state).toEqual({
      ...collapsed.state,
      regions: {
        ...collapsed.state.regions,
        primarySidebar: {
          ...collapsed.state.regions.primarySidebar,
          visible: false,
        },
      },
    });

    const shown = transitionWorkbenchLayout(hidden.state, {
      type: "region.toggle",
      region: "primarySidebar",
    });
    expect(shown).toEqual({ ok: true, state: collapsed.state });
  });

  test("moves and reorders Views without creating domain ownership", () => {
    const moved = transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "view.move",
      view: "evidence",
      toRegion: "secondarySidebar",
      toIndex: 0,
    });
    expect(moved).toMatchObject({
      ok: true,
      state: {
        regions: {
          secondarySidebar: {
            views: ["evidence", "activeTabOutline"],
            activeViewId: "evidence",
            visible: true,
          },
          bottomPanel: {
            views: ["preview", "physicalEntries", "runResult"],
            activeViewId: "preview",
            visible: true,
          },
        },
      },
    });
    if (!moved.ok) throw new Error("expected move to succeed");

    const reordered = transitionWorkbenchLayout(moved.state, {
      type: "view.reorder",
      view: "activeTabOutline",
      toIndex: 0,
    });
    expect(reordered).toMatchObject({
      ok: true,
      state: {
        regions: {
          secondarySidebar: {
            views: ["activeTabOutline", "evidence"],
            activeViewId: "evidence",
          },
        },
      },
    });
  });

  test("activates the revealed View in a tabbed Bottom Panel", () => {
    const moved = transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "view.move",
      view: "activeTabOutline",
      toRegion: "bottomPanel",
    });
    expect(moved).toMatchObject({
      ok: true,
      state: {
        regions: {
          bottomPanel: {
            views: ["evidence", "preview", "physicalEntries", "runResult", "activeTabOutline"],
            activeViewId: "activeTabOutline",
          },
          secondarySidebar: {
            views: [],
            activeViewId: null,
            visible: true,
          },
        },
      },
    });
    if (!moved.ok) throw new Error("expected move to succeed");

    expect(transitionWorkbenchLayout(moved.state, {
      type: "view.reveal",
      view: "evidence",
    })).toMatchObject({
      ok: true,
      state: {
        regions: { bottomPanel: { activeViewId: "evidence", visible: true } },
      },
    });
  });

  test("hides one Bottom Panel View without hiding its siblings", () => {
    const moved = transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "view.move",
      view: "workspaceExplorer",
      toRegion: "bottomPanel",
    });
    if (!moved.ok) throw new Error("expected move to succeed");

    const hidden = transitionWorkbenchLayout(moved.state, {
      type: "view.toggleCollapsed",
      view: "workspaceExplorer",
    });
    expect(hidden).toMatchObject({
      ok: true,
      state: {
        collapsedViews: ["workspaceExplorer"],
        regions: {
          bottomPanel: {
            views: ["evidence", "preview", "physicalEntries", "runResult", "workspaceExplorer"],
            activeViewId: "runResult",
            visible: true,
          },
        },
      },
    });
    if (!hidden.ok) throw new Error("expected hide to succeed");

    const revealed = transitionWorkbenchLayout(hidden.state, {
      type: "view.reveal",
      view: "workspaceExplorer",
    });
    expect(revealed).toMatchObject({
      ok: true,
      state: {
        collapsedViews: [],
        regions: {
          bottomPanel: {
            activeViewId: "workspaceExplorer",
            visible: true,
          },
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
    const resized = transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "region.resize",
      region: "primarySidebar",
      requestedSize: 360,
    });
    expect(resized).toMatchObject({
      ok: true,
      state: { regions: { primarySidebar: { requestedSize: 360 } } },
    });

    const rejected = transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "region.resize",
      region: "bottomPanel",
      requestedSize: 99,
    });
    expect(rejected).toEqual({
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

    if (!resized.ok) throw new Error("expected resize to succeed");
    expect(transitionWorkbenchLayout(resized.state, { type: "reset" })).toEqual({
      ok: true,
      state: createWorkbenchLayout(),
    });
  });

  test("drags an unbounded bottom Panel to the viewport restore strip", () => {
    const resized = expectOk(transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "region.resize",
      region: "bottomPanel",
      requestedSize: 10_000,
    }));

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
      expect(projectWorkbenchLayout(resized, {
        width: 1440,
        height: viewport.height,
      })).toMatchObject({
          ok: true,
          projection: {
            editor: { height: 35 },
            regions: {
              bottomPanel: {
                requestedSize: 10_000,
                effectiveSize: viewport.effectiveSize,
                visible: true,
              },
            },
          },
        });
    }
  });

  test("swaps the remembered Panel size only when the dock orientation changes", () => {
    const initial = createWorkbenchLayout();
    const right = expectOk(transitionWorkbenchLayout(initial, {
      type: "panel.move",
      position: "right",
    }));
    // The 220px height parks in panelCrossSize; the remembered 320px becomes
    // the live width.
    expect(right).toMatchObject({
      panelPosition: "right",
      panelCrossSize: 220,
      regions: { bottomPanel: { requestedSize: 320 } },
    });

    const widened = expectOk(transitionWorkbenchLayout(right, {
      type: "region.resize",
      region: "bottomPanel",
      requestedSize: 400,
    }));
    const left = expectOk(transitionWorkbenchLayout(widened, {
      type: "panel.move",
      position: "left",
    }));
    // Sliding across the Editor keeps the same orientation, so the width rides
    // along untouched.
    expect(left).toMatchObject({
      panelPosition: "left",
      panelCrossSize: 220,
      regions: { bottomPanel: { requestedSize: 400 } },
    });

    const backToBottom = expectOk(transitionWorkbenchLayout(left, {
      type: "panel.move",
      position: "bottom",
    }));
    expect(backToBottom).toMatchObject({
      panelPosition: "bottom",
      panelCrossSize: 400,
      regions: { bottomPanel: { requestedSize: 220 } },
    });

    expect(transitionWorkbenchLayout(initial, {
      type: "panel.move",
      position: "bottom",
    })).toEqual({ ok: true, state: initial });
  });

  test("bounds a side-docked Panel as a width and rejects Bottom-only sizes", () => {
    const right = expectOk(transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "panel.move",
      position: "right",
    }));
    expect(workbenchRegionSizeBounds(right, "bottomPanel")).toEqual({
      minimum: 200,
      maximum: 420,
    });
    expect(transitionWorkbenchLayout(right, {
      type: "region.resize",
      region: "bottomPanel",
      requestedSize: 150,
    })).toMatchObject({
      ok: false,
      error: { code: "invalid-size", minimum: 200, maximum: 420 },
    });
  });

  test("charges a side-docked Panel to the width budget, not the height", () => {
    const right = expectOk(transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "panel.move",
      position: "right",
    }));
    expect(projectWorkbenchLayout(right, { width: 1800, height: 920 }))
      .toMatchObject({
        ok: true,
        projection: {
          panelPosition: "right",
          // Width pays for three columns: 1800 - 56 chrome (the joined rail
          // card) - 3 4px sashes - 280 - 360 - 320. Height only pays for the
          // 59px chrome.
          editor: { width: 772, height: 861 },
          regions: { bottomPanel: { effectiveSize: 320, visible: true } },
        },
      });
  });

  test("suppresses a side-docked Panel before the Explorer when width runs out", () => {
    const left = expectOk(transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "panel.move",
      position: "left",
    }));
    // At 1000px the Panel only has to shrink to its 200px floor.
    expect(projectWorkbenchLayout(left, { width: 1000, height: 900 }))
      .toMatchObject({
        ok: true,
        projection: {
          responsiveSuppression: ["secondarySidebar"],
          regions: { bottomPanel: { effectiveSize: 200, visible: true } },
        },
      });
    // At 900px it gives up its column, and the Explorer still holds.
    expect(projectWorkbenchLayout(left, { width: 900, height: 900 }))
      .toMatchObject({
        ok: true,
        projection: {
          responsiveSuppression: ["secondarySidebar", "bottomPanel"],
          regions: {
            primarySidebar: { visible: true },
            bottomPanel: { visible: false, suppressed: true },
          },
        },
      });
  });

  test("keeps a requested-visible Region open when its final View moves away", () => {
    const firstMove = transitionWorkbenchLayout(createWorkbenchLayout(), {
      type: "view.move",
      view: "evidence",
      toRegion: "secondarySidebar",
    });
    if (!firstMove.ok) throw new Error("expected move to succeed");
    const secondMove = transitionWorkbenchLayout(firstMove.state, {
      type: "view.move",
      view: "preview",
      toRegion: "secondarySidebar",
    });
    if (!secondMove.ok) throw new Error("expected second move to succeed");
    const moved = transitionWorkbenchLayout(secondMove.state, {
      type: "view.move",
      view: "physicalEntries",
      toRegion: "secondarySidebar",
    });
    if (!moved.ok) throw new Error("expected third move to succeed");
    const finalMove = transitionWorkbenchLayout(moved.state, {
      type: "view.move",
      view: "runResult",
      toRegion: "secondarySidebar",
    });
    if (!finalMove.ok) throw new Error("expected fourth move to succeed");
    expect(finalMove.state.regions.bottomPanel).toMatchObject({
      views: [],
      activeViewId: null,
      visible: true,
    });
    expect(projectWorkbenchLayout(finalMove.state, {
      width: 1440,
      height: 920,
    })).toMatchObject({
      ok: true,
      projection: {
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
      },
    });

    const hidden = transitionWorkbenchLayout(finalMove.state, {
      type: "region.toggle",
      region: "bottomPanel",
    });
    expect(hidden).toMatchObject({
      ok: true,
      state: {
        regions: {
          bottomPanel: {
            views: [],
            activeViewId: null,
            visible: false,
          },
        },
      },
    });
  });

  test("projects requested sizes while preserving the Editor minimum", () => {
    expect(projectWorkbenchLayout(createWorkbenchLayout(), {
      width: 1440,
      height: 920,
    })).toMatchObject({
      ok: true,
      projection: {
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
      },
    });
  });

  test("shrinks then deterministically suppresses Regions without mutating requests", () => {
    const compact = projectWorkbenchLayout(createWorkbenchLayout(), {
      width: 1080,
      height: 700,
    });
    expect(compact).toMatchObject({
      ok: true,
      projection: {
        editor: { width: 520, height: 417 },
        responsiveSuppression: [],
        regions: {
          primarySidebar: { effectiveSize: 280, visible: true },
          secondarySidebar: { effectiveSize: 216, visible: true },
          bottomPanel: { effectiveSize: 220, visible: true },
        },
      },
    });

    const narrow = projectWorkbenchLayout(createWorkbenchLayout(), {
      width: 900,
      height: 500,
    });
    expect(narrow).toMatchObject({
      ok: true,
      projection: {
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
      },
    });
    expect(createWorkbenchLayout().regions.secondarySidebar.requestedSize).toBe(360);
  });

  test("suppresses both Sidebars in a stable order at the minimum projection", () => {
    // With both Sidebars suppressed the rail stands alone, so the smallest
    // Window spends 56px of chrome plus the rail's 4px inter-card gap.
    expect(projectWorkbenchLayout(createWorkbenchLayout(), {
      width: 580,
      height: 419,
    })).toMatchObject({
      ok: true,
      projection: {
        editor: { width: 520, height: 136 },
        responsiveSuppression: [
          "secondarySidebar",
          "primarySidebar",
        ],
        regions: {
          bottomPanel: { effectiveSize: 220, visible: true, suppressed: false },
        },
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
    const malformed: readonly WorkbenchLayoutState[] = [
      {
        ...base,
        regions: {
          ...base.regions,
          primarySidebar: {
            ...base.regions.primarySidebar,
            views: ["workspaceExplorer", "evidence"],
          },
        },
      },
      {
        ...base,
        regions: {
          ...base.regions,
          primarySidebar: {
            ...base.regions.primarySidebar,
            activeViewId: "evidence",
          },
        },
      },
      {
        ...base,
        regions: {
          ...base.regions,
          primarySidebar: {
            ...base.regions.primarySidebar,
            requestedSize: Number.NaN,
          },
        },
      },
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
      { ...base, collapsedViews: ["evidence", "evidence"] },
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
      expect(transitionWorkbenchLayout(state, {
        type: "region.toggle",
        region: "primarySidebar",
      })).toMatchObject({ ok: false, error: { code: "invalid-state" } });
      expect(projectWorkbenchLayout(state, {
        width: 1440,
        height: 920,
      })).toMatchObject({ ok: false, error: { code: "invalid-state" } });
    }
  });
});
