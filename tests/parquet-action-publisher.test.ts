import { expect, test } from "bun:test";
import { mockOverview, mockRowGroups } from "../src/mockData";
import type { WorkerPresentationBinding } from "../src/types";
import { createParquetActionPublisher } from "../src/workbench/parquetActionPublisher";
import { readSessionStructure } from "../src/workbench/pluginSessionSlot";
import { structureWindowRows } from "../src/workbench/inspectionPaging";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce,
  type InspectorWorkspaceAction } from "../src/workbench/workspaceReducer";

const producer: WorkerPresentationBinding = {
  workerGroupId: "prisena.plugin.parquet.v1",
  entryReference: "entry-a",
  epochReference: "entry-a:1",
};

test("Parquet publisher admits one producer Session and refuses a peer or stale epoch", () => {
  let state = createInspectorWorkspaceState();
  for (const sessionId of ["session-a", "session-b"]) {
    state = reduce(state, { type: "session/opened", placement: "current", session: {
      overview: { ...mockOverview, sessionId, worker: producer },
      openedAt: "2026-09-24T00:00:00Z",
    } });
  }
  let forwarded = 0;
  const publish = createParquetActionPublisher({
    sessionId: "session-a", producer, readWorkspace: () => state,
    dispatch: (action: InspectorWorkspaceAction) => {
      forwarded += 1;
      const next = reduce(state, action);
      if (next === state) return false;
      state = next;
      return true;
    },
  });
  const start = { type: "metadata/row-groups-started" as const,
    requestId: "rows-1", subjectKey: "session", offset: 0,
    limit: structureWindowRows() };
  expect(publish({ ...start, sessionId: "session-b" })).toBe(false);
  expect(forwarded).toBe(0);
  expect(state.sessions["session-b"]?.pendingMetadata).toBeNull();
  expect(publish({ type: "session/set-query-draft", sessionId: "session-a", sql: "SELECT 1" }))
    .toBe(false);
  expect(forwarded).toBe(0);
  expect(publish({ ...start, sessionId: "session-a" })).toBe(true);
  expect(state.sessions["session-a"]?.pendingMetadata).toBeNull();
  expect(readSessionStructure(state.sessions["session-a"]!).pendingMetadata?.kind).toBe("rowGroups");

  const old = state.sessions["session-a"]!;
  state = { ...state, sessions: { ...state.sessions, "session-a": {
    ...old, worker: { ...producer, epochReference: "entry-a:2" },
  } } };
  expect(publish({ type: "metadata/row-groups-loaded", sessionId: "session-a",
    requestId: "rows-1", subjectKey: "session",
    page: { offset: 0, limit: structureWindowRows(),
      total: mockRowGroups.length, items: mockRowGroups.slice(0, 1) } })).toBe(false);
  expect(forwarded).toBe(1);
  expect(state.sessions["session-a"]?.metadata.rowGroups).toEqual([]);
});

test("Page Detail publication refuses another Session's File Tab", () => {
  let state = createInspectorWorkspaceState();
  for (const sessionId of ["session-a", "session-b"]) {
    state = reduce(state, { type: "session/opened", placement: "current", session: {
      overview: { ...mockOverview, sessionId, worker: producer },
      openedAt: "2026-09-24T00:00:00Z",
    } });
  }
  let forwarded = 0;
  const publish = createParquetActionPublisher({
    sessionId: "session-a", producer, readWorkspace: () => state,
    dispatch: () => { forwarded += 1; return true; },
  });
  expect(publish({ type: "page-detail/started", sessionId: "session-a",
    tabId: "session-b", requestId: "detail-1", subjectKey: "session",
    rowGroup: 0, column: 0, page: 0 })).toBe(false);
  expect(forwarded).toBe(0);
  expect(publish({ type: "page-detail/started", sessionId: "session-a",
    tabId: "session-a", requestId: "detail-1", subjectKey: "session",
    rowGroup: 0, column: 0, page: 0 })).toBe(true);
  expect(forwarded).toBe(1);
});
