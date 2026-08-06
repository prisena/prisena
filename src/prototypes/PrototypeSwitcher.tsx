import type { ReactNode } from "react";

export interface PrototypeVariant<Key extends string> {
  key: Key;
  name: string;
  stance: string;
}

export function PrototypeSwitcher<Key extends string>({
  current,
  onPrevious,
  onNext,
  className = "prototype-switcher",
}: {
  current: PrototypeVariant<Key>;
  onPrevious(): void;
  onNext(): void;
  className?: string;
}): ReactNode {
  return (
    <div className={className} role="toolbar" aria-label="Prototype variants">
      <button type="button" onClick={onPrevious} aria-label="Previous variant">←</button>
      <div>
        <strong>{current.key} — {current.name}</strong>
        <span>{current.stance} · use ← → outside controls</span>
      </div>
      <button type="button" onClick={onNext} aria-label="Next variant">→</button>
    </div>
  );
}
