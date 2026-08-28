import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import { PrototypeSwitcher, type PrototypeVariant } from "../PrototypeSwitcher";
import { useAutoTitles } from "./useAutoTitles";
import { useVariantRoute } from "./useVariantRoute";
import "./harness.css";

export type SurfaceTone = "light" | "dark";

export interface SurfaceToneControl {
  tone: SurfaceTone;
  setTone(tone: SurfaceTone): void;
  toggleTone(): void;
}

const ToneContext = createContext<SurfaceToneControl | null>(null);

/**
 * Read and drive the page's surface tone.
 *
 * Tone used to be component-local state in every prototype that had it, so a
 * "Light" button flipped one panel while `body { background: #0e1014 }` kept
 * the page dark around it. Every light specimen was therefore judged as a
 * bright island inside a dark surround — simultaneous contrast, on prototypes
 * whose entire subject is which colour means what. Hoisting tone to the
 * document is the whole point: the light halves of these palettes already
 * existed in the fixtures and had never been seen on a light page.
 */
export function useSurfaceTone(): SurfaceToneControl {
  const value = useContext(ToneContext);
  if (!value) {
    throw new Error("useSurfaceTone must be called inside <PrototypeHarness>");
  }
  return value;
}

function initialTone(preferred: SurfaceTone | undefined): SurfaceTone {
  if (preferred) {
    return preferred;
  }
  return window.matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";
}

/**
 * Page-level tone and the baseline interaction rules, without a variant route.
 *
 * `icon-glass` is the one prototype with nothing to switch between, so it takes
 * this directly rather than being given an invented single variant.
 */
export function PrototypeBaseline({
  defaultTone,
  children,
}: {
  /** Omit to follow the reviewer's OS appearance. */
  defaultTone?: SurfaceTone;
  children: ReactNode;
}): ReactNode {
  const [tone, setTone] = useState<SurfaceTone>(() => initialTone(defaultTone));

  useEffect(() => {
    const root = document.documentElement;
    root.dataset.prototypeTone = tone;
    return () => {
      delete root.dataset.prototypeTone;
    };
  }, [tone]);

  useAutoTitles();

  const toggleTone = useCallback(() => {
    setTone((current) => (current === "dark" ? "light" : "dark"));
  }, []);

  const toneControl = useMemo<SurfaceToneControl>(
    () => ({ tone, setTone, toggleTone }),
    [toggleTone, tone],
  );

  return <ToneContext.Provider value={toneControl}>{children}</ToneContext.Provider>;
}

/**
 * The shared shell every throwaway prototype with variants mounts inside.
 *
 * It owns the three things no prototype meant to design and all thirteen had to
 * re-decide: the `?variant=` route and its keyboard chord, the page-level
 * surface tone, and the baseline interaction rules (focus ring, clipped-text
 * recovery) that live in `harness.css` and `useAutoTitles`.
 */
export function PrototypeHarness<Key extends string>({
  variants,
  defaultTone,
  switcherClassName,
  children,
}: {
  variants: ReadonlyArray<PrototypeVariant<Key>>;
  /** Omit to follow the reviewer's OS appearance. */
  defaultTone?: SurfaceTone;
  switcherClassName?: string;
  children(variant: Key): ReactNode;
}): ReactNode {
  const route = useVariantRoute(variants);

  return (
    <PrototypeBaseline defaultTone={defaultTone}>
      {children(route.variant)}
      {import.meta.env.DEV && variants.length > 1 && (
        <PrototypeSwitcher
          current={route.selected}
          onPrevious={() => route.cycle(-1)}
          onNext={() => route.cycle(1)}
          className={switcherClassName}
        />
      )}
    </PrototypeBaseline>
  );
}
