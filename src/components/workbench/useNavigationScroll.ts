import { useLayoutEffect, type RefObject } from "react";
import { navigationScrollRestoration } from "../../workbench/navigationScroll";
import type { WorkbenchScrollMemory } from "./WorkbenchProjectionContext";

type ScrollMemory = WorkbenchScrollMemory & { intentVersion?(): number };
const SCROLL_KEYS = new Set(["ArrowUp", "ArrowDown", "PageUp", "PageDown", "Home", "End", " "]);

/**
 * Restore only this page's outer scroll surface. Its first child is the stable
 * content wrapper, observed while a short/loading layout cannot reach the
 * saved offset. No timer, polling, SQL cursor or nested table state is involved.
 */
export function useNavigationScroll(
  ref: RefObject<HTMLElement | null>,
  memory: ScrollMemory,
  key: string,
  hidden = false,
): void {
  // Revealing a moved Tab can change owner focus while this exact page stays
  // mounted. Retire the old intent's observer and attach to the new snapshot,
  // using its latest shared offset rather than leaving the page at the top.
  const intentVersion = memory.intentVersion?.();
  useLayoutEffect(() => {
    const element = ref.current;
    if (!element || hidden) return;
    return attachNavigationScroll(element, memory, key, () => ref.current === element);
  }, [hidden, intentVersion, key, memory, ref]);
}


/** The DOM subscription is separate from React so its whole lifetime is testable. */
export function attachNavigationScroll(
  element: HTMLElement,
  memory: ScrollMemory,
  key: string,
  isCurrentElement: () => boolean = () => true,
): () => void {
  const intent = memory.intentVersion?.();
  const saved = memory.read(key);
  let restoring = true;
  let recording = true;
  let disposed = false;
  let observer: ResizeObserver | undefined;
  const stopRestoring = () => {
    restoring = false;
    observer?.disconnect();
  };
  const restore = () => {
    if (!restoring || disposed) return;
    if (!isCurrentElement() || memory.intentVersion?.() !== intent) {
      stopRestoring();
      recording = false;
      return;
    }
    const attempt = navigationScrollRestoration(saved, element.scrollHeight, element.clientHeight);
    element.scrollTop = attempt.top;
    if (attempt.reached && Math.abs(element.scrollTop - attempt.top) < 1) stopRestoring();
  };
  const rememberCurrent = () => {
    const top = element.scrollTop;
    if (Number.isFinite(top) && top >= 0) memory.write(key, top);
  };
  const onScroll = (event: Event) => {
    if (event.target !== element) return;
    // Resize clamping and our own scrollTop assignments also emit scroll.
    // While restoration waits for content, neither may overwrite its saved
    // destination. Reader input below ends that wait before scrolling.
    if (restoring) {
      if (memory.intentVersion?.() !== intent) {
        stopRestoring();
        recording = false;
      }
      return;
    }
    if (recording) rememberCurrent();
  };
  const onReaderInput = () => {
    if (disposed || !isCurrentElement()) return;
    stopRestoring();
    recording = true;
    // Input at the current scroll boundary may produce no scroll event. The
    // visible position is now the reader's choice even when nothing moved.
    rememberCurrent();
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (!event.defaultPrevented && !event.isComposing && SCROLL_KEYS.has(event.key)) onReaderInput();
  };
  element.addEventListener("scroll", onScroll);
  element.addEventListener("wheel", onReaderInput, { passive: true });
  element.addEventListener("touchstart", onReaderInput, { passive: true });
  element.addEventListener("pointerdown", onReaderInput);
  element.addEventListener("keydown", onKeyDown);
  restore();
  const Resize = element.ownerDocument.defaultView?.ResizeObserver;
  if (restoring && Resize) {
    observer = new Resize(restore);
    observer.observe(element);
    if (element.firstElementChild) observer.observe(element.firstElementChild);
  }
  return () => {
    disposed = true;
    stopRestoring();
    element.removeEventListener("scroll", onScroll);
    element.removeEventListener("wheel", onReaderInput);
    element.removeEventListener("touchstart", onReaderInput);
    element.removeEventListener("pointerdown", onReaderInput);
    element.removeEventListener("keydown", onKeyDown);
  };
}
