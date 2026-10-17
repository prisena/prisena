import { expect, test } from "bun:test";
import { history, undo } from "@codemirror/commands";
import type { EditorState, Transaction } from "@codemirror/state";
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

test("no note and no retained state starts plainly from the draft", () => {
  const state = startingEditorState(undefined, undefined, "SELECT 1", [history()]);
  expect(state.doc.toString()).toBe("SELECT 1");
  expect(undone(state)).toBe("SELECT 1");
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
