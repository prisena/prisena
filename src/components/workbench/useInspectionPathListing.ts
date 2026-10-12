import { useEffect, useRef } from "react";
import { documentFunctionIsRequestable, useFormatCapabilities } from "../../formats/frontend";
import type { InspectionSessionBinding } from "../../types";
import { MAX_SESSION_OUTLINE_NODES } from "../../workbench/documentState";
import { inspectionRouteKey } from "../../workbench/inspectionRoute";
import type { InspectionOutlineReveal } from "./inspectionOutlineModel";

/**
 * Materialize only the next known branch of a page's path. Outline reveal
 * and breadcrumbs share the same bounded progress rules; Session IO dedupes
 * their requests against its live state and remains the read authority.
 */
export function useInspectionPathListing(
  session: InspectionSessionBinding,
  next: InspectionOutlineReveal["listing"],
  shouldFollow: () => boolean,
): void {
  const formatCapabilities = useFormatCapabilities();
  const intentKey = JSON.stringify([session.tab.tabId, inspectionRouteKey(session.route)]);
  const attemptsRef = useRef({ intentKey, keys: new Set<string>(), retainedNodes: -1 });
  // Evaluate after layout: the Outline may have settled its reveal there.
  useEffect(() => {
    if (attemptsRef.current.intentKey !== intentKey) {
      attemptsRef.current = { intentKey, keys: new Set(), retainedNodes: -1 };
    }
    if (!shouldFollow() || !next) return;
    const attempts = attemptsRef.current;
    const key = JSON.stringify([next.nodeId, next.operation]);
    if (attempts.keys.has(key) || next.retainedNodes <= attempts.retainedNodes
      || attempts.keys.size >= MAX_SESSION_OUTLINE_NODES) return;
    const producer = session.producer ?? session.document.overview.worker ?? null;
    const scoped = producer ? formatCapabilities.forProvider(producer) : formatCapabilities;
    if (!documentFunctionIsRequestable(
      scoped, scoped.frontendModule(session.tab.targetKind), next.operation.functionId,
    )) return;
    attempts.keys.add(key);
    attempts.retainedNodes = next.retainedNodes;
    void session.actions.loadOutlineChildren(next.nodeId);
  });
}
