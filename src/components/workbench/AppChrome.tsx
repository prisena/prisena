import type { ReactNode } from "react";
import { useI18n } from "../../i18n";
import { cx } from "../../shared/classNames";

export function AppChrome({
  compact = false,
  center,
  actions,
}: {
  compact?: boolean;
  center?: ReactNode;
  actions?: ReactNode;
}) {
  const { t } = useI18n();
  return (
    <header
      className={cx("app-chrome", compact && "is-compact")}
      data-tauri-drag-region="deep"
    >
      <div className="app-chrome__native-controls" aria-hidden="true" />
      <div className="app-chrome__identity">
        <div>
          <strong>{t("app.title")}</strong>
          <span className="prototype-label">{t("app.prototypeLabel")}</span>
        </div>
      </div>
      <div className="app-chrome__center">{center}</div>
      <div className="app-chrome__actions" role="toolbar" aria-label={t("commandCenter.groupActions")}>
        {actions}
      </div>
    </header>
  );
}
