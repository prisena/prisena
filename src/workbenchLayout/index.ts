export type WorkbenchViewId =
  | "workspaceExplorer"
  | "activeTabOutline"
  | "evidence"
  | "queryResults";

export type WorkbenchRegionId =
  | "primarySidebar"
  | "secondarySidebar"
  | "bottomPanel";

export interface WorkbenchRegionState {
  readonly views: readonly WorkbenchViewId[];
  readonly activeViewId: WorkbenchViewId | null;
  readonly visible: boolean;
  readonly requestedSize: number;
}

export interface WorkbenchLayoutState {
  readonly regions: Readonly<Record<WorkbenchRegionId, WorkbenchRegionState>>;
  readonly collapsedViews: readonly WorkbenchViewId[];
}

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
  readonly width: number;
  readonly height: number;
}

export interface ProjectedWorkbenchView {
  readonly id: WorkbenchViewId;
  readonly collapsed: boolean;
}

export interface ProjectedWorkbenchRegion {
  readonly requestedVisible: boolean;
  readonly visible: boolean;
  readonly suppressed: boolean;
  readonly requestedSize: number;
  readonly effectiveSize: number;
  readonly activeViewId: WorkbenchViewId | null;
  readonly views: readonly ProjectedWorkbenchView[];
}

export interface WorkbenchLayoutProjection {
  readonly viewport: WorkbenchViewport;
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
      secondarySidebar: {
        views: ["activeTabOutline"],
        activeViewId: "activeTabOutline",
        visible: true,
        requestedSize: 360,
      },
      bottomPanel: {
        views: ["evidence", "queryResults"],
        activeViewId: "evidence",
        visible: true,
        requestedSize: 220,
      },
    },
    collapsedViews: [],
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
    return success(updateRegion(state, transition.region, (region) => ({
      ...region,
      visible: !region.visible,
    })));
  }

  if (transition.type === "region.resize") {
    const bounds = WORKBENCH_REGION_SIZE_BOUNDS[transition.region];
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
  return success(updateRegion(collapsedState, "bottomPanel", (current) => ({
    ...current,
    activeViewId: nextActive,
    visible: nextActive === null ? false : current.visible,
  })));
}

export function projectWorkbenchLayout(
  state: WorkbenchLayoutState,
  viewport: WorkbenchViewport,
): WorkbenchProjectionOutcome {
  const stateError = validateWorkbenchLayoutState(state);
  if (stateError !== null) return { ok: false, error: stateError };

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

  const minimumViewport = {
    width: HORIZONTAL_CHROME + MINIMUM_EDITOR_WIDTH,
    height: VERTICAL_CHROME + MINIMUM_EDITOR_HEIGHT,
  };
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

  const sideProjection = projectSideRegions(state, viewport.width);
  const panelProjection = projectBottomPanel(state, viewport.height);
  const effectiveSizes: Record<WorkbenchRegionId, number> = {
    primarySidebar: sideProjection.sizes.primarySidebar,
    secondarySidebar: sideProjection.sizes.secondarySidebar,
    bottomPanel: panelProjection.size,
  };
  const suppressed = [
    ...sideProjection.suppressed,
    ...panelProjection.suppressed,
  ];
  const visibleSideCount = SIDEBAR_IDS.filter(
    (region) => state.regions[region].visible
      && !suppressed.includes(region),
  ).length;
  const editorWidth = viewport.width
    - HORIZONTAL_CHROME
    - visibleSideCount * REGION_GAP
    - effectiveSizes.primarySidebar
    - effectiveSizes.secondarySidebar;
  const panelVisible = state.regions.bottomPanel.visible
    && !suppressed.includes("bottomPanel");
  const editorHeight = viewport.height
    - VERTICAL_CHROME
    - (panelVisible ? REGION_GAP : 0)
    - effectiveSizes.bottomPanel;

  const projectRegion = (
    regionId: WorkbenchRegionId,
  ): ProjectedWorkbenchRegion => {
    const region = state.regions[regionId];
    const isSuppressed = suppressed.includes(regionId);
    return {
      requestedVisible: region.visible,
      visible: region.visible && !isSuppressed,
      suppressed: isSuppressed,
      requestedSize: region.requestedSize,
      effectiveSize: effectiveSizes[regionId],
      activeViewId: region.activeViewId,
      views: region.views.map((view) => ({
        id: view,
        collapsed: state.collapsedViews.includes(view),
      })),
    };
  };

  return {
    ok: true,
    projection: {
      viewport,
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
const WORKBENCH_VIEW_IDS = [
  "workspaceExplorer",
  "activeTabOutline",
  "evidence",
  "queryResults",
] as const satisfies readonly WorkbenchViewId[];
const SIDEBAR_SUPPRESSION_ORDER = [
  "secondarySidebar",
  "primarySidebar",
] as const satisfies readonly WorkbenchRegionId[];
const MINIMUM_EDITOR_WIDTH = 520;
const MINIMUM_EDITOR_HEIGHT = 360;
const HORIZONTAL_CHROME = 56;
// 38px title + 22px status + 2px Dock host bottom inset.
const VERTICAL_CHROME = 62;
const REGION_GAP = 6;

function projectSideRegions(
  state: WorkbenchLayoutState,
  viewportWidth: number,
): {
  readonly sizes: Record<(typeof SIDEBAR_IDS)[number], number>;
  readonly suppressed: readonly WorkbenchRegionId[];
} {
  let active = SIDEBAR_IDS.filter(
    (region) => state.regions[region].visible,
  );
  const suppressed: WorkbenchRegionId[] = [];

  while (true) {
    const budget = viewportWidth
      - HORIZONTAL_CHROME
      - active.length * REGION_GAP
      - MINIMUM_EDITOR_WIDTH;
    const minimumTotal = active.reduce(
      (total, region) => total + WORKBENCH_REGION_SIZE_BOUNDS[region].minimum,
      0,
    );
    if (minimumTotal <= budget) {
      const sizes: Record<(typeof SIDEBAR_IDS)[number], number> = {
        primarySidebar: active.includes("primarySidebar")
          ? state.regions.primarySidebar.requestedSize
          : 0,
        secondarySidebar: active.includes("secondarySidebar")
          ? state.regions.secondarySidebar.requestedSize
          : 0,
      };
      let overflow = active.reduce(
        (total, region) => total + sizes[region],
        0,
      ) - budget;
      for (const region of SIDEBAR_SUPPRESSION_ORDER) {
        if (overflow <= 0 || !active.includes(region)) continue;
        const shrink = Math.min(
          overflow,
          sizes[region] - WORKBENCH_REGION_SIZE_BOUNDS[region].minimum,
        );
        sizes[region] -= shrink;
        overflow -= shrink;
      }
      return { sizes, suppressed };
    }

    const nextSuppressed = SIDEBAR_SUPPRESSION_ORDER.find(
      (region) => active.includes(region),
    );
    if (nextSuppressed === undefined) {
      return {
        sizes: { primarySidebar: 0, secondarySidebar: 0 },
        suppressed,
      };
    }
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
  const available = viewportHeight
    - VERTICAL_CHROME
    - REGION_GAP
    - MINIMUM_EDITOR_HEIGHT;
  if (available < WORKBENCH_REGION_SIZE_BOUNDS.bottomPanel.minimum) {
    return { size: 0, suppressed: ["bottomPanel"] };
  }
  return { size: Math.min(panel.requestedSize, available), suppressed: [] };
}

export const WORKBENCH_REGION_SIZE_BOUNDS = {
  primarySidebar: { minimum: 180, maximum: 420 },
  secondarySidebar: { minimum: 200, maximum: 420 },
  bottomPanel: { minimum: 120, maximum: 410 },
} as const satisfies Readonly<Record<
  WorkbenchRegionId,
  { readonly minimum: number; readonly maximum: number }
>>;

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

  const assignments: Record<WorkbenchViewId, number> = {
    workspaceExplorer: 0,
    activeTabOutline: 0,
    evidence: 0,
    queryResults: 0,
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
    const bounds = WORKBENCH_REGION_SIZE_BOUNDS[regionId];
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
