import { useI18n } from "../../i18n";
import { AppearanceMenu } from "../AppearanceMenu";
import { OpenSourceMenu } from "../InspectorViews";

/**
 * The leftmost Shell rail. The top hosts view items — Explorer is the only
 * view in this slice, and its item doubles as the sidebar's collapse toggle —
 * while the bottom hosts the relocated Open and Appearance utilities.
 */
export function ActivityBar({
  explorerVisible,
  onToggleExplorer,
  busy,
  disabled,
  onOpen,
  onOpenPaimonTable,
}: {
  explorerVisible: boolean;
  onToggleExplorer(): void;
  busy: boolean;
  disabled: boolean;
  onOpen(): void;
  onOpenPaimonTable(): void;
}) {
  const { t } = useI18n();
  return (
    <nav className="activity-bar" aria-label={t("shell.activityBar")}>
      <div className="activity-bar__views">
        <button
          type="button"
          className={`activity-bar__item ${explorerVisible ? "is-active" : ""}`}
          aria-pressed={explorerVisible}
          aria-label={t("shell.toggleExplorer")}
          title={t("shell.toggleExplorer")}
          onClick={onToggleExplorer}
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path
              d="M4.5 5h6l1.8 2h7.2v12h-15z"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.5"
              strokeLinejoin="round"
            />
          </svg>
        </button>
      </div>
      <div className="activity-bar__utilities">
        <OpenSourceMenu
          busy={busy}
          disabled={disabled}
          iconOnly
          onOpen={onOpen}
          onOpenPaimonTable={onOpenPaimonTable}
        />
        <AppearanceMenu />
      </div>
    </nav>
  );
}
