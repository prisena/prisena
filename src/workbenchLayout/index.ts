import type {
  WorkbenchLayoutRegions,
  WorkbenchLayoutState,
  WorkbenchPanelAlignment,
  WorkbenchPanelPosition,
  WorkbenchRegionState,
  WorkbenchViewId,
} from "../generated/wire/types";

/**
 * The requested layout crosses the native boundary since the Workbench State
 * Document remembers it (ADR-0173), so its shape is the Rust definition:
 * - `WorkbenchPanelPosition`: `bottom` keeps the Panel below the Editor as a
 *   row; `left` and `right` turn it into a column between the Editor and the
 *   matching Sidebar, mirroring how Code-OSS reorders its middle grid section.
 * - `panelCrossSize`: the Panel size remembered for the orientation it is
 *   *not* docked in, so a bottom → right → bottom round trip restores the
 *   original height instead of reinterpreting a width as a height.
 * - `panelMaximized`: whether the Panel temporarily replaces the Editor along
 *   its dock axis.
 */
export type {
  WorkbenchLayoutState,
  WorkbenchPanelAlignment,
  WorkbenchPanelPosition,
  WorkbenchRegionState,
  WorkbenchViewId,
};

export type WorkbenchRegionId = keyof WorkbenchLayoutRegions;

export type WorkbenchLayoutTransition =
  | { readonly type: "view.reveal"; readonly view: WorkbenchViewId }
  | { readonly type: "view.toggleCollapsed"; readonly view: WorkbenchViewId }
  | { readonly type: "view.collapse"; readonly view: WorkbenchViewId }
  | {
      readonly type: "view.move";
      readonly view: WorkbenchViewId;
      readonly toRegion: WorkbenchRegionId;
      readonly toIndex?: number;
    }
  | {
      readonly type: "view.reorder";
      readonly view: WorkbenchViewId;
      readonly toIndex: number;
    }
  | { readonly type: "region.toggle"; readonly region: WorkbenchRegionId }
  | {
      readonly type: "region.resize";
      readonly region: WorkbenchRegionId;
      readonly requestedSize: number;
    }
  | {
      readonly type: "panel.move";
      readonly position: WorkbenchPanelPosition;
    }
  | {
      readonly type: "panel.align";
      readonly alignment: WorkbenchPanelAlignment;
    }
  | { readonly type: "panel.toggleMaximized" }
  | { readonly type: "reset" };

export interface InvalidWorkbenchLayoutStateError {
  readonly code: "invalid-state";
  readonly message: string;
}

export type WorkbenchLayoutError =
  | InvalidWorkbenchLayoutStateError
  | {
      readonly code: "invalid-index";
      readonly message: string;
      readonly minimum: number;
      readonly maximum: number;
      readonly received: number;
    }
  | {
      readonly code: "invalid-size";
      readonly message: string;
      readonly region: WorkbenchRegionId;
      readonly minimum: number;
      readonly maximum: number;
      readonly received: number;
    };

export type WorkbenchLayoutOutcome =
  | { readonly ok: true; readonly state: WorkbenchLayoutState }
  | { readonly ok: false; readonly error: WorkbenchLayoutError };

export interface WorkbenchViewport {
  readonly activityBarVisible?: boolean;
  readonly width: number;
  readonly height: number;
}

export interface ProjectedWorkbenchView {
  readonly id: WorkbenchViewId;
  readonly collapsed: boolean;
}

export interface ProjectedWorkbenchRegion {
  /**
   * Whether this context gives the Region anything to show. A Region holding
   * only Views this window does not have — the Explorer in an Editor Window —
   * is unavailable, and cannot be opened. A Region holding no Views at all
   * stays available: it is the empty destination a Tool View is dropped into.
   */
  readonly available: boolean;
  readonly requestedVisible: boolean;
  readonly visible: boolean;
  readonly suppressed: boolean;
  /** Temporarily covered by a maximized bottom Panel, without changing intent. */
  readonly occluded: boolean;
  readonly requestedSize: number;
  readonly effectiveSize: number;
  readonly activeViewId: WorkbenchViewId | null;
  readonly views: readonly ProjectedWorkbenchView[];
  /** Why this projection has no visible Tool, without changing region intent. */
  readonly emptyReason: "unassigned" | "inapplicable" | "collapsed" | null;
}

export interface WorkbenchLayoutProjection {
  readonly viewport: WorkbenchViewport;
  readonly panelPosition: WorkbenchPanelPosition;
  readonly panelAlignment: WorkbenchPanelAlignment;
  readonly panelCanMaximize: boolean;
  readonly panelMaximized: boolean;
  readonly editor: {
    readonly width: number;
    readonly height: number;
    readonly minimumWidth: number;
    readonly minimumHeight: number;
  };
  readonly regions: Readonly<Record<
    WorkbenchRegionId,
    ProjectedWorkbenchRegion
  >>;
  readonly responsiveSuppression: readonly WorkbenchRegionId[];
}

export type WorkbenchProjectionError =
  | InvalidWorkbenchLayoutStateError
  | {
      readonly code: "invalid-viewport";
      readonly message: string;
      readonly viewport: WorkbenchViewport;
    }
  | {
      readonly code: "viewport-too-small";
      readonly message: string;
      readonly viewport: WorkbenchViewport;
      readonly minimumViewport: WorkbenchViewport;
    };

export type WorkbenchProjectionOutcome =
  | { readonly ok: true; readonly projection: WorkbenchLayoutProjection }
  | { readonly ok: false; readonly error: WorkbenchProjectionError };

export function createWorkbenchLayout(): WorkbenchLayoutState {
  return {
    regions: {
      primarySidebar: {
        views: ["workspaceExplorer"],
        activeViewId: "workspaceExplorer",
        visible: true,
        requestedSize: 280,
      },
      // The Properties Tool reads beside the page, under its Outline, as a
      // property sheet docks to the right; the Panel keeps the data Tools that
      // want the Editor's full width.
      secondarySidebar: {
        views: ["activeTabOutline", "properties"],
        activeViewId: "activeTabOutline",
        visible: true,
        requestedSize: 360,
      },
      bottomPanel: {
        views: ["preview", "physicalEntries", "runResult"],
        activeViewId: "preview",
        visible: true,
        requestedSize: 220,
      },
    },
    collapsedViews: [],
    panelPosition: "bottom",
    panelAlignment: "justify",
    panelCrossSize: 320,
    panelMaximized: false,
  };
}

/**
 * A remembered layout this build can use (ADR-0173), or `null` for the
 * defaults. It passes the same validation every transition does — a layout
 * from a build with other Views or other size bounds is refused whole rather
 * than repaired — and a Panel remembered as maximized while closed opens in
 * normal mode.
 */
export function restoreWorkbenchLayout(
  candidate: WorkbenchLayoutState | null,
): WorkbenchLayoutState | null {
  if (candidate === null || validateWorkbenchLayoutState(candidate) !== null) return null;
  return candidate.panelMaximized && !candidate.regions.bottomPanel.visible
    ? { ...candidate, panelMaximized: false }
    : candidate;
}

/**
 * The Regions the empty startup Welcome keeps closed. The requested layout —
 * remembered or the default — keeps its own visibility underneath, so the
 * Welcome surface starts clear without forgetting where the reader keeps the
 * Tools: the mask ends when the first Tab opens, and a transition that opens a
 * masked Region ends it for that Region alone.
 */
export type WorkbenchWelcomeMask = readonly WorkbenchRegionId[];

export const WORKBENCH_WELCOME_MASK: WorkbenchWelcomeMask = [
  "primarySidebar",
  "secondarySidebar",
  "bottomPanel",
];

/** The requested layout and the Regions the Welcome still keeps closed over it. */
export interface MaskedWorkbenchLayout {
  readonly state: WorkbenchLayoutState;
  readonly mask: WorkbenchWelcomeMask;
}

/** What the Workbench shows: `state` with every masked Region closed. */
export function maskWorkbenchLayout(
  state: WorkbenchLayoutState,
  mask: WorkbenchWelcomeMask,
): WorkbenchLayoutState {
  const closed = mask.reduce(
    (current, region) => current.regions[region].visible
      ? updateRegion(current, region, (requested) => ({ ...requested, visible: false }))
      : current,
    state,
  );
  // A maximized Panel needs to be open; it maximizes again once unmasked.
  return closed.panelMaximized && mask.includes("bottomPanel")
    ? { ...closed, panelMaximized: false }
    : closed;
}

/**
 * Apply a transition under the Welcome. What the reader sees decides which
 * masked Regions the transition opens: those leave the mask and take what the
 * reader now sees, maximized Panel included. Everything else follows the same
 * transition applied to the request itself, so a Region that stays masked
 * keeps its requested visibility and a rule such as "aligning the Panel leaves
 * maximized mode" holds as it does without a mask. An invalid transition
 * changes nothing.
 */
export function transitionMaskedWorkbenchLayout(
  current: MaskedWorkbenchLayout,
  transition: WorkbenchLayoutTransition,
): MaskedWorkbenchLayout {
  const shown = transitionWorkbenchLayout(
    maskWorkbenchLayout(current.state, current.mask),
    transition,
  );
  if (!shown.ok) return current;
  if (current.mask.length === 0) return { state: shown.state, mask: current.mask };
  const requested = transitionWorkbenchLayout(current.state, transition);
  // The mask touches only visibility and maximized mode, which no transition
  // validates, so the request accepts whatever the shown layout accepted.
  const base = requested.ok ? requested.state : shown.state;
  const opened = current.mask.filter((region) => shown.state.regions[region].visible);
  const state = opened.reduce(
    (merged, region) => updateRegion(merged, region, () => shown.state.regions[region]),
    opened.includes("bottomPanel")
      ? { ...base, panelMaximized: shown.state.panelMaximized }
      : base,
  );
  return {
    state,
    mask: current.mask.filter((region) => !opened.includes(region)),
  };
}

export function transitionWorkbenchLayout(
  state: WorkbenchLayoutState,
  transition: WorkbenchLayoutTransition,
): WorkbenchLayoutOutcome {
  if (transition.type === "reset") return success(createWorkbenchLayout());

  const stateError = validateWorkbenchLayoutState(state);
  if (stateError !== null) return { ok: false, error: stateError };

  if (transition.type === "region.toggle") {
    const next = updateRegion(state, transition.region, (region) => ({
      ...region,
      visible: !region.visible,
    }));
    return success(
      transition.region === "bottomPanel"
      && state.regions.bottomPanel.visible
        ? { ...next, panelMaximized: false }
        : next,
    );
  }

  if (transition.type === "panel.toggleMaximized") {
    if (!state.regions.bottomPanel.visible) {
      return success(updateRegion(
        { ...state, panelMaximized: true },
        "bottomPanel",
        (region) => ({ ...region, visible: true }),
      ));
    }
    return success({ ...state, panelMaximized: !state.panelMaximized });
  }

  if (transition.type === "panel.align") {
    if (!isWorkbenchPanelAlignment(transition.alignment)) {
      return {
        ok: false,
        error: invalidState(
          `Panel alignment ${String(transition.alignment)} is not one of left, center, right, justify.`,
        ),
      };
    }
    return success({
      ...movePanel(state, "bottom"),
      panelAlignment: transition.alignment,
      panelMaximized: false,
    });
  }

  if (transition.type === "panel.move") {
    if (!isWorkbenchPanelPosition(transition.position)) {
      return {
        ok: false,
        error: invalidState(
          `Panel position ${String(transition.position)} is not one of bottom, left, right.`,
        ),
      };
    }
    return success(movePanel(state, transition.position));
  }

  if (transition.type === "region.resize") {
    const bounds = workbenchRegionSizeBounds(state, transition.region);
    if (
      !Number.isFinite(transition.requestedSize)
      || transition.requestedSize < bounds.minimum
      || transition.requestedSize > bounds.maximum
    ) {
      return {
        ok: false,
        error: {
          code: "invalid-size",
          message: `Requested ${transition.region} size ${transition.requestedSize}px is outside ${bounds.minimum}..${bounds.maximum}px.`,
          region: transition.region,
          minimum: bounds.minimum,
          maximum: bounds.maximum,
          received: transition.requestedSize,
        },
      };
    }
    return success(updateRegion(state, transition.region, (region) => ({
      ...region,
      requestedSize: transition.requestedSize,
    })));
  }

  const regionId = findViewRegion(state, transition.view);
  if (regionId === null) {
    return {
      ok: false,
      error: {
        code: "invalid-state",
        message: `View ${transition.view} is not assigned to a Region.`,
      },
    };
  }

  if (transition.type === "view.move") {
    const source = state.regions[regionId];
    const sourceIndex = source.views.indexOf(transition.view);
    const sourceViews = state.regions[regionId].views.filter(
      (view) => view !== transition.view,
    );
    const targetWithoutView = regionId === transition.toRegion
      ? sourceViews
      : state.regions[transition.toRegion].views.filter(
          (view) => view !== transition.view,
        );
    const toIndex = transition.toIndex ?? targetWithoutView.length;
    const indexError = validateIndex(toIndex, targetWithoutView.length);
    if (indexError !== null) return { ok: false, error: indexError };

    const targetViews = insertAt(targetWithoutView, transition.view, toIndex);
    const withoutSource = updateRegion(state, regionId, (region) => ({
      ...region,
      views: sourceViews,
      activeViewId: sourceViews.length === 0
        ? null
        : region.activeViewId === transition.view
          ? sourceViews[Math.min(sourceIndex, sourceViews.length - 1)]
          : region.activeViewId,
      // Placement and requested Region visibility are independent. Moving the
      // final View out leaves a visible empty drop destination until the user
      // explicitly toggles that Region off.
      visible: region.visible,
    }));
    const moved = updateRegion(withoutSource, transition.toRegion, (region) => ({
      ...region,
      views: targetViews,
      activeViewId: transition.view,
      visible: true,
    }));
    return success({
      ...moved,
      collapsedViews: moved.collapsedViews.filter(
        (view) => view !== transition.view,
      ),
    });
  }

  if (transition.type === "view.reorder") {
    const views = state.regions[regionId].views;
    const indexError = validateIndex(transition.toIndex, views.length - 1);
    if (indexError !== null) return { ok: false, error: indexError };
    return success(updateRegion(state, regionId, (region) => ({
      ...region,
      views: insertAt(
        views.filter((view) => view !== transition.view),
        transition.view,
        transition.toIndex,
      ),
    })));
  }

  if (transition.type === "view.reveal") {
    const revealed = updateRegion(state, regionId, (region) => ({
      ...region,
      activeViewId: transition.view,
      visible: true,
    }));
    return success({
      ...revealed,
      collapsedViews: revealed.collapsedViews.filter(
        (view) => view !== transition.view,
      ),
    });
  }

  const isCollapsed = state.collapsedViews.includes(transition.view);
  const shouldCollapse = transition.type === "view.collapse" || !isCollapsed;
  const collapsedViews = shouldCollapse
    ? isCollapsed
      ? state.collapsedViews
      : [...state.collapsedViews, transition.view]
    : state.collapsedViews.filter((view) => view !== transition.view);
  const collapsedState: WorkbenchLayoutState = {
    ...state,
    collapsedViews,
  };
  if (regionId !== "bottomPanel") return success(collapsedState);

  const region = collapsedState.regions.bottomPanel;
  if (!shouldCollapse) {
    return success(updateRegion(collapsedState, "bottomPanel", (current) => ({
      ...current,
      activeViewId: transition.view,
      visible: true,
    })));
  }
  if (region.activeViewId !== transition.view) return success(collapsedState);

  const currentIndex = region.views.indexOf(transition.view);
  const available = region.views.filter(
    (view) => !collapsedViews.includes(view),
  );
  const nextActive = available.length === 0
    ? null
    : available[Math.min(currentIndex, available.length - 1)];
  const collapsedPanel = updateRegion(collapsedState, "bottomPanel", (current) => ({
    ...current,
    activeViewId: nextActive,
    visible: nextActive === null ? false : current.visible,
  }));
  // Hiding the last Tool closes the Panel, and a closed Panel is never
  // maximized: the Editor would otherwise stay replaced by nothing.
  return success(nextActive === null
    ? { ...collapsedPanel, panelMaximized: false }
    : collapsedPanel);
}

/** The smallest viewport that preserves the Editor after suppressing Tools. */
export function minimumWorkbenchViewport(activityBarVisible = true): WorkbenchViewport {
  return {
    width: horizontalChrome(false, activityBarVisible) + MINIMUM_EDITOR_WIDTH,
    height: VERTICAL_CHROME + MINIMUM_EDITOR_HEIGHT,
  };
}

export function projectWorkbenchLayout(
  requested: WorkbenchLayoutState,
  viewport: WorkbenchViewport,
  availableViewIds: readonly WorkbenchViewId[] = WORKBENCH_VIEW_IDS,
  windowViewIds: readonly WorkbenchViewId[] = WORKBENCH_VIEW_IDS,
): WorkbenchProjectionOutcome {
  const stateError = validateWorkbenchLayoutState(requested);
  if (stateError !== null) return { ok: false, error: stateError };

  // Two different absences. A View this window does not have — the Explorer in
  // an Editor Window — makes its Region unavailable: nothing can open it and it
  // is never drawn. A View the active Tab has nothing for is only contextually
  // absent; its Region stays as it was, including as an empty drop target.
  const windowViews = new Set(windowViewIds);
  const contextualViews = new Set(
    availableViewIds.filter((view) => windowViews.has(view)),
  );
  const regionAvailable = (regionId: WorkbenchRegionId): boolean => {
    const views = requested.regions[regionId].views;
    return views.length === 0 || views.some((view) => windowViews.has(view));
  };
  // Settled before any size is spent, so the Editor's projected width agrees
  // with the columns the Shell actually lays out.
  const state = WORKBENCH_REGION_IDS.reduce(
    (current, regionId) => regionAvailable(regionId) || !current.regions[regionId].visible
      ? current
      : updateRegion(current, regionId, (region) => ({ ...region, visible: false })),
    requested,
  );

  if (
    !Number.isFinite(viewport.width)
    || !Number.isFinite(viewport.height)
    || viewport.width <= 0
    || viewport.height <= 0
  ) {
    return {
      ok: false,
      error: {
        code: "invalid-viewport",
        message: "Viewport width and height must be positive finite numbers.",
        viewport,
      },
    };
  }

  // The smallest Window keeps only the Editor, so the rail stands alone.
  const minimumViewport = minimumWorkbenchViewport(viewport.activityBarVisible);
  if (
    viewport.width < minimumViewport.width
    || viewport.height < minimumViewport.height
  ) {
    return {
      ok: false,
      error: {
        code: "viewport-too-small",
        message: `Viewport cannot preserve the ${MINIMUM_EDITOR_WIDTH}x${MINIMUM_EDITOR_HEIGHT}px Editor minimum.`,
        viewport,
        minimumViewport,
      },
    };
  }

  const panelIsColumn = state.panelPosition !== "bottom";
  const bottomPanelOccludesWorkbench = state.panelMaximized && !panelIsColumn;
  const projectionState = state.panelMaximized && panelIsColumn
    ? updateRegion(state, "bottomPanel", (region) => ({
        ...region,
        visible: false,
      }))
    : state;
  const sideProjection = bottomPanelOccludesWorkbench
    ? {
        sizes: {
          primarySidebar: 0,
          secondarySidebar: 0,
          bottomPanel: 0,
        },
        suppressed: [] as const,
      }
    : projectSideRegions(projectionState, viewport.width, viewport.activityBarVisible);
  const panelProjection = state.panelMaximized
    ? {
        size: panelIsColumn
          ? maximizedSidePanelSize(state, viewport.width, sideProjection, viewport.activityBarVisible)
          : viewport.height - VERTICAL_CHROME,
        suppressed: [] as const,
      }
    : panelIsColumn
      ? { size: sideProjection.sizes.bottomPanel, suppressed: [] as const }
      : projectBottomPanel(state, viewport.height);
  const effectiveSizes: Record<WorkbenchRegionId, number> = {
    primarySidebar: sideProjection.sizes.primarySidebar,
    secondarySidebar: sideProjection.sizes.secondarySidebar,
    bottomPanel: panelProjection.size,
  };
  const suppressed = [
    ...sideProjection.suppressed,
    ...panelProjection.suppressed,
  ];
  const columnRegions = panelIsColumn
    ? SIDE_REGION_SUPPRESSION_ORDER
    : SIDEBAR_IDS;
  const visibleColumnCount = columnRegions.filter(
    (region) => state.regions[region].visible
      && !suppressed.includes(region),
  ).length;
  const primaryColumnVisible = state.regions.primarySidebar.visible
    && !suppressed.includes("primarySidebar");
  const editorWidth = state.panelMaximized
    ? 0
    : viewport.width
    - horizontalChrome(primaryColumnVisible, viewport.activityBarVisible)
    - visibleColumnCount * REGION_GAP
    - effectiveSizes.primarySidebar
    - effectiveSizes.secondarySidebar
    - (panelIsColumn ? effectiveSizes.bottomPanel : 0);
  const panelVisible = state.regions.bottomPanel.visible
    && !suppressed.includes("bottomPanel");
  const editorHeight = state.panelMaximized && !panelIsColumn
    ? 0
    : viewport.height
    - VERTICAL_CHROME
    - (panelVisible && !panelIsColumn ? REGION_GAP : 0)
    - (panelIsColumn ? 0 : effectiveSizes.bottomPanel);

  const projectRegion = (
    regionId: WorkbenchRegionId,
  ): ProjectedWorkbenchRegion => {
    const region = state.regions[regionId];
    const isSuppressed = suppressed.includes(regionId);
    const isOccluded = bottomPanelOccludesWorkbench
      && regionId !== "bottomPanel"
      && region.visible;
    const views = region.views
      .filter((view) => contextualViews.has(view))
      .map((view) => ({
        id: view,
        collapsed: state.collapsedViews.includes(view),
      }));
    const activeCandidates = regionId === "bottomPanel"
      ? views.filter(({ collapsed }) => !collapsed)
      : views;
    const activeViewId = region.activeViewId === null
      ? null
      : activeCandidates.some(({ id }) => id === region.activeViewId)
        ? region.activeViewId
        : activeCandidates[0]?.id ?? null;
    return {
      available: regionAvailable(regionId),
      requestedVisible: region.visible,
      visible: region.visible && !isSuppressed && !isOccluded,
      suppressed: isSuppressed,
      occluded: isOccluded,
      requestedSize: region.requestedSize,
      effectiveSize: effectiveSizes[regionId],
      activeViewId,
      views,
      emptyReason: !region.views.some((view) => windowViews.has(view))
        ? "unassigned"
        : views.length === 0 ? "inapplicable"
          : activeCandidates.length === 0 ? "collapsed" : null,
    };
  };

  return {
    ok: true,
    projection: {
      viewport,
      panelPosition: state.panelPosition,
      panelAlignment: state.panelAlignment,
      panelCanMaximize: true,
      panelMaximized: state.panelMaximized,
      editor: {
        width: editorWidth,
        height: editorHeight,
        minimumWidth: MINIMUM_EDITOR_WIDTH,
        minimumHeight: MINIMUM_EDITOR_HEIGHT,
      },
      regions: {
        primarySidebar: projectRegion("primarySidebar"),
        secondarySidebar: projectRegion("secondarySidebar"),
        bottomPanel: projectRegion("bottomPanel"),
      },
      responsiveSuppression: suppressed,
    },
  };
}

const SIDEBAR_IDS = [
  "primarySidebar",
  "secondarySidebar",
] as const satisfies readonly WorkbenchRegionId[];
const WORKBENCH_REGION_IDS = [
  "primarySidebar",
  "secondarySidebar",
  "bottomPanel",
] as const satisfies readonly WorkbenchRegionId[];
/** Every Tool View the Workbench owns, in their reset order. */
export const WORKBENCH_VIEW_IDS = [
  "workspaceExplorer",
  "activeTabOutline",
  "properties",
  "preview",
  "physicalEntries",
  "runResult",
] as const satisfies readonly WorkbenchViewId[];
/**
 * Deterministic order in which column Regions yield space. The Explorer is the
 * last to go; a side-docked Panel yields before it but after the Secondary
 * Sidebar, so the bottom-docked default keeps its historical two-step order.
 */
const SIDE_REGION_SUPPRESSION_ORDER = [
  "secondarySidebar",
  "bottomPanel",
  "primarySidebar",
] as const satisfies readonly WorkbenchRegionId[];
const MINIMUM_EDITOR_WIDTH = 520;
const MINIMUM_EDITOR_HEIGHT = 360;
// Keep the 32px Pane tab strip plus its boundary reachable while the user
// deliberately drags a bottom-docked Panel upward. Maximize is the distinct
// mode that replaces this final Editor restore strip as well.
export const WORKBENCH_EDITOR_RESTORE_HEIGHT = 35;
// The Shell's own horizontal padding: `.workspace-shell { padding: 0 4px 4px }`,
// upstream's 4px gutter on each window side. An Editor Window zeroes
// `--activitybar-width/lane/gap` (`.workspace-shell.is-editor-window`), so
// these two insets are all the horizontal chrome it spends.
const SHELL_HORIZONTAL_INSET = 4 + 4;
// Plus the 44px Activity rail card: a 36px action column (`--activitybar-width`)
// in an 8px lane (`--activitybar-lane`). The rail meets the Primary Side Bar
// flush; when no Primary card stands beside it the Shell spends the 4px
// inter-card margin after the rail as well (`--activitybar-gap` in the sheet).
const HORIZONTAL_CHROME = SHELL_HORIZONTAL_INSET + 36 + 8;
const RAIL_STANDALONE_GAP = 4;
function horizontalChrome(primaryVisible: boolean, activityBarVisible = true): number {
  if (!activityBarVisible) return SHELL_HORIZONTAL_INSET;
  return HORIZONTAL_CHROME + (primaryVisible ? 0 : RAIL_STANDALONE_GAP);
}
// 35px title + 28px status (a 22px row over the 6px gutter Code-OSS's floating
// panels reserve beneath it) + the 4px gutter between the cards and it.
const VERTICAL_CHROME = 35 + 28 + 4;
// The sash track the Dock host emits between two cards: upstream's
// `FLOATING_PANEL_MARGIN` and `--vscode-sash-size`, both 4px. Projection has to
// spend exactly what the Shell grid spends, or the Editor's projected size
// would disagree with the one the browser lays out.
const REGION_GAP = 4;

/**
 * Width projection for every Region that occupies a column. A side-docked
 * Panel competes for the same budget as the Sidebars and yields before the
 * Explorer but after the Secondary Sidebar.
 */
function projectSideRegions(
  state: WorkbenchLayoutState,
  viewportWidth: number,
  activityBarVisible = true,
): {
  readonly sizes: Record<WorkbenchRegionId, number>;
  readonly suppressed: readonly WorkbenchRegionId[];
} {
  const columnRegions: readonly WorkbenchRegionId[] = state.panelPosition === "bottom"
    ? SIDEBAR_IDS
    : SIDE_REGION_SUPPRESSION_ORDER;
  let active = columnRegions.filter((region) => state.regions[region].visible);
  const suppressed: WorkbenchRegionId[] = [];
  const none: Record<WorkbenchRegionId, number> = {
    primarySidebar: 0,
    secondarySidebar: 0,
    bottomPanel: 0,
  };
  const order = SIDE_REGION_SUPPRESSION_ORDER.filter(
    (region) => columnRegions.includes(region),
  );

  while (true) {
    const budget = viewportWidth
      - horizontalChrome(active.includes("primarySidebar"), activityBarVisible)
      - active.length * REGION_GAP
      - MINIMUM_EDITOR_WIDTH;
    const minimumTotal = active.reduce(
      (total, region) => total + workbenchRegionSizeBounds(state, region).minimum,
      0,
    );
    if (minimumTotal <= budget) {
      const sizes: Record<WorkbenchRegionId, number> = { ...none };
      for (const region of active) {
        sizes[region] = state.regions[region].requestedSize;
      }
      let overflow = active.reduce(
        (total, region) => total + sizes[region],
        0,
      ) - budget;
      for (const region of order) {
        if (overflow <= 0 || !active.includes(region)) continue;
        const shrink = Math.min(
          overflow,
          sizes[region] - workbenchRegionSizeBounds(state, region).minimum,
        );
        sizes[region] -= shrink;
        overflow -= shrink;
      }
      return { sizes, suppressed };
    }

    const nextSuppressed = order.find((region) => active.includes(region));
    if (nextSuppressed === undefined) return { sizes: none, suppressed };
    active = active.filter((region) => region !== nextSuppressed);
    suppressed.push(nextSuppressed);
  }
}

function projectBottomPanel(
  state: WorkbenchLayoutState,
  viewportHeight: number,
): { readonly size: number; readonly suppressed: readonly WorkbenchRegionId[] } {
  const panel = state.regions.bottomPanel;
  if (!panel.visible) {
    return { size: 0, suppressed: [] };
  }
  const resizeAvailable = viewportHeight
    - VERTICAL_CHROME
    - REGION_GAP
    - WORKBENCH_EDITOR_RESTORE_HEIGHT;
  if (resizeAvailable < WORKBENCH_REGION_SIZE_BOUNDS.bottomPanel.minimum) {
    return { size: 0, suppressed: ["bottomPanel"] };
  }
  return {
    size: Math.min(panel.requestedSize, resizeAvailable),
    suppressed: [],
  };
}

function maximizedSidePanelSize(
  state: WorkbenchLayoutState,
  viewportWidth: number,
  sideProjection: ReturnType<typeof projectSideRegions>,
  activityBarVisible = true,
): number {
  const visibleSidebars = SIDEBAR_IDS.filter(
    (region) => state.regions[region].visible
      && !sideProjection.suppressed.includes(region),
  );
  const sidebarWidth = visibleSidebars.reduce(
    (total, region) => total + sideProjection.sizes[region],
    0,
  );
  return viewportWidth
    - horizontalChrome(visibleSidebars.includes("primarySidebar"), activityBarVisible)
    - (visibleSidebars.length + 1) * REGION_GAP
    - sidebarWidth;
}

export interface WorkbenchSizeBounds {
  readonly minimum: number;
  readonly maximum: number;
}

export const WORKBENCH_REGION_SIZE_BOUNDS = {
  primarySidebar: { minimum: 180, maximum: 420 },
  secondarySidebar: { minimum: 200, maximum: 420 },
  // Bottom-docked height has no state-level ceiling. Projection still clamps
  // the effective height to the current viewport's Shell/Editor budget; an
  // explicit maximize transition is the only mode that replaces the Editor.
  bottomPanel: { minimum: 120, maximum: Number.POSITIVE_INFINITY },
} as const satisfies Readonly<Record<WorkbenchRegionId, WorkbenchSizeBounds>>;

/** A side-docked Panel is measured as a width, so it takes Sidebar bounds. */
export const WORKBENCH_PANEL_SIDE_SIZE_BOUNDS: WorkbenchSizeBounds = {
  minimum: 200,
  maximum: 420,
};

/** Size bounds for a Region given where the Panel is currently docked. */
export function workbenchRegionSizeBounds(
  state: WorkbenchLayoutState,
  region: WorkbenchRegionId,
): WorkbenchSizeBounds {
  return region === "bottomPanel"
    ? panelSizeBounds(state.panelPosition)
    : WORKBENCH_REGION_SIZE_BOUNDS[region];
}

function panelSizeBounds(position: WorkbenchPanelPosition): WorkbenchSizeBounds {
  return position === "bottom"
    ? WORKBENCH_REGION_SIZE_BOUNDS.bottomPanel
    : WORKBENCH_PANEL_SIDE_SIZE_BOUNDS;
}

function panelOrientation(
  position: WorkbenchPanelPosition,
): "horizontal" | "vertical" {
  return position === "bottom" ? "horizontal" : "vertical";
}

function isWorkbenchPanelPosition(
  value: unknown,
): value is WorkbenchPanelPosition {
  return value === "bottom" || value === "left" || value === "right";
}

function isWorkbenchPanelAlignment(
  value: unknown,
): value is WorkbenchPanelAlignment {
  return value === "left"
    || value === "center"
    || value === "right"
    || value === "justify";
}

function movePanel(
  state: WorkbenchLayoutState,
  position: WorkbenchPanelPosition,
): WorkbenchLayoutState {
  if (position === state.panelPosition) return state;
  // Only a change of orientation reinterprets the stored size. Sliding the
  // Panel from left to right keeps the same width.
  if (panelOrientation(position) === panelOrientation(state.panelPosition)) {
    return { ...state, panelPosition: position };
  }
  const nextBounds = panelSizeBounds(position);
  const previousBounds = panelSizeBounds(state.panelPosition);
  return {
    ...updateRegion(state, "bottomPanel", (region) => ({
      ...region,
      requestedSize: clampSize(state.panelCrossSize, nextBounds),
    })),
    panelPosition: position,
    // Changing dock orientation restores normal mode before interpreting the
    // remembered cross-axis size in the new axis.
    panelMaximized: false,
    panelCrossSize: clampSize(
      state.regions.bottomPanel.requestedSize,
      previousBounds,
    ),
  };
}

function clampSize(value: number, bounds: WorkbenchSizeBounds): number {
  if (!Number.isFinite(value)) return bounds.minimum;
  return Math.min(bounds.maximum, Math.max(bounds.minimum, Math.round(value)));
}

function validateWorkbenchLayoutState(
  state: WorkbenchLayoutState,
): InvalidWorkbenchLayoutStateError | null {
  if (
    typeof state.regions !== "object"
    || state.regions === null
    || !hasExactlyFixedRegions(state.regions)
  ) {
    return invalidState("Layout state must contain exactly the three fixed Regions.");
  }

  if (!isWorkbenchPanelPosition(state.panelPosition)) {
    return invalidState("Panel position must be bottom, left, or right.");
  }
  if (!isWorkbenchPanelAlignment(state.panelAlignment)) {
    return invalidState("Panel alignment must be left, center, right, or justify.");
  }
  if (typeof state.panelMaximized !== "boolean") {
    return invalidState("Panel maximized state must be boolean.");
  }
  const crossBounds = panelSizeBounds(
    state.panelPosition === "bottom" ? "right" : "bottom",
  );
  if (
    !Number.isFinite(state.panelCrossSize)
    || state.panelCrossSize < crossBounds.minimum
    || state.panelCrossSize > crossBounds.maximum
  ) {
    return invalidState(
      `Remembered Panel cross-axis size must be finite and within ${crossBounds.minimum}..${crossBounds.maximum}px.`,
    );
  }

  const assignments: Record<WorkbenchViewId, number> = {
    workspaceExplorer: 0,
    activeTabOutline: 0,
    properties: 0,
    preview: 0,
    physicalEntries: 0,
    runResult: 0,
  };
  for (const regionId of WORKBENCH_REGION_IDS) {
    const candidate: unknown = state.regions[regionId];
    if (typeof candidate !== "object" || candidate === null) {
      return invalidState(`${regionId} must contain Region state.`);
    }
    const region = candidate as WorkbenchRegionState;
    if (!Array.isArray(region.views)) {
      return invalidState(`${regionId} Views must be an array.`);
    }
    if (typeof region.visible !== "boolean") {
      return invalidState(`${regionId} visibility must be boolean.`);
    }
    const bounds = workbenchRegionSizeBounds(state, regionId);
    if (
      !Number.isFinite(region.requestedSize)
      || region.requestedSize < bounds.minimum
      || region.requestedSize > bounds.maximum
    ) {
      return invalidState(
        `${regionId} requested size must be finite and within ${bounds.minimum}..${bounds.maximum}px.`,
      );
    }

    for (const view of region.views as readonly unknown[]) {
      if (!isWorkbenchViewId(view)) {
        return invalidState(`${regionId} contains an unknown View.`);
      }
      assignments[view] += 1;
    }

    const activeViewId: unknown = region.activeViewId;
    if (
      activeViewId !== null
      && (
        !isWorkbenchViewId(activeViewId)
        || !region.views.includes(activeViewId)
      )
    ) {
      return invalidState(
        `${regionId} active View must belong to that Region or be null.`,
      );
    }
  }

  for (const view of WORKBENCH_VIEW_IDS) {
    if (assignments[view] !== 1) {
      return invalidState(`View ${view} must be assigned exactly once.`);
    }
  }

  if (!Array.isArray(state.collapsedViews)) {
    return invalidState("Collapsed Views must be an array.");
  }
  const collapsed = new Set<WorkbenchViewId>();
  for (const view of state.collapsedViews as readonly unknown[]) {
    if (!isWorkbenchViewId(view)) {
      return invalidState("Collapsed Views contains an unknown View.");
    }
    if (collapsed.has(view)) {
      return invalidState(`Collapsed View ${view} must be unique.`);
    }
    collapsed.add(view);
  }

  return null;
}

function hasExactlyFixedRegions(
  regions: Readonly<Record<WorkbenchRegionId, WorkbenchRegionState>>,
): boolean {
  const keys = Object.keys(regions);
  return keys.length === WORKBENCH_REGION_IDS.length
    && WORKBENCH_REGION_IDS.every((region) => keys.includes(region));
}

function isWorkbenchViewId(value: unknown): value is WorkbenchViewId {
  return typeof value === "string"
    && WORKBENCH_VIEW_IDS.includes(value as WorkbenchViewId);
}

function invalidState(message: string): InvalidWorkbenchLayoutStateError {
  return { code: "invalid-state", message };
}

function validateIndex(
  received: number,
  maximum: number,
): Extract<WorkbenchLayoutError, { code: "invalid-index" }> | null {
  if (Number.isInteger(received) && received >= 0 && received <= maximum) {
    return null;
  }
  return {
    code: "invalid-index",
    message: `Index ${received} is outside the allowed range 0..${maximum}.`,
    minimum: 0,
    maximum,
    received,
  };
}

function insertAt(
  views: readonly WorkbenchViewId[],
  view: WorkbenchViewId,
  index: number,
): readonly WorkbenchViewId[] {
  return [...views.slice(0, index), view, ...views.slice(index)];
}

function success(state: WorkbenchLayoutState): WorkbenchLayoutOutcome {
  return { ok: true, state };
}

function findViewRegion(
  state: WorkbenchLayoutState,
  view: WorkbenchViewId,
): WorkbenchRegionId | null {
  return WORKBENCH_REGION_IDS.find(
    (region) => state.regions[region].views.includes(view),
  )
    ?? null;
}

function updateRegion(
  state: WorkbenchLayoutState,
  regionId: WorkbenchRegionId,
  update: (region: WorkbenchRegionState) => WorkbenchRegionState,
): WorkbenchLayoutState {
  return {
    ...state,
    regions: {
      ...state.regions,
      [regionId]: update(state.regions[regionId]),
    },
  };
}
