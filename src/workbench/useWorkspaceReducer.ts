import { useCallback, useEffect, useReducer, useRef, useState } from "react";
import type { InspectorData, RetainedRun } from "../types";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
} from "./workspaceReducer";
import type { InspectorWorkspaceState } from "./workspaceState";
import { WorkbenchPluginLifetimes } from "./pluginLifetimeScope";

export type WorkspaceDispatch = (action: InspectorWorkspaceAction) => boolean;

/**
 * Keeps the reducer as the only admission authority while making an accepted
 * transition visible synchronously to later callbacks in the same React batch.
 */
export function useWorkspaceReducer(initialData: InspectorData, initialRun?: RetainedRun) {
  const [workspace, reactDispatch] = useReducer(
    inspectorWorkspaceReducer,
    { initialData, initialRun },
    (seed) => createInspectorWorkspaceState(seed.initialData, seed.initialRun),
  );
  const workspaceRef = useRef(workspace);
  workspaceRef.current = workspace;
  const [lifetimes] = useState(() => new WorkbenchPluginLifetimes(() => workspaceRef.current));
  useEffect(() => {
    lifetimes.activate();
    return () => lifetimes.deactivate();
  }, [lifetimes]);

  const dispatch = useCallback<WorkspaceDispatch>((action) => {
    const result = reduceWorkspaceAction(workspaceRef.current, action);
    if (!result.accepted) return false;
    workspaceRef.current = result.state;
    lifetimes.reconcile();
    reactDispatch(action);
    return true;
  }, [lifetimes]);

  return { workspace, workspaceRef, dispatch, lifetimes };
}

export function reduceWorkspaceAction(
  state: InspectorWorkspaceState,
  action: InspectorWorkspaceAction,
): { accepted: boolean; state: InspectorWorkspaceState } {
  const next = inspectorWorkspaceReducer(state, action);
  return { accepted: next !== state, state: next };
}
