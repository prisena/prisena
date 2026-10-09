import type {
  PointerEvent as ReactPointerEvent,
  RefObject,
} from "react";
import { useI18n } from "../../i18n";
import { clamp } from "../../shared/math";
import type { WorkspaceSplitNode } from "../../types";
import { SPLIT_GUTTER, splitRatioBounds } from "../../workbench/layoutTree";
import { beginSashDrag } from "./sashDrag";

/**
 * The divider between an Editor Split's two sides, as a Code-OSS grid sash
 * between Editor Groups (ADR-0174): it follows the pointer from where the
 * drag began, stops only where a side would fall below its Editor Groups'
 * minimum, and a double-click shares the Split evenly.
 */
export function WorkspaceDivider({
  node,
  containerRef,
  extent,
  onChange,
}: {
  node: Extract<WorkspaceSplitNode, { kind: "split" }>;
  containerRef: RefObject<HTMLDivElement | null>;
  /** The Split container's length along its axis, as last observed. */
  extent: number;
  onChange(ratio: number): void;
}) {
  const { t } = useI18n();
  const { orientation, ratio } = node;
  const axis = orientation === "vertical" ? "x" : "y";
  const measured = (): number => {
    const bounds = containerRef.current?.getBoundingClientRect();
    if (!bounds) return extent;
    return orientation === "vertical" ? bounds.width : bounds.height;
  };
  /** `next` within this container's bounds, or nothing when it has none. */
  const bounded = (next: number, size: number): number | null => {
    const bounds = splitRatioBounds(node, size);
    return bounds ? clamp(next, bounds.minimum, bounds.maximum) : null;
  };
  const change = (next: number, size = measured()) => {
    const share = bounded(next, size);
    if (share !== null) onChange(share);
  };
  const ariaBounds = splitRatioBounds(node, extent);
  const onPointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    const size = measured();
    const room = size - SPLIT_GUTTER;
    if (room <= 0) return;
    beginSashDrag({
      pointerId: event.pointerId,
      start: axis === "x" ? event.clientX : event.clientY,
      axis,
      sash: event.currentTarget,
      onMove: (delta) => change(ratio + (delta / room) * 100, size),
    });
  };
  return (
    <div
      className={`workspace-split-divider is-${orientation}`}
      role="separator"
      aria-label={t("workspace.resizePanes")}
      aria-orientation={orientation === "vertical" ? "vertical" : "horizontal"}
      aria-valuemin={Math.round(ariaBounds?.minimum ?? ratio)}
      aria-valuemax={Math.round(ariaBounds?.maximum ?? ratio)}
      aria-valuenow={Math.round(ratio)}
      tabIndex={0}
      onPointerDown={onPointerDown}
      onDoubleClick={() => change(50)}
      onKeyDown={(event) => {
        const decrement = orientation === "vertical" ? "ArrowLeft" : "ArrowUp";
        const increment = orientation === "vertical" ? "ArrowRight" : "ArrowDown";
        const size = measured();
        if (event.key === "Home" || event.key === "End") {
          event.preventDefault();
          change(event.key === "Home" ? 0 : 100, size);
          return;
        }
        if (event.key !== decrement && event.key !== increment) return;
        event.preventDefault();
        change(ratio + (event.key === increment ? 5 : -5), size);
      }}
    >
      <span />
    </div>
  );
}
