import { useI18n } from "../../i18n";
import type { InspectorErrorCategory } from "../../types";

export function ErrorBanner({
  error,
  category,
  onDismiss,
}: {
  error: string | null;
  category?: InspectorErrorCategory | null;
  onDismiss?(): void;
}) {
  const { t } = useI18n();
  if (!error) return null;
  return (
    <div
      className="error-banner"
      role="alert"
      data-error-category={category ?? undefined}
    >
      <WarningGlyph />
      <span>{error}</span>
      {onDismiss && <button onClick={onDismiss}>{t("error.dismiss")}</button>}
    </div>
  );
}

function WarningGlyph() {
  return (
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <path d="M8 1.8 15 14H1z" />
      <path d="M8 5.4v4.3M8 12.1v.1" />
    </svg>
  );
}
