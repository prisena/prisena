import { describe, expect, test } from "bun:test";
import {
  normalizePaimonAccountPage,
  normalizePaimonCurrentRevisionRoot,
  PAIMON_ARTIFACT_FAMILIES,
  PAIMON_ARTIFACT_SURFACES,
  PAIMON_DEPENDENCY_REVISION,
  phaseOneCapabilityDisposition,
} from "../src/api/paimonDecode";
import { mockPaimonOverview } from "../src/mockData";
import type { PaimonAccountPageRequest } from "../src/types";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
} from "../src/workbench/workspaceReducer";

const provenance = {
  kind: "accountDerived",
  producer: "prisena-paimon",
  version: "current-revision-v1",
};
const complete = {
  status: "complete",
  examined: 0,
  retained: 0,
  omitted: 0,
  limit: 20_000,
};
const section = { status: "available", total: 0, coverage: complete, provenance };

const root = normalizePaimonCurrentRevisionRoot({
  accountSchemaVersion: 1,
  policyVersion: "paimon-open-v2",
  origin: { kind: "native" },
  targetRevision: {
    branch: "main",
    snapshotId: "4",
    schemaId: "1",
    sourceRevision: mockPaimonOverview.sourceRevision,
    snapshotValue: {
      retainedValueReference: "paimon-retained-value-state-0",
      kind: "snapshotJson",
      totalBytes: 2,
      previewUtf8: "{}",
      previewTruncated: false,
    },
    schemaValue: {
      retainedValueReference: "paimon-retained-value-state-1",
      kind: "schemaJson",
      totalBytes: 2,
      previewUtf8: "{}",
      previewTruncated: false,
    },
  },
  sections: {
    revisionRoots: section,
    manifestLedger: section,
    activeFiles: section,
    layout: section,
    changelog: section,
    indexes: section,
    deletionVectors: section,
    providerInventory: section,
  },
  providerInventory: {
    status: "agrees",
    manifestIdentities: 0,
    providerIdentities: 0,
    coverage: complete,
  },
  capabilities: PAIMON_ARTIFACT_FAMILIES.flatMap((family) => (
    PAIMON_ARTIFACT_SURFACES.map((surface) => ({
      family,
      surface,
      ...phaseOneCapabilityDisposition(family, surface),
      dependencyRevision: PAIMON_DEPENDENCY_REVISION,
    }))
  )),
  causalLimits: ["physicalRecordsAreNotLogicalRows"],
}, "native");

const request: PaimonAccountPageRequest = {
  kind: "partitions",
  parent: null,
  offset: 0,
  limit: 100,
};

const page = normalizePaimonAccountPage({
  kind: "partitions",
  parent: null,
  offset: 0,
  limit: 100,
  total: 0,
  status: "available",
  coverage: complete,
  items: [],
}, request, "native");

function opened() {
  const state = createInspectorWorkspaceState();
  return inspectorWorkspaceReducer(state, {
    type: "session/opened",
    placement: { kind: "pane", paneId: state.activePaneId },
    session: {
      overview: { ...mockPaimonOverview, sessionId: "session-current" },
      openedAt: "2026-08-23T00:00:00.000Z",
    },
  });
}

describe("Session-owned Paimon Current Revision state", () => {
  test("publishes only a matching root completion", () => {
    let state = opened();
    expect(state.sessions["session-current"]?.paimonCurrentRevision.root).toBeNull();

    state = inspectorWorkspaceReducer(state, {
      type: "paimon-current/root-started",
      sessionId: "session-current",
      targetRevision: mockPaimonOverview.sourceRevision,
      requestId: "current-root-1",
    });
    state = inspectorWorkspaceReducer(state, {
      type: "paimon-current/root-started",
      sessionId: "session-current",
      targetRevision: mockPaimonOverview.sourceRevision,
      requestId: "current-root-2",
    });
    state = inspectorWorkspaceReducer(state, {
      type: "paimon-current/root-loaded",
      sessionId: "session-current",
      targetRevision: mockPaimonOverview.sourceRevision,
      requestId: "current-root-1",
      root,
    });
    expect(state.sessions["session-current"]?.paimonCurrentRevision.root).toBeNull();

    state = inspectorWorkspaceReducer(state, {
      type: "paimon-current/root-loaded",
      sessionId: "session-current",
      targetRevision: mockPaimonOverview.sourceRevision,
      requestId: "current-root-2",
      root,
    });
    expect(state.sessions["session-current"]?.paimonCurrentRevision.root)
      .toBe(root);
  });

  test("keeps committed route data while a replacement fails", () => {
    let state = opened();
    state = inspectorWorkspaceReducer(state, {
      type: "paimon-current/page-started",
      sessionId: "session-current",
      targetRevision: mockPaimonOverview.sourceRevision,
      owner: "route",
      requestId: "current-page-1",
      request,
    });
    state = inspectorWorkspaceReducer(state, {
      type: "paimon-current/page-loaded",
      sessionId: "session-current",
      targetRevision: mockPaimonOverview.sourceRevision,
      owner: "route",
      requestId: "current-page-1",
      request,
      page,
    });
    expect(state.sessions["session-current"]?.paimonCurrentRevision.routePage.committed)
      .toBe(page);

    const replacement = { ...request, offset: 100 };
    state = inspectorWorkspaceReducer(state, {
      type: "paimon-current/page-started",
      sessionId: "session-current",
      targetRevision: mockPaimonOverview.sourceRevision,
      owner: "route",
      requestId: "current-page-2",
      request: replacement,
    });
    expect(state.sessions["session-current"]?.paimonCurrentRevision.routePage.committed)
      .toBe(page);
    state = inspectorWorkspaceReducer(state, {
      type: "paimon-current/page-failed",
      sessionId: "session-current",
      targetRevision: mockPaimonOverview.sourceRevision,
      owner: "route",
      requestId: "current-page-2",
      request: replacement,
      error: "transport failed",
    });
    const slot = state.sessions["session-current"]?.paimonCurrentRevision.routePage;
    expect(slot?.committed).toBe(page);
    expect(slot?.pending).toBeNull();
    expect(slot?.error).toBe("transport failed");
  });

  test("ignores a stale page after replacement and Session close", () => {
    let state = opened();
    state = inspectorWorkspaceReducer(state, {
      type: "paimon-current/page-started",
      sessionId: "session-current",
      targetRevision: mockPaimonOverview.sourceRevision,
      owner: "route",
      requestId: "current-page-1",
      request,
    });
    state = inspectorWorkspaceReducer(state, {
      type: "paimon-current/page-started",
      sessionId: "session-current",
      targetRevision: mockPaimonOverview.sourceRevision,
      owner: "route",
      requestId: "current-page-2",
      request,
    });
    state = inspectorWorkspaceReducer(state, {
      type: "paimon-current/page-loaded",
      sessionId: "session-current",
      targetRevision: mockPaimonOverview.sourceRevision,
      owner: "route",
      requestId: "current-page-1",
      request,
      page,
    });
    expect(state.sessions["session-current"]?.paimonCurrentRevision.routePage.committed)
      .toBeNull();

    const tabId = Object.values(state.tabs).find(
      (tab) => tab.sessionId === "session-current",
    )!.id;
    state = inspectorWorkspaceReducer(state, {
      type: "session/close-started",
      sessionId: "session-current",
      tabId,
      requestId: "close-current",
    });
    state = inspectorWorkspaceReducer(state, {
      type: "session/close-succeeded",
      sessionId: "session-current",
      tabId,
      requestId: "close-current",
    });
    state = inspectorWorkspaceReducer(state, {
      type: "paimon-current/page-loaded",
      sessionId: "session-current",
      targetRevision: mockPaimonOverview.sourceRevision,
      owner: "route",
      requestId: "current-page-2",
      request,
      page,
    });
    expect(state.sessions["session-current"]).toBeUndefined();
  });

  test("publishes retained Snapshot text only for the matching root reference", () => {
    let state = opened();
    state = inspectorWorkspaceReducer(state, {
      type: "paimon-current/root-started",
      sessionId: "session-current",
      targetRevision: mockPaimonOverview.sourceRevision,
      requestId: "root-for-text",
    });
    state = inspectorWorkspaceReducer(state, {
      type: "paimon-current/root-loaded",
      sessionId: "session-current",
      targetRevision: mockPaimonOverview.sourceRevision,
      requestId: "root-for-text",
      root,
    });
    const reference = root.targetRevision.snapshotValue!.retainedValueReference;
    state = inspectorWorkspaceReducer(state, {
      type: "paimon-current/retained-text-started",
      sessionId: "session-current",
      targetRevision: mockPaimonOverview.sourceRevision,
      kind: "snapshotJson",
      retainedValueReference: reference,
      requestId: "text-1",
    });
    state = inspectorWorkspaceReducer(state, {
      type: "paimon-current/retained-text-started",
      sessionId: "session-current",
      targetRevision: mockPaimonOverview.sourceRevision,
      kind: "snapshotJson",
      retainedValueReference: reference,
      requestId: "text-2",
    });
    state = inspectorWorkspaceReducer(state, {
      type: "paimon-current/retained-text-loaded",
      sessionId: "session-current",
      targetRevision: mockPaimonOverview.sourceRevision,
      kind: "snapshotJson",
      retainedValueReference: reference,
      requestId: "text-1",
      text: "stale",
    });
    expect(state.sessions["session-current"]?.paimonCurrentRevision.retainedText
      .snapshotJson.committed).toBeNull();
    state = inspectorWorkspaceReducer(state, {
      type: "paimon-current/retained-text-loaded",
      sessionId: "session-current",
      targetRevision: mockPaimonOverview.sourceRevision,
      kind: "snapshotJson",
      retainedValueReference: reference,
      requestId: "text-2",
      text: "{\"id\":4}",
    });
    expect(state.sessions["session-current"]?.paimonCurrentRevision.retainedText
      .snapshotJson.committed).toBe("{\"id\":4}");
  });
});
