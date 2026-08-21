import { useI18n } from "../../i18n";
import type { InspectorErrorCategory } from "../../types";
import { WarningGlyph } from "../primitives/Glyphs";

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
