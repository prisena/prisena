import {
  createContext,
  useCallback,
  useContext,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import type { PlanRepresentation } from "./planModel";
import type {
  PlanArtifact,
  PlanProjectionNode,
  QueryResult,
} from "../../types";
import {
  operatorProjection,
  selectedPlanProjectionNode,
  selectedPlanRepresentation,
} from "./planModel";

export interface PlanInspectorProjection {
  readonly runId: string;
  readonly mode: "inspect" | "phasePair";
  readonly artifactId: string | null;
  readonly nodeId: string | null;
  readonly representation: PlanRepresentation;
}

export interface ResolvedPlanInspector {
  readonly artifact: PlanArtifact;
  readonly node: PlanProjectionNode | null;
}

interface PlanInspectorProjectionStore {
  readonly byTabId: ReadonlyMap<string, PlanInspectorProjection>;
  publish(tabId: string, projection: PlanInspectorProjection | null): void;
}

const PlanInspectorProjectionContext = createContext<
  PlanInspectorProjectionStore | null
>(null);

export function PlanInspectorProjectionProvider({
  children,
}: {
  children: ReactNode;
}) {
  const [byTabId, setByTabId] = useState<ReadonlyMap<
    string,
    PlanInspectorProjection
  >>(() => new Map());
  const publish = useCallback((
    tabId: string,
    projection: PlanInspectorProjection | null,
  ) => {
    setByTabId((current) => {
      const previous = current.get(tabId) ?? null;
      if (sameProjection(previous, projection)) return current;
      const next = new Map(current);
      if (projection) next.set(tabId, projection);
      else next.delete(tabId);
      return next;
    });
  }, []);
  const value = useMemo(
    () => ({ byTabId, publish }),
    [byTabId, publish],
  );
  return (
    <PlanInspectorProjectionContext.Provider value={value}>
      {children}
    </PlanInspectorProjectionContext.Provider>
  );
}

export function usePlanInspectorPublisher() {
  return useContext(PlanInspectorProjectionContext)?.publish ?? null;
}

export function usePlanInspectorProjection(tabId: string | null) {
  const store = useContext(PlanInspectorProjectionContext);
  return tabId && store ? store.byTabId.get(tabId) ?? null : null;
}

/**
 * Resolves ephemeral selection IDs back through one immutable Run snapshot.
 * A selection is an atomic, Artifact-scoped tuple: a stale Run or unknown
 * Artifact discards the whole tuple so a coincidentally equal Node ID can
 * never migrate across Runs or Artifacts.
 */
export function resolvePlanInspectorEvidence(
  query: QueryResult,
  selection: PlanInspectorProjection | null,
): ResolvedPlanInspector | null {
  if (selection?.mode === "phasePair") return null;
  const artifacts = [...query.planEvidence.artifacts].sort(
    (left, right) => left.phase.order - right.phase.order,
  );
  const preferred = artifacts.find(
    (artifact) => artifact.phase.nativeId === "physical.executed",
  ) ?? [...artifacts].reverse().find(
    (artifact) => artifact.executionBinding === "sameExecutionInstance",
  ) ?? artifacts.at(-1) ?? null;
  if (!preferred) return null;

  const selectedArtifact = selection?.artifactId
    ? artifacts.find((artifact) => artifact.artifactId === selection.artifactId)
      ?? null
    : null;
  const trusted = Boolean(
    selection
    && selection.runId === query.runId
    && selection.mode === "inspect"
    && selectedArtifact,
  );
  const artifact = trusted && selectedArtifact ? selectedArtifact : preferred;
  const representation = trusted && selection
    ? selection.representation
    : selectedPlanRepresentation(artifact, new Map());
  if (representation === "raw") return null;

  if (trusted && selection?.nodeId) {
    const node = operatorProjection(artifact)?.nodes.find(
      (candidate) => candidate.id === selection.nodeId,
    ) ?? null;
    return { artifact, node };
  }
  return {
    artifact,
    node: selectedPlanProjectionNode(artifact, new Map()),
  };
}

function sameProjection(
  left: PlanInspectorProjection | null,
  right: PlanInspectorProjection | null,
): boolean {
  return left === right || Boolean(
    left
    && right
    && left.runId === right.runId
    && left.mode === right.mode
    && left.artifactId === right.artifactId
    && left.nodeId === right.nodeId
    && left.representation === right.representation,
  );
}
