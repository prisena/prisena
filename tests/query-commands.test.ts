import { describe, expect, test } from "bun:test";
import { createCompleteFormatFrontendsForTest, createReducedFormatFrontendsForTest } from "../src/formats/frontend";
import type { QueryMenuCommand } from "../src/generated/wire/types";
import type { InspectionRoute, InspectionSessionBinding, RunRecord, RunView } from "../src/types";
import {
  QUERY_COMMAND_KEYS,
  decideQueryKey,
  decideQueryMenuCommand,
  queryCommandAvailability,
  queryCommandOfKey,
  queryMenuEnabled,
  runQueryCommand,
  workspaceQueryCommandSubject,
  type QueryCommandSubject,
} from "../src/workbench/queryCommands";
import { RUN_EVIDENCE_VIEWS, runEvidenceViewAvailable, selectRunEvidenceView } from "../src/workbench/runEvidenceViews";
import { offeredRunAddresses } from "../src/workbench/runPages";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import { mockOverview } from "./documentFixtures";
import { acceptRun, submitRun, succeedRun } from "./runFixtures";
import { fileTabBinding, noopSessionActions, runExecution, sessionBinding } from "./sessionFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { runTabBinding } from "./workspaceFixtures";

const complete = createCompleteFormatFrontendsForTest();

function key(fields: Partial<KeyboardEvent>): Pick<KeyboardEvent, "key" | "code" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey"> {
  return { key: "", code: "", metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, ...fields };
}

const run = (overrides: Partial<RunRecord> = {}): RunRecord => ({
  runId: "run-1", displayOrdinal: 1, state: "succeeded", tabId: "run-tab", durationMs: 12, closedSequence: null,
  input: { sql: "SELECT * FROM data", captureProfile: { runtimeMetrics: "collect" } }, ...overrides,
});

/** The editor page of a live File Tab, its draft and its Current Run as a test states them. */
function editorPage(overrides: Parameters<typeof sessionBinding>[0] = {}): InspectionSessionBinding {
  const route: InspectionRoute = { root: "query" };
  return sessionBinding({ route, tab: fileTabBinding(mockOverview, { route }), ...overrides });
}

/** A Run page; succeeded with its delivered evidence unless a test says otherwise. */
function runPage(
  execution = runExecution(),
  { draft = "SELECT * FROM data" }: { draft?: string } = {},
): InspectionSessionBinding {
  const route: InspectionRoute = { root: "run", view: "results", part: "rows" };
  const succeeded = execution.state === "succeeded";
  return {
    ...sessionBinding({
      route,
      tab: runTabBinding(execution.runId, { route, execution }),
      runSnapshot: succeeded ? mockQueryRun : null,
      ui: { queryDraft: draft },
    }),
    runAddresses: offeredRunAddresses(succeeded ? mockQueryRun : null, succeeded ? mockQueryRun.evidence : null),
  };
}

function offered(session: InspectionSessionBinding | null, extra: Partial<QueryCommandSubject> = {}) {
  return [...queryCommandAvailability({ session, openReadersBusy: false, ...extra }, complete)].sort();
}

describe("Query keys", () => {
  test("map the key table to its commands and nothing else", () => {
    expect(queryCommandOfKey(key({ key: "Enter", code: "Enter", metaKey: true }))).toBe("run");
    expect(queryCommandOfKey(key({ key: "Enter", code: "NumpadEnter", metaKey: true }))).toBe("run");
    expect(queryCommandOfKey(key({ key: ".", code: "Period", metaKey: true }))).toBe("cancelRun");
    expect(queryCommandOfKey(key({ key: "1", code: "Digit1", metaKey: true }))).toBe("results");
    expect(queryCommandOfKey(key({ key: "2", code: "Digit2", metaKey: true }))).toBe("plan");
    expect(queryCommandOfKey(key({ key: "3", code: "Digit3", metaKey: true }))).toBe("profile");
    expect(queryCommandOfKey(key({ key: "f", code: "KeyF", metaKey: true }))).toBe("find");
    expect(queryCommandOfKey(key({ key: "/", code: "Slash" }))).toBe("find");
    // A layout that types / with Shift still finds.
    expect(queryCommandOfKey(key({ key: "/", code: "Digit7", shiftKey: true }))).toBe("find");
    expect(QUERY_COMMAND_KEYS).toEqual({
      run: "Meta+Enter", cancelRun: "Meta+.", results: "Meta+1", plan: "Meta+2", profile: "Meta+3",
    });
  });

  test("leave every existing shortcut and every other modifier to its owner", () => {
    for (const owned of [
      key({ key: "p", code: "KeyP", metaKey: true }),
      key({ key: ",", code: "Comma", metaKey: true }),
      key({ key: "o", code: "KeyO", metaKey: true }),
      key({ key: "o", code: "KeyO", metaKey: true, shiftKey: true }),
      key({ key: "n", code: "KeyN", metaKey: true, shiftKey: true }),
      key({ key: "-", code: "Minus", ctrlKey: true }),
      key({ key: "_", code: "Minus", ctrlKey: true, shiftKey: true }),
      key({ key: "Enter", code: "Enter" }),
      key({ key: "Enter", code: "Enter", metaKey: true, shiftKey: true }),
      key({ key: "Enter", code: "Enter", ctrlKey: true }),
      key({ key: "Enter", code: "Enter", metaKey: true, altKey: true }),
      key({ key: ".", code: "Period" }),
      key({ key: "1", code: "Digit1", ctrlKey: true }),
      key({ key: "4", code: "Digit4", metaKey: true }),
      key({ key: "/", code: "Slash", metaKey: true }),
      key({ key: "f", code: "KeyF", metaKey: true, shiftKey: true }),
      key({ key: "Escape", code: "Escape" }),
    ]) {
      expect(queryCommandOfKey(owned)).toBeNull();
    }
  });
});

describe("Query command scope", () => {
  test("the editor page runs an idle Session's draft, and Cancel replaces Run while its Run waits or runs", () => {
    expect(offered(editorPage())).toEqual(["run"]);
    expect(offered(editorPage({ ui: { queryDraft: "   \n" } }))).toEqual([]);
    expect(offered(editorPage({ query: { submitting: true } }))).toEqual([]);
    for (const state of ["queued", "running"] as const) {
      expect(offered(editorPage({ query: { runs: [run({ state })] } }))).toEqual(["cancelRun"]);
      expect(offered(editorPage({ query: { runs: [run({ state })], cancelRequested: true } }))).toEqual([]);
    }
    expect(offered(editorPage({ query: { runs: [run({ state: "failed" })] } }))).toEqual(["run"]);
  });

  test("Run is held by what holds the button: an Open in the window, another read, a lost Session or no Query", () => {
    expect(offered(editorPage(), { openReadersBusy: true })).toEqual([]);
    expect(offered(editorPage({ ui: { busy: "page" } }))).toEqual([]);
    expect(offered(editorPage({ ui: { busy: "query" } }))).toEqual(["run"]);
    const lostTab = fileTabBinding(mockOverview, {
      route: { root: "query" },
      presentation: { state: "lost", entryReference: "worker-entry-test", epochReference: "worker-entry-test:1", directoryRevision: "1" },
    });
    expect(offered(editorPage({ tab: lostTab }))).toEqual([]);
    const noQuery = createReducedFormatFrontendsForTest({ declared: ["parquet.recognize", "parquet.open"] });
    expect([...queryCommandAvailability({ session: editorPage(), openReadersBusy: false }, noQuery)]).toEqual([]);
    // A File Tab elsewhere than its Query page offers nothing.
    expect(offered(sessionBinding())).toEqual([]);
    expect(offered(null)).toEqual([]);
  });

  test("a queued or running Run page cancels its own Run and always goes back to its SQL", () => {
    for (const state of ["queued", "running"] as const) {
      expect(offered(runPage(runExecution({ state, durationMs: null })))).toEqual(["cancelRun", "editSql"]);
      expect(offered(runPage(runExecution({ state, durationMs: null, cancelRequested: true }))))
        .toEqual(["editSql"]);
    }
  });

  test("a Run page with delivered evidence offers its three views; failed and canceled ones have none yet", () => {
    expect(offered(runPage())).toEqual(["editSql", "plan", "profile", "results"]);
    for (const state of ["failed", "canceled"] as const) {
      expect(offered(runPage(runExecution({ state })))).toEqual(["editSql"]);
    }
  });

  test("Use this SQL is offered only while the editor's draft differs beyond whitespace", () => {
    expect(offered(runPage(runExecution(), { draft: "  SELECT *\n FROM   data " }))).not.toContain("useRunSql");
    expect(offered(runPage(runExecution(), { draft: "SELECT 1" }))).toContain("useRunSql");
  });

  test("the menu greys, in its own order, what the active Tab does not offer", () => {
    expect(queryMenuEnabled({ session: runPage(runExecution(), { draft: "SELECT 1" }), openReadersBusy: false }, complete))
      .toEqual(["results", "plan", "profile", "editSql", "useRunSql"]);
    expect(queryMenuEnabled({ session: editorPage(), openReadersBusy: false }, complete)).toEqual(["run"]);
    expect(queryMenuEnabled({ session: null, openReadersBusy: false }, complete)).toEqual([]);
  });
});

describe("Run evidence views", () => {
  test("are the Run page's three views wherever its Run delivered evidence, and nowhere else", () => {
    expect(RUN_EVIDENCE_VIEWS).toEqual(["results", "plan", "profile"]);
    for (const view of RUN_EVIDENCE_VIEWS) {
      expect(runEvidenceViewAvailable(runPage(), view)).toBe(true);
      expect(runEvidenceViewAvailable(runPage(runExecution({ state: "running", durationMs: null })), view)).toBe(false);
      expect(runEvidenceViewAvailable(editorPage(), view)).toBe(false);
    }
  });

  test("are chosen through the page's own selectRunView, never on a page without them", () => {
    const calls: string[] = [];
    const selectRunView = (tabId: string, view: RunView) => { calls.push(`${tabId}:${view}`); return true; };
    expect(selectRunEvidenceView(runPage(), "profile", selectRunView)).toBe(true);
    expect(selectRunEvidenceView(runPage(runExecution({ state: "failed" })), "plan", selectRunView)).toBe(false);
    expect(selectRunEvidenceView(editorPage(), "results", selectRunView)).toBe(false);
    expect(calls).toEqual(["run-tab:profile"]);
  });
});

describe("Query key decisions", () => {
  const everything = new Set<QueryMenuCommand>(["run", "cancelRun", "results", "plan", "profile", "editSql", "useRunSql"]);
  const nothing = new Set<QueryMenuCommand>();

  test("yield to the IME and to a component that handled the key, keeping its default", () => {
    for (const yielded of ["composing", "handled"] as const) {
      expect(decideQueryKey("run", yielded, everything)).toEqual({ preventDefault: false, dismissOverlay: false, command: null });
      expect(decideQueryKey("cancelRun", yielded, everything)).toEqual({ preventDefault: false, dismissOverlay: false, command: null });
    }
  });

  test("an open dialog, menu or popover takes the key: ⌘. closes it and nothing acts behind it", () => {
    for (const overlay of ["surface", null] as const) {
      expect(decideQueryKey("cancelRun", "overlay", everything, overlay)).toEqual({ preventDefault: true, dismissOverlay: true, command: null });
      for (const command of ["run", "results", "plan", "profile"] as const) {
        expect(decideQueryKey(command, "overlay", everything, overlay)).toEqual({ preventDefault: true, dismissOverlay: false, command: null });
      }
    }
  });

  test("the SQL editor's open completion list takes the key: ⌘↩ and ⌘. close it, and nothing acts behind it", () => {
    for (const command of ["run", "cancelRun"] as const) {
      expect(decideQueryKey(command, "overlay", everything, "completionList"))
        .toEqual({ preventDefault: true, dismissOverlay: true, command: null });
    }
    for (const command of ["results", "plan", "profile"] as const) {
      expect(decideQueryKey(command, "overlay", everything, "completionList"))
        .toEqual({ preventDefault: true, dismissOverlay: false, command: null });
    }
    // The IME's composition still keeps the key from the list.
    expect(decideQueryKey("run", "composing", everything, "completionList")).toEqual({ preventDefault: false, dismissOverlay: false, command: null });
  });

  test("act where offered and keep the key from the native accelerator either way", () => {
    expect(decideQueryKey("run", null, everything)).toEqual({ preventDefault: true, dismissOverlay: false, command: "run" });
    expect(decideQueryKey("run", null, nothing)).toEqual({ preventDefault: true, dismissOverlay: false, command: null });
  });

  test("a menu command follows its key's scope, the IME's composition and the overlay's claim", () => {
    const idle = { overlay: null, composing: false };
    expect(decideQueryMenuCommand("editSql", idle, everything)).toEqual({ dismissOverlay: false, command: "editSql" });
    expect(decideQueryMenuCommand("editSql", idle, nothing)).toEqual({ dismissOverlay: false, command: null });
    const surface = { overlay: "surface", composing: false } as const;
    expect(decideQueryMenuCommand("cancelRun", surface, everything)).toEqual({ dismissOverlay: true, command: null });
    expect(decideQueryMenuCommand("run", surface, everything)).toEqual({ dismissOverlay: false, command: null });
    // Run's first choice with the completion list open closes the list, as ⌘↩ does.
    const list = { overlay: "completionList", composing: false } as const;
    expect(decideQueryMenuCommand("run", list, everything)).toEqual({ dismissOverlay: true, command: null });
    expect(decideQueryMenuCommand("cancelRun", list, everything)).toEqual({ dismissOverlay: true, command: null });
    // A key the input method took cannot act through its accelerator either.
    for (const command of ["run", "cancelRun"] as const) {
      for (const overlay of ["surface", "completionList"] as const) {
        expect(decideQueryMenuCommand(command, { overlay, composing: true }, everything))
          .toEqual({ dismissOverlay: false, command: null });
      }
    }
  });
});

describe("Query commands carry out the Tab's own actions", () => {
  test("once each, through the same Session actions as the buttons", () => {
    const calls: string[] = [];
    const actions = noopSessionActions({
      async runQuery(sql) { calls.push(`run:${sql}`); },
      async cancelQuery() { calls.push("cancel"); },
      editSql() { calls.push("edit"); },
      useRunSql(runId) { calls.push(`use:${runId}`); },
    });
    const selectRunView = (tabId: string, view: RunView) => { calls.push(`view:${tabId}:${view}`); return true; };
    const editor = { ...editorPage({ ui: { queryDraft: "SELECT 2" } }), actions };
    runQueryCommand("run", editor, selectRunView);
    runQueryCommand("cancelRun", editor, selectRunView);
    const page = { ...runPage(runExecution({ runId: "run-9" })), actions };
    for (const command of ["results", "plan", "profile", "editSql", "useRunSql"] as const) runQueryCommand(command, page, selectRunView);
    expect(calls).toEqual([
      "run:SELECT 2",
      "cancel",
      "view:run-tab:results",
      "view:run-tab:plan",
      "view:run-tab:profile",
      "edit",
      "use:run-9",
    ]);
  });
});

describe("the Workspace's report to the native Query menu", () => {
  function opened() {
    let state = reduce(createInspectorWorkspaceState(), { type: "session/opened", placement: "current", session: {
      overview: { ...mockOverview, sessionId: "file" }, openedAt: mockOverview.modifiedAt, queryDraft: "SELECT 1",
    } });
    state = reduce(state, { type: "tab/navigate", sourceTabId: "file", route: { root: "query" } });
    return state;
  }

  test("follows the active Tab of the focused window, an Editor Window included (D3)", () => {
    let state = opened();
    expect(queryMenuEnabled(workspaceQueryCommandSubject(state), complete)).toEqual(["run"]);
    state = acceptRun(submitRun(state, "file", { sql: "SELECT 1" }), "file");
    // The accepted Run's Tab took focus: its page cancels it and goes back to its SQL.
    expect(queryMenuEnabled(workspaceQueryCommandSubject(state), complete)).toEqual(["cancelRun", "editSql"]);
    state = succeedRun(state, "file", { ...mockQueryRun, runId: "run-1" });
    const runTab = Object.values(state.tabs).find((tab) => tab.kind === "run")!;
    expect(queryMenuEnabled(workspaceQueryCommandSubject(state), complete)).toEqual(["results", "plan", "profile", "editSql"]);
    // The Run Tab moves to an Editor Window, which the reader focuses.
    state = reduce(state, { type: "editor-window/detach", tabId: runTab.id, windowId: "editor-1" });
    state = reduce(state, { type: "editor-window/focus", windowId: "editor-1" });
    expect(queryMenuEnabled(workspaceQueryCommandSubject(state), complete)).toEqual(["results", "plan", "profile", "editSql"]);
    // Back in the main window, its File Tab's editor page is the active Tab.
    state = reduce(state, { type: "editor-window/focus", windowId: null });
    state = reduce(state, { type: "tab/activate", paneId: state.activePaneId, tabId: "file" });
    expect(queryMenuEnabled(workspaceQueryCommandSubject(state), complete)).toEqual(["run"]);
  });
});
