import type { WorkerPresentationBinding } from "../types";
import type { InspectorWorkspaceAction } from "./workspaceReducer";
import { sessionIsLive, type InspectorWorkspaceState } from "./workspaceState";
import type { WorkspaceDispatch } from "./useWorkspaceReducer";

const PARQUET_EVIDENCE_ACTION = /^metadata\/(?:row-groups|column-chunks|outline-column-chunks|pages|outline-pages)-(?:started|loaded|failed)$/;
const PARQUET_DETAIL_ACTION = /^page-detail\/(?:started|loaded|failed)$/;

/**
 * Host-owned Module: a plugin's Parquet-structure callback can publish only
 * the Parquet level actions of its own producer Session. The action names are
 * Parquet page structure until the Inspection Document replaces them.
 */
export function createParquetActionPublisher(input: {
  readonly sessionId: string;
  readonly producer: WorkerPresentationBinding | null;
  readonly readWorkspace: () => InspectorWorkspaceState;
  readonly dispatch: WorkspaceDispatch;
}): WorkspaceDispatch {
  return (action: InspectorWorkspaceAction) => {
    if (!("sessionId" in action) || action.sessionId !== input.sessionId) return false;
    const detail = PARQUET_DETAIL_ACTION.test(action.type);
    if (!detail && !PARQUET_EVIDENCE_ACTION.test(action.type)) return false;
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
    if (detail) {
      if (!("tabId" in action) || typeof action.tabId !== "string") return false;
      const tab = state.tabs[action.tabId];
      if (tab?.kind !== "file" || tab.sessionId !== input.sessionId) return false;
    }
    return input.dispatch(action);
  };
}
