import type { PluginOpenLoadingPresentation } from "../../formats/frontend/pluginCapabilities";
import { useI18n } from "../../i18n";
import { Spinner } from "../primitives/Spinner";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";

/** Parquet may change this content without owning the host's Open controls. */
export function ParquetOpenLoadingStatus({ phase, message, state }: PluginOpenLoadingPresentation) {
  const { t } = useI18n();
  return <div className="parquet-open-loading">
    <div className="opening-page__status-heading">
      <span className="opening-page__indicator" aria-hidden="true">
        {state === "failed" ? <WorkbenchIcon name="error" />
          : state === "queued" ? <span className="opening-queued-icon" />
            : <Spinner />}
      </span>
      <strong>{phase}</strong>
      {state === "running" && <span className="opening-page__live" aria-hidden="true">
        {t("workspace.openInProgress")}
      </span>}
    </div>
    {(state === "running" || state === "canceling")
      && <div className="opening-page__activity" aria-hidden="true"><span /></div>}
    <p className={state === "failed" ? "opening-page__failure" : undefined}>{message}</p>
  </div>;
}
