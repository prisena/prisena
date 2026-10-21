import {
  createWorkbenchLayout,
  projectWorkbenchLayout,
  transitionWorkbenchLayout,
  type WorkbenchLayoutProjection,
  type WorkbenchLayoutState,
  type WorkbenchLayoutTransition,
  type WorkbenchPanelAlignment,
  type WorkbenchPanelPosition,
  type WorkbenchRegionId,
  type WorkbenchViewId,
  type WorkbenchViewSizes,
  type WorkbenchViewport,
} from "../src/workbenchLayout";

/**
 * The pure Workbench Layout interface as the layout, Dock and control tests
 * drive it: transitions applied in order and projections into one viewport.
 */

/** The desktop Window every layout test projects into unless it says otherwise. */
export const VIEWPORT: WorkbenchViewport = { width: 1440, height: 920 };

/** Apply transitions in order, failing the test on the first refusal. */
export function applyLayout(
  state: WorkbenchLayoutState,
  ...transitions: readonly WorkbenchLayoutTransition[]
): WorkbenchLayoutState {
  return transitions.reduce((current, transition) => {
    const outcome = transitionWorkbenchLayout(current, transition);
    if (!outcome.ok) throw new Error(`expected ${transition.type} to succeed: ${outcome.error.message}`);
    return outcome.state;
  }, state);
}

/** Project a layout, failing the test when the projection is refused. */
export function projectLayout(
  state: WorkbenchLayoutState,
  viewport: WorkbenchViewport = VIEWPORT,
  availableViews?: readonly WorkbenchViewId[],
): WorkbenchLayoutProjection {
  const outcome = projectWorkbenchLayout(state, viewport, availableViews);
  if (!outcome.ok) throw new Error(`expected the projection to succeed: ${outcome.error.message}`);
  return outcome.projection;
}

export const alignPanel = (alignment: WorkbenchPanelAlignment): WorkbenchLayoutTransition => (
  { type: "panel.align", alignment }
);
export const movePanel = (position: WorkbenchPanelPosition): WorkbenchLayoutTransition => (
  { type: "panel.move", position }
);
export const MAXIMIZE_PANEL: WorkbenchLayoutTransition = { type: "panel.toggleMaximized" };
export const RESET_LAYOUT: WorkbenchLayoutTransition = { type: "reset" };
export const toggleRegion = (region: WorkbenchRegionId): WorkbenchLayoutTransition => (
  { type: "region.toggle", region }
);
export const resizeRegion = (region: WorkbenchRegionId, requestedSize: number): WorkbenchLayoutTransition => (
  { type: "region.resize", region, requestedSize }
);
export const moveView = (
  view: WorkbenchViewId,
  toRegion: WorkbenchRegionId,
  toIndex?: number,
): WorkbenchLayoutTransition => (toIndex === undefined
  ? { type: "view.move", view, toRegion }
  : { type: "view.move", view, toRegion, toIndex });
export const revealView = (view: WorkbenchViewId): WorkbenchLayoutTransition => ({ type: "view.reveal", view });

/** Every Bottom Panel View moved to the Secondary Side Bar, emptying the Panel. */
export const EMPTY_BOTTOM_PANEL: readonly WorkbenchLayoutTransition[] = (
  ["preview", "physicalEntries", "selectedBytes", "runResults"] as const
).map((view) => moveView(view, "secondarySidebar"));

/**
 * The layout before ADR-0173 and ADR-0174 moved the Tools: the Outline alone
 * in the Secondary Side Bar, Properties first in the Panel and active there.
 * The Dock mechanics tests drive the Panel's tabs with it, as they were
 * written against it.
 */
export function propertiesInPanelLayout(): WorkbenchLayoutState {
  return applyLayout(
    createWorkbenchLayout(),
    moveView("activeTabOutline", "secondarySidebar", 0),
    moveView("properties", "bottomPanel", 0),
  );
}

export const resizeViews = (
  region: WorkbenchRegionId,
  sizes: WorkbenchViewSizes,
): WorkbenchLayoutTransition => ({ type: "region.resizeViews", region, sizes });
