import { useId } from "react";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";

/** A dismissible row-semantics explanation; dismissal leaves no collapsed row. */
export function RowsNotice({
  title,
  description,
  dismissed = false,
  dismissLabel,
  onDismiss,
}: {
  title: string;
  description: string;
  dismissed?: boolean;
  dismissLabel: string;
  onDismiss?(): void;
}) {
  const titleId = useId();
  if (dismissed) return null;

  return (
    <div className="rows-notice" role="note" aria-labelledby={titleId}>
      <div>
        <strong id={titleId}>{title}</strong>
        <span>{description}</span>
      </div>
      {onDismiss && (
        <button
          type="button"
          className="rows-notice__dismiss"
          aria-label={dismissLabel}
          title={dismissLabel}
          onClick={onDismiss}
        >
          <WorkbenchIcon name="close" />
        </button>
      )}
    </div>
  );
}
