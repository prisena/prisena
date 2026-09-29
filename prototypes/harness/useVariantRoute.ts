import { useCallback, useEffect, useState } from "react";
import type { PrototypeVariant } from "../PrototypeSwitcher";

// Bare ArrowLeft/ArrowRight used to cycle variants, which put the switcher in
// direct competition with every prototype that gives arrow keys their own
// meaning — trees, rails, tablists, the plan map. Each prototype kept them
// apart with its own copy of a guard that tested
// `closest("input, textarea, select, button, [contenteditable='true']")`.
// Counting `button` as a text field meant the chord died the moment any button
// held focus, and in settings-page the same list was reused for Escape, so the
// window stopped closing once the TOC had focus.
//
// A modifier chord cannot collide with a prototype's own arrow keys, so the
// guard is only responsible for real text entry.
const CHORD_HINT = "Alt+← / Alt+→";

function isTextEntry(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) {
    return false;
  }
  return Boolean(target.closest("input, textarea, select, [contenteditable='true']"));
}

export interface VariantRoute<Key extends string> {
  variant: Key;
  selected: PrototypeVariant<Key>;
  select(key: Key): void;
  cycle(delta: number): void;
}

export const VARIANT_CHORD_HINT = CHORD_HINT;

/**
 * Own the `?variant=` route for one prototype: read it, write it, cycle it, and
 * keep it in step with browser history.
 *
 * Every prototype used to carry its own copy of this — same reader, same
 * `replaceState`, same modulo cycle, same keydown effect — which is why one bad
 * guard reached seven of them.
 */
export function useVariantRoute<Key extends string>(
  variants: ReadonlyArray<PrototypeVariant<Key>>,
): VariantRoute<Key> {
  const read = useCallback((): Key => {
    const candidate = new URLSearchParams(window.location.search).get("variant")?.toUpperCase();
    return (variants.find((item) => item.key === candidate) ?? variants[0]).key;
  }, [variants]);

  const [variant, setVariant] = useState<Key>(read);

  const select = useCallback((key: Key) => {
    const url = new URL(window.location.href);
    url.searchParams.set("variant", key);
    window.history.replaceState(null, "", url);
    setVariant(key);
    window.scrollTo({ top: 0, left: 0 });
  }, []);

  const cycle = useCallback(
    (delta: number) => {
      const index = variants.findIndex((item) => item.key === variant);
      select(variants[(index + delta + variants.length) % variants.length].key);
    },
    [select, variant, variants],
  );

  useEffect(() => {
    const onPopState = (): void => setVariant(read());
    const onKeyDown = (event: KeyboardEvent): void => {
      if (!event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) {
        return;
      }
      if (isTextEntry(event.target)) {
        return;
      }
      if (event.key === "ArrowLeft") {
        event.preventDefault();
        cycle(-1);
      }
      if (event.key === "ArrowRight") {
        event.preventDefault();
        cycle(1);
      }
    };

    window.addEventListener("popstate", onPopState);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("popstate", onPopState);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [cycle, read]);

  return {
    variant,
    selected: variants.find((item) => item.key === variant) ?? variants[0],
    select,
    cycle,
  };
}
