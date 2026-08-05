import { useCallback, useReducer, useRef } from "react";
import type { InspectorData } from "../types";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
} from "./workspaceReducer";
import type { InspectorWorkspaceState } from "./workspaceState";

export type WorkspaceDispatch = (action: InspectorWorkspaceAction) => boolean;

/**
 * Keeps the reducer as the only admission authority while making an accepted
 * transition visible synchronously to later callbacks in the same React batch.
 */
export function useWorkspaceReducer(initialData: InspectorData) {
  const [workspace, reactDispatch] = useReducer(
    inspectorWorkspaceReducer,
    initialData,
    createInspectorWorkspaceState,
  );
  const workspaceRef = useRef(workspace);
  workspaceRef.current = workspace;

  const dispatch = useCallback<WorkspaceDispatch>((action) => {
    const result = reduceWorkspaceAction(workspaceRef.current, action);
    if (!result.accepted) return false;
    workspaceRef.current = result.state;
    reactDispatch(action);
    return true;
  }, []);

  return { workspace, workspaceRef, dispatch };
}

export function reduceWorkspaceAction(
  state: InspectorWorkspaceState,
  action: InspectorWorkspaceAction,
): { accepted: boolean; state: InspectorWorkspaceState } {
  const next = inspectorWorkspaceReducer(state, action);
  return { accepted: next !== state, state: next };
}
