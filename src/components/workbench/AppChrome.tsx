import { useEffect, useState, type ReactNode } from "react";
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
  // Upstream dims the whole title strip while the Window is inactive. The
  // static renderer has no Window, so the strip starts active and only a real
  // focus event can dim it.
  const [windowActive, setWindowActive] = useState(true);
  useEffect(() => {
    if (typeof window === "undefined" || typeof document === "undefined") return;
    setWindowActive(document.hasFocus());
    const activate = () => setWindowActive(true);
    const deactivate = () => setWindowActive(false);
    window.addEventListener("focus", activate);
    window.addEventListener("blur", deactivate);
    return () => {
      window.removeEventListener("focus", activate);
      window.removeEventListener("blur", deactivate);
    };
  }, []);
  return (
    <header
      className={cx(
        "app-chrome",
        compact && "is-compact",
        !windowActive && "is-inactive",
      )}
      data-tauri-drag-region="deep"
    >
      <div className="app-chrome__leading">
        <div className="app-chrome__native-controls" aria-hidden="true" />
        <div className="app-chrome__identity">
          <div>
            <strong>{t("app.title")}</strong>
            <span className="prototype-label">{t("app.prototypeLabel")}</span>
          </div>
        </div>
      </div>
      <div className="app-chrome__center">{center}</div>
      <div className="app-chrome__actions" role="toolbar" aria-label={t("commandCenter.groupActions")}>
        {actions}
      </div>
    </header>
  );
}
