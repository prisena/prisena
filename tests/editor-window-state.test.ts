import { expect, test } from "bun:test";
import { PARQUET_PAGES, mockOverview, parquetDocument, recordedPage, recordedRows } from "./documentFixtures";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import { findTabPaneId, sessionTabReferenceCount, findWorkspaceActivationSession, projectWorkspacePanes } from "../src/workbench/workspaceSelectors";
import { FormatJobFailure } from "../src/api/formatOperation";
import { operationFailureFromError } from "../src/api/operationFailure";
import { editorTabPlacement, projectEditorWindowState, workspacePaneIds } from "../src/workbench/editorWindowState";
import { getLeafPaneIds } from "../src/workbench/layoutTree";
import { mockQueryRun } from "./tabularFixtures";
import { acceptRun, completeRun, submitRun, succeedRun } from "./runFixtures";

function initial() {
  const state = reduce(createInspectorWorkspaceState(), { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "file" }, openedAt: mockOverview.modifiedAt,
    queryDraft: "SELECT count(*) FROM data",
  } });
  return completeRun(state, "file", mockQueryRun, { attemptId: "attempt-initial" });
}

test("an Opening Tab's failure keeps its Job and Worker Epoch when projected to its Editor Window", () => {
  let state = reduce(createInspectorWorkspaceState(), { type: "workspace/open-started", openRequestId: "open-failed" });
  state = reduce(state, { type: "editor-window/detach", tabId: "opening-open-failed", windowId: "editor-1" });
  const failure = operationFailureFromError(new FormatJobFailure("job-editor-open", "failed", "parquetCaptureFailed",
    "open", undefined, false, false, {
      origin: "plugins/formats/parquet/native/src/lib.rs:459:44",
      developerDetail: { message: "Invalid footer", truncated: false },
      worker: {
        workerGroupId: "prisena.plugin.parquet.v1",
        entryReference: "worker-entry-editor",
        epochReference: "worker-entry-editor:epoch-1",
      },
    }));
  state = reduce(state, { type: "workspace/open-failed", openRequestId: "open-failed", error: failure });
  const owner = projectWorkspacePanes(projectEditorWindowState(state, null));
  expect(owner.flatMap((pane) => pane.tabs)).toHaveLength(0);
  const editor = projectWorkspacePanes(projectEditorWindowState(state, "editor-1"));
  const tab = structuredClone(editor[0]?.tabs[0]);
  expect(tab).toMatchObject({ kind: "opening", failure });
  expect(tab?.kind === "opening" && tab.failure?.jobId).toBe("job-editor-open");
});

test("detaching the last File Tab retains the exact Session and Tab and keeps a main group", () => {
  const before = initial();
  const state = reduce(before, { type: "editor-window/detach", tabId: "file", windowId: "editor-1" });
  expect(state.tabs.file).toBe(before.tabs.file);
  expect(state.sessions).toBe(before.sessions);
  expect(state.panes[findTabPaneId(state, "file")!].tabIds).toEqual(["file"]);
  expect(projectEditorWindowState(state, null).activePaneId).toBe("pane-1");
  expect(projectEditorWindowState(state, "editor-1").activePaneId).toBe("pane-2");
  expect(findWorkspaceActivationSession(state, ["file"], mockOverview.sourceRevision, "pane-1")?.paneId).toBe("pane-2");
});

test("a submitted query opens its Run Tab in the moved File Tab's window at acceptance", () => {
  let state = submitRun(initial(), "file", { attemptId: "attempt-moved", sql: "SELECT * FROM data", submittedAtMillis: 1000 });
  const held = state.tabs.file;
  state = reduce(state, { type: "editor-window/detach", tabId: "file", windowId: "editor-1" });
  expect(state.tabs.file).toBe(held);
  state = acceptRun(state, "file", { attemptId: "attempt-moved", runId: "run-moved" });
  state = succeedRun(state, "file", { ...mockQueryRun, runId: "run-moved" }, { attemptId: "attempt-moved" });
  const run = Object.values(state.tabs).filter((tab) => tab.kind === "run").at(-1)!;
  expect(findTabPaneId(state, run.id)).toBe(findTabPaneId(state, "file"));
  expect(sessionTabReferenceCount(state, "file")).toBeGreaterThan(1);
  const session = state.sessions.file;
  state = reduce(state, { type: "editor-window/return", windowId: "editor-1" });
  expect(state.tabs[run.id]).toBe(run);
  expect(state.sessions.file).toBe(session);
  expect(findTabPaneId(state, run.id)).toBe("pane-1");
});

test("splitting inside an editor window leaves the main layout intact and returns every Tab once", () => {
  let state = initial();
  const mainLayout = state.layout;
  const run = Object.values(state.tabs).find((tab) => tab.kind === "run")!;
  state = reduce(state, { type: "editor-window/detach", tabId: "file", windowId: "editor-1" });
  state = reduce(state, { type: "tab/move", tabId: run.id, targetPaneId: "pane-2" });
  state = reduce(state, { type: "tab/split", tabId: run.id, targetPaneId: "pane-2", direction: "down" });
  expect(state.layout).toEqual(mainLayout);
  expect(getLeafPaneIds(state.editorWindows["editor-1"].layout)).toHaveLength(2);
  state = reduce(state, { type: "editor-window/return", windowId: "editor-1" });
  expect(new Set(state.panes["pane-1"].tabIds).size).toBe(2);
  expect(workspacePaneIds(state)).toEqual(["pane-1"]);
  expect(Object.keys(state.editorWindows)).toHaveLength(0);
  expect(reduce(state, { type: "editor-window/return", windowId: "editor-1" })).toBe(state);
});

test("moving between editor windows contracts only empty split groups and keeps one Session", () => {
  let state = initial();
  const run = Object.values(state.tabs).find((tab) => tab.kind === "run")!;
  state = reduce(state, { type: "editor-window/detach", tabId: "file", windowId: "editor-1" });
  state = reduce(state, { type: "editor-window/detach", tabId: run.id, windowId: "editor-2" });
  state = reduce(state, { type: "tab/move", tabId: "file", targetPaneId: "pane-3" });
  state = reduce(state, { type: "editor-window/return", windowId: "editor-1" });
  expect(state.panes["pane-3"].tabIds).toEqual([run.id, "file"]);
  expect(Object.keys(state.sessions)).toEqual(["file"]);
  expect(state.editorWindows["editor-2"]).toBeDefined();
});

test("stale Tabs and duplicate window identities cannot move state", () => {
  const state = initial();
  expect(reduce(state, { type: "editor-window/detach", tabId: "missing", windowId: "editor-1" })).toBe(state);
  const detached = reduce(state, { type: "editor-window/detach", tabId: "file", windowId: "editor-1" });
  expect(reduce(detached, { type: "editor-window/detach", tabId: "file", windowId: "editor-1" })).toBe(detached);
});

test("Open publication replaces the pending Tab inside its detached window", () => {
  let state = reduce(createInspectorWorkspaceState(), { type: "workspace/open-started", openRequestId: "read-1" });
  state = reduce(state, { type: "editor-window/detach", tabId: "opening-read-1", windowId: "editor-1" });
  const attempts = state.openAttempts;
  expect(findTabPaneId(state, "opening-read-1")).toBe("pane-2");
  state = reduce(state, { type: "session/opened", openRequestId: "read-1", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "opened" }, openedAt: mockOverview.modifiedAt,
  } });
  expect(attempts["read-1"]).toBeDefined();
  expect(state.openAttempts["read-1"]).toBeUndefined();
  expect(state.tabs["opening-read-1"]).toBeUndefined();
  expect(state.panes["pane-2"].tabIds).toEqual(["opened"]);
  expect(state.panes["pane-1"].tabIds).toEqual([]);
});

test("a new Tab lands in the window the reader is focused on, not the last one touched", () => {
  let state = reduce(initial(), { type: "editor-window/detach", tabId: "file", windowId: "editor-1" });
  // Detaching leaves the new window active, the way opening it does.
  expect(state.activePaneId).toBe("pane-2");

  state = reduce(state, { type: "editor-window/focus", windowId: null });
  expect(state.activePaneId).toBe("pane-1");
  expect(state.editorWindows["editor-1"].activePaneId).toBe("pane-2");
  state = reduce(state, { type: "workspace/open-started", openRequestId: "read-1" });
  expect(findTabPaneId(state, "opening-read-1")).toBe("pane-1");
  state = reduce(state, { type: "session/opened", openRequestId: "read-1", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "from-main" }, openedAt: mockOverview.modifiedAt,
  } });
  expect(findTabPaneId(state, "from-main")).toBe("pane-1");

  state = reduce(state, { type: "editor-window/focus", windowId: "editor-1" });
  state = reduce(state, { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "from-editor" }, openedAt: mockOverview.modifiedAt,
  } });
  expect(findTabPaneId(state, "from-editor")).toBe("pane-2");
});

test("a picker's Tab lands in the window that asked, even after focus returns to the owner", () => {
  let state = reduce(initial(), { type: "editor-window/detach", tabId: "file", windowId: "editor-1" });
  state = reduce(state, { type: "editor-window/focus", windowId: "editor-1" });
  const editorPaneId = state.editorWindows["editor-1"].activePaneId;
  expect(editorPaneId).toBe("pane-2");

  // The Open fixes its destination when the command runs, before the native
  // sheet is even up, so nothing that happens while it is up can move it.
  state = reduce(state, {
    type: "workspace/open-started", openRequestId: "read-1",
    placement: { kind: "pane", paneId: editorPaneId },
  });
  expect(findTabPaneId(state, "opening-read-1")).toBe(editorPaneId);

  // The reader clicks the owner while the picker is still open — which is
  // exactly what happened when the sheet came up on the wrong window.
  state = reduce(state, { type: "editor-window/focus", windowId: null });
  expect(state.activePaneId).toBe("pane-1");

  state = reduce(state, {
    type: "session/opened", openRequestId: "read-1",
    placement: { kind: "pane", paneId: editorPaneId },
    session: { overview: { ...mockOverview, sessionId: "picked" }, openedAt: mockOverview.modifiedAt },
  });
  expect(findTabPaneId(state, "picked")).toBe(editorPaneId);
  expect(state.panes["pane-1"].tabIds).not.toContain("picked");
  expect(state.tabs["opening-read-1"]).toBeUndefined();
});

test("focusing an unknown window changes nothing at all", () => {
  const state = reduce(initial(), { type: "editor-window/detach", tabId: "file", windowId: "editor-1" });
  expect(reduce(state, { type: "editor-window/focus", windowId: "editor-9" })).toBe(state);
  expect(reduce(state, { type: "editor-window/focus", windowId: "editor-1" })).toBe(state);
});

test("one Tab moves between windows without copying its Session or touching the other layout", () => {
  let state = initial();
  const mainLayout = state.layout;
  const run = Object.values(state.tabs).find((tab) => tab.kind === "run")!;
  const heldSession = state.sessions.file;
  state = reduce(state, { type: "editor-window/detach", tabId: "file", windowId: "editor-1" });
  const heldTab = state.tabs.file;

  // Editor Window back into the main window, one Tab at a time.
  state = reduce(state, { type: "editor-window/move-tab", tabId: "file", windowId: null });
  expect(state.panes["pane-1"].tabIds).toEqual([run.id, "file"]);
  expect(state.panes["pane-1"].activeTabId).toBe("file");
  expect(state.activePaneId).toBe("pane-1");
  expect(state.tabs.file).toBe(heldTab);
  expect(state.sessions.file).toBe(heldSession);
  expect(state.layout).toEqual(mainLayout);
  // The emptied window keeps its Pane; the owner closes it from the projection.
  expect(getLeafPaneIds(state.editorWindows["editor-1"].layout)).toHaveLength(1);
  expect(state.panes[state.editorWindows["editor-1"].activePaneId].tabIds).toEqual([]);

  // Main window into that same still-open Editor Window.
  state = reduce(state, { type: "editor-window/move-tab", tabId: run.id, windowId: "editor-1" });
  expect(state.panes["pane-1"].tabIds).toEqual(["file"]);
  expect(findTabPaneId(state, run.id)).toBe("pane-2");
  expect(state.layout).toEqual(mainLayout);
  expect(Object.keys(state.sessions)).toEqual(["file"]);
});

test("moving a Tab between two Editor Windows contracts the emptied split group", () => {
  let state = initial();
  const run = Object.values(state.tabs).find((tab) => tab.kind === "run")!;
  state = reduce(state, { type: "editor-window/detach", tabId: "file", windowId: "editor-1" });
  state = reduce(state, { type: "editor-window/detach", tabId: run.id, windowId: "editor-2" });
  state = reduce(state, { type: "editor-window/move-tab", tabId: "file", windowId: "editor-2" });
  state = reduce(state, { type: "tab/split", tabId: run.id, targetPaneId: "pane-3", direction: "down" });
  expect(getLeafPaneIds(state.editorWindows["editor-2"].layout)).toHaveLength(2);
  expect(getLeafPaneIds(state.editorWindows["editor-1"].layout)).toHaveLength(1);

  state = reduce(state, { type: "editor-window/move-tab", tabId: run.id, windowId: "editor-1" });
  expect(state.panes[state.editorWindows["editor-1"].activePaneId].tabIds).toEqual([run.id]);
  expect(getLeafPaneIds(state.editorWindows["editor-2"].layout)).toHaveLength(1);
  expect(workspacePaneIds(state)).toHaveLength(3);
});

test("a Tab is not moved into the window it is already in, or into one that is not there", () => {
  let state = reduce(initial(), { type: "editor-window/detach", tabId: "file", windowId: "editor-1" });
  expect(reduce(state, { type: "editor-window/move-tab", tabId: "file", windowId: "editor-1" })).toBe(state);
  expect(reduce(state, { type: "editor-window/move-tab", tabId: "file", windowId: "editor-9" })).toBe(state);
  expect(reduce(state, { type: "editor-window/move-tab", tabId: "missing", windowId: null })).toBe(state);
  const run = Object.values(state.tabs).find((tab) => tab.kind === "run")!;
  expect(reduce(state, { type: "editor-window/move-tab", tabId: run.id, windowId: null })).toBe(state);
});

test("a Tab whose Session is closing stays where it is, as detaching it would", () => {
  let state = reduce(createInspectorWorkspaceState(), { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: "file" }, openedAt: mockOverview.modifiedAt,
  } });
  state = reduce(state, { type: "editor-window/detach", tabId: "file", windowId: "editor-1" });
  const closing = reduce(state, {
    type: "session/close-started", sessionId: "file", tabId: "file", requestId: "close-1",
  });
  expect(closing.sessions.file.closeRequest).not.toBeNull();
  expect(editorTabPlacement(state, "file")).toBe("pane-2");
  expect(editorTabPlacement(closing, "file")).toBeNull();
  expect(reduce(closing, { type: "editor-window/move-tab", tabId: "file", windowId: null })).toBe(closing);
  expect(reduce(closing, { type: "editor-window/detach", tabId: "file", windowId: "editor-2" })).toBe(closing);
});

test("a Tab placement follows its Pane while focus and ordering leave the move guard intact", () => {
  let state = initial();
  const placement = editorTabPlacement(state, "file");
  expect(placement).toBe("pane-1");
  state = reduce(state, { type: "tab/move", tabId: "file", targetPaneId: "pane-1", targetIndex: 2 });
  expect(editorTabPlacement(state, "file")).toBe(placement);
  state = reduce(state, { type: "editor-window/detach", tabId: "file", windowId: "editor-1" });
  const detachedPlacement = editorTabPlacement(state, "file");
  expect(detachedPlacement).toBe("pane-2");
  expect(detachedPlacement).not.toBe(placement);
  state = reduce(state, { type: "editor-window/focus", windowId: null });
  expect(state.activePaneId).toBe("pane-1");
  expect(editorTabPlacement(state, "file")).toBe(detachedPlacement);
  state = reduce(state, { type: "editor-window/move-tab", tabId: "file", windowId: null });
  expect(editorTabPlacement(state, "file")).toBe(placement);
});

test("missing Tabs, Sessions and unowned Panes cannot authorize an asynchronous move", () => {
  const state = initial();
  expect(editorTabPlacement(state, "missing")).toBeNull();
  expect(editorTabPlacement({ ...state, sessions: {} }, "file")).toBeNull();
  const unowned = {
    ...state,
    panes: {
      ...state.panes,
      "pane-1": { ...state.panes["pane-1"], tabIds: state.panes["pane-1"].tabIds.filter((id) => id !== "file") },
      orphan: { id: "orphan", tabIds: ["file"], activeTabId: "file" },
    },
  };
  expect(editorTabPlacement(unowned, "file")).toBeNull();
  expect(reduce(unowned, { type: "editor-window/detach", tabId: "file", windowId: "editor-1" })).toBe(unowned);
});

test("duplicate Tab membership or duplicate Pane ownership cannot authorize a window move", () => {
  const state = reduce(initial(), { type: "editor-window/detach", tabId: "file", windowId: "editor-1" });
  const duplicateInPane = {
    ...state,
    panes: { ...state.panes, "pane-2": { ...state.panes["pane-2"], tabIds: ["file", "file"] } },
  };
  const duplicateAcrossPanes = {
    ...state,
    panes: { ...state.panes, "pane-1": { ...state.panes["pane-1"], tabIds: [...state.panes["pane-1"].tabIds, "file"] } },
  };
  const duplicatePaneOwner = {
    ...state,
    editorWindows: { ...state.editorWindows, "editor-2": state.editorWindows["editor-1"] },
  };
  for (const invalid of [duplicateInPane, duplicateAcrossPanes, duplicatePaneOwner]) {
    expect(editorTabPlacement(invalid, "file")).toBeNull();
    expect(reduce(invalid, { type: "editor-window/move-tab", tabId: "file", windowId: null })).toBe(invalid);
    expect(reduce(invalid, { type: "editor-window/detach", tabId: "file", windowId: "editor-3" })).toBe(invalid);
  }
});

test("closing the window emptied by a second detach preserves the moved Tab's active window", () => {
  let state = reduce(initial(), { type: "editor-window/detach", tabId: "file", windowId: "editor-1" });
  state = reduce(state, { type: "editor-window/detach", tabId: "file", windowId: "editor-2" });
  const activePaneId = state.activePaneId;
  const heldTab = state.tabs.file;
  const heldSession = state.sessions.file;

  // The host observes that editor-1 is now empty and closes that presentation.
  state = reduce(state, { type: "editor-window/return", windowId: "editor-1" });
  expect(state.activePaneId).toBe(activePaneId);
  expect(state.editorWindows["editor-1"]).toBeUndefined();
  expect(state.tabs.file).toBe(heldTab);
  expect(state.sessions.file).toBe(heldSession);
  expect(workspacePaneIds(state).flatMap((id) => state.panes[id].tabIds)
    .filter((id) => id === "file")).toHaveLength(1);

  state = reduce(state, { type: "workspace/open-started", openRequestId: "read-2" });
  expect(findTabPaneId(state, "opening-read-2")).toBe(activePaneId);
});

test("repeated detach and return keep one Tab with its in-flight Preview, retained Page detail and Run", () => {
  // Page #1 as its detail read (ADR-0160) completes it.
  const detail = recordedPage(parquetDocument, PARQUET_PAGES.page001Detail, "page:0:0:1");
  const descriptor = { id: detail.id, title: detail.title, breadcrumbs: detail.breadcrumbs, load: PARQUET_PAGES.page001 };
  const route = { root: "file" as const, file: { kind: "parquetFile" as const,
    page: { page: "document" as const, pageId: detail.id } } };
  const previewRequest = { sessionId: "file", tabId: "file", requestId: "preview-held" };
  let state = reduce(initial(), { type: "document/descriptor-recorded", sessionId: "file", descriptor });
  state = reduce(state, { type: "tab/navigate", sourceTabId: "file", route });
  state = reduce(state, { type: "document/page-started", sessionId: "file", pageId: detail.id, requestId: "detail-held" });
  state = reduce(state, { type: "document/page-loaded", sessionId: "file", pageId: detail.id,
    requestId: "detail-held", page: detail });
  state = reduce(state, { type: "document/preview-started", ...previewRequest, pageId: detail.id,
    title: "Rows", operation: PARQUET_PAGES.filePreview, offset: 0, limit: 50 });
  const waitingTab = state.tabs.file;
  if (waitingTab.kind !== "file") throw new Error("Expected the opened File Tab");
  expect(waitingTab.preview?.rows.loading).toBe(true);
  expect(state.sessions.file.document.pages[detail.id]?.status).toBe("loaded");
  const run = Object.values(state.tabs).find((tab) => tab.kind === "run")!;
  const session = state.sessions.file;
  const tabs = state.tabs;

  for (let cycle = 0; cycle < 3; cycle += 1) {
    const first = `first-${cycle}`;
    const second = `second-${cycle}`;
    state = reduce(state, { type: "editor-window/detach", tabId: "file", windowId: first });
    state = reduce(state, { type: "editor-window/detach", tabId: "file", windowId: second });
    state = reduce(state, { type: "editor-window/return", windowId: first });
    state = reduce(state, { type: "editor-window/move-tab", tabId: "file", windowId: null });
    state = reduce(state, { type: "editor-window/return", windowId: second });
    expect(state.tabs).toBe(tabs);
    expect(state.sessions.file).toBe(session);
    expect(state.tabs[run.id]).toBe(run);
    expect(workspacePaneIds(state).flatMap((id) => state.panes[id].tabIds).sort())
      .toEqual(Object.keys(tabs).sort());
    expect(sessionTabReferenceCount(state, "file")).toBe(2);
  }

  // The same owner callback can finish after any number of presentation moves.
  const preview = recordedRows(parquetDocument, PARQUET_PAGES.filePreview, 0, 50);
  state = reduce(state, { type: "document/preview-loaded", ...previewRequest, data: preview });
  const completedTab = state.tabs.file;
  if (completedTab.kind !== "file") throw new Error("Expected the original File Tab");
  expect(completedTab.preview?.rows.data).toBe(preview);
  expect(completedTab.route).toBe(waitingTab.route);
  expect(state.tabs[run.id]).toBe(run);
  expect(state.sessions.file.overview).toBe(session.overview);
  expect(state.sessions.file.document).toBe(session.document);
  expect(state.sessions.file.queryDraft).toBe(session.queryDraft);
  expect(Object.keys(state.sessions)).toEqual(["file"]);
});
