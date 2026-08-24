import { describe, expect, test } from "bun:test";
import {
  mockAvroBlockDetail,
  mockAvroOverview,
} from "../src/api/formatBrowserFixtures";
import { avroRoute } from "../src/workbench/inspectionRoute";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
} from "../src/workbench/workspaceReducer";

describe("Avro Data Block Introspect lifecycle", () => {
  test("rejects late and mismatched Block Detail completions", () => {
    let state = reduce(createInspectorWorkspaceState(), {
      type: "session/opened",
      placement: "current",
      session: {
        overview: { ...mockAvroOverview, sessionId: "session-avro-detail" },
        openedAt: mockAvroOverview.modifiedAt,
        route: { root: "file", file: avroRoute({ page: "block", block: 0 }) },
      },
    }, {
      type: "avro/block-detail-started",
      sessionId: "session-avro-detail",
      tabId: "session-avro-detail",
      requestId: "request-a",
      subjectKey: "session",
      block: 0,
    }, {
      type: "tab/navigate",
      sourceTabId: "session-avro-detail",
      route: { root: "file", file: avroRoute({ page: "header" }) },
    });

    const beforeLate = state.sessions["session-avro-detail"];
    state = reduce(state, {
      type: "avro/block-detail-loaded",
      sessionId: "session-avro-detail",
      tabId: "session-avro-detail",
      requestId: "request-a",
      subjectKey: "session",
      block: 0,
      detail: mockAvroBlockDetail(0),
    }, {
      type: "tab/navigate",
      sourceTabId: "session-avro-detail",
      route: { root: "file", file: avroRoute({ page: "block", block: 0 }) },
    }, {
      type: "avro/block-detail-started",
      sessionId: "session-avro-detail",
      tabId: "session-avro-detail",
      requestId: "request-b",
      subjectKey: "session",
      block: 0,
    });
    const beforeMismatch = state.sessions["session-avro-detail"];
    const wrongDetail = mockAvroBlockDetail(0);
    state = reduce(state, {
      type: "avro/block-detail-loaded",
      sessionId: "session-avro-detail",
      tabId: "session-avro-detail",
      requestId: "request-b",
      subjectKey: "session",
      block: 0,
      detail: {
        ...wrongDetail,
        block: { ...wrongDetail.block, ordinal: 1 },
      },
    });

    expect(beforeLate.metadata.avroBlockDetail).toMatchObject({ requestId: "request-a" });
    expect(state.sessions["session-avro-detail"]).toBe(beforeMismatch);
    expect(state.sessions["session-avro-detail"].metadata).toMatchObject({
      avroBlockDetail: { requestId: "request-b", block: 0, loading: true },
      avroBlockDetails: {},
    });
  });
});

function reduce(
  state: ReturnType<typeof createInspectorWorkspaceState>,
  ...actions: InspectorWorkspaceAction[]
) {
  return actions.reduce(inspectorWorkspaceReducer, state);
}
