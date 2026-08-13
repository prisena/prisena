import type {
  PointerEvent as ReactPointerEvent,
  RefObject,
} from "react";
import { useI18n } from "../../i18n";

export function WorkspaceDivider({
  orientation,
  ratio,
  containerRef,
  onChange,
}: {
  orientation: "horizontal" | "vertical";
  ratio: number;
  containerRef: RefObject<HTMLDivElement | null>;
  onChange(ratio: number): void;
}) {
  const { t } = useI18n();
  const onPointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    const pointerId = event.pointerId;
    const handleMove = (pointerEvent: PointerEvent) => {
      if (pointerEvent.pointerId !== pointerId || !containerRef.current) return;
      const bounds = containerRef.current.getBoundingClientRect();
      const raw = orientation === "vertical"
        ? ((pointerEvent.clientX - bounds.left) / bounds.width) * 100
        : ((pointerEvent.clientY - bounds.top) / bounds.height) * 100;
      onChange(raw);
    };
    const cleanup = () => {
      window.removeEventListener("pointermove", handleMove);
      window.removeEventListener("pointerup", cleanup);
      window.removeEventListener("pointercancel", cleanup);
    };
    window.addEventListener("pointermove", handleMove);
    window.addEventListener("pointerup", cleanup);
    window.addEventListener("pointercancel", cleanup);
  };
  return (
    <div
      className={`workspace-split-divider is-${orientation}`}
      role="separator"
      aria-label={t("workspace.resizePanes")}
      aria-orientation={orientation === "vertical" ? "vertical" : "horizontal"}
      aria-valuemin={10}
      aria-valuemax={90}
      aria-valuenow={ratio}
      tabIndex={0}
      onPointerDown={onPointerDown}
      onKeyDown={(event) => {
        const decrement = orientation === "vertical" ? "ArrowLeft" : "ArrowUp";
        const increment = orientation === "vertical" ? "ArrowRight" : "ArrowDown";
        if (event.key !== decrement && event.key !== increment) return;
        event.preventDefault();
        onChange(ratio + (event.key === increment ? 5 : -5));
      }}
    >
      <span />
    </div>
  );
}
