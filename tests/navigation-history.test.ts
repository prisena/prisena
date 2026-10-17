import { describe, expect, test } from "bun:test";
import type { NavigationHistory, NavigationLocation } from "../src/types";
import {
  EMPTY_NAVIGATION_HISTORY,
  MAX_NAVIGATION_LOCATIONS,
  navigationLocationKey,
  reconcileNavigationHistory,
  replayNavigationHistory,
  visitNavigationHistory,
} from "../src/workbench/navigationHistory";

const at = (tabId: string): NavigationLocation => ({ kind: "opening", tabId });
function visits(...ids: string[]): NavigationHistory {
  return ids.reduce((history, id) => visitNavigationHistory(history, at(id)), EMPTY_NAVIGATION_HISTORY);
}
const ids = (history: NavigationHistory) => history.entries.map(location => location.tabId);

describe("bounded navigation history", () => {
  test("counts the current anchor in its 50-position bound and only keeps the newest visits", () => {
    const history = visits(...Array.from({ length: 80 }, (_, i) => String(i)));
    expect(history.entries).toHaveLength(MAX_NAVIGATION_LOCATIONS);
    expect(ids(history)).toEqual(Array.from({ length: 50 }, (_, i) => String(i + 30)));
    expect(history.cursor).toBe(49);
  });

  test("compacts adjacent duplicates, preserving distinct returns to the same location", () => {
    expect(ids(visits("A", "A", "B", "B", "A"))).toEqual(["A", "B", "A"]);
    const history = visits("A", "B", "A");
    expect(replayNavigationHistory(history, 0, at("A")).cursor).toBe(0);
    expect(replayNavigationHistory(history, 1, at("wrong"))).toBe(history);
  });

  test("a genuine new visit branches from the cursor", () => {
    const back = replayNavigationHistory(visits("A", "B", "C"), 1, at("B"));
    expect(visitNavigationHistory(back, at("B"))).toBe(back);
    expect(ids(visitNavigationHistory(back, at("D")))).toEqual(["A", "B", "D"]);
  });

  test("automatic fallback replaces the anchor and retains the forward branch", () => {
    const history = visits("A", "B", "C");
    const closedLast = reconcileNavigationHistory(history, at("B"), location => location.tabId === "C" ? null : location);
    expect(ids(closedLast)).toEqual(["A", "B"]);
    expect(closedLast.cursor).toBe(1);
    const back = replayNavigationHistory(history, 1, at("B"));
    const closedBack = reconcileNavigationHistory(back, at("A"), location => location.tabId === "B" ? null : location);
    expect(ids(closedBack)).toEqual(["A", "C"]);
    expect(closedBack.cursor).toBe(0);
  });

  test("a different fallback replaces rather than appends, and mapping compacts around the cursor", () => {
    const back = replayNavigationHistory(visits("A", "B", "C"), 1, at("B"));
    const replaced = reconcileNavigationHistory(back, at("D"));
    expect(ids(replaced)).toEqual(["A", "D", "C"]);
    expect(replaced.cursor).toBe(1);
    const mapped = reconcileNavigationHistory(back, at("A"), location => location.tabId === "B" ? at("A") : location);
    expect(ids(mapped)).toEqual(["A", "C"]);
    expect(mapped.cursor).toBe(0);
  });

  test("the empty Workspace has neither an anchor nor retained positions", () => {
    expect(reconcileNavigationHistory(visits("A"), null, () => null)).toBe(EMPTY_NAVIGATION_HISTORY);
    const lastValid = visits("A", "B");
    expect(reconcileNavigationHistory(lastValid, null)).toBe(lastValid);
    expect(EMPTY_NAVIGATION_HISTORY.cursor).toBe(-1);
  });

  test("keys distinguish exact Sessions, Run snapshots, jobs and canonical routes", () => {
    const file: NavigationLocation = { kind: "file", tabId: "a", sessionId: "s1", route: { root: "query" } };
    const keys = [file, { ...file, sessionId: "s2" }, { ...file, route: { root: "revision" } },
      { kind: "run", tabId: "a", sessionId: "s1", runId: "old", route: { root: "run", view: "results", part: "rows" } },
      { kind: "run", tabId: "a", sessionId: "s1", runId: "old", route: { root: "run", view: "results", part: "batches" } },
      { kind: "run", tabId: "a", sessionId: "s1", runId: "old", route: { root: "run", view: "plan", phase: "physical.executed" } },
      { kind: "run", tabId: "a", sessionId: "s1", runId: "old", route: { root: "run", view: "profile", part: "operators" } },
      { kind: "run", tabId: "a", sessionId: "s1", runId: "new", route: { root: "run", view: "results", part: "rows" } },
      { kind: "generation", tabId: "a", jobId: "one" }, { kind: "generation", tabId: "a", jobId: "two" },
    ] satisfies NavigationLocation[];
    expect(new Set(keys.map(navigationLocationKey)).size).toBe(keys.length);
  });
});
