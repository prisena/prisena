import { useEffect, useRef } from "react";
import { useI18n } from "../../i18n";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";

export function RouteHeader({ title, onBack, actions }: { title: string; onBack(): void; actions?: React.ReactNode }) {
  const { t } = useI18n();
  const headingRef = useRef<HTMLHeadingElement>(null);
  // A menu-triggered route change removes the trigger. Give keyboard and
  // screen-reader users an explicit destination in the new inline page.
  useEffect(() => { headingRef.current?.focus({ preventScroll: true }); }, [title]);
  return (
    <header className={`connections-sidebar__route-header${actions ? " has-actions" : ""}`}>
      <button type="button" aria-label={t("connections.back")} onClick={onBack}>
        <WorkbenchIcon name="arrowLeft" />
      </button>
      <h3 ref={headingRef} tabIndex={-1}>{title}</h3>
      {actions}
    </header>
  );
}

export function Field({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <label className="connections-sidebar__field">
      <span>{label}</span>
      {children}
    </label>
  );
}

export function FormActions({
  busy,
  submitDisabled = false,
  onCancel,
  submitLabel,
}: {
  busy: boolean;
  submitDisabled?: boolean;
  onCancel(): void;
  submitLabel: string;
}) {
  const { t } = useI18n();
  return (
    <div className="connections-sidebar__form-actions">
      <button type="button" disabled={busy} onClick={onCancel}>{t("connections.cancel")}</button>
      <button type="submit" className="is-primary" disabled={busy || submitDisabled}>
        {busy ? t("connections.saving") : submitLabel}
      </button>
    </div>
  );
}
