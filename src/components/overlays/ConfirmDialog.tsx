import { useEffect, useId, useRef } from "react";

/**
 * A modal question with one confirming and one dismissing answer. Escape and
 * the dismissing button both decline; focus starts on the dismissing button,
 * so a stray Return never confirms a destructive answer.
 */
export function ConfirmDialog({
  open,
  title,
  body,
  confirmLabel,
  cancelLabel,
  destructive = false,
  onConfirm,
  onCancel,
}: {
  open: boolean;
  title: string;
  body: string;
  confirmLabel: string;
  cancelLabel: string;
  destructive?: boolean;
  onConfirm(): void;
  onCancel(): void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const keep = useRef<HTMLButtonElement>(null);
  const titleId = useId();
  const bodyId = useId();
  useEffect(() => {
    const element = dialog.current;
    if (!element) return;
    if (open && !element.open) {
      if (typeof element.showModal === "function") element.showModal();
      else element.setAttribute("open", "");
      keep.current?.focus();
    }
    if (!open && element.open) element.close();
  }, [open]);
  return (
    <dialog
      ref={dialog}
      className="confirm-dialog"
      role="alertdialog"
      aria-labelledby={titleId}
      aria-describedby={bodyId}
      onCancel={(event) => { event.preventDefault(); onCancel(); }}
    >
      <h2 id={titleId} className="confirm-dialog__title">{title}</h2>
      <p id={bodyId} className="confirm-dialog__body">{body}</p>
      <div className="confirm-dialog__actions">
        <button ref={keep} type="button" className="control-button" onClick={onCancel}>{cancelLabel}</button>
        <button
          type="button"
          className={destructive ? "control-button confirm-dialog__confirm is-destructive" : "control-button confirm-dialog__confirm"}
          onClick={onConfirm}
        >
          {confirmLabel}
        </button>
      </div>
    </dialog>
  );
}
