import { useI18n } from "../../i18n";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";

/**
 * The leftmost Shell rail retains only the Workspace Explorer entry. Outline
 * and Evidence are Tool Views managed through Region controls and View move
 * menus rather than additional top-level activity destinations.
 */
export function ActivityBar({
  explorerActive,
  onToggleExplorer,
}: {
  explorerActive: boolean;
  onToggleExplorer(): void;
}) {
  const { t } = useI18n();
  return (
    <nav className="activity-bar" aria-label={t("shell.activityBar")}>
      <div className="activity-bar__views">
        <button
          type="button"
          className={`activity-bar__item ${explorerActive ? "is-active" : ""}`}
          aria-label={t("shell.toggleExplorer")}
          aria-pressed={explorerActive}
          title={t("shell.toggleExplorer")}
          onClick={onToggleExplorer}
        >
          <WorkbenchIcon name="explorer" />
        </button>
      </div>
      <div className="activity-bar__utilities" />
    </nav>
  );
}
