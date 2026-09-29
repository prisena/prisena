// PROTOTYPE / THROWAWAY. How much evidence one variant puts in view: the fact
// rows and metric tiles, and the table rows, that are wholly visible in the
// page's scroll viewport right now. Recounted on scroll, resize and any change
// to the page, so the number follows the reader.
import { useEffect, useState, type RefObject } from "react";

export interface EvidenceInView {
  readonly facts: number;
  readonly tableRows: number;
}

const FACTS = ".structure-ledger__row, .kpi";
const TABLE_ROWS = '.virtual-table__row[role="row"], [data-table-row]';

/** Wholly visible top to bottom, and at least partly across: a wide table scrolls sideways. */
function wholly(inner: DOMRect, outer: DOMRect): boolean {
  return inner.height > 0 && inner.top >= outer.top - 1 && inner.bottom <= outer.bottom + 1
    && inner.right > outer.left && inner.left < outer.right;
}

export function useEvidenceInView(scroll: RefObject<HTMLElement | null>, resetKey: string): EvidenceInView {
  const [count, setCount] = useState<EvidenceInView>({ facts: 0, tableRows: 0 });
  useEffect(() => {
    const root = scroll.current;
    if (root === null) return undefined;
    let frame = 0;
    const measure = () => {
      frame = 0;
      const box = root.getBoundingClientRect();
      let facts = 0;
      for (const element of root.querySelectorAll<HTMLElement>(FACTS)) {
        if (wholly(element.getBoundingClientRect(), box)) facts += 1;
      }
      let tableRows = 0;
      for (const element of root.querySelectorAll<HTMLElement>(TABLE_ROWS)) {
        const rect = element.getBoundingClientRect();
        // A virtual table renders a few rows past its own viewport; only the
        // ones inside both that viewport and the page's count.
        const viewport = element.closest(".virtual-table__viewport");
        if (wholly(rect, box) && (viewport === null || wholly(rect, viewport.getBoundingClientRect()))) tableRows += 1;
      }
      setCount((previous) => (previous.facts === facts && previous.tableRows === tableRows ? previous : { facts, tableRows }));
    };
    const schedule = () => { if (frame === 0) frame = requestAnimationFrame(measure); };
    root.addEventListener("scroll", schedule, { passive: true });
    const resizes = new ResizeObserver(schedule);
    resizes.observe(root);
    const mutations = new MutationObserver(schedule);
    mutations.observe(root, { subtree: true, childList: true, attributes: true, attributeFilter: ["class", "style"] });
    schedule();
    return () => {
      root.removeEventListener("scroll", schedule);
      resizes.disconnect();
      mutations.disconnect();
      if (frame !== 0) cancelAnimationFrame(frame);
    };
  }, [resetKey, scroll]);
  return count;
}
