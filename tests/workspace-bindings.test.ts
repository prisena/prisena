import { describe, expect, test } from "bun:test";
import { mockOverview } from "../src/mockData";
import type { InspectorActions } from "../src/types";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
} from "../src/workbench/workspaceReducer";
import { createWorkspacePaneBindingsProjector } from "../src/workbench/workspaceBindings";

const inspectorActions: InspectorActions = {
  async pickFile() {},
  selectSection() {},
  async loadRowGroupPage() {},
  async selectRowGroup() {},
  async loadColumnChunkPage() {},
  selectColumn() {},
  async loadParquetPagePage() {},
  selectParquetPage() {},
  async loadPreview() {},
  dismissPreview() {},
  updateQueryDraft() {},
  async runQuery() {},
};

describe("Workspace Pane binding projector", () => {
  test("preserves unaffected Pane projections across reducer changes", () => {
    let state = createInspectorWorkspaceState();
    state = inspectorWorkspaceReducer(state, {
      type: "session/opened",
      placement: "current",
      session: sessionSeed("session-a", "2026-08-05T09:00:00Z"),
    });
    state = inspectorWorkspaceReducer(state, {
      type: "session/opened",
      placement: "current",
      session: sessionSeed("session-b", "2026-08-05T09:01:00Z"),
    });
    state = inspectorWorkspaceReducer(state, {
      type: "tab/move-to-new-column",
      tabId: "session-b",
    });

    const project = createWorkspacePaneBindingsProjector(
      () => inspectorActions,
    );
    const initial = project(state);
    const initialFirstPane = initial.find((pane) => pane.id === "pane-1");
    const initialSecondPane = initial.find((pane) => pane.id === "pane-2");

    state = inspectorWorkspaceReducer(state, {
      type: "session/set-query-draft",
      sessionId: "session-a",
      sql: "SELECT count(*) FROM data",
    });
    const afterFirstSessionChange = project(state);

    expect(afterFirstSessionChange).not.toBe(initial);
    expect(afterFirstSessionChange.find((pane) => pane.id === "pane-1"))
      .not.toBe(initialFirstPane);
    expect(afterFirstSessionChange.find((pane) => pane.id === "pane-2"))
      .toBe(initialSecondPane);

    state = inspectorWorkspaceReducer(state, {
      type: "layout/set-split-ratio",
      splitId: "split-1",
      ratio: 61,
    });
    const afterLayoutChange = project(state);

    expect(afterLayoutChange).toBe(afterFirstSessionChange);

    state = inspectorWorkspaceReducer(state, {
      type: "workspace/set-error",
      error: "illustrative Workspace error",
    });
    expect(project(state)).toBe(afterLayoutChange);
  });
});

function sessionSeed(sessionId: string, openedAt: string) {
  return {
    overview: { ...mockOverview, sessionId },
    openedAt,
  };
}
