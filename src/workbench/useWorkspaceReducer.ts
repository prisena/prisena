import { createPluginRetentionRecorder } from "./pluginRetention";
import { useCallback, useEffect, useReducer, useRef, useState } from "react";
import type { BrowserMockSeededRun } from "../api/browserFixtures";
import { QueryFailedWithEvidence } from "../api/queryOperation";
import type { DocumentOverview, QueryRun } from "../types";
import { operationFailureFromError } from "../api/operationFailure";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
  type SeededRun,
} from "./workspaceReducer";
import type { InspectorWorkspaceState } from "./workspaceState";
import { WorkbenchPluginLifetimes } from "./pluginLifetimeScope";

export type WorkspaceDispatch = (action: InspectorWorkspaceAction) => boolean;

/** A Run the Browser Mock seeds, settled as `executeSessionQuery` settles a Query. */
export function seededRunOf({ input, runId, settled }: BrowserMockSeededRun): SeededRun {
  return settled instanceof QueryFailedWithEvidence
    ? { input, runId, failure: operationFailureFromError(settled), evidence: settled.evidence }
    : { input, runId, query: settled };
}

/**
 * Keeps the reducer as the only admission authority while making an accepted
 * transition visible synchronously to later callbacks in the same React batch.
 */
export function useWorkspaceReducer(
  initialOverview: DocumentOverview | null = null,
  initialRun?: QueryRun,
  furtherRuns: readonly BrowserMockSeededRun[] = [],
) {
  const [workspace, reactDispatch] = useReducer(
    inspectorWorkspaceReducer,
    { initialOverview, initialRun, furtherRuns },
    (seed) => createInspectorWorkspaceState(seed.initialOverview, seed.initialRun, seed.furtherRuns.map(seededRunOf), new Date().toISOString()),
  );
  const workspaceRef = useRef(workspace);
  workspaceRef.current = workspace;
  const [recordRetention] = useState(() => createPluginRetentionRecorder());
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
    recordRetention(action.type, result.state, lifetimes.activeLeaseCount);
    reactDispatch(action);
    return true;
  }, [lifetimes, recordRetention]);

  return { workspace, workspaceRef, dispatch, lifetimes };
}

export function reduceWorkspaceAction(
  state: InspectorWorkspaceState,
  action: InspectorWorkspaceAction,
): { accepted: boolean; state: InspectorWorkspaceState } {
  const next = inspectorWorkspaceReducer(state, action);
  return { accepted: next !== state, state: next };
}
