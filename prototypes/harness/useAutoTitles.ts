import { useEffect } from "react";

const MANAGED = "data-harness-title";

/**
 * Give every clipped identity string a hover recovery.
 *
 * All thirteen prototypes style `text-overflow: ellipsis` on the strings that
 * identify a row — file names, exact type tokens, operator names — and not one
 * of them sets `title`. That is only cosmetic until the clipped strings differ
 * *inside* the clipped region: sidebar-workbench shows three
 * `*_tripdata_*.parquet` fixtures that are distinguishable only by the part
 * that gets cut, and storage-semantic-glyphs deliberately authors Paimon and
 * Arrow type tokens too long to fit and then clips them silently.
 *
 * This lives in the harness rather than at each call site so that no prototype
 * has to remember it and prototype fourteen inherits it. It is presentation
 * only — it never changes what is drawn, just what a hover can recover — and it
 * yields to any `title` or `aria-label` the prototype set itself.
 */
export function useAutoTitles(): void {
  useEffect(() => {
    if (!import.meta.env.DEV) {
      return;
    }

    let pending = 0;

    const sync = (): void => {
      pending = 0;
      for (const element of document.body.querySelectorAll<HTMLElement>("*")) {
        const managed = element.hasAttribute(MANAGED);
        // Never overwrite a name the prototype chose for itself.
        if ((element.title && !managed) || element.getAttribute("aria-label")) {
          continue;
        }

        const clipped =
          getComputedStyle(element).textOverflow === "ellipsis" &&
          element.scrollWidth > element.clientWidth + 1;
        const text = clipped ? (element.textContent ?? "").trim() : "";

        if (text) {
          if (element.title !== text) {
            element.title = text;
            element.setAttribute(MANAGED, "");
          }
        } else if (managed) {
          element.removeAttribute("title");
          element.removeAttribute(MANAGED);
        }
      }
    };

    const schedule = (): void => {
      // Coalesce bursts of mutations into one pass; the densest prototype is
      // ~3.5k nodes and this reads layout for each of them.
      //
      // A timeout rather than requestAnimationFrame: rAF does not run while the
      // document is hidden, so a reviewer who switched away and came back would
      // find the recoveries missing until something else happened to mutate the
      // DOM.
      pending ||= window.setTimeout(sync, 0);
    };

    // `title` and the marker attribute are deliberately outside the filter, so
    // writing them cannot re-trigger this observer.
    const mutations = new MutationObserver(schedule);
    mutations.observe(document.body, {
      subtree: true,
      childList: true,
      characterData: true,
      attributes: true,
      attributeFilter: ["class", "style", "hidden"],
    });

    const resizes = new ResizeObserver(schedule);
    resizes.observe(document.documentElement);
    resizes.observe(document.body);

    // The first pass lands before the codicon webfont has swapped in, when
    // nothing overflows yet. A font swap mutates no node and resizes no
    // container the observers above are watching, so without this the pass that
    // matters never runs.
    let cancelled = false;
    void document.fonts.ready.then(() => {
      if (!cancelled) {
        schedule();
      }
    });

    window.addEventListener("resize", schedule);
    schedule();

    return () => {
      cancelled = true;
      mutations.disconnect();
      resizes.disconnect();
      window.removeEventListener("resize", schedule);
      if (pending) {
        window.clearTimeout(pending);
      }
      for (const element of document.body.querySelectorAll<HTMLElement>(`[${MANAGED}]`)) {
        element.removeAttribute("title");
        element.removeAttribute(MANAGED);
      }
    };
  }, []);
}
