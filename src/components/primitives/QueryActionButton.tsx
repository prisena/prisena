import { PlayGlyph } from "./PlayGlyph";
import { Spinner } from "./Spinner";

/**
 * One visual and accessibility interface for actions that read table data.
 *
 * Callers still own the important semantic distinction: a SQL action creates
 * an immutable Run, while a structural preview only reads a bounded window.
 * This module owns only their shared control behaviour and presentation hook.
 */
export function QueryActionButton({
  label,
  busyLabel,
  busy,
  disabled = false,
  title,
  controlsId,
  onAction,
}: {
  label: string;
  busyLabel: string;
  busy: boolean;
  disabled?: boolean;
  title?: string;
  controlsId?: string;
  onAction(): void;
}) {
  return (
    <button
      type="button"
      className="query-action-button"
      aria-busy={busy}
      aria-controls={controlsId}
      disabled={busy || disabled}
      title={title}
      onClick={onAction}
    >
      {busy ? <Spinner /> : <PlayGlyph />}
      {busy ? busyLabel : label}
    </button>
  );
}
