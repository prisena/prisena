import { editorWindowId, parentEditorWindowHost } from "../../editorWindows";

/**
 * The draft an editor held before Use this SQL or Query Current File replaced
 * it, kept only for a Session whose SQL editor has no state yet (after Reopen
 * its File Tab may never have shown Query). The editor starts from it and
 * applies the replacement as an edit, so Undo brings the draft back.
 */
const priorDrafts = new Map<string, string>();

export function notePriorSqlDraft(documentId: string, previous: string): void {
  priorDrafts.set(documentId, previous);
}

/** The draft to start from, once; `undefined` when none was noted. */
export function takePriorSqlDraft(documentId: string): string | undefined {
  const previous = priorDrafts.get(documentId);
  priorDrafts.delete(documentId);
  const id = typeof window === "undefined" ? null : editorWindowId();
  // Actions run in the owner, while an Editor Window mounts CodeMirror in
  // its own realm. Consume that action's baseline through the exact child.
  return (id ? parentEditorWindowHost()?.takePriorSqlDraft?.(id, window, documentId) : undefined) ?? previous;
}

export function forgetPriorSqlDraft(documentId: string): void {
  takePriorSqlDraft(documentId);
}
