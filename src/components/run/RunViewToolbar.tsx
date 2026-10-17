import { useId, type ReactNode } from "react";
import { cx } from "../../shared/classNames";

/** The strip above one view of a Run's page: its second-view toggle and its reading. */
export function RunViewToolbar({ children }: { children: ReactNode }) {
  return <div className="run-view__toolbar">{children}</div>;
}

export interface RunViewToggleOption<T extends string> {
  readonly id: T;
  readonly label: string;
  /** Why this second view cannot be shown, stated beside it; `null` or absent when it can. */
  readonly unavailable?: string | null;
}

/**
 * A view's two second views (ADR-0182): Rows or Batches, Operators or
 * Observations. Each is an address of the Run's page, so choosing one is a
 * navigation; one the Run does not have stays visible, disabled, with its
 * reason as its description.
 */
export function RunViewToggle<T extends string>({ label, value, options, onSelect }: {
  label: string;
  value: T;
  options: readonly RunViewToggleOption<T>[];
  onSelect(value: T): void;
}) {
  const id = useId().replaceAll(":", "");
  return (
    <div className="segmented-control run-view__toggle" role="group" aria-label={label}>
      {options.map((option) => {
        const unavailable = option.unavailable ?? null;
        return (
          <button
            key={option.id}
            type="button"
            className={cx(option.id === value && "is-active")}
            aria-pressed={option.id === value}
            disabled={unavailable !== null}
            title={unavailable ?? undefined}
            aria-describedby={unavailable !== null ? `${id}-${option.id}` : undefined}
            onClick={() => { if (option.id !== value) onSelect(option.id); }}
          >
            {option.label}
          </button>
        );
      })}
      {options.map((option) => option.unavailable
        ? <span key={option.id} id={`${id}-${option.id}`} className="visually-hidden">{option.unavailable}</span>
        : null)}
    </div>
  );
}
