import { useLayoutEffect, useState, type RefObject } from "react";

export interface ObservedSize {
  width: number;
  height: number;
}

export function useObservedSize(
  ref: RefObject<HTMLElement | null>,
  {
    enabled = true,
    fallback = { width: 0, height: 0 },
  }: {
    enabled?: boolean;
    fallback?: ObservedSize;
  } = {},
): ObservedSize {
  const [size, setSize] = useState(fallback);

  useLayoutEffect(() => {
    const element = ref.current;
    if (!enabled || !element) return;
    const update = () => {
      const next = {
        width: Math.max(0, Math.round(element.clientWidth)),
        height: Math.max(1, Math.round(element.clientHeight)),
      };
      setSize((current) => (
        current.width === next.width && current.height === next.height
          ? current
          : next
      ));
    };
    update();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(update);
    observer.observe(element);
    return () => observer.disconnect();
  }, [enabled, ref]);

  return enabled ? size : fallback;
}
