import { describe, expect, test } from "bun:test";
import {
  mockIcebergOverview,
  mockIcebergPage,
  mockIcebergRoot,
  mockQueryableIcebergOverview,
} from "../src/api/icebergBrowserFixtures";
import {
  createIcebergRevisionState,
  icebergPageKey,
  retainIcebergOutlinePage,
  sameIcebergPageRequest,
} from "../src/workbench/icebergRevisionState";
import type { IcebergPageRequest } from "../src/types";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
} from "../src/workbench/workspaceReducer";
import { getSessionState } from "../src/workbench/workspaceSelectors";
import { icebergRoute } from "../src/workbench/inspectionRoute";
import { mockQueryResult } from "../src/mockData";

describe("Session-owned Iceberg revision state", () => {
  test("keeps Editor and Outline windows independently keyed by native request", () => {
    const first: IcebergPageRequest = {
      kind: "fileIdentities",
      parentRef: null,
      offset: 0,
      limit: 100,
    };
    const second = { ...first, offset: 100 };
    expect(sameIcebergPageRequest(first, { ...first })).toBe(true);
    expect(sameIcebergPageRequest(first, second)).toBe(false);
    expect(icebergPageKey(first)).not.toBe(icebergPageKey(second));

    const state = createIcebergRevisionState();
    const retained = retainIcebergOutlinePage(
      retainIcebergOutlinePage(state.outlinePages, first, mockIcebergPage(first)),
      second,
      mockIcebergPage(second),
    );
    expect(Object.keys(retained)).toEqual([icebergPageKey(first), icebergPageKey(second)]);
    expect(state.routePage.committed).toBeNull();
  });

  test("bounds the Outline cache without changing page identity", () => {
    let retained = createIcebergRevisionState().outlinePages;
    for (let offset = 0; offset < 4; offset += 1) {
      const request: IcebergPageRequest = {
        kind: "schemaFields",
        parentRef: null,
        offset,
        limit: 1,
      };
      retained = retainIcebergOutlinePage(retained, request, mockIcebergPage(request), 2);
    }
    expect(Object.keys(retained).length).toBe(2);
    expect(Object.keys(retained)[0]).toContain("2");
  });

  test("admits only the latest request for the exact Session Revision", () => {
    const overview = mockIcebergOverview("iceberg-state-session");
    let workspace = createInspectorWorkspaceState();
    workspace = inspectorWorkspaceReducer(workspace, {
      type: "session/opened",
      placement: { kind: "pane", paneId: "pane-1" },
      session: {
        overview,
        openedAt: overview.modifiedAt,
        route: { root: "file", file: icebergRoute({ page: "overview" }) },
      },
    });
    workspace = inspectorWorkspaceReducer(workspace, {
      type: "iceberg/root-started",
      sessionId: overview.sessionId,
      targetRevision: overview.sourceRevision,
      requestId: "root-new",
    });
    workspace = inspectorWorkspaceReducer(workspace, {
      type: "iceberg/root-loaded",
      sessionId: overview.sessionId,
      targetRevision: overview.sourceRevision,
      requestId: "root-old",
      root: mockIcebergRoot(),
    });
    expect(getSessionState(workspace, overview.sessionId)?.icebergRevision.root).toBeNull();
    workspace = inspectorWorkspaceReducer(workspace, {
      type: "iceberg/root-loaded",
      sessionId: overview.sessionId,
      targetRevision: overview.sourceRevision,
      requestId: "root-new",
      root: mockIcebergRoot(),
    });
    expect(getSessionState(workspace, overview.sessionId)?.icebergRevision.root)
      .toEqual(mockIcebergRoot());

    const request: IcebergPageRequest = {
      kind: "fileIdentities",
      parentRef: null,
      offset: 0,
      limit: 100,
    };
    for (const requestId of ["page-old", "page-new"]) {
      workspace = inspectorWorkspaceReducer(workspace, {
        type: "iceberg/page-started",
        sessionId: overview.sessionId,
        targetRevision: overview.sourceRevision,
        owner: "route",
        requestId,
        request,
      });
    }
    workspace = inspectorWorkspaceReducer(workspace, {
      type: "iceberg/page-loaded",
      sessionId: overview.sessionId,
      targetRevision: overview.sourceRevision,
      owner: "route",
      requestId: "page-old",
      request,
      page: mockIcebergPage(request),
    });
    expect(getSessionState(workspace, overview.sessionId)?.icebergRevision.routePage.committed)
      .toBeNull();
    workspace = inspectorWorkspaceReducer(workspace, {
      type: "iceberg/page-loaded",
      sessionId: overview.sessionId,
      targetRevision: overview.sourceRevision,
      owner: "route",
      requestId: "page-new",
      request,
      page: mockIcebergPage(request),
    });
    expect(getSessionState(workspace, overview.sessionId)?.icebergRevision.routePage.committed?.kind)
      .toBe("fileIdentities");
  });

  test("rejects Run admission for disabled Iceberg and admits the exact provider", () => {
    const open = (overview: ReturnType<typeof mockIcebergOverview>) => inspectorWorkspaceReducer(
      createInspectorWorkspaceState(),
      {
        type: "session/opened",
        placement: { kind: "pane", paneId: "pane-1" },
        session: {
          overview,
          openedAt: overview.modifiedAt,
          route: { root: "query" },
        },
      },
    );
    const disabledOverview = mockIcebergOverview("iceberg-disabled-run");
    const disabled = open(disabledOverview);
    expect(inspectorWorkspaceReducer(disabled, {
      type: "run/started",
      sessionId: disabledOverview.sessionId,
      tabId: disabledOverview.sessionId,
    })).toBe(disabled);

    const availableOverview = mockQueryableIcebergOverview("iceberg-available-run");
    const available = open(availableOverview);
    const running = inspectorWorkspaceReducer(available, {
      type: "run/started",
      sessionId: availableOverview.sessionId,
      tabId: availableOverview.sessionId,
    });
    expect(running.runningSessionIds).toEqual([availableOverview.sessionId]);
    expect(Object.values(running.tabs).filter((tab) => tab.kind === "run")).toHaveLength(0);
    const completed = inspectorWorkspaceReducer(running, {
      type: "run/succeeded",
      sessionId: availableOverview.sessionId,
      tabId: availableOverview.sessionId,
      query: {
        ...mockQueryResult,
        targetBinding: {
          targetKind: "icebergTable",
          sourceName: availableOverview.sourceName,
          sourceRevision: availableOverview.sourceRevision,
          metadataSha256: availableOverview.boundSnapshot.metadataSha256,
          reference: "main",
          snapshotId: availableOverview.boundSnapshot.snapshotId,
          sequenceNumber: availableOverview.boundSnapshot.sequenceNumber,
          schemaId: availableOverview.boundSnapshot.schemaId,
          sourceAccess: availableOverview.sourceAccess,
        },
      },
    });
    const runTabs = Object.values(completed.tabs).filter((tab) => tab.kind === "run");
    expect(runTabs).toHaveLength(1);
    expect(getSessionState(completed, availableOverview.sessionId)?.latestRun?.targetBinding)
      .toMatchObject({
        targetKind: "icebergTable",
        sourceRevision: availableOverview.sourceRevision,
        snapshotId: availableOverview.boundSnapshot.snapshotId,
      });
  });
});
