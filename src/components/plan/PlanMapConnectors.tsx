import type { PlanMapConnector } from "./planMapModel";
import { connectorX, connectorY } from "./planMapViewGeometry";
import { cx } from "../../shared/classNames";

export function PlanMapConnectors({
  connectors,
  selectedPathNodeIds,
  scale,
  rowHeight,
  nodeHeight,
  totalHeight,
}: {
  connectors: readonly PlanMapConnector[];
  selectedPathNodeIds: ReadonlySet<string>;
  scale: number;
  rowHeight: number;
  nodeHeight: number;
  totalHeight: number;
}) {
  if (connectors.length === 0) return null;
  return (
    <svg
      className="plan-map-connectors"
      width="100%"
      height={totalHeight}
      aria-hidden="true"
      style={{ height: totalHeight }}
    >
      {connectors.map((connector) => {
        const sourceX = connectorX(connector.sourceDepth, scale);
        const targetX = connectorX(connector.targetDepth, scale);
        const sourceY = connectorY(connector.sourceIndex, rowHeight, nodeHeight);
        const targetY = connectorY(connector.targetIndex, rowHeight, nodeHeight);
        return (
          <path
            className={cx(
              "plan-map-connector",
              selectedPathNodeIds.has(connector.targetId) && "is-selected-path",
            )}
            d={`M ${sourceX} ${sourceY} V ${targetY} H ${targetX}`}
            data-plan-edge={`${connector.sourceId}->${connector.targetId}`}
            key={connector.targetId}
          />
        );
      })}
    </svg>
  );
}
