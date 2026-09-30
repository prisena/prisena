import type { NavigationLocation, WorkspaceTabBinding } from "../types";
import { MAX_NAVIGATION_LOCATIONS, navigationLocationKey } from "./navigationHistory";

export interface NavigationScrollMemory {
  read(key: string): number;
  write(key: string, top: number): void;
  intentVersion(): number;
}

/**
 * One Workspace owns these offsets, shared by its presentation windows. Only
 * keys still referenced by its bounded history can retain a value; a stale
 * scroll/unmount callback cannot resurrect a discarded location.
 */
export function createNavigationScrollMemory(
  getLocations: () => readonly NavigationLocation[],
  getIntentVersion: () => number,
): NavigationScrollMemory {
  const positions = new Map<string, number>();
  const reconcile = () => {
    const retained = new Set<string>();
    const locations = getLocations();
    for (let index = locations.length - 1; index >= 0 && retained.size < MAX_NAVIGATION_LOCATIONS; index--) {
      retained.add(navigationLocationKey(locations[index]));
    }
    for (const key of positions.keys()) if (!retained.has(key)) positions.delete(key);
    return retained;
  };
  return {
    read(key) {
      reconcile();
      return positions.get(key) ?? 0;
    },
    write(key, top) {
      const retained = reconcile();
      if (retained.has(key) && Number.isFinite(top) && top >= 0) positions.set(key, top);
    },
    intentVersion() {
      reconcile();
      return getIntentVersion();
    },
  };
}

/** The same exact location identity used by history, without Pane/window identity. */
export function navigationScrollKey(tab: WorkspaceTabBinding): string {
  switch (tab.kind) {
    case "opening": return navigationLocationKey({ kind: tab.kind, tabId: tab.tabId });
    case "generation": return navigationLocationKey({ kind: tab.kind, tabId: tab.tabId, jobId: tab.jobId });
    case "run": return navigationLocationKey({ kind: tab.kind, tabId: tab.tabId,
      sessionId: tab.sessionId, runId: tab.runId, route: tab.route });
    case "file": return navigationLocationKey({ kind: tab.kind, tabId: tab.tabId,
      sessionId: tab.sessionId, route: tab.route });
  }
}

/** Clamp the DOM's current attempt without replacing the saved destination. */
export function navigationScrollRestoration(
  saved: number, scrollHeight: number, clientHeight: number,
): { top: number; reached: boolean } {
  const target = Number.isFinite(saved) && saved >= 0 ? saved : 0;
  const height = Number.isFinite(scrollHeight) && scrollHeight >= 0 ? scrollHeight : 0;
  const viewport = Number.isFinite(clientHeight) && clientHeight >= 0 ? clientHeight : 0;
  const top = Math.min(target, Math.max(0, height - viewport));
  return { top, reached: top === target };
}
