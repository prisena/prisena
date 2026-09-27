import { describe, expect, test } from "bun:test";
import { mockOverview } from "../src/mockData";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer } from "../src/workbench/workspaceReducer";
import { inspectionPreviewPreviousOffset } from "../src/workbench/previewScope";
import { pageWindow } from "../src/shared/paging";
import { recordedPreview } from "./tabularFixtures";
type InspectorWorkspaceState = ReturnType<typeof createInspectorWorkspaceState>;

function opened() {
  return inspectorWorkspaceReducer(createInspectorWorkspaceState(), {
    type: "session/opened", placement: "current",
    session: { overview: mockOverview, openedAt: "2026-09-08T00:00:00Z" },
  });
}

function shortWindow(state: InspectorWorkspaceState, offset: number, outcome: "loaded" | "failed" = "loaded") {
  const tabId = Object.keys(state.tabs)[0]!;
  const scope = { kind: "file" as const };
  const request = { sessionId: mockOverview.sessionId, tabId, requestId: `preview-${offset}-${outcome}`,
    scope, scopeKey: "file", offset, limit: 50 };
  state = inspectorWorkspaceReducer(state, { type: "preview/started", ...request });
  if (outcome === "failed") return inspectorWorkspaceReducer(state, { type: "preview/failed", ...request, error: "read failed" });
  const data = recordedPreview(scope, offset, 2);
  if (data.kind !== "rows") throw new Error("rows");
  return inspectorWorkspaceReducer(state, {
    type: "preview/loaded", ...request, data: { ...data, limit: 50, byteLimited: true },
  });
}

function offsets(state: InspectorWorkspaceState) {
  const tab = state.tabs[Object.keys(state.tabs)[0]!];
  if (tab?.kind !== "file") throw new Error("file tab");
  return tab.preview?.navigationOffsets;
}

describe("Preview navigation offsets", () => {
  test("records actual short windows, truncates forward visits on backtracking, and ignores failures", () => {
    let state = shortWindow(opened(), 0);
    state = shortWindow(state, 2);
    state = shortWindow(state, 4);
    expect(offsets(state)).toEqual([0, 2, 4]);
    const tab = state.tabs[Object.keys(state.tabs)[0]!];
    if (tab?.kind !== "file" || !tab.preview) throw new Error("preview");
    expect(pageWindow({ offset: 4, limit: 50, total: 7, itemCount: 2,
      previousOffset: inspectionPreviewPreviousOffset(tab.preview), nextOffset: 6,
    })).toMatchObject({ previousOffset: 2, nextOffset: 6, hasPrevious: true });
    state = shortWindow(state, 2);
    expect(offsets(state)).toEqual([0, 2]);
    state = shortWindow(state, 4, "failed");
    expect(offsets(state)).toEqual([0, 2]);
    state = shortWindow(state, 0);
    expect(offsets(state)).toEqual([0]);
  });

  test("bounds navigation-only retention and starts a new trail on a new scope", () => {
    let state = opened();
    for (let offset = 0; offset < 300; offset += 1) state = shortWindow(state, offset);
    const visited = offsets(state)!;
    expect(visited).toHaveLength(256);
    expect(visited.at(-2)).toBe(298);
    expect(visited.at(-1)).toBe(299);
    const tabId = Object.keys(state.tabs)[0]!;
    state = inspectorWorkspaceReducer(state, {
      type: "tab/navigate", sourceTabId: tabId,
      route: { root: "file", file: { kind: "parquetFile", page: { page: "row-group", rowGroup: 1 } } },
    });
    expect(offsets(state)).toBeUndefined();
  });
});
