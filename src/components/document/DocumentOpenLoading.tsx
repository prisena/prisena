import { useI18n } from "../../i18n";
import type { PluginOpenLoadingPresentation } from "../../formats/frontend/pluginCapabilities";
import { Spinner } from "../primitives/Spinner";

/** The Open loading state every document plugin shares inside the Opening Tab. */
export function DocumentOpenLoading({ phase, message, state }: PluginOpenLoadingPresentation) {
  const { t } = useI18n();
  return (
    <div className="document-open-loading" role={state === "failed" ? "alert" : "status"}>
      <div className="opening-page__status-heading">
        {state !== "failed" && <span className="opening-page__indicator" aria-hidden="true"><Spinner /></span>}
        <strong>{phase}</strong>
      </div>
      <p className={state === "failed" ? "opening-page__failure" : undefined}>{message}</p>
      {state !== "failed" && <p className="document-open-loading__hint">{t("document.openLoading")}</p>}
    </div>
  );
}
