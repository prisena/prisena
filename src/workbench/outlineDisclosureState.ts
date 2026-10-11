export interface InspectionOutlineDisclosureState {
  readonly expandedIds: ReadonlySet<string>;
  readonly routeCollapse: {
    readonly routeKey: string;
    readonly ids: ReadonlySet<string>;
  };
  readonly focusedId: string | null;
}

export function createInspectionOutlineDisclosureState(): InspectionOutlineDisclosureState {
  return {
    expandedIds: new Set(),
    routeCollapse: { routeKey: "", ids: new Set() },
    focusedId: null,
  };
}

/**
 * A revealed Route contributes sticky disclosure. Later Routes add their path
 * without collapsing paths the reader has already opened in this Tab.
 */
export function revealInspectionOutlineRoute(
  state: InspectionOutlineDisclosureState,
  routeKey: string,
  ancestorIds: ReadonlySet<string>,
): InspectionOutlineDisclosureState {
  const expandedIds = new Set(state.expandedIds);
  let changed = false;
  for (const id of ancestorIds) {
    if (expandedIds.has(id)) continue;
    expandedIds.add(id);
    changed = true;
  }
  const sameRoute = state.routeCollapse.routeKey === routeKey;
  if (!changed && sameRoute) return state;
  return {
    ...state,
    expandedIds,
    routeCollapse: sameRoute
      ? state.routeCollapse
      : { routeKey, ids: new Set() },
  };
}

/**
 * A Tab made active — another Tab in its Pane, or the reader moving to
 * another Pane — reveals its Route as Code-OSS's Outline reveals the active
 * element whenever the active editor changes: every row on the way to its
 * current page opens again, including one the reader closed there before.
 */
export function reopenInspectionOutlineRoute(
  state: InspectionOutlineDisclosureState,
  routeKey: string,
  ancestorIds: ReadonlySet<string>,
): InspectionOutlineDisclosureState {
  const revealed = revealInspectionOutlineRoute(state, routeKey, ancestorIds);
  if (revealed.routeCollapse.ids.size === 0) return revealed;
  return { ...revealed, routeCollapse: { routeKey, ids: new Set() } };
}

export function toggleInspectionOutlineDisclosure(
  state: InspectionOutlineDisclosureState,
  routeKey: string,
  routeAncestorIds: ReadonlySet<string>,
  id: string,
  opening: boolean,
): InspectionOutlineDisclosureState {
  const expandedIds = new Set(state.expandedIds);
  if (opening) expandedIds.add(id);
  else expandedIds.delete(id);

  const currentCollapsed = state.routeCollapse.routeKey === routeKey
    ? state.routeCollapse.ids
    : new Set<string>();
  const collapsedIds = new Set(currentCollapsed);
  if (!opening && routeAncestorIds.has(id)) collapsedIds.add(id);
  else collapsedIds.delete(id);
  return {
    ...state,
    expandedIds,
    routeCollapse: { routeKey, ids: collapsedIds },
  };
}

export function focusInspectionOutlineItem(
  state: InspectionOutlineDisclosureState,
  focusedId: string | null,
): InspectionOutlineDisclosureState {
  return state.focusedId === focusedId ? state : { ...state, focusedId };
}

export function retainInspectionOutlineTabState(
  current: ReadonlyMap<string, InspectionOutlineDisclosureState>,
  tabId: string,
  state: InspectionOutlineDisclosureState,
): ReadonlyMap<string, InspectionOutlineDisclosureState> {
  if (current.get(tabId) === state) return current;
  const retained = new Map(current);
  retained.delete(tabId);
  retained.set(tabId, state);
  return new Map([...retained.entries()].slice(-32));
}
