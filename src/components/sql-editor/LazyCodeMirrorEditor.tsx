import { lazy, type ComponentType } from "react";
import type { SessionCodeMirrorEditorProps } from "./SessionCodeMirrorEditor";
export { notePriorSqlDraft } from "./sqlDraftHistory";

let releaseLoadedDocument: ((documentId: string) => void) | null = null;
let requestLoadedFocus: ((documentId: string) => void) | null = null;
let loadedEditor: ComponentType<SessionCodeMirrorEditorProps> | null = null;
let editorModulePromise: ReturnType<typeof importEditorModule> | null = null;

function importEditorModule() {
  return import("./SessionCodeMirrorEditor");
}

function loadEditorModule() {
  editorModulePromise ??= importEditorModule().then((module) => {
    loadedEditor = module.SessionCodeMirrorEditor;
    releaseLoadedDocument = module.releaseCodeMirrorDocument;
    requestLoadedFocus = module.requestSqlEditorFocus;
    return module;
  });
  return editorModulePromise;
}

const SuspendedCodeMirrorEditor = lazy(async () => {
  const module = await loadEditorModule();
  return { default: module.SessionCodeMirrorEditor };
});

export function LazyCodeMirrorEditor(props: SessionCodeMirrorEditorProps) {
  const Editor = loadedEditor;
  return Editor ? <Editor {...props} /> : <SuspendedCodeMirrorEditor {...props} />;
}

/** Starts the deferred editor chunk after the first Workbench paint. */
export function preloadSqlEditor() {
  return loadEditorModule().then(() => undefined);
}

/** Does not load the editor chunk solely to release a document that cannot exist. */
export function releaseSqlEditorDocument(documentId: string) {
  releaseLoadedDocument?.(documentId);
}

/** Put the cursor in one Session's SQL editor once it is drawn (Edit SQL). */
export function focusSqlEditor(documentId: string) {
  if (requestLoadedFocus) requestLoadedFocus(documentId);
  else void loadEditorModule().then((module) => module.requestSqlEditorFocus(documentId));
}
