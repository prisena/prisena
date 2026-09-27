import type { WorkerPresentationBinding } from "../types";
import {
  isDocumentEvidenceAction,
  type DocumentEvidenceAction,
} from "../formats/frontend/documentEvidenceContract";
import { sessionIsLive, type InspectorWorkspaceState } from "./workspaceState";
import type { WorkspaceDispatch } from "./useWorkspaceReducer";

/**
 * Host-owned Module: a document plugin's Session I/O publishes only the
 * Inspection Document events of its own live producer Session and, for a
 * `rows` window, only into one of that Session's own File Tabs.
 */
export function createDocumentEvidencePublisher(input: {
  readonly sessionId: string;
  readonly producer: WorkerPresentationBinding | null;
  readonly readWorkspace: () => InspectorWorkspaceState;
  readonly dispatch: WorkspaceDispatch;
}): (action: DocumentEvidenceAction) => boolean {
  return (action) => {
    if (action.sessionId !== input.sessionId || !isDocumentEvidenceAction(action)) return false;
    const state = input.readWorkspace();
    const session = state.sessions[input.sessionId];
    if (!session || !sessionIsLive(session)) return false;
    const current = session.worker ?? session.overview.worker ?? null;
    const sameProducer = current === null || input.producer === null
      ? current === input.producer
      : current.workerGroupId === input.producer.workerGroupId
        && current.entryReference === input.producer.entryReference
        && current.epochReference === input.producer.epochReference;
    if (!sameProducer) return false;
    if ("tabId" in action) {
      const tab = state.tabs[action.tabId];
      if (tab?.kind !== "file" || tab.sessionId !== input.sessionId) return false;
    }
    return input.dispatch(action);
  };
}
