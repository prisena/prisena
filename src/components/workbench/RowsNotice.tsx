import { useId, useRef } from "react";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";

/** One persistent row-semantics title with a reversible explanation. */
export function RowsNotice({
  title,
  description,
  dismissed = false,
  dismissLabel,
  restoreLabel,
  onToggle,
}: {
  title: string;
  description: string;
  dismissed?: boolean;
  dismissLabel: string;
  restoreLabel: string;
  onToggle?(): void;
}) {
  const titleId = useId();
  const control = useRef<HTMLButtonElement>(null);
  const toggle = () => {
    onToggle?.();
    // React commits the replacement control before the next frame. The ref
    // remains local when multiple mounted Preview surfaces use this component.
    requestAnimationFrame(() => control.current?.focus());
  };

  if (dismissed && onToggle) {
    return (
      <button
        ref={control}
        type="button"
        className="rows-label"
        aria-label={restoreLabel}
        aria-expanded={false}
        title={restoreLabel}
        onClick={toggle}
      >
        <WorkbenchIcon name="chevron" />
        <strong>{title}</strong>
      </button>
    );
  }

  return (
    <div className="rows-notice" role="note" aria-labelledby={titleId}>
      <div>
        <strong id={titleId}>{title}</strong>
        <span>{description}</span>
      </div>
      {onToggle && (
        <button
          ref={control}
          type="button"
          className="rows-notice__dismiss"
          aria-label={dismissLabel}
          aria-expanded={true}
          title={dismissLabel}
          onClick={toggle}
        >
          <WorkbenchIcon name="close" />
        </button>
      )}
    </div>
  );
}
