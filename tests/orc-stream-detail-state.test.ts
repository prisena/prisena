import { describe, expect, test } from "bun:test";
import type { OrcStreamDetail } from "../src/types";
import { orcRoute } from "../src/workbench/inspectionRoute";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
} from "../src/workbench/workspaceReducer";

const detail: OrcStreamDetail = {
  stream: {
    streamReference: "orc-stream-a",
    stripeOrdinal: 0,
    streamOrdinal: 0,
    columnId: 1,
    kind: "ROW_INDEX",
    offset: 3,
    length: 11,
    section: "index",
  },
  storedSampleBase64: "T1JD",
  sampledBytes: 3,
  sampleTruncated: false,
  storageEntries: {
    offset: 0,
    limit: 100,
    total: 1,
    items: [{
      ordinal: 0,
      kind: "compressedChunk",
      streamRelativeOffset: 0,
      fileOffset: 3,
      headerBytes: 3,
      payloadBytes: 8,
      storedBytes: 11,
    }],
  },
  rowIndexEntries: { offset: 0, limit: 100, total: 0, items: [] },
  bloomEntries: { offset: 0, limit: 100, total: 0, items: [] },
  warnings: [],
};

describe("ORC Stream Introspect lifecycle", () => {
  test("rejects late success and failure after the File Tab leaves the exact Stream", () => {
    let state = createInspectorWorkspaceState();
    state = reduce(state, {
      type: "session/opened",
      placement: "current",
      session: {
        overview: {
          targetKind: "orcFile",
          sessionId: "session-orc-detail",
          sourceName: "sample.orc",
          sourcePath: "/tmp/sample.orc",
          sourceRevision: "file:345:1",
          fileSize: 345,
          modifiedAt: "2026-08-24T00:00:00Z",
          sourceAccess: { kind: "local" },
          warnings: [],
          rowCount: 2,
          compression: "ZSTD",
          compressionBlockSize: 262_144,
          typeCount: 3,
          stripeCount: 1,
          streamCount: 6,
          rowIndexStreams: 3,
          bloomStreams: 0,
          statisticRecords: 4,
          rowIndexCoverageRecords: 3,
          bloomCoverageRecords: 0,
          normalizedRecords: 20,
          userMetadataEntries: 0,
          ownedStringBytes: 24,
          formatVersion: [0, 12],
        },
        openedAt: "2026-08-24T00:00:00Z",
        route: { root: "file", file: orcRoute({ page: "stream", stripe: 0, stream: 0 }) },
      },
    });
    state = reduce(state, {
      type: "orc/stream-detail-started",
      sessionId: "session-orc-detail",
      tabId: "session-orc-detail",
      requestId: "request-a",
      subjectKey: "session",
      stripe: 0,
      stream: 0,
      offset: 0,
      limit: 100,
    }, {
      type: "tab/navigate",
      sourceTabId: "session-orc-detail",
      route: {
        root: "file",
        file: orcRoute({ page: "stream", stripe: 0, stream: 1 }),
      },
    });

    const beforeLateSession = state.sessions["session-orc-detail"];
    state = reduce(state, {
      type: "orc/stream-detail-loaded",
      sessionId: "session-orc-detail",
      tabId: "session-orc-detail",
      requestId: "request-a",
      subjectKey: "session",
      key: "0:0",
      detail,
    }, {
      type: "orc/stream-detail-failed",
      sessionId: "session-orc-detail",
      tabId: "session-orc-detail",
      requestId: "request-a",
      subjectKey: "session",
      stripe: 0,
      stream: 0,
      offset: 0,
      limit: 100,
      error: "late failure",
    });
    expect(state.sessions["session-orc-detail"]).toBe(beforeLateSession);
    expect(state.sessions["session-orc-detail"].metadata).toMatchObject({
      formatSubjectKey: "session",
      orcStreamDetail: {
        requestId: "request-a",
        loading: true,
        error: null,
      },
      orcStreamDetails: {},
    });
  });
});

function reduce(
  state: ReturnType<typeof createInspectorWorkspaceState>,
  ...actions: InspectorWorkspaceAction[]
) {
  return actions.reduce(inspectorWorkspaceReducer, state);
}
