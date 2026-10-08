import { useEffect, useState, type ReactNode } from "react";
import { nativeWindowLabel } from "../../api";
import { startNativeWindowDrag } from "../../api/workspaceWindowPlatform";
import { useI18n } from "../../i18n";
import { cx } from "../../shared/classNames";

/**
 * The fields of a press the row's rule reads, and nothing else. React's own
 * mouse event satisfies it, and so does a test with no DOM to raise one.
 */
export interface ChromePress {
  button: number;
  detail: number;
  target: unknown;
  currentTarget: unknown;
  preventDefault: () => void;
}

/**
 * A press on the row moves the window the row is drawn in.
 *
 * Only a primary, single press whose target is the row element itself counts:
 * the leading column is `pointer-events: none`, and the centre and actions
 * columns are their own subtrees, so that one condition reproduces exactly the
 * regions the withdrawn drag-region attribute described, deep on the row and
 * false on those two columns.
 *
 * The window is named because a child's transport is its opener's: WebKit
 * refuses to replace the inherited `ipc` URL-scheme handler (ADR-0120), so
 * every `invoke` from an Editor Window arrives as the Workspace owner and an
 * unnamed `start_dragging` moves the owner instead of this window (ADR-0127).
 * The label the per-WebView bootstrap gives this document is right even though
 * its transport is not. Double-click-to-zoom is not reimplemented, because the
 * command it would send is granted by no Prisena capability. Where there is no
 * shell there is no label, and the press is left entirely alone.
 */
export function startChromeWindowDrag(press: ChromePress) {
  if (press.button !== 0 || press.detail !== 1) return;
  if (press.target !== press.currentTarget) return;
  const label = nativeWindowLabel();
  if (!label) return;
  press.preventDefault();
  void startNativeWindowDrag(label).catch(() => undefined);
}

/**
 * The one fused title row. Every Prisena window wears it — a Workspace owner
 * and an Editor Window alike (ADR-0126) — so it always carries the leading
 * column with its traffic-light spacer and the press that moves the window
 * through `plugin:window|start_dragging`.
 */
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
  // The shell gutters and the status bar follow the Window's focus as well
  // (tokens.css), so the state is mirrored on the root every plane reads.
  useEffect(() => {
    if (typeof document === "undefined") return;
    const root = document.documentElement;
    root.dataset.windowActive = String(windowActive);
    return () => {
      delete root.dataset.windowActive;
    };
  }, [windowActive]);
  return (
    <header
      className={cx(
        "app-chrome",
        compact && "is-compact",
        !windowActive && "is-inactive",
      )}
      onMouseDown={startChromeWindowDrag}
    >
      <div className="app-chrome__leading">
        <div className="app-chrome__native-controls" aria-hidden="true" />
        <div className="app-chrome__identity">
          <div>
            <strong>{t("app.title")}</strong>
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
