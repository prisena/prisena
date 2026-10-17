import { expect, test } from "bun:test";
import { history, undo } from "@codemirror/commands";
import { EditorState, Transaction } from "@codemirror/state";
import { startingEditorState } from "../src/components/sql-editor/SessionCodeMirrorEditor";
import { notePriorSqlDraft, takePriorSqlDraft } from "../src/components/sql-editor/sqlDraftHistory";

function undone(state: EditorState): string {
  let current = state;
  undo({ state: current, dispatch: (transaction: Transaction) => { current = transaction.state; } });
  return current.doc.toString();
}

test("Use this SQL into an editor never drawn is still one edit Undo takes back", () => {
  notePriorSqlDraft("session-new", "SELECT draft");
  const state = startingEditorState(undefined, takePriorSqlDraft("session-new"), "SELECT ran", [history()]);
  expect(state.doc.toString()).toBe("SELECT ran");
  expect(undone(state)).toBe("SELECT draft");
  // The note is used once.
  expect(takePriorSqlDraft("session-new")).toBeUndefined();
});

test("a retained editor applies the replacement as its own undoable edit", () => {
  const retained = startingEditorState(undefined, undefined, "SELECT before", [history()]);
  const state = startingEditorState(retained, "ignored", "SELECT after", [history()]);
  expect(state.doc.toString()).toBe("SELECT after");
  expect(undone(state)).toBe("SELECT before");
});

test("a SQL replacement does not merge with the editor's immediately preceding typing", () => {
  const initial = EditorState.create({ doc: "SELECT 1", extensions: [history()] });
  const typed = initial.update({
    changes: { from: 7, to: 8, insert: "2" }, annotations: Transaction.userEvent.of("input.type"),
  }).state;
  const replaced = startingEditorState(typed, undefined, "SELECT 3", [history()]);
  expect(undone(replaced)).toBe("SELECT 2");
  const typedAgain = replaced.update({
    changes: { from: 7, to: 8, insert: "4" }, annotations: Transaction.userEvent.of("input.type"),
  }).state;
  expect(undone(typedAgain)).toBe("SELECT 3");
});

test("no note and no retained state starts plainly from the draft", () => {
  const state = startingEditorState(undefined, undefined, "SELECT 1", [history()]);
  expect(state.doc.toString()).toBe("SELECT 1");
  expect(undone(state)).toBe("SELECT 1");
});

test("a first-mounted child editor consumes the owner's replacement baseline for Undo", async () => {
  const { mountReactDom } = await import("./reactDomFixture");
  const dom = await mountReactDom(null);
  const calls: string[] = [];
  let baseline: string | undefined = "SELECT previous_draft";
  try {
    window.location.hash = "#editor-window=editor-1";
    Object.defineProperty(window, "opener", { configurable: true, value: {
      __prisenaEditorWindows: {
        takePriorSqlDraft(id: string, child: Window, documentId: string) {
          expect(child).toBe(window);
          calls.push(`${id}:${documentId}`);
          const previous = baseline;
          baseline = undefined;
          return previous;
        },
      },
    } });
    const state = startingEditorState(undefined, takePriorSqlDraft("child-session"), "SELECT run_sql", [history()]);
    expect(state.doc.toString()).toBe("SELECT run_sql");
    expect(undone(state)).toBe("SELECT previous_draft");
    expect(takePriorSqlDraft("child-session")).toBeUndefined();
    expect(calls).toEqual(["editor-1:child-session", "editor-1:child-session"]);
  } finally { await dom.dispose(); }
});

test("Edit SQL's focus request survives a StrictMode setup, cleanup and setup", async () => {
  const { StrictMode, createElement } = await import("react");
  const { act } = await import("react");
  const { mountReactDom } = await import("./reactDomFixture");
  const { SessionCodeMirrorEditor, requestSqlEditorFocus } = await import("../src/components/sql-editor/SessionCodeMirrorEditor");
  requestSqlEditorFocus("strict-session");
  const mounted = await mountReactDom(createElement(StrictMode, null, createElement(SessionCodeMirrorEditor, {
    documentId: "strict-session", value: "SELECT 1", ariaLabel: "SQL query",
    completion: { fields: [], tables: [] }, onChange() {},
  })));
  try {
    await act(async () => { await new Promise((resolve) => requestAnimationFrame(() => resolve(null))); });
    expect(document.activeElement?.classList.contains("cm-content")).toBe(true);
  } finally {
    await mounted.dispose();
  }
});
