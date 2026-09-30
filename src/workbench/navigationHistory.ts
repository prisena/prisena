import type { NavigationHistory, NavigationLocation } from "../types";
import { inspectionRouteKey } from "./inspectionRoute";

/** The anchor counts toward the bound. There is no persistence or unbounded log. */
export const MAX_NAVIGATION_LOCATIONS = 50;
export const EMPTY_NAVIGATION_HISTORY: NavigationHistory = Object.freeze({ entries: Object.freeze([]), cursor: -1 });

/** A path is never identity: equal paths may belong to unrelated Sessions and Runs. */
export function navigationLocationKey(location: NavigationLocation): string {
  switch (location.kind) {
    case "opening": return JSON.stringify([location.kind, location.tabId]);
    case "generation": return JSON.stringify([location.kind, location.tabId, location.jobId]);
    case "run": return JSON.stringify([location.kind, location.tabId, location.sessionId, location.runId, inspectionRouteKey(location.route)]);
    case "file": return JSON.stringify([location.kind, location.tabId, location.sessionId,
      location.route.root === "file" ? location.route.file.kind : null, inspectionRouteKey(location.route)]);
  }
}

export function sameNavigationLocation(left: NavigationLocation | null | undefined, right: NavigationLocation | null | undefined): boolean {
  return left === right || (left != null && right != null && navigationLocationKey(left) === navigationLocationKey(right));
}

type LocationMap = (location: NavigationLocation) => NavigationLocation | null;
const unchanged: LocationMap = (location) => location;

/** A deliberate visit is the only transition which discards the forward branch. */
export function visitNavigationHistory(
  history: NavigationHistory,
  location: NavigationLocation,
  map: LocationMap = unchanged,
): NavigationHistory {
  if (sameNavigationLocation(history.entries[history.cursor], location)) {
    return reconcileNavigationHistory(history, location, map);
  }
  const visited = history.entries.slice(0, history.cursor + 1).map(map);
  return compactHistory(history, [...visited, location], visited.length);
}

/**
 * A close, move or publication replaces the current anchor without making a
 * visit. Map and prune around that anchor before compacting, so a deleted
 * current entry never shifts the cursor onto an unrelated forward entry.
 */
export function reconcileNavigationHistory(
  history: NavigationHistory,
  current: NavigationLocation | null,
  map: LocationMap = unchanged,
): NavigationHistory {
  if (current === null) {
    // An empty focused window is not an empty Workspace: its Editor Windows
    // may still own Tabs. Keep the last valid anchor, pruning only dead refs.
    const mapped = history.entries.map(map);
    let anchor = history.cursor;
    if (!mapped[anchor]) {
      anchor = Math.min(history.cursor - 1, mapped.length - 1);
      while (anchor >= 0 && mapped[anchor] === null) anchor -= 1;
      if (anchor < 0) anchor = mapped.findIndex(location => location !== null);
    }
    return anchor < 0 ? (history.entries.length === 0 ? history : EMPTY_NAVIGATION_HISTORY)
      : compactHistory(history, mapped, anchor);
  }
  const before = history.entries.slice(0, Math.max(0, history.cursor)).map(map);
  const after = history.entries.slice(history.cursor + 1).map(map);
  return compactHistory(history, [...before, current, ...after], before.length);
}

/** Commit only a previously selected index; duplicate visits are distinct positions. */
export function replayNavigationHistory(history: NavigationHistory, index: number, target: NavigationLocation): NavigationHistory {
  if (!Number.isInteger(index) || !sameNavigationLocation(history.entries[index], target)) return history;
  return history.cursor === index ? history : { ...history, cursor: index };
}

function compactHistory(
  previous: NavigationHistory,
  candidates: readonly (NavigationLocation | null)[],
  anchor: number,
): NavigationHistory {
  const entries: NavigationLocation[] = [];
  let cursor = -1;
  for (const [index, candidate] of candidates.entries()) {
    if (candidate === null) continue;
    if (!sameNavigationLocation(entries.at(-1), candidate)) entries.push(candidate);
    if (index === anchor) cursor = entries.length - 1;
  }
  // Usually at most 50 already; a new visit drops the oldest. Preserve an
  // early anchor if reconciliation inserted the first valid position.
  const excess = Math.max(0, entries.length - MAX_NAVIGATION_LOCATIONS);
  const trimStart = Math.min(excess, Math.max(0, cursor));
  if (trimStart > 0) { entries.splice(0, trimStart); cursor -= trimStart; }
  if (entries.length > MAX_NAVIGATION_LOCATIONS) entries.length = MAX_NAVIGATION_LOCATIONS;
  if (cursor === previous.cursor && entries.length === previous.entries.length
    && entries.every((entry, index) => sameNavigationLocation(entry, previous.entries[index]))) return previous;
  return { entries, cursor };
}
