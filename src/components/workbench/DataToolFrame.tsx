import {
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import { clamp } from "../../shared/math";

const DATA_TOOL_RAIL_WIDTH = {
  minimum: 220,
  default: 280,
  maximum: 420,
} as const;
const DATA_TOOL_CONTENT_MINIMUM = 180;
const DATA_TOOL_SEPARATOR_WIDTH = 7;

interface DataToolRailPointerResizeOptions {
  readonly target: EventTarget;
  readonly pointerId: number;
  readonly startX: number;
  readonly startWidth: number;
  readonly onWidth: (width: number) => void;
}

/**
 * Tracks a rail drag outside the narrow separator hit target.
 *
 * Embedded browser surfaces do not consistently keep pointer capture once the
 * cursor leaves a narrow sash, so the gesture follows the same window-listener
 * pattern as the workbench dock and workspace dividers. The returned cleanup
 * is idempotent so React can also stop an in-flight gesture when the frame
 * unmounts.
 */
function beginDataToolRailPointerResize({
  target,
  pointerId,
  startX,
  startWidth,
  onWidth,
}: DataToolRailPointerResizeOptions): () => void {
  let active = true;

  function handleMove(event: Event) {
    const pointerEvent = event as PointerEvent;
    if (pointerEvent.pointerId !== pointerId) return;
    onWidth(startWidth + pointerEvent.clientX - startX);
  }

  function handleEnd(event: Event) {
    const pointerEvent = event as PointerEvent;
    if (pointerEvent.pointerId !== pointerId) return;
    cleanup();
  }

  function cleanup() {
    if (!active) return;
    active = false;
    target.removeEventListener("pointermove", handleMove);
    target.removeEventListener("pointerup", handleEnd);
    target.removeEventListener("pointercancel", handleEnd);
  }

  target.addEventListener("pointermove", handleMove);
  target.addEventListener("pointerup", handleEnd);
  target.addEventListener("pointercancel", handleEnd);
  return cleanup;
}

/**
 * Shared presentation frame for data Tool Views.
 *
 * Preview and Run Result retain separate public ownership modules; this frame
 * owns only their common responsive surface and accessible rail resizing.
 */
export function DataToolFrame({
  rail,
  resizeLabel,
  children,
}: {
  rail: ReactNode;
  resizeLabel: string;
  children: ReactNode;
}) {
  const [railWidth, setRailWidth] = useState<number>(
    DATA_TOOL_RAIL_WIDTH.default,
  );
  const [maximumRailWidth, setMaximumRailWidth] = useState<number>(
    DATA_TOOL_RAIL_WIDTH.maximum,
  );
  const frameRef = useRef<HTMLDivElement>(null);
  const resizeCleanupRef = useRef<(() => void) | null>(null);
  const setWidth = (next: number) => setRailWidth(clamp(
    Math.round(next),
    DATA_TOOL_RAIL_WIDTH.minimum,
    maximumRailWidth,
  ));

  useEffect(() => {
    const frame = frameRef.current;
    if (!frame || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(([entry]) => {
      if (!entry) return;
      const nextMaximum = clamp(
        Math.floor(
          entry.contentRect.width
          - DATA_TOOL_SEPARATOR_WIDTH
          - DATA_TOOL_CONTENT_MINIMUM,
        ),
        DATA_TOOL_RAIL_WIDTH.minimum,
        DATA_TOOL_RAIL_WIDTH.maximum,
      );
      setMaximumRailWidth(nextMaximum);
      setRailWidth((current) => clamp(
        current,
        DATA_TOOL_RAIL_WIDTH.minimum,
        nextMaximum,
      ));
    });
    observer.observe(frame);
    return () => observer.disconnect();
  }, []);

  useEffect(() => () => {
    resizeCleanupRef.current?.();
    resizeCleanupRef.current = null;
  }, []);

  return (
    <div
      ref={frameRef}
      className="data-tool-view__frame data-tool-frame"
      data-rail-width={railWidth}
      style={{
        "--data-tool-rail-width": `${railWidth}px`,
      } as CSSProperties}
    >
      <div className="data-tool-frame__rail">{rail}</div>
      <div
        className="data-tool-frame__separator"
        role="separator"
        aria-label={resizeLabel}
        aria-orientation="vertical"
        aria-valuemin={DATA_TOOL_RAIL_WIDTH.minimum}
        aria-valuemax={maximumRailWidth}
        aria-valuenow={railWidth}
        tabIndex={0}
        onDoubleClick={() => setWidth(DATA_TOOL_RAIL_WIDTH.default)}
        onPointerDown={(event) => {
          if (event.button !== 0) return;
          event.preventDefault();
          resizeCleanupRef.current?.();
          resizeCleanupRef.current = beginDataToolRailPointerResize({
            target: window,
            pointerId: event.pointerId,
            startX: event.clientX,
            startWidth: railWidth,
            onWidth: setWidth,
          });
        }}
        onKeyDown={(event) => {
          const next = dataToolRailWidthForKey(
            railWidth,
            event.key,
            event.shiftKey,
          );
          if (next === null) return;
          event.preventDefault();
          event.stopPropagation();
          setWidth(next);
        }}
      >
        <span aria-hidden="true" />
      </div>
      <div className="data-tool-frame__content">{children}</div>
    </div>
  );
}

/** Pure keyboard projection shared by the DOM adapter and focused tests. */
function dataToolRailWidthForKey(
  current: number,
  key: KeyboardEvent["key"] | string,
  coarse = false,
): number | null {
  const step = coarse ? 40 : 12;
  let next: number | null = null;
  if (key === "ArrowLeft") next = current - step;
  if (key === "ArrowRight") next = current + step;
  if (key === "Home") next = DATA_TOOL_RAIL_WIDTH.minimum;
  if (key === "End") next = DATA_TOOL_RAIL_WIDTH.maximum;
  return next === null
    ? null
    : clamp(
        Math.round(next),
        DATA_TOOL_RAIL_WIDTH.minimum,
        DATA_TOOL_RAIL_WIDTH.maximum,
      );
}
