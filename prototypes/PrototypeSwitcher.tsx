import type { ReactNode } from "react";
import { VARIANT_CHORD_HINT } from "./harness/useVariantRoute";

export interface PrototypeVariant<Key extends string> {
  key: Key;
  name: string;
  stance: string;
}

/**
 * The review chrome: which variant is on screen, and how to reach the others.
 *
 * It stays collapsed to the variant key in a corner and expands on hover or
 * focus, because the previous bottom-centre bar covered the layouts it was
 * meant to help review — see the note in `harness/harness.css`.
 */
export function PrototypeSwitcher<Key extends string>({
  current,
  onPrevious,
  onNext,
  className,
}: {
  current: PrototypeVariant<Key>;
  onPrevious(): void;
  onNext(): void;
  className?: string;
}): ReactNode {
  return (
    <div
      className={className ? `prototype-switcher ${className}` : "prototype-switcher"}
      role="toolbar"
      aria-label={`Prototype variants — showing ${current.key}, ${current.name}`}
    >
      <span className="prototype-switcher__key" aria-hidden="true">
        {current.key}
      </span>
      <div className="prototype-switcher__body">
        <button type="button" onClick={onPrevious} aria-label="Previous variant">
          ←
        </button>
        <div className="prototype-switcher__label">
          <strong>
            {current.key} — {current.name}
          </strong>
          <span>
            {current.stance} · {VARIANT_CHORD_HINT}
          </span>
        </div>
        <button type="button" onClick={onNext} aria-label="Next variant">
          →
        </button>
      </div>
    </div>
  );
}
