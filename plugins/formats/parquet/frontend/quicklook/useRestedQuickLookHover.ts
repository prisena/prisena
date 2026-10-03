import { useCallback, useEffect, useRef } from "react";
import { QUICK_LOOK_HOVER_REST_MS } from "./quickLookPointer";

/**
 * Report only the Quick Look node on which the pointer or focus has rested.
 *
 * A Quick Look picture updates its own compositor-only rings immediately, but
 * its Tab owns the hover shared with Outline. Reporting every crossed node
 * would re-render the whole Workbench, so both picture implementations cross
 * this one interface instead of each maintaining its own timer protocol.
 */
export function useRestedQuickLookHover(
  hoverKey: string | null,
  onHover: (key: string | null) => void,
): (key: string | null) => void {
  const onHoverRef = useRef(onHover);
  const sentRef = useRef<string | null>(hoverKey);
  const pendingRef = useRef<string | null>(null);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    onHoverRef.current = onHover;
  }, [onHover]);

  useEffect(() => {
    sentRef.current = hoverKey;
  }, [hoverKey]);

  useEffect(() => () => {
    if (timerRef.current !== null) clearTimeout(timerRef.current);
  }, []);

  return useCallback((key: string | null) => {
    pendingRef.current = key;
    if (timerRef.current !== null) clearTimeout(timerRef.current);
    timerRef.current = setTimeout(() => {
      timerRef.current = null;
      const next = pendingRef.current;
      if (next === sentRef.current) return;
      sentRef.current = next;
      onHoverRef.current(next);
    }, QUICK_LOOK_HOVER_REST_MS);
  }, []);
}
